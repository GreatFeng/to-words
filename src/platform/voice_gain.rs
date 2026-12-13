//! Bounded automatic gain for low-level microphone audio before speech detection.

#[cfg(windows)]
use std::collections::VecDeque;

#[cfg(windows)]
use sonora::config::{AdaptiveDigital, GainController2};
#[cfg(windows)]
use sonora::{AudioProcessing, Config, StreamConfig};

#[cfg(windows)]
use crate::platform::voice::SAMPLE_RATE;

#[cfg(windows)]
const FRAME_SAMPLES: usize = SAMPLE_RATE / 100;

#[cfg(windows)]
pub(crate) struct VoiceGain {
    processor: AudioProcessing,
    pending: VecDeque<i16>,
}

#[cfg(windows)]
impl VoiceGain {
    pub(crate) fn new() -> Self {
        let stream = StreamConfig::new(SAMPLE_RATE as u32, 1);
        let processor = AudioProcessing::builder()
            .config(Config {
                gain_controller2: Some(GainController2 {
                    input_volume_controller: false,
                    adaptive_digital: Some(AdaptiveDigital {
                        max_gain_db: 24.0,
                        initial_gain_db: 12.0,
                        max_gain_change_db_per_second: 6.0,
                        ..Default::default()
                    }),
                    ..Default::default()
                }),
                ..Default::default()
            })
            .capture_config(stream)
            .build();
        Self {
            processor,
            pending: VecDeque::new(),
        }
    }

    pub(crate) fn process(&mut self, chunk: Vec<i16>) -> Vec<i16> {
        self.pending.extend(chunk);
        let mut processed = Vec::with_capacity(self.pending.len() / FRAME_SAMPLES * FRAME_SAMPLES);
        while self.pending.len() >= FRAME_SAMPLES {
            let mut input = [0_i16; FRAME_SAMPLES];
            for sample in &mut input {
                *sample = self.pending.pop_front().unwrap_or_default();
            }
            let mut output = [0_i16; FRAME_SAMPLES];
            if self
                .processor
                .process_capture_i16(&input, &mut output)
                .is_ok()
            {
                processed.extend_from_slice(&output);
            } else {
                processed.extend_from_slice(&input);
            }
        }
        processed
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::{FRAME_SAMPLES, VoiceGain};

    #[test]
    fn buffers_partial_capture_packets_without_losing_samples() {
        let mut gain = VoiceGain::new();
        assert!(gain.process(vec![100; FRAME_SAMPLES - 1]).is_empty());
        assert_eq!(gain.process(vec![100]).len(), FRAME_SAMPLES);
        assert_eq!(
            gain.process(vec![100; FRAME_SAMPLES * 2]).len(),
            FRAME_SAMPLES * 2
        );
    }

    #[test]
    fn low_level_audio_receives_bounded_gain() {
        let mut gain = VoiceGain::new();
        let frame: Vec<i16> = (0..FRAME_SAMPLES)
            .map(|index| {
                let phase = index as f32 * std::f32::consts::TAU * 180.0 / 16_000.0;
                (phase.sin() * 50.0) as i16
            })
            .collect();
        let output = (0..100)
            .flat_map(|_| gain.process(frame.clone()))
            .collect::<Vec<_>>();
        let peak = output
            .iter()
            .map(|&sample| (sample as i32).abs())
            .max()
            .unwrap_or(0);
        assert!(peak > 100, "automatic gain should raise weak audio: {peak}");
        assert!(
            peak < i32::from(i16::MAX),
            "automatic gain must avoid clipping"
        );
    }

    #[test]
    fn normal_level_audio_is_not_hard_clipped() {
        let mut gain = VoiceGain::new();
        let frame: Vec<i16> = (0..FRAME_SAMPLES)
            .map(|index| {
                let phase = index as f32 * std::f32::consts::TAU * 180.0 / 16_000.0;
                (phase.sin() * 8_000.0) as i16
            })
            .collect();
        let output = (0..100)
            .flat_map(|_| gain.process(frame.clone()))
            .collect::<Vec<_>>();
        let clipped = output
            .iter()
            .filter(|&&sample| (sample as i32).abs() >= 32_767)
            .count();
        assert!(
            clipped * 100 < output.len(),
            "normal microphone audio clipped"
        );
    }
}
