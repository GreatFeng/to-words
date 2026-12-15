//! React 运行时使用的设置模型和路径。迁移期与旧版配置保持相同的 JSON 字段。

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::ai::PolitenessLevel;
use crate::domain::{storage, translation_language};

/// Temporarily disables every selected-text entry point while retaining saved values.
pub(crate) const SELECTED_TEXT_TRANSLATION_ACTIVE: bool = false;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct UiConfig {
    pub(crate) input: InputConfig,
    pub(crate) results: ResultsConfig,
    pub(crate) hotkeys: HotkeyConfig,
    pub(crate) gap: f32,
    pub(crate) continuous_input: bool,
    pub(crate) ai_translation: bool,
    pub(crate) translation_provider: TranslationProvider,
    pub(crate) ai_auto_save: bool,
    pub(crate) selected_text_context_menu: bool,
    #[serde(alias = "ai_polite_mode", alias = "ai_korean_honorific")]
    pub(crate) ai_politeness: PolitenessLevel,
    pub(crate) ocr_auto_translate: bool,
    pub(crate) ocr_show_original: bool,
    pub(crate) voice_auto_copy_first: bool,
    pub(crate) voice_aion2_manual_paste: bool,
    pub(crate) voice_keep_input: bool,
    pub(crate) voice_hold_to_talk: bool,
    pub(crate) voice_owner_filter: bool,
    pub(crate) voice_playback_filter: bool,
    pub(crate) voice_input_device: String,
    pub(crate) system_audio_monitor: bool,
    pub(crate) system_audio_translate: bool,
    pub(crate) system_audio_device: String,
    pub(crate) system_audio_source: AudioSource,
    pub(crate) system_audio_language: String,
    pub(crate) system_audio_silence_seconds: f32,
    pub(crate) system_audio_max_segment_seconds: f32,
    pub(crate) subtitle_font_size: f32,
    pub(crate) subtitle_bounds: Option<SubtitleBounds>,
    pub(crate) voice_silence_seconds: f32,
    pub(crate) command_silence_seconds: f32,
    pub(crate) voice_backend: String,
    pub(crate) voice_language: String,
    pub(crate) speech_voices: HashMap<String, String>,
    pub(crate) mic_tts_enabled: bool,
    pub(crate) mic_output_device: String,
    pub(crate) translation_language: String,
    pub(crate) source_language: String,
    pub(crate) ui_language: String,
    pub(crate) text_color: String,
    pub(crate) selected_color: String,
    pub(crate) selected_text_color: String,
    pub(crate) selected_opacity: f32,
}

impl Default for UiConfig {
    fn default() -> Self {
        Self {
            input: InputConfig::default(),
            results: ResultsConfig::default(),
            hotkeys: HotkeyConfig::default(),
            gap: 4.0,
            continuous_input: false,
            ai_translation: false,
            translation_provider: TranslationProvider::default(),
            ai_auto_save: true,
            selected_text_context_menu: false,
            ai_politeness: PolitenessLevel::Informal,
            ocr_auto_translate: true,
            ocr_show_original: true,
            voice_auto_copy_first: true,
            voice_aion2_manual_paste: false,
            voice_keep_input: false,
            voice_hold_to_talk: false,
            voice_owner_filter: false,
            voice_playback_filter: false,
            voice_input_device: String::new(),
            system_audio_monitor: false,
            system_audio_translate: false,
            system_audio_device: String::new(),
            system_audio_source: AudioSource::System,
            system_audio_language: "auto".into(),
            system_audio_silence_seconds: 0.8,
            system_audio_max_segment_seconds: 5.0,
            subtitle_font_size: 20.0,
            subtitle_bounds: None,
            voice_silence_seconds: 0.6,
            command_silence_seconds: 0.9,
            voice_backend: "sensevoice".into(),
            voice_language: "auto".into(),
            speech_voices: HashMap::new(),
            mic_tts_enabled: false,
            mic_output_device: String::new(),
            translation_language: String::new(),
            source_language: "auto".into(),
            ui_language: "zh-CN".into(),
            text_color: "#24272E".into(),
            selected_color: "#A9CEFF".into(),
            selected_text_color: "#0B57D0".into(),
            selected_opacity: 0.72,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum TranslationProvider {
    #[default]
    DeepSeek,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum AudioSource {
    #[default]
    System,
    // Store the executable path, never a PID that Windows can reuse.
    Application {
        path: String,
    },
    Tab,
    PreferCaptions,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub(crate) struct SubtitleBounds {
    pub(crate) x: i32,
    pub(crate) y: i32,
    pub(crate) width: u32,
    pub(crate) height: u32,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct InputConfig {
    pub(crate) background_color: String,
    pub(crate) opacity: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) font_size: f32,
    pub(crate) corner_radius: f32,
}

impl Default for InputConfig {
    fn default() -> Self {
        Self {
            background_color: "#E8E8E8".into(),
            opacity: 0.20,
            width: 200.0,
            height: 30.0,
            font_size: 14.0,
            corner_radius: 9.0,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct ResultsConfig {
    pub(crate) background_color: String,
    pub(crate) opacity: f32,
    pub(crate) min_width: f32,
    pub(crate) max_width: f32,
    pub(crate) min_row_height: f32,
    pub(crate) max_height: f32,
    pub(crate) font_size: f32,
    pub(crate) corner_radius: f32,
    pub(crate) max_visible_results: usize,
}

impl Default for ResultsConfig {
    fn default() -> Self {
        Self {
            background_color: "#E8E8E8".into(),
            opacity: 0.20,
            min_width: 200.0,
            max_width: 600.0,
            min_row_height: 28.0,
            max_height: 360.0,
            font_size: 12.0,
            corner_radius: 7.0,
            max_visible_results: 8,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct HotkeyConfig {
    pub(crate) popup: String,
    pub(crate) settings: String,
    pub(crate) clear_composed: String,
    pub(crate) ocr: String,
    pub(crate) voice: String,
    pub(crate) command: String,
    pub(crate) mic_tts: String,
    pub(crate) system_audio: String,
    pub(crate) selected_translate: String,
}

impl Default for HotkeyConfig {
    fn default() -> Self {
        Self {
            popup: "ctrl+alt+enter".into(),
            settings: "ctrl+alt+s".into(),
            clear_composed: "ctrl+backspace".into(),
            ocr: "ctrl+alt+o".into(),
            voice: "ctrl+alt+v".into(),
            command: "ctrl+alt+c".into(),
            mic_tts: "ctrl+f12".into(),
            system_audio: "ctrl+alt+b".into(),
            selected_translate: "ctrl+alt+t".into(),
        }
    }
}

impl UiConfig {
    pub(crate) fn normalized(mut self) -> Self {
        self.input.opacity = self.input.opacity.clamp(0.0, 1.0);
        self.input.width = self.input.width.clamp(80.0, 1200.0);
        self.input.height = self.input.height.clamp(18.0, 200.0);
        self.input.font_size = self.input.font_size.clamp(8.0, 72.0);
        self.input.corner_radius = self.input.corner_radius.clamp(0.0, 100.0);
        self.results.opacity = self.results.opacity.clamp(0.0, 1.0);
        self.results.min_width = self.results.min_width.clamp(80.0, 1200.0);
        self.results.max_width = self.results.max_width.clamp(self.results.min_width, 1600.0);
        self.results.min_row_height = self.results.min_row_height.clamp(18.0, 200.0);
        self.results.max_height = self.results.max_height.clamp(40.0, 1200.0);
        self.results.font_size = self.results.font_size.clamp(8.0, 72.0);
        self.results.corner_radius = self.results.corner_radius.clamp(0.0, 100.0);
        self.results.max_visible_results = self.results.max_visible_results.clamp(1, 100);
        if !self.voice_silence_seconds.is_finite() {
            self.voice_silence_seconds = 0.6;
        }
        self.voice_silence_seconds =
            (self.voice_silence_seconds.clamp(0.2, 3.0) * 10.0).round() / 10.0;
        self.system_audio_silence_seconds = if self.system_audio_silence_seconds.is_finite() {
            (self.system_audio_silence_seconds.clamp(0.2, 3.0) * 10.0).round() / 10.0
        } else {
            0.8
        };
        self.system_audio_max_segment_seconds = if self.system_audio_max_segment_seconds.is_finite()
        {
            (self.system_audio_max_segment_seconds.clamp(1.0, 15.0) * 2.0).round() / 2.0
        } else {
            5.0
        };
        if !self.command_silence_seconds.is_finite() {
            self.command_silence_seconds = 0.9;
        }
        self.command_silence_seconds =
            (self.command_silence_seconds.clamp(0.3, 3.0) * 10.0).round() / 10.0;
        self.gap = self.gap.clamp(0.0, 40.0);
        self.selected_opacity = self.selected_opacity.clamp(0.0, 1.0);
        self.translation_language =
            translation_language::normalize_language_code(&self.translation_language);
        self.source_language = translation_language::normalize_source_code(&self.source_language);
        self.ui_language = crate::i18n::UiLanguage::from_code(&self.ui_language)
            .code()
            .to_string();
        self.voice_language = translation_language::normalize_source_code(&self.voice_language);
        if !matches!(
            self.system_audio_language.as_str(),
            "target" | "auto" | "cn" | "en" | "ja" | "ko"
        ) {
            self.system_audio_language = "auto".into();
        }
        self.subtitle_font_size = if self.subtitle_font_size.is_finite() {
            self.subtitle_font_size.clamp(12.0, 48.0).round()
        } else {
            20.0
        };
        if let Some(bounds) = &mut self.subtitle_bounds {
            bounds.width = bounds.width.clamp(320, 2400);
            bounds.height = bounds.height.clamp(70, 500);
        }
        if !matches!(self.voice_backend.as_str(), "sensevoice" | "whisper") {
            self.voice_backend = "sensevoice".into();
        }
        self
    }
}

pub(crate) fn project_directory() -> PathBuf {
    let working = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    if working.join("ui_config.json").exists()
        || working.join(storage::DATABASE_FILE).exists()
        || working.join("user_words.json").exists()
        || working.join("word_libraries").exists()
    {
        return working;
    }
    std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(Path::to_path_buf))
        .unwrap_or(working)
}

pub(crate) fn word_library_directory() -> PathBuf {
    project_directory().join("word_libraries")
}

pub(crate) fn load_ui_config() -> Result<UiConfig> {
    let Some(content) = storage::load_setting("ui_config")? else {
        return Ok(UiConfig::default());
    };
    parse_ui_config(&content)
}

fn parse_ui_config(content: &str) -> Result<UiConfig> {
    let mut config: UiConfig =
        serde_json::from_str(content).context("数据库中的 UI 设置格式错误")?;
    // Preserve the previous effective pause until the two settings are saved separately.
    if !content.contains("\"system_audio_silence_seconds\"") {
        config.system_audio_silence_seconds = config.voice_silence_seconds.max(0.8);
    }
    // 仅迁移旧设置。新设置若故意录制了相同快捷键，由保存时的冲突校验提示用户。
    if !content.contains("\"mic_tts\"") && config.hotkeys.voice.eq_ignore_ascii_case("ctrl+f12") {
        config.hotkeys.voice = "ctrl+alt+v".into();
    }
    if !content.contains("\"command\"") {
        let occupied = [
            &config.hotkeys.popup,
            &config.hotkeys.settings,
            &config.hotkeys.clear_composed,
            &config.hotkeys.ocr,
            &config.hotkeys.voice,
            &config.hotkeys.mic_tts,
            &config.hotkeys.system_audio,
            &config.hotkeys.selected_translate,
        ];
        for candidate in ["ctrl+alt+c", "ctrl+alt+shift+c", "ctrl+shift+f11"] {
            if occupied
                .iter()
                .all(|binding| !binding.eq_ignore_ascii_case(candidate))
            {
                config.hotkeys.command = candidate.into();
                break;
            }
        }
    }
    if !content.contains("\"selected_translate\"") {
        let occupied = [
            &config.hotkeys.popup,
            &config.hotkeys.settings,
            &config.hotkeys.clear_composed,
            &config.hotkeys.ocr,
            &config.hotkeys.voice,
            &config.hotkeys.command,
            &config.hotkeys.mic_tts,
            &config.hotkeys.system_audio,
        ];
        for candidate in ["ctrl+alt+t", "ctrl+alt+shift+t", "ctrl+shift+f10"] {
            let parsed_candidate = candidate.parse::<crate::domain::shortcut::Shortcut>().ok();
            if occupied
                .iter()
                .all(|binding| binding.parse().ok() != parsed_candidate)
            {
                config.hotkeys.selected_translate = candidate.into();
                break;
            }
        }
    }
    Ok(config.normalized())
}

pub(crate) fn save_ui_config(config: &UiConfig) -> Result<()> {
    let content = serde_json::to_string_pretty(config).context("无法生成 UI 配置")?;
    storage::save_setting("ui_config", &content)
}

#[cfg(windows)]
pub(crate) fn web_query_position(width: f32, height: f32, scale: f32) -> Option<(i32, i32)> {
    crate::platform::caret_position::query_position(width, height, scale)
}

#[cfg(not(windows))]
pub(crate) fn web_query_position(_width: f32, _height: f32, _scale: f32) -> Option<(i32, i32)> {
    None
}

#[cfg(test)]
mod tests {
    use super::UiConfig;
    use crate::ai::PolitenessLevel;

    #[test]
    fn subtitle_timing_migrates_and_round_trips_independently() {
        let mut cfg = super::parse_ui_config(r#"{"voice_silence_seconds":1.3}"#).unwrap();
        assert_eq!(cfg.system_audio_silence_seconds, 1.3);
        assert_eq!(cfg.system_audio_max_segment_seconds, 5.0);
        assert_eq!(
            super::parse_ui_config("{}")
                .unwrap()
                .system_audio_silence_seconds,
            0.8
        );
        cfg.system_audio_silence_seconds = 0.4;
        cfg.system_audio_max_segment_seconds = 7.5;
        let saved = super::parse_ui_config(&serde_json::to_string(&cfg).unwrap()).unwrap();
        assert_eq!(saved.voice_silence_seconds, 1.3);
        assert_eq!(saved.command_silence_seconds, 0.9);
        assert_eq!(saved.system_audio_silence_seconds, 0.4);
        assert_eq!(saved.system_audio_max_segment_seconds, 7.5);
        cfg.system_audio_silence_seconds = 0.01;
        cfg.system_audio_max_segment_seconds = 100.0;
        let bounded = cfg.normalized();
        assert_eq!(bounded.system_audio_silence_seconds, 0.2);
        assert_eq!(bounded.system_audio_max_segment_seconds, 15.0);
    }

    #[test]
    fn command_pause_is_independent_from_voice_input_pause() {
        let old: UiConfig = serde_json::from_str(r#"{"voice_silence_seconds":0.6}"#).unwrap();
        assert_eq!(old.voice_silence_seconds, 0.6);
        assert_eq!(old.command_silence_seconds, 0.9);
        let mut changed = old;
        changed.command_silence_seconds = 1.4;
        let restored: UiConfig =
            serde_json::from_str(&serde_json::to_string(&changed).unwrap()).unwrap();
        assert_eq!(restored.voice_silence_seconds, 0.6);
        assert_eq!(restored.command_silence_seconds, 1.4);
    }
    #[test]
    fn old_polite_switch_migrates_to_conversational_and_new_level_round_trips() {
        let old: UiConfig = serde_json::from_str(r#"{"ai_polite_mode":true}"#).unwrap();
        assert_eq!(old.ai_politeness, PolitenessLevel::Conversational);
        let older: UiConfig = serde_json::from_str(r#"{"ai_korean_honorific":false}"#).unwrap();
        assert_eq!(older.ai_politeness, PolitenessLevel::Informal);
        let formal: UiConfig = serde_json::from_str(r#"{"ai_politeness":"formal"}"#).unwrap();
        assert_eq!(formal.ai_politeness, PolitenessLevel::Formal);
        let saved = serde_json::to_value(formal).unwrap();
        assert_eq!(saved["ai_politeness"], "formal");
        assert!(saved.get("ai_polite_mode").is_none());
    }

    #[test]
    fn ocr_original_display_defaults_on_and_persists_when_disabled() {
        let old: UiConfig = serde_json::from_str("{}").unwrap();
        assert!(old.ocr_show_original);
        let hidden: UiConfig = serde_json::from_str(r#"{"ocr_show_original":false}"#).unwrap();
        assert!(!hidden.ocr_show_original);
        let saved = serde_json::to_value(hidden).unwrap();
        assert_eq!(saved["ocr_show_original"], false);
    }

    #[test]
    fn translation_provider_defaults_to_deepseek_and_round_trips() {
        let config: UiConfig = serde_json::from_str("{}").unwrap();
        let saved = serde_json::to_value(config).unwrap();
        assert_eq!(saved["translation_provider"], "deepseek");
        assert_eq!(
            serde_json::from_value::<UiConfig>(saved)
                .unwrap()
                .translation_provider,
            super::TranslationProvider::DeepSeek
        );
    }

    #[test]
    fn system_audio_monitor_is_opt_in_for_existing_settings() {
        let old: UiConfig = serde_json::from_str("{}").unwrap();
        assert!(!old.system_audio_monitor);
        assert!(!old.system_audio_translate);
        assert!(old.system_audio_device.is_empty());
        assert_eq!(old.system_audio_source, super::AudioSource::System);
        let app = super::AudioSource::Application {
            path: "C:/Apps/Player.exe".into(),
        };
        let json = serde_json::to_string(&app).unwrap();
        assert_eq!(
            serde_json::from_str::<super::AudioSource>(&json).unwrap(),
            app
        );
        assert_eq!(old.system_audio_language, "auto");
        assert_eq!(old.subtitle_font_size, 20.0);
        let enabled: UiConfig = serde_json::from_str(
            r#"{"system_audio_monitor":true,"system_audio_translate":true,"system_audio_device":"selected-output"}"#,
        )
        .unwrap();
        let saved = serde_json::to_value(enabled).unwrap();
        assert_eq!(saved["system_audio_monitor"], true);
        assert_eq!(saved["system_audio_translate"], true);
        assert_eq!(saved["system_audio_device"], "selected-output");
    }

    #[test]
    fn existing_settings_use_default_microphone_until_user_selects_one() {
        let mut old: UiConfig = serde_json::from_str("{}").unwrap();
        assert!(old.voice_input_device.is_empty());
        old.voice_input_device = "bluetooth-device-id".into();
        let saved = serde_json::to_string(&old).unwrap();
        let loaded: UiConfig = serde_json::from_str(&saved).unwrap();
        assert_eq!(loaded.voice_input_device, "bluetooth-device-id");
    }

    #[test]
    fn old_hotkeys_receive_command_mode_binding() {
        let config: UiConfig =
            serde_json::from_str(r#"{"hotkeys":{"voice":"ctrl+alt+v"}}"#).unwrap();
        assert_eq!(config.hotkeys.command, "ctrl+alt+c");
    }

    #[test]
    fn selected_translation_settings_round_trip_and_default_to_opt_in_menu() {
        let mut config: UiConfig = serde_json::from_str("{}").unwrap();
        assert!(!config.selected_text_context_menu);
        assert_eq!(config.hotkeys.selected_translate, "ctrl+alt+t");
        config.selected_text_context_menu = true;
        config.hotkeys.selected_translate = "ctrl+shift+t".into();
        let saved = serde_json::to_string(&config).unwrap();
        let loaded: UiConfig = serde_json::from_str(&saved).unwrap();
        assert!(loaded.selected_text_context_menu);
        assert_eq!(loaded.hotkeys.selected_translate, "ctrl+shift+t");
    }
}
