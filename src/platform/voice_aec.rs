//! Windows communications capture with the system's acoustic echo cancellation.
//! This removes audio from the selected render endpoint before speech detection.

use anyhow::{Context, Result};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use crate::platform::voice_metrics::VoiceTrace;
use crate::platform::voice_software_aec;

/// Level-only diagnostics for the filtered microphone test. No audio is stored.
#[derive(Default)]
pub(crate) struct FilterProbe {
    mode: AtomicU8,
    microphone_level: AtomicU32,
    reference_level: AtomicU32,
    filtered_level: AtomicU32,
}

impl FilterProbe {
    pub(crate) fn hardware(&self) {
        self.mode.store(1, Ordering::Relaxed);
    }

    pub(crate) fn software(&self) {
        self.mode.store(2, Ordering::Relaxed);
    }

    pub(crate) fn microphone(&self, rms: f32) {
        self.microphone_level
            .fetch_max(rms_to_units(rms), Ordering::Relaxed);
    }

    pub(crate) fn reference(&self, rms: f32) {
        self.reference_level
            .fetch_max(rms_to_units(rms), Ordering::Relaxed);
    }

    pub(crate) fn filtered(&self, rms: f32) {
        self.filtered_level
            .fetch_max(rms_to_units(rms), Ordering::Relaxed);
    }

    pub(crate) fn snapshot(&self) -> (&'static str, f32, f32, f32) {
        let backend = match self.mode.load(Ordering::Relaxed) {
            1 => "hardware",
            2 => "software",
            _ => "unknown",
        };
        (
            backend,
            self.microphone_level.load(Ordering::Relaxed) as f32 / 100.0,
            self.reference_level.load(Ordering::Relaxed) as f32 / 100.0,
            self.filtered_level.load(Ordering::Relaxed) as f32 / 100.0,
        )
    }
}

fn rms_to_units(rms: f32) -> u32 {
    // Normalized PCM: 1.0 means 100%, so units are 0.01%.
    (rms.max(0.0) * 10_000.0).round() as u32
}

#[cfg(windows)]
pub(crate) fn record(
    stop: Arc<AtomicBool>,
    sender: Sender<Vec<i16>>,
    keep_input: bool,
    trace: VoiceTrace,
    device_id: &str,
    output_device: &str,
) -> Result<()> {
    record_with_probe(
        stop,
        sender,
        keep_input,
        trace,
        device_id,
        output_device,
        None,
    )
}

#[cfg(windows)]
pub(crate) fn record_with_probe(
    stop: Arc<AtomicBool>,
    sender: Sender<Vec<i16>>,
    keep_input: bool,
    trace: VoiceTrace,
    device_id: &str,
    output_device: &str,
    probe: Option<Arc<FilterProbe>>,
) -> Result<()> {
    match record_hardware(
        Arc::clone(&stop),
        sender.clone(),
        keep_input,
        trace.clone(),
        device_id,
        output_device,
        probe.clone(),
    ) {
        Ok(()) => Ok(()),
        Err(hardware_error) if !stop.load(Ordering::Acquire) => {
            eprintln!("硬件回声消除无法采集到可用语音，切换软件消除：{hardware_error:#}");
            trace.record(0, "hardware_aec", None, "software_fallback");
            voice_software_aec::record(
                stop,
                sender,
                keep_input,
                trace,
                device_id,
                output_device,
                probe,
            )
            .with_context(|| {
                format!("硬件回声消除不可用（{hardware_error:#}），软件消除也无法启动")
            })
        }
        Err(error) => Err(error),
    }
}

#[cfg(windows)]
fn record_hardware(
    stop: Arc<AtomicBool>,
    sender: Sender<Vec<i16>>,
    keep_input: bool,
    trace: VoiceTrace,
    device_id: &str,
    output_device: &str,
    probe: Option<Arc<FilterProbe>>,
) -> Result<()> {
    use wasapi::{
        AudioClientProperties, DeviceEnumerator, Direction, SampleType, StreamCategory, StreamMode,
        WaveFormat, initialize_mta,
    };

    initialize_mta()
        .ok()
        .context("无法初始化 Windows 音频线程")?;
    let devices = DeviceEnumerator::new().context("无法列举音频设备")?;
    let microphone = crate::platform::voice_input::select_device(&devices, device_id)?;
    let mut client = microphone
        .get_iaudioclient()
        .context("无法打开通信麦克风")?;
    client
        .set_properties(AudioClientProperties::new().set_category(StreamCategory::Communications))
        .context("无法设置通信音频流")?;
    let format = WaveFormat::new(16, 16, &SampleType::Int, 16_000, 1, None);
    let (_, minimum_period) = client.get_device_period()?;
    client
        .initialize_client(
            &format,
            &Direction::Capture,
            &StreamMode::EventsShared {
                autoconvert: true,
                buffer_duration_hns: minimum_period,
            },
        )
        .context("无法启动回声消除录音格式")?;
    if !matches!(client.is_aec_supported(), Ok(true)) {
        anyhow::bail!("当前通信麦克风不支持硬件 AEC");
    }
    let output = if output_device.is_empty() {
        devices
            .get_default_device(&Direction::Render)
            .context("没有默认播放设备")?
    } else {
        devices
            .get_device(output_device)
            .context("所选的系统声音播放设备不可用")?
    };
    client
        .get_aec_control()?
        .set_echo_cancellation_render_endpoint(Some(output.get_id()?))
        .context("无法绑定播放设备作为回声消除参考")?;
    let event = client.set_get_eventhandle()?;
    let capture = client.get_audiocaptureclient()?;
    let mut buffer = vec![0_u8; client.get_buffer_size()? as usize * 4];
    client.start_stream().context("无法开始回声消除录音")?;
    if let Some(probe) = &probe {
        probe.hardware();
    }
    trace.record(0, "microphone_ready", None, "aec");
    let started = Instant::now();
    let mut strongest_rms = 0.0_f32;
    let outcome = (|| -> Result<()> {
        while !stop.load(Ordering::Acquire) {
            if !keep_input && started.elapsed() >= Duration::from_secs(90) {
                stop.store(true, Ordering::Release);
                break;
            }
            match event.wait_for_event(200) {
                Ok(()) | Err(wasapi::WasapiError::EventTimeout) => {}
                Err(error) => return Err(error).context("等待麦克风数据失败"),
            }
            while capture
                .get_next_packet_size()?
                .is_some_and(|count| count > 0)
            {
                let (frames, _) = capture.read_from_device(&mut buffer)?;
                if frames == 0 {
                    break;
                }
                let samples = buffer[..frames as usize * 2]
                    .chunks_exact(2)
                    .map(|pair| i16::from_le_bytes([pair[0], pair[1]]))
                    .collect::<Vec<_>>();
                let mean_square = samples
                    .iter()
                    .map(|&sample| (sample as f64).powi(2))
                    .sum::<f64>()
                    / samples.len().max(1) as f64;
                strongest_rms = strongest_rms.max(mean_square.sqrt() as f32);
                if let Some(probe) = &probe {
                    probe.filtered(mean_square.sqrt() as f32 / 32768.0);
                }
                if sender.send(samples).is_err() {
                    break;
                }
            }
            // A Bluetooth endpoint can start successfully yet deliver silence.
            // The ordinary microphone path uses waveIn first for this reason.
            // Give the communications effect time to initialize, then switch
            // to software AEC if it has never produced a usable level.
            if started.elapsed() >= Duration::from_secs(2)
                && strongest_rms < 50.0
                && !stop.load(Ordering::Acquire)
            {
                anyhow::bail!("硬件回声消除持续输出近乎静音的音频");
            }
        }
        Ok(())
    })();
    let _ = client.stop_stream();
    outcome
}

#[cfg(not(windows))]
pub(crate) fn record(
    _stop: Arc<AtomicBool>,
    _sender: Sender<Vec<i16>>,
    _keep_input: bool,
    _trace: VoiceTrace,
    _device_id: &str,
    _output_device: &str,
) -> Result<()> {
    anyhow::bail!("回声消除仅支持 Windows")
}
