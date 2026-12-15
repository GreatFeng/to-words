//! Local bridge for Chrome text tracks and explicit single-tab PCM capture.

use serde::Deserialize;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const ADDRESS: &str = "127.0.0.1:47836";

#[derive(Default)]
pub(super) struct BrowserCaptionState {
    pub(super) text: String,
    pub(super) has_track: bool,
    pub(super) updated: Option<Instant>,
    tab_enabled: bool,
    generation: u64,
    tab: Option<TabStream>,
}

struct TabStream {
    origin: String,
    id: String,
    updated: Instant,
    sender: Option<std::sync::mpsc::SyncSender<Vec<i16>>>,
}

impl BrowserCaptionState {
    // Disconnect immediately on source change. A stopped extension must never
    // make the worker fall back to the default playback device.
    pub(super) fn poll_tab(&mut self, enabled: bool) -> Option<u64> {
        self.tab_enabled = enabled;
        if !enabled
            || self
                .tab
                .as_ref()
                .is_some_and(|t| t.updated.elapsed() >= Duration::from_secs(3))
        {
            self.tab = None;
        }
        self.tab.as_ref().map(|_| self.generation)
    }

    pub(super) fn subscribe(
        &mut self,
        generation: u64,
    ) -> Option<std::sync::mpsc::Receiver<Vec<i16>>> {
        if generation != self.generation {
            return None;
        }
        let (tx, rx) = std::sync::mpsc::sync_channel(10);
        self.tab.as_mut()?.sender = Some(tx);
        Some(rx)
    }

    fn tab_request(&mut self, origin: &str, route: &str, body: &[u8]) -> bool {
        if !self.tab_enabled {
            return false;
        }
        let Some((action, id)) = route.split_once('/') else {
            return false;
        };
        if id.len() != 36 || !id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') {
            return false;
        }
        if action == "start" {
            self.generation = self.generation.wrapping_add(1);
            self.tab = Some(TabStream {
                origin: origin.into(),
                id: id.into(),
                updated: Instant::now(),
                sender: None,
            });
            return true;
        }
        let Some(tab) = &mut self.tab else {
            return false;
        };
        if tab.id != id || tab.origin != origin {
            return false;
        }
        match action {
            "stop" => self.tab = None,
            "audio" if body.len() == 3200 => {
                // 100 ms of mono 16 kHz signed little-endian PCM. Keep latency bounded.
                tab.updated = Instant::now();
                if let Some(sender) = &tab.sender {
                    let samples = body
                        .chunks_exact(2)
                        .map(|b| i16::from_le_bytes([b[0], b[1]]))
                        .collect();
                    let _ = sender.try_send(samples);
                }
            }
            _ => return false,
        }
        true
    }

    pub(super) fn active(&self) -> bool {
        self.has_track
            && !self.text.trim().is_empty()
            && self
                .updated
                .is_some_and(|time| time.elapsed() < Duration::from_secs(3))
    }
}

#[derive(Deserialize)]
struct CaptionPayload {
    text: String,
    has_track: bool,
    playing: bool,
}

pub(super) fn start_bridge(state: Arc<Mutex<BrowserCaptionState>>) {
    std::thread::spawn(move || {
        let listener = match TcpListener::bind(ADDRESS) {
            Ok(listener) => listener,
            Err(error) => {
                eprintln!("Chrome 字幕连接无法监听 {ADDRESS}：{error}");
                return;
            }
        };
        for connection in listener.incoming() {
            match connection {
                Ok(mut stream) => handle_connection(&mut stream, &state),
                Err(error) => eprintln!("Chrome 字幕连接失败：{error}"),
            }
        }
    });
}

fn handle_connection(stream: &mut TcpStream, state: &Arc<Mutex<BrowserCaptionState>>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    let mut data = Vec::with_capacity(1024);
    let mut buffer = [0_u8; 1024];
    while data.len() < 8192 && !data.windows(4).any(|part| part == b"\r\n\r\n") {
        let Ok(count) = stream.read(&mut buffer) else {
            return;
        };
        if count == 0 {
            return;
        }
        data.extend_from_slice(&buffer[..count]);
    }
    let Some(header_end) = data.windows(4).position(|part| part == b"\r\n\r\n") else {
        return;
    };
    let Ok(header) = std::str::from_utf8(&data[..header_end]) else {
        return;
    };
    let header = header.to_owned();
    let origin = header
        .lines()
        .find_map(|line| {
            line.strip_prefix("Origin: ")
                .or_else(|| line.strip_prefix("origin: "))
        })
        .unwrap_or("")
        .trim();
    // Browser pages cannot forge a chrome-extension Origin. Restrict the bridge
    // to extensions and never expose the listener beyond loopback.
    if !origin.starts_with("chrome-extension://") || origin.len() > 100 {
        respond(stream, "403 Forbidden", "", "");
        return;
    }
    let route = header.split_whitespace().nth(1).unwrap_or("");
    let tab_route = route.strip_prefix("/tab/");
    if header.starts_with("OPTIONS ") && (route == "/caption" || tab_route.is_some()) {
        respond(stream, "204 No Content", origin, "");
        return;
    }
    if !header.starts_with("POST ") || (route != "/caption" && tab_route.is_none()) {
        respond(stream, "404 Not Found", origin, "");
        return;
    }
    let length = header
        .lines()
        .find_map(|line| {
            line.to_ascii_lowercase()
                .strip_prefix("content-length: ")?
                .trim()
                .parse::<usize>()
                .ok()
        })
        .unwrap_or(0);
    if length == 0 || length > 4096 {
        respond(stream, "413 Payload Too Large", origin, "");
        return;
    }
    let body_start = header_end + 4;
    while data.len() - body_start < length {
        let Ok(count) = stream.read(&mut buffer) else {
            return;
        };
        if count == 0 {
            return;
        }
        data.extend_from_slice(&buffer[..count]);
    }
    if let Some(route) = tab_route {
        let accepted = state.lock().is_ok_and(|mut current| {
            current.tab_request(origin, route, &data[body_start..body_start + length])
        });
        respond(
            stream,
            if accepted { "200 OK" } else { "409 Conflict" },
            origin,
            "",
        );
        return;
    }
    let Ok(payload) =
        serde_json::from_slice::<CaptionPayload>(&data[body_start..body_start + length])
    else {
        respond(stream, "400 Bad Request", origin, "");
        return;
    };
    if payload.text.len() > 2000 {
        respond(stream, "413 Payload Too Large", origin, "");
        return;
    }
    if let Ok(mut current) = state.lock() {
        current.text = payload.text;
        current.has_track = payload.has_track && payload.playing;
        current.updated = Some(Instant::now());
    }
    respond(stream, "200 OK", origin, "ok");
}

fn respond(stream: &mut TcpStream, status: &str, origin: &str, body: &str) {
    let reply = format!(
        "HTTP/1.1 {status}\r\nAccess-Control-Allow-Origin: {origin}\r\nAccess-Control-Allow-Methods: POST, OPTIONS\r\nAccess-Control-Allow-Headers: Content-Type\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(reply.as_bytes());
}

#[cfg(test)]
mod tests {
    use super::{BrowserCaptionState, handle_connection};
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::{Arc, Mutex};
    #[test]
    fn stale_browser_captions_do_not_override_audio_recognition() {
        let state = BrowserCaptionState::default();
        assert!(!state.active());
    }

    #[test]
    fn empty_caption_track_does_not_suppress_audio_recognition() {
        let state = BrowserCaptionState {
            text: String::new(),
            has_track: true,
            updated: Some(std::time::Instant::now()),
            ..Default::default()
        };
        assert!(!state.active());
    }

    #[test]
    fn tab_audio_requires_opt_in_and_rejects_old_or_mixed_streams() {
        let mut state = BrowserCaptionState::default();
        let origin = "chrome-extension://a";
        let first = "00000000-0000-0000-0000-000000000001";
        let start = format!("start/{first}");
        let audio = format!("audio/{first}");
        assert!(!state.tab_request(origin, &start, b"1"));
        assert_eq!(state.poll_tab(true), None);
        assert!(state.tab_request(origin, &start, b"1"));
        let generation = state.poll_tab(true).unwrap();
        let rx = state.subscribe(generation).unwrap();
        let mut pcm = [0; 3200];
        pcm[..2].copy_from_slice(&(-513i16).to_le_bytes());
        assert!(!state.tab_request("chrome-extension://b", &audio, &pcm));
        assert!(!state.tab_request(origin, &audio, &pcm[..100]));
        assert!(state.tab_request(origin, &audio, &pcm));
        assert_eq!(rx.try_recv().unwrap()[0], -513);
        assert!(state.tab_request(origin, "start/00000000-0000-0000-0000-000000000002", b"1"));
        assert!(!state.tab_request(origin, &audio, &pcm));
        assert!(state.subscribe(generation).is_none());
        state.tab.as_mut().unwrap().updated -= std::time::Duration::from_secs(4);
        assert_eq!(state.poll_tab(true), None);
        state.poll_tab(false);
        assert!(!state.tab_request(origin, &start, b"1"));
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires ffmpeg, local speech sample and SenseVoice"]
    fn tab_sample_reaches_sensevoice_without_output_device() {
        use crate::platform::voice::{Playback, VoiceEvent, start_playback};
        use std::time::{Duration, Instant};
        let mut bridge = BrowserCaptionState::default();
        let origin = "chrome-extension://test";
        let id = "00000000-0000-0000-0000-000000000001";
        bridge.poll_tab(true);
        assert!(bridge.tab_request(origin, &format!("start/{id}"), b"1"));
        let input = bridge.subscribe(bridge.generation).unwrap();
        let mut session = start_playback(
            "sensevoice",
            crate::platform::voice::PlaybackTiming::new(0.8, 5.0),
            Playback::Tab(input),
            "auto",
        )
        .unwrap();
        let pcm = std::process::Command::new("ffmpeg")
            .args([
                "-loglevel",
                "error",
                "-i",
                "assets/voice/test_samples/test-voice2.wav",
                "-t",
                "8",
                "-ar",
                "16000",
                "-ac",
                "1",
                "-f",
                "s16le",
                "-",
            ])
            .output()
            .unwrap();
        assert!(pcm.status.success());
        let route = format!("audio/{id}");
        for packet in pcm
            .stdout
            .chunks_exact(3200)
            .chain(std::iter::repeat_n(&[0_u8; 3200][..], 10))
        {
            assert!(bridge.tab_request(origin, &route, packet));
            std::thread::sleep(Duration::from_millis(15));
        }
        let deadline = Instant::now() + Duration::from_secs(25);
        let mut recognized = false;
        while Instant::now() < deadline {
            match session.receiver.recv_timeout(Duration::from_millis(250)) {
                Ok(VoiceEvent::Utterance(_, Ok(text))) if !text.trim().is_empty() => {
                    recognized = true;
                    break;
                }
                Ok(VoiceEvent::Utterance(_, Err(reason))) => panic!("{reason}"),
                Ok(VoiceEvent::Stopped(reason)) => panic!("unexpected stop: {reason:?}"),
                _ => {}
            }
        }
        session.cancel_for_handoff();
        assert!(recognized);
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "real-time playback timing; requires local sample, ffmpeg and SenseVoice"]
    fn subtitle_realtime_latency() {
        use crate::platform::voice::{Playback, VoiceEvent, start_playback};
        use std::sync::mpsc;
        use std::time::{Duration, Instant};
        let pcm = std::process::Command::new("ffmpeg")
            .args([
                "-loglevel",
                "error",
                "-i",
                "assets/voice/test_samples/test-voice2.wav",
                "-t",
                "9",
                "-ar",
                "16000",
                "-ac",
                "1",
                "-f",
                "s16le",
                "-",
            ])
            .output()
            .unwrap();
        assert!(pcm.status.success());
        let (tx, rx) = mpsc::channel();
        let mut session = start_playback(
            "sensevoice",
            crate::platform::voice::PlaybackTiming::new(0.8, 5.0),
            Playback::Tab(rx),
            "auto",
        )
        .unwrap();
        let start = Instant::now();
        let mut speech = None;
        let mut first = false;
        let mut count = 0;
        let mut frames = pcm
            .stdout
            .chunks_exact(3200)
            .chain(std::iter::repeat_n(&[0_u8; 3200][..], 12));
        let mut next = 100;
        while start.elapsed() < Duration::from_millis(10500) {
            if start.elapsed().as_millis() >= next
                && let Some(frame) = frames.next()
            {
                tx.send(
                    frame
                        .chunks_exact(2)
                        .map(|p| i16::from_le_bytes([p[0], p[1]]))
                        .collect(),
                )
                .unwrap();
                next += 100;
            }
            for event in session.receiver.try_iter() {
                match event {
                    VoiceEvent::SpeechStarted(id) => {
                        speech = Some((id, Instant::now()));
                        first = true;
                    }
                    VoiceEvent::Partial(id, text) | VoiceEvent::Utterance(id, Ok(text))
                        if first
                            && speech.is_some_and(|(n, _)| n == id)
                            && !crate::domain::voice_word_cache::is_obviously_bad(&text)
                            && text.chars().filter(|c| c.is_alphanumeric()).count() >= 2 =>
                    {
                        println!(
                            "segment {id}: first ASR after speech detection {} ms",
                            speech.unwrap().1.elapsed().as_millis()
                        );
                        first = false;
                        count += 1;
                    }
                    VoiceEvent::Utterance(_, Err(e)) => panic!("{e}"),
                    _ => {}
                }
            }
            std::thread::sleep(Duration::from_millis(16));
        }
        session.cancel_for_handoff();
        assert!(count > 0);
    }

    #[test]
    fn accepts_extension_caption_and_rejects_webpage_origin() {
        let state = Arc::new(Mutex::new(BrowserCaptionState::default()));
        for (origin, accepted) in [
            ("chrome-extension://test", true),
            ("https://example.com", false),
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let address = listener.local_addr().unwrap();
            let shared = state.clone();
            let worker = std::thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                handle_connection(&mut stream, &shared);
            });
            let mut stream = TcpStream::connect(address).unwrap();
            let body = r#"{"text":"你好","has_track":true,"playing":true}"#;
            write!(stream, "POST /caption HTTP/1.1\r\nHost: 127.0.0.1\r\nOrigin: {origin}\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
            let mut reply = String::new();
            // Windows may reset the socket after a rejected request whose body
            // remains unread; any response bytes already received are enough.
            let _ = stream.read_to_string(&mut reply);
            worker.join().unwrap();
            assert_eq!(reply.starts_with("HTTP/1.1 200"), accepted);
        }
        assert!(state.lock().unwrap().active());
        assert_eq!(state.lock().unwrap().text, "你好");
    }
}
