//! Shared-mode Windows microphone capture. Windows converts Bluetooth HFP rates to 16 kHz PCM.

use anyhow::Result;
#[cfg(windows)]
use anyhow::{Context, bail};
use serde::Serialize;
#[cfg(windows)]
use std::sync::Arc;
#[cfg(windows)]
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(windows)]
use std::sync::mpsc::Sender;
#[cfg(windows)]
use std::time::{Duration, Instant};
#[cfg(windows)]
use wasapi::{DeviceEnumerator, Direction, Role, SampleType, StreamMode, WaveFormat};

#[cfg(windows)]
use crate::platform::voice::SAMPLE_RATE;
#[cfg(windows)]
use crate::platform::voice_metrics::VoiceTrace;

#[derive(Serialize)]
pub(crate) struct AudioInputDevice {
    id: String,
    name: String,
}

#[cfg(windows)]
pub(crate) fn list_devices() -> Result<Vec<AudioInputDevice>> {
    wasapi::initialize_mta()
        .ok()
        .context("无法初始化 Windows 音频服务")?;
    let result = (|| {
        let devices = DeviceEnumerator::new()?;
        let collection = devices.get_device_collection(&Direction::Capture)?;
        let mut found = Vec::new();
        for index in 0..collection.get_nbr_devices()? {
            let device = collection.get_device_at_index(index)?;
            found.push(AudioInputDevice {
                id: device.get_id()?,
                name: device.get_friendlyname()?,
            });
        }
        found.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(found)
    })();
    wasapi::deinitialize();
    result
}

#[cfg(not(windows))]
pub(crate) fn list_devices() -> Result<Vec<AudioInputDevice>> {
    Ok(Vec::new())
}

#[cfg(windows)]
pub(crate) fn select_device(devices: &DeviceEnumerator, device_id: &str) -> Result<wasapi::Device> {
    if device_id.is_empty() {
        devices
            .get_default_device_for_role(&Direction::Capture, &Role::Communications)
            .or_else(|_| devices.get_default_device(&Direction::Capture))
            .context("没有可用的默认麦克风")
    } else {
        devices
            .get_device(device_id)
            .context("所选麦克风已断开，请在设置中重新选择输入设备")
    }
}

#[cfg(windows)]
pub(crate) fn record(
    stop: Arc<AtomicBool>,
    sender: Sender<Vec<i16>>,
    keep_input: bool,
    trace: VoiceTrace,
    device_id: &str,
) -> Result<()> {
    wasapi::initialize_mta()
        .ok()
        .context("无法初始化 Windows 音频线程")?;
    let result = record_inner(stop, sender, keep_input, trace, device_id);
    wasapi::deinitialize();
    result
}

#[cfg(windows)]
fn record_inner(
    stop: Arc<AtomicBool>,
    sender: Sender<Vec<i16>>,
    keep_input: bool,
    trace: VoiceTrace,
    device_id: &str,
) -> Result<()> {
    let opened = Instant::now();
    let devices = DeviceEnumerator::new()?;
    let device = select_device(&devices, device_id)?;
    let name = device
        .get_friendlyname()
        .unwrap_or_else(|_| "未知设备".into());
    let mut client = device.get_iaudioclient().context("无法打开所选麦克风")?;
    let (_, period) = client.get_device_period()?;
    let format = WaveFormat::new(16, 16, &SampleType::Int, SAMPLE_RATE, 1, None);
    client
        .initialize_client(
            &format,
            &Direction::Capture,
            &StreamMode::EventsShared {
                autoconvert: true,
                buffer_duration_hns: period,
            },
        )
        .with_context(|| format!("无法以 16 kHz 录制麦克风“{name}”"))?;
    let event = client.set_get_eventhandle()?;
    let capture = client.get_audiocaptureclient()?;
    let mut buffer = vec![0_u8; client.get_buffer_size()? as usize * 2];
    client.start_stream().context("无法开始麦克风录音")?;
    trace.record(0, "microphone_open", Some(opened.elapsed()), "ok");
    trace.record(0, "microphone_ready", None, "wasapi");
    let started = Instant::now();
    let mut total_samples = 0;
    let outcome = (|| -> Result<()> {
        while !stop.load(Ordering::Acquire) {
            if !keep_input && started.elapsed() >= Duration::from_secs(90) {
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
                let samples: Vec<i16> = buffer[..frames as usize * 2]
                    .chunks_exact(2)
                    .map(|bytes| i16::from_le_bytes([bytes[0], bytes[1]]))
                    .collect();
                total_samples += samples.len();
                if sender.send(samples).is_err() {
                    break;
                }
                if !keep_input && total_samples >= SAMPLE_RATE * 90 {
                    stop.store(true, Ordering::Release);
                    break;
                }
            }
        }
        Ok(())
    })();
    client.stop_stream().context("无法停止麦克风录音")?;
    if total_samples == 0 && !stop.load(Ordering::Acquire) {
        bail!("麦克风“{name}”没有提供音频数据，请检查 Windows 输入设备和蓝牙连接");
    }
    outcome
}
