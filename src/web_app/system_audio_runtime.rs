//! System playback recognition and optional subtitle translation.

use super::*;
use crate::web_config::AudioSource;

#[tauri::command]
pub(super) async fn audio_applications() -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(crate::platform::audio_apps::list)
        .await
        .map_err(error)?
        .map_err(error)
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum SubtitleSource {
    Device(String),
    Application(String),
    Tab(u64),
    Track,
    Waiting(&'static str),
}

fn subtitle_source(config: &UiConfig, track_active: bool, tab: Option<u64>) -> SubtitleSource {
    match &config.system_audio_source {
        AudioSource::Application { path } if path.is_empty() => {
            SubtitleSource::Waiting("请先选择要识别的程序")
        }
        AudioSource::Application { path } => SubtitleSource::Application(path.clone()),
        AudioSource::Tab => tab
            .map(SubtitleSource::Tab)
            .unwrap_or(SubtitleSource::Waiting(
                "请在目标标签页点击 to_words 扩展图标",
            )),
        AudioSource::PreferCaptions if track_active => SubtitleSource::Track,
        AudioSource::System | AudioSource::PreferCaptions => {
            SubtitleSource::Device(config.system_audio_device.clone())
        }
    }
}

// Each new visible caption invalidates stale network work. Bound the number
// of requests even when the connection stalls during continuous playback.
struct TranslationJob {
    seq: u64,
    original: String,
    target: String,
    source: Option<String>,
    style: ai::PolitenessLevel,
}

struct TranslationUpdate {
    seq: u64,
    result: Result<String, String>,
    complete: bool,
    skip_review: bool,
}

struct LiveTranslation {
    seq: Arc<AtomicU64>,
    jobs: mpsc::SyncSender<TranslationJob>,
    updates: Receiver<TranslationUpdate>,
    original: String,
    provisional: bool,
    text: String,
    complete: bool,
    skip_review: bool,
}

fn subtitle_target(config: &UiConfig) -> &str {
    if config.source_language == "auto" {
        "cn"
    } else {
        &config.source_language
    }
}

impl LiveTranslation {
    fn new() -> Self {
        let seq = Arc::new(AtomicU64::new(0));
        let (jobs, queue) = mpsc::sync_channel::<TranslationJob>(4);
        let queue = Arc::new(Mutex::new(queue));
        let (tx, updates) = mpsc::channel();
        for _ in 0..3 {
            let (queue, tx, latest) = (queue.clone(), tx.clone(), seq.clone());
            std::thread::spawn(move || {
                loop {
                    let job = { queue.lock().unwrap().recv() };
                    let Ok(job) = job else { break };
                    let current = || latest.load(Ordering::Acquire) == job.seq;
                    if !current() {
                        continue;
                    }
                    if let Some(source) = &job.source
                        && let Some(text) = storage::subtitle_match(
                            &library_name(&job.target, source),
                            &job.original,
                        )
                    {
                        let _ = tx.send(TranslationUpdate {
                            seq: job.seq,
                            result: Ok(text),
                            complete: true,
                            skip_review: true,
                        });
                        continue;
                    }
                    if !current() {
                        continue;
                    }
                    let result = match credentials::load_key() {
                        Ok(Some(key)) if !key.trim().is_empty() && current() => {
                            let mut last = None;
                            ai::translate_subtitle_text(
                                &job.original,
                                &job.target,
                                &key,
                                job.style,
                                |text| {
                                    if !current() {
                                        return false;
                                    }
                                    if last.is_none_or(|time: Instant| {
                                        time.elapsed() >= Duration::from_millis(40)
                                    }) {
                                        last = Some(Instant::now());
                                        return tx
                                            .send(TranslationUpdate {
                                                seq: job.seq,
                                                result: Ok(text.into()),
                                                complete: false,
                                                skip_review: false,
                                            })
                                            .is_ok();
                                    }
                                    true
                                },
                            )
                            .map_err(error)
                        }
                        _ => Err("请先设置 DeepSeek API Key".into()),
                    };
                    if current() {
                        let _ = tx.send(TranslationUpdate {
                            seq: job.seq,
                            result,
                            complete: true,
                            skip_review: false,
                        });
                    }
                }
            });
        }
        Self {
            seq,
            jobs,
            updates,
            original: String::new(),
            provisional: false,
            text: String::new(),
            complete: false,
            skip_review: false,
        }
    }

    fn clear(&mut self) {
        self.seq.fetch_add(1, Ordering::AcqRel);
        self.original.clear();
        self.text.clear();
        self.complete = false;
        self.skip_review = false;
        self.provisional = false;
    }

    fn start(
        &mut self,
        config: &UiConfig,
        original: &str,
        provisional: bool,
        track: bool,
    ) -> VoiceDisplay {
        let target = subtitle_target(config);
        let mut display = VoiceDisplay {
            original: original.into(),
            ..Default::default()
        };
        // Reuse the preview request if final recognition confirms its exact text.
        if self.original == original && (!self.complete || !self.text.is_empty()) {
            self.provisional = provisional;
            display.result = self.text.clone();
            return display;
        }
        self.clear();
        if !config.system_audio_translate {
            return display;
        }
        let detected = translation_language::detect_source_language(original);
        let configured = recognition_language(config);
        if (!track && configured == target) || detected == Some(target) {
            return display;
        }
        self.original = original.into();
        self.provisional = provisional;
        let source = detected.or_else(|| (!track && configured != "auto").then_some(configured));
        let job = TranslationJob {
            seq: self.seq.load(Ordering::Acquire),
            original: original.into(),
            target: target.into(),
            source: source.map(str::to_owned),
            style: config.ai_politeness,
        };
        if self.jobs.try_send(job).is_err() {
            self.complete = true;
            if !provisional {
                display.status = "翻译繁忙，请稍候".into();
            }
        }
        display
    }

    fn poll(&mut self) -> Option<VoiceDisplay> {
        let mut display = None;
        for update in self.updates.try_iter() {
            if update.seq != self.seq.load(Ordering::Acquire) {
                continue;
            }
            self.complete = update.complete;
            self.skip_review = update.skip_review;
            let mut status = String::new();
            match update.result {
                Ok(text) => self.text = text,
                Err(reason) => {
                    self.text.clear();
                    if !self.provisional {
                        status = format!("字幕翻译失败：{reason}");
                    }
                }
            }
            display = Some(VoiceDisplay {
                original: self.original.clone(),
                result: self.text.clone(),
                status,
            });
        }
        display
    }
}

/// Subtitle translations use the same cache and AI review as microphone speech.
/// A known recognition language is required so the pair cannot enter the wrong library.
fn subtitle_cache_request(
    config: &UiConfig,
    original: &str,
    translated: &str,
    session_id: u64,
    previous: Option<String>,
) -> Option<VoiceCacheRequest> {
    let original = original.trim();
    let translated = translated.trim();
    if original == translated
        || voice_word_cache::is_obviously_bad(original)
        || voice_word_cache::is_obviously_bad(translated)
    {
        return None;
    }
    let target = if config.source_language == "auto" {
        "cn"
    } else {
        config.source_language.as_str()
    };
    let configured = if config.system_audio_language == "target" {
        config.translation_language.as_str()
    } else {
        config.system_audio_language.as_str()
    };
    let source = match translation_language::detect_source_language(original) {
        Some(language) => language,
        None if !matches!(configured, "auto" | "")
            && translation_language::accepts_same_language_text(original, configured) =>
        {
            configured
        }
        None => return None,
    };
    if source == target || translation_language::normalize_language_code(source).is_empty() {
        return None;
    }
    Some(VoiceCacheRequest {
        candidate: AiCandidate {
            source: original.to_owned(),
            translated: translated.to_owned(),
            pronunciation: String::new(),
            source_language_code: target.to_owned(),
            language_code: source.to_owned(),
            direction: ai::TranslationDirection::Reverse,
        },
        session_id,
        previous,
        next: None,
    })
}

#[tauri::command]
pub(super) fn get_system_audio_display(state: State<'_, WebState>) -> Result<VoiceDisplay, String> {
    state
        .system_audio_display
        .lock()
        .map(|value| value.clone())
        .map_err(error)
}

pub(super) fn toggle_system_audio(app: &AppHandle) {
    use tauri::Emitter;
    let changed = change_system_audio(app, None);
    if let Err(reason) = changed {
        eprintln!("切换系统声音字幕失败：{reason}");
        let _ = app.emit_to("settings", "system-audio-status", reason);
    }
}

pub(super) fn change_system_audio(app: &AppHandle, desired: Option<bool>) -> Result<bool, String> {
    use tauri::Emitter;
    let state = app.state::<WebState>();
    let changed = (|| -> Result<bool, String> {
        let mut config = state.config.lock().map_err(error)?;
        let enabled =
            desired.unwrap_or(!(config.system_audio_monitor && config.system_audio_translate));
        let mut next = config.clone();
        next.system_audio_monitor = enabled;
        next.system_audio_translate = enabled;
        save_ui_config(&next).map_err(error)?;
        *config = next;
        Ok(enabled)
    })();
    match changed {
        Ok(enabled) => {
            let status = if enabled {
                "系统声音字幕与翻译已开启"
            } else {
                "系统声音字幕与翻译已关闭"
            };
            let _ = app.emit_to("settings", "system-audio-toggle", enabled);
            let _ = app.emit_to("settings", "system-audio-status", status);
            Ok(enabled)
        }
        Err(reason) => Err(reason),
    }
}

fn position_system_audio(app: &AppHandle) {
    let Some(window) = app.get_webview_window("system_audio") else {
        return;
    };
    let saved = app
        .state::<WebState>()
        .config
        .lock()
        .ok()
        .and_then(|config| config.subtitle_bounds);
    let (x, y, width, height) = if let Some(bounds) = saved.and_then(|saved| {
        crate::platform::window_monitor::restored_subtitle_bounds(
            saved.x,
            saved.y,
            saved.width,
            saved.height,
        )
    }) {
        bounds
    } else {
        let height = 115_u32;
        let Some((x, y, width)) = crate::platform::window_monitor::subtitle_bounds(1020, height)
        else {
            return;
        };
        (x, y, width, height)
    };
    let _ = window.set_size(tauri::Size::Physical(tauri::PhysicalSize::new(
        width, height,
    )));
    let _ = window.set_position(tauri::Position::Physical(tauri::PhysicalPosition::new(
        x, y,
    )));
}

fn show_subtitle(app: &AppHandle, display: VoiceDisplay) -> bool {
    use tauri::Emitter;
    if let Ok(mut current) = app.state::<WebState>().system_audio_display.lock() {
        *current = display.clone();
    }
    if let Some(window) = app.get_webview_window("system_audio") {
        if !window.is_visible().unwrap_or(false) {
            position_system_audio(app);
        }
        let shown = window.show();
        let sent = app.emit_to("system_audio", "system-audio-display", display);
        if let Err(reason) = &shown {
            eprintln!("系统声音字幕窗口无法显示：{reason}");
            if let Ok(mut current) = app.state::<WebState>().system_audio_display.lock() {
                current.status = format!("系统声音字幕窗口无法显示：{reason}");
            }
        }
        if let Err(reason) = &sent {
            eprintln!("系统声音字幕更新失败：{reason}");
        }
        shown.is_ok() && sent.is_ok()
    } else {
        if let Ok(mut current) = app.state::<WebState>().system_audio_display.lock() {
            current.status = "系统声音字幕窗口不存在".into();
        }
        false
    }
}

#[tauri::command]
pub(super) fn save_subtitle_bounds(
    bounds: crate::web_config::SubtitleBounds,
    state: State<'_, WebState>,
) -> Result<(), String> {
    let mut config = state.config.lock().map_err(error)?;
    config.subtitle_bounds = Some(bounds);
    *config = config.clone().normalized();
    save_ui_config(&config).map_err(error)
}

fn recognition_language(config: &UiConfig) -> &'static str {
    let selected = if config.system_audio_language == "target" {
        config.translation_language.as_str()
    } else {
        config.system_audio_language.as_str()
    };
    match selected {
        "cn" | "zh_tw" => "cn",
        "en" => "en",
        "ja" => "ja",
        "ko" => "ko",
        _ => "auto",
    }
}

fn hide_subtitle(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("system_audio") {
        let _ = window.hide();
    }
}

pub(super) fn start_system_audio_worker(app: AppHandle) {
    std::thread::spawn(move || {
        let session_seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;
        let mut translation = LiveTranslation::new();
        let mut translation_options = None;
        let mut preview_id = 0;
        let mut session: Option<VoiceSession> = None;
        let mut active_settings = None;
        let timing = voice::PlaybackTiming::new(0.8, 5.0);
        let mut generation = 0_u64;
        let mut latest_utterance = 0_u64;
        let mut latest_final_id = 0_u64;
        let mut latest_partial_id = 0_u64;
        let mut browser_was_active = false;
        let mut last_browser_text = String::new();
        let mut empty_utterances = 0_u32;
        let mut hide_at: Option<Instant> = None;
        let mut retry_at = Instant::now();
        let mut was_enabled = false;
        let mut recent_text: Option<(String, Instant)> = None;
        let mut previous_cached_subtitle: Option<String> = None;
        let mut awaiting_audio_since: Option<Instant> = None;
        loop {
            let config = match app.state::<WebState>().config.lock() {
                Ok(config) => config.clone(),
                Err(_) => break,
            };
            let (track_active, browser_text, tab) = app
                .state::<WebState>()
                .browser_caption
                .lock()
                .map(|mut caption| {
                    let tab = caption.poll_tab(
                        config.system_audio_monitor
                            && config.system_audio_source == AudioSource::Tab,
                    );
                    (caption.active(), caption.text.clone(), tab)
                })
                .unwrap_or_default();
            let options = (
                config.system_audio_translate,
                config.ai_politeness,
                config.source_language.clone(),
            );
            if translation_options.as_ref() != Some(&options) {
                translation.clear();
                last_browser_text.clear();
                recent_text = None;
                translation_options = Some(options);
            }
            let source = subtitle_source(&config, track_active, tab);
            let browser_active = config.system_audio_monitor && source == SubtitleSource::Track;
            timing.update(
                config.system_audio_silence_seconds,
                config.system_audio_max_segment_seconds,
            );
            let settings = (
                config.voice_backend.clone(),
                source.clone(),
                recognition_language(&config).to_owned(),
            );
            if !config.system_audio_monitor {
                if was_enabled {
                    generation = generation.wrapping_add(1);
                    translation.clear();
                    previous_cached_subtitle = None;
                    // The shortcut also turns both switches off. Show that
                    // transition so it cannot be mistaken for a failed hotkey.
                    show_subtitle(
                        &app,
                        VoiceDisplay {
                            status: "系统声音字幕与翻译已关闭".into(),
                            ..Default::default()
                        },
                    );
                    hide_at = Some(Instant::now() + Duration::from_secs(2));
                    awaiting_audio_since = None;
                }
                if let Some(mut active) = session.take() {
                    active.cancel_for_handoff();
                }
                active_settings = None;
                was_enabled = false;
            } else {
                if active_settings.as_ref() != Some(&settings) {
                    // Drop the old receiver and invalidate in-flight translations before
                    // starting the next source, even when it is not available yet.
                    generation = generation.wrapping_add(1);
                    translation.clear();
                    if let Some(mut active) = session.take() {
                        active.cancel_for_handoff();
                    }
                    previous_cached_subtitle = None;
                    recent_text = None;
                    awaiting_audio_since = None;
                    retry_at = Instant::now();
                    active_settings = Some(settings);
                    if let SubtitleSource::Waiting(status) = &source {
                        show_subtitle(
                            &app,
                            VoiceDisplay {
                                status: (*status).into(),
                                ..Default::default()
                            },
                        );
                        hide_at = Some(Instant::now() + Duration::from_secs(4));
                    }
                }
                was_enabled = true;
                if !matches!(source, SubtitleSource::Waiting(_) | SubtitleSource::Track)
                    && session.is_none()
                    && Instant::now() >= retry_at
                {
                    let playback = match &source {
                        SubtitleSource::Device(id) => voice::Playback::Device(id.clone()),
                        SubtitleSource::Application(path) => {
                            voice::Playback::Application(path.clone())
                        }
                        SubtitleSource::Tab(id) => {
                            let Some(input) = app
                                .state::<WebState>()
                                .browser_caption
                                .lock()
                                .ok()
                                .and_then(|mut state| state.subscribe(*id))
                            else {
                                continue;
                            };
                            voice::Playback::Tab(input)
                        }
                        SubtitleSource::Track | SubtitleSource::Waiting(_) => unreachable!(),
                    };
                    match voice::start_playback(
                        &config.voice_backend,
                        timing.clone(),
                        playback,
                        recognition_language(&config),
                    ) {
                        Ok(started) => {
                            generation = generation.wrapping_add(1);
                            translation.clear();
                            previous_cached_subtitle = None;
                            latest_utterance = 0;
                            latest_final_id = 0;
                            latest_partial_id = 0;
                            preview_id = 0;
                            empty_utterances = 0;
                            session = Some(started);
                            awaiting_audio_since = Some(Instant::now());
                            show_subtitle(
                                &app,
                                VoiceDisplay {
                                    status: match source {
                                        SubtitleSource::Application(_) => "正在监听指定程序的声音…",
                                        SubtitleSource::Tab(_) => "正在监听指定标签页的声音…",
                                        _ => "正在监听系统播放声音…",
                                    }
                                    .into(),
                                    ..Default::default()
                                },
                            );
                            hide_at = Some(Instant::now() + Duration::from_secs(3));
                        }
                        Err(reason) => {
                            let status = format!("系统声音监听无法启动：{reason:#}");
                            eprintln!("{status}");
                            show_subtitle(
                                &app,
                                VoiceDisplay {
                                    status,
                                    ..Default::default()
                                },
                            );
                            hide_at = Some(Instant::now() + Duration::from_secs(4));
                            retry_at = Instant::now() + Duration::from_secs(8);
                        }
                    }
                }
            }

            if browser_active != browser_was_active {
                generation = generation.wrapping_add(1);
                translation.clear();
                previous_cached_subtitle = None;
                last_browser_text.clear();
                browser_was_active = browser_active;
            }
            if browser_active && !browser_text.is_empty() && browser_text != last_browser_text {
                last_browser_text = browser_text.clone();
                let display = translation.start(&config, &browser_text, false, true);
                show_subtitle(&app, display);
                hide_at = Some(Instant::now() + Duration::from_secs(5));
            }

            let events = session
                .as_ref()
                .map(|active| active.receiver.try_iter().collect::<Vec<_>>())
                .unwrap_or_default();
            for event in events {
                match event {
                    VoiceEvent::Partial(id, text)
                        if config.system_audio_monitor
                            && !browser_active
                            && id > latest_final_id =>
                    {
                        let original = text.trim().to_owned();
                        if !original.is_empty() && !voice_word_cache::is_obviously_bad(&original) {
                            // A new preview must not interrupt a confirmed translation.
                            if id == preview_id
                                || (!translation.provisional
                                    && !translation.complete
                                    && !translation.original.is_empty())
                            {
                                continue;
                            }
                            latest_partial_id = id;
                            // Limit speculative translation to one meaningful prefix per utterance.
                            let display = if config.system_audio_translate
                                && original.chars().filter(|c| c.is_alphanumeric()).count() >= 2
                            {
                                let display = translation.start(&config, &original, true, false);
                                if !translation.original.is_empty() {
                                    preview_id = id;
                                }
                                display
                            } else {
                                translation.clear();
                                VoiceDisplay {
                                    original,
                                    ..Default::default()
                                }
                            };
                            show_subtitle(&app, display);
                            hide_at = Some(Instant::now() + Duration::from_secs(5));
                        }
                    }
                    VoiceEvent::SpeechStarted(_) if config.system_audio_monitor => {
                        if browser_active {
                            continue;
                        }
                        awaiting_audio_since = None;
                        if latest_utterance == 0 && empty_utterances == 0 {
                            show_subtitle(
                                &app,
                                VoiceDisplay {
                                    status: "检测到播放声音，正在生成字幕…".into(),
                                    ..Default::default()
                                },
                            );
                            hide_at = Some(Instant::now() + Duration::from_secs(5));
                        }
                    }
                    VoiceEvent::Recognizing(id) if config.system_audio_monitor => {
                        if browser_active {
                            continue;
                        }
                        if latest_partial_id == id {
                            continue;
                        }
                        if latest_utterance == 0 && empty_utterances == 0 {
                            show_subtitle(
                                &app,
                                VoiceDisplay {
                                    status: "正在识别系统播放声音…".into(),
                                    ..Default::default()
                                },
                            );
                            hide_at = Some(Instant::now() + Duration::from_secs(5));
                        }
                    }
                    VoiceEvent::Utterance(id, Ok(text)) if config.system_audio_monitor => {
                        latest_final_id = id;
                        if browser_active || id < latest_partial_id {
                            continue;
                        }
                        let original = text.trim().to_owned();
                        if original.is_empty() || voice_word_cache::is_obviously_bad(&original) {
                            // Noise in a later segment cannot invalidate a confirmed sentence.
                            if latest_partial_id == id {
                                translation.clear();
                            }
                            empty_utterances = empty_utterances.saturating_add(1);
                            if let Some(active) = &session {
                                active
                                    .trace
                                    .record(id, "subtitle_text", None, "empty_or_bad");
                            }
                            if latest_utterance == 0 {
                                show_subtitle(
                                    &app,
                                    VoiceDisplay {
                                        status: "已收到声音，但尚未识别出可显示的文字".into(),
                                        ..Default::default()
                                    },
                                );
                                hide_at = Some(Instant::now() + Duration::from_secs(4));
                            } else if latest_partial_id == id {
                                hide_subtitle(&app);
                                hide_at = None;
                            }
                            continue;
                        }
                        empty_utterances = 0;
                        if recent_text.as_ref().is_some_and(|(last, when)| {
                            last == &original && when.elapsed() < Duration::from_secs(2)
                        }) && latest_partial_id != id
                        {
                            continue;
                        }
                        latest_utterance = id;
                        recent_text = Some((original.clone(), Instant::now()));
                        let display = translation.start(&config, &original, false, false);
                        let displayed = show_subtitle(&app, display);
                        if let Some(active) = &session {
                            active.trace.record(
                                id,
                                "subtitle_display",
                                None,
                                if displayed { "ok" } else { "error" },
                            );
                        }
                        hide_at = Some(Instant::now() + Duration::from_secs(5));
                    }
                    VoiceEvent::Utterance(id, Err(reason)) if config.system_audio_monitor => {
                        if browser_active || id < latest_partial_id {
                            continue;
                        }
                        latest_final_id = id;
                        eprintln!("系统声音识别失败：{reason}");
                        if !translation.provisional
                            && !translation.complete
                            && !translation.original.is_empty()
                        {
                            continue;
                        }
                        translation.clear();
                        show_subtitle(
                            &app,
                            VoiceDisplay {
                                status: format!("系统声音识别失败：{reason}"),
                                ..Default::default()
                            },
                        );
                        hide_at = Some(Instant::now() + Duration::from_secs(3));
                    }
                    VoiceEvent::Stopped(reason) => {
                        session = None;
                        awaiting_audio_since = None;
                        if let Some(reason) = reason {
                            if config.system_audio_monitor && !browser_active {
                                let status = format!("系统声音监听已中断：{reason}");
                                eprintln!("{status}");
                                show_subtitle(
                                    &app,
                                    VoiceDisplay {
                                        status,
                                        ..Default::default()
                                    },
                                );
                                hide_at = Some(Instant::now() + Duration::from_secs(4));
                                retry_at = Instant::now() + Duration::from_secs(8);
                            }
                        } else {
                            retry_at = Instant::now();
                        }
                    }
                    _ => {}
                }
            }
            if !browser_active
                && awaiting_audio_since
                    .is_some_and(|since| since.elapsed() >= Duration::from_secs(10))
            {
                awaiting_audio_since = None;
                show_subtitle(
                    &app,
                    VoiceDisplay {
                        status: match source {
                            SubtitleSource::Application(_) => {
                                "未检测到指定程序的声音，请确认程序正在播放"
                            }
                            SubtitleSource::Tab(_) => {
                                "未检测到指定标签页的声音，请确认页面正在播放"
                            }
                            _ => "未检测到播放声音，请在设置中选择视频使用的播放设备",
                        }
                        .into(),
                        ..Default::default()
                    },
                );
                hide_at = Some(Instant::now() + Duration::from_secs(6));
            }
            let awaiting_first = translation.text.is_empty();
            if let Some(display) = translation.poll() {
                if awaiting_first
                    && !display.result.is_empty()
                    && let Some(active) = &session
                {
                    let id = if translation.provisional {
                        latest_partial_id
                    } else {
                        latest_utterance
                    };
                    active.trace.record(
                        id,
                        "subtitle_first_translation",
                        None,
                        if translation.skip_review {
                            "dictionary"
                        } else {
                            "api"
                        },
                    );
                }
                show_subtitle(&app, display);
                hide_at = Some(Instant::now() + Duration::from_secs(6));
            }
            // Only completed translations of confirmed speech may enter review.
            if translation.complete
                && !translation.provisional
                && !translation.skip_review
                && !translation.text.is_empty()
            {
                translation.skip_review = true;
                if let Some(request) = subtitle_cache_request(
                    &config,
                    &translation.original,
                    &translation.text,
                    session_seed.wrapping_add(generation),
                    previous_cached_subtitle.clone(),
                ) && let Some(sender) = app
                    .state::<WebState>()
                    .voice_cache
                    .lock()
                    .ok()
                    .and_then(|value| value.clone())
                    && sender.send(CacheCommand::Candidate(request)).is_ok()
                {
                    previous_cached_subtitle = Some(translation.original.clone());
                }
            }
            if browser_active && !browser_text.is_empty() {
                hide_at = Some(Instant::now() + Duration::from_secs(5));
            }
            if hide_at.is_some_and(|deadline| Instant::now() >= deadline) {
                hide_subtitle(&app);
                hide_at = None;
            }
            std::thread::sleep(Duration::from_millis(if config.system_audio_monitor {
                16
            } else {
                80
            }));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{UiConfig, recognition_language, subtitle_cache_request};
    use crate::ai::TranslationDirection;

    #[test]
    fn matching_final_promotes_preview_and_ignores_late_tokens() {
        use super::*;
        let (jobs, queue) = mpsc::sync_channel(1);
        let (tx, updates) = mpsc::channel();
        let mut live = LiveTranslation {
            seq: Arc::new(AtomicU64::new(0)),
            jobs,
            updates,
            original: String::new(),
            provisional: false,
            text: String::new(),
            complete: false,
            skip_review: false,
        };
        let config = UiConfig {
            system_audio_translate: true,
            ..Default::default()
        };
        live.start(&config, "Good morning", true, false);
        let first = queue.try_recv().unwrap();
        let send = |seq, text: &str, complete| {
            tx.send(TranslationUpdate {
                seq,
                result: Ok(text.into()),
                complete,
                skip_review: false,
            })
            .unwrap()
        };
        send(first.seq, "早", false);
        assert_eq!(live.poll().unwrap().result, "早");
        assert!(!live.complete && live.provisional);
        assert_eq!(
            live.start(&config, "Good morning", false, false).result,
            "早"
        );
        assert!(queue.try_recv().is_err());
        send(first.seq, "早上好", true);
        assert_eq!(live.poll().unwrap().result, "早上好");
        assert!(live.complete && !live.provisional);
        live.start(&config, "Good evening", false, false);
        send(first.seq, "过期", true);
        assert!(live.poll().is_none());
        live.clear();
        send(queue.try_recv().unwrap().seq, "过期", true);
        assert!(live.poll().is_none());
    }

    #[test]
    fn selected_sources_never_fall_back_to_unrelated_audio_or_tracks() {
        use super::{AudioSource, SubtitleSource, subtitle_source};
        let mut config = UiConfig::default();
        assert_eq!(
            subtitle_source(&config, true, Some(5)),
            SubtitleSource::Device(String::new())
        );
        config.system_audio_source = AudioSource::Application {
            path: String::new(),
        };
        assert!(matches!(
            subtitle_source(&config, true, None),
            SubtitleSource::Waiting(_)
        ));
        config.system_audio_source = AudioSource::Application {
            path: "player.exe".into(),
        };
        assert_eq!(
            subtitle_source(&config, true, Some(5)),
            SubtitleSource::Application("player.exe".into())
        );
        config.system_audio_source = AudioSource::Tab;
        assert_eq!(
            subtitle_source(&config, true, Some(5)),
            SubtitleSource::Tab(5)
        );
        assert!(matches!(
            subtitle_source(&config, true, None),
            SubtitleSource::Waiting(_)
        ));
        config.system_audio_source = AudioSource::PreferCaptions;
        assert_eq!(subtitle_source(&config, true, None), SubtitleSource::Track);
        assert!(matches!(
            subtitle_source(&config, false, None),
            SubtitleSource::Device(_)
        ));
    }

    #[test]
    fn subtitle_language_follows_target_unless_overridden() {
        let mut config = UiConfig::default();
        config.translation_language = "ko".into();
        config.system_audio_language = "target".into();
        assert_eq!(recognition_language(&config), "ko");
        config.system_audio_language = "ja".into();
        assert_eq!(recognition_language(&config), "ja");
        config.system_audio_language = "auto".into();
        assert_eq!(recognition_language(&config), "auto");
    }

    #[test]
    fn reviewed_subtitle_uses_recognized_language_as_library_key() {
        let mut config = UiConfig::default();
        config.source_language = "cn".into();
        config.translation_language = "ko".into();
        config.system_audio_language = "target".into();
        let request = subtitle_cache_request(&config, "안녕하세요", "你好", 7, None).unwrap();
        assert_eq!(request.candidate.source_language_code, "cn");
        assert_eq!(request.candidate.language_code, "ko");
        assert_eq!(request.candidate.direction, TranslationDirection::Reverse);
        assert!(subtitle_cache_request(&config, "안녕하세요", "안녕하세요", 7, None).is_none());
        assert!(subtitle_cache_request(&config, "[no_speech]", "你好", 7, None).is_none());
        config.system_audio_language = "ja".into();
        assert_eq!(
            subtitle_cache_request(&config, "안녕하세요", "你好", 7, None)
                .unwrap()
                .candidate
                .language_code,
            "ko"
        );
    }
}
