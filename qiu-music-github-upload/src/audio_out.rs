//! 音频输出设备枚举与定向播放。
//!
//! 浏览器内核（WebView2）不允许网页枚举/切换系统输出设备，
//! 所以这里用 cpal 直接枚举系统输出设备；当前端选择了非默认设备时，
//! 由网页用 WebAudio 抓取正在播放的 PCM，经本地 WebSocket 送到这里，
//! 再由 cpal 输出到用户选中的设备（「跟随系统默认」时完全不走这条链路）。

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

static CHUNKS_IN: AtomicU64 = AtomicU64::new(0);
static FRAMES_IN: AtomicU64 = AtomicU64::new(0);
static FRAMES_OUT: AtomicU64 = AtomicU64::new(0);
static UNDERFLOWS: AtomicU64 = AtomicU64::new(0);
static SESSIONS: AtomicU64 = AtomicU64::new(0);

/// 定向播放统计（便于自检与排查：收到多少帧、实际输出多少帧）
pub fn stats() -> Value {
    json!({
        "sessions": SESSIONS.load(Ordering::Relaxed),
        "chunks_in": CHUNKS_IN.load(Ordering::Relaxed),
        "frames_in": FRAMES_IN.load(Ordering::Relaxed),
        "frames_out": FRAMES_OUT.load(Ordering::Relaxed),
        "underflows": UNDERFLOWS.load(Ordering::Relaxed),
    })
}

/// 枚举系统输出设备（去重，标记默认设备）
pub fn list_devices() -> Value {
    let host = cpal::default_host();
    let default_name = host.default_output_device().and_then(|d| d.name().ok());
    let mut devices: Vec<Value> = Vec::new();
    match host.output_devices() {
        Ok(iter) => {
            for device in iter {
                let Ok(name) = device.name() else { continue };
                if devices
                    .iter()
                    .any(|d| d["name"].as_str() == Some(name.as_str()))
                {
                    continue;
                }
                devices.push(json!({
                    "name": name,
                    "is_default": default_name.as_deref() == Some(name.as_str())
                }));
            }
        }
        Err(e) => {
            return json!({ "ok": false, "error": e.to_string(), "devices": [] });
        }
    }
    json!({
        "ok": true,
        "devices": devices,
        "has_default": default_name.is_some()
    })
}

/// 前端统一送 48k 左右的立体声 f32 交错 PCM；这里负责按设备采样率线性插值输出
const SRC_CHANNELS: usize = 2;

struct Playback {
    queue: VecDeque<f32>,
    /// 相对队首的小数帧偏移
    pos: f64,
    src_rate: f64,
    dev_rate: f64,
    dev_channels: usize,
}

impl Playback {
    fn new(rate: u32) -> Self {
        Self {
            queue: VecDeque::new(),
            pos: 0.0,
            src_rate: rate.max(8000) as f64,
            dev_rate: rate.max(8000) as f64,
            dev_channels: 2,
        }
    }

    fn push(&mut self, samples: &[f32]) {
        self.queue.extend(samples.iter().copied());
        // 队列过长（时钟漂移/网络堆积）时丢弃最旧的数据，把延迟控制在 3 秒内
        let max_samples = (self.dev_rate * 3.0) as usize * SRC_CHANNELS;
        if self.queue.len() > max_samples {
            let drop_n = (self.queue.len() - max_samples + 1) & !1;
            self.queue.drain(..drop_n.min(self.queue.len()));
        }
    }

    /// 读取一帧（必要时线性插值重采样）；数据不足返回 None
    fn next_frame(&mut self) -> Option<(f32, f32)> {
        let frames_avail = self.queue.len() / SRC_CHANNELS;
        if frames_avail < 2 {
            // 只剩一帧且已消费完小数偏移时直接播放
            if frames_avail == 1 && self.pos < 1.0 {
                let l = self.queue[0];
                let r = self.queue[1];
                self.queue.drain(..2);
                self.pos = (self.pos - 1.0).max(0.0);
                return Some((l, r));
            }
            return None;
        }
        let idx = self.pos.floor() as usize;
        if idx + 1 >= frames_avail {
            return None;
        }
        let frac = (self.pos - idx as f64) as f32;
        let i0 = idx * SRC_CHANNELS;
        let i1 = i0 + SRC_CHANNELS;
        let l = self.queue[i0] + (self.queue[i1] - self.queue[i0]) * frac;
        let r = self.queue[i0 + 1] + (self.queue[i1 + 1] - self.queue[i0 + 1]) * frac;
        self.pos += self.src_rate / self.dev_rate;
        let drop_frames = self.pos.floor() as usize;
        if drop_frames > 0 {
            let drop_n = (drop_frames * SRC_CHANNELS).min(self.queue.len());
            self.queue.drain(..drop_n);
            self.pos -= drop_frames as f64;
        }
        Some((l, r))
    }
}

fn fill_output<T>(data: &mut [T], shared: &Arc<Mutex<Playback>>)
where
    T: cpal::SizedSample + cpal::FromSample<f32>,
{
    let zero = T::from_sample(0.0f32);
    let Ok(mut pb) = shared.lock() else {
        for s in data.iter_mut() {
            *s = zero;
        }
        return;
    };
    let dev_ch = pb.dev_channels.max(1);
    let mut underflow = false;
    let mut frames_out = 0u64;
    for frame in data.chunks_mut(dev_ch) {
        match pb.next_frame() {
            Some((l, r)) => {
                if dev_ch == 1 {
                    frame[0] = T::from_sample((l + r) * 0.5);
                } else {
                    frame[0] = T::from_sample(l);
                    frame[1] = T::from_sample(r);
                    for c in frame.iter_mut().skip(2) {
                        *c = zero;
                    }
                }
                frames_out += 1;
            }
            None => {
                underflow = true;
                for s in frame.iter_mut() {
                    *s = zero;
                }
            }
        }
    }
    drop(pb);
    if frames_out > 0 {
        FRAMES_OUT.fetch_add(frames_out, Ordering::Relaxed);
    }
    if underflow {
        UNDERFLOWS.fetch_add(1, Ordering::Relaxed);
    }
}

fn build_stream(
    device: &cpal::Device,
    stream_rate: u32,
    shared: Arc<Mutex<Playback>>,
) -> Result<cpal::Stream, String> {
    let default_cfg = device
        .default_output_config()
        .map_err(|e| format!("读取设备配置失败: {e}"))?;

    // 尽量用前端采样率打开设备，避免重采样；找不到时退回设备默认配置。
    // 同一采样率可能对应多种位深（部分虚拟声卡首先列出 U8），优先与设备默认格式一致且为立体声的配置。
    let default_format = default_cfg.sample_format();
    let mut candidates: Vec<(cpal::StreamConfig, cpal::SampleFormat)> = Vec::new();
    if let Ok(ranges) = device.supported_output_configs() {
        for range in ranges {
            let min = range.min_sample_rate().0;
            let max = range.max_sample_rate().0;
            let ch = range.channels();
            let fmt = range.sample_format();
            let supported = matches!(
                fmt,
                cpal::SampleFormat::F32
                    | cpal::SampleFormat::I16
                    | cpal::SampleFormat::U16
                    | cpal::SampleFormat::I8
                    | cpal::SampleFormat::U8
            );
            if supported && (1..=8).contains(&ch) && min <= stream_rate && stream_rate <= max {
                let cfg = range
                    .with_sample_rate(cpal::SampleRate(stream_rate))
                    .config();
                candidates.push((cfg, fmt));
            }
        }
    }
    candidates.sort_by_key(|(cfg, fmt)| {
        let fmt_rank = if *fmt == default_format {
            0
        } else if *fmt == cpal::SampleFormat::F32 {
            10
        } else if *fmt == cpal::SampleFormat::I16 {
            20
        } else if *fmt == cpal::SampleFormat::U16 {
            30
        } else {
            40
        };
        let ch_rank = if cfg.channels == 2 {
            0
        } else if cfg.channels == 1 {
            1
        } else {
            5
        };
        fmt_rank + ch_rank
    });
    let (config, format) = candidates
        .into_iter()
        .next()
        .unwrap_or_else(|| (default_cfg.config(), default_format));
    {
        let mut g = shared.lock().map_err(|_| "状态锁异常".to_string())?;
        g.dev_rate = config.sample_rate.0.max(8000) as f64;
        g.dev_channels = config.channels.max(1) as usize;
    }

    let err_fn = |e| eprintln!("[audio_out] 输出流错误: {e}");
    let stream = match format {
        cpal::SampleFormat::F32 => device.build_output_stream(
            &config,
            move |data: &mut [f32], _| fill_output(data, &shared),
            err_fn,
            None,
        ),
        cpal::SampleFormat::I16 => device.build_output_stream(
            &config,
            move |data: &mut [i16], _| fill_output(data, &shared),
            err_fn,
            None,
        ),
        cpal::SampleFormat::U16 => device.build_output_stream(
            &config,
            move |data: &mut [u16], _| fill_output(data, &shared),
            err_fn,
            None,
        ),
        cpal::SampleFormat::U8 => device.build_output_stream(
            &config,
            move |data: &mut [u8], _| fill_output(data, &shared),
            err_fn,
            None,
        ),
        cpal::SampleFormat::I8 => device.build_output_stream(
            &config,
            move |data: &mut [i8], _| fill_output(data, &shared),
            err_fn,
            None,
        ),
        other => return Err(format!("暂不支持的输出格式: {other:?}")),
    }
    .map_err(|e| format!("创建输出流失败: {e}"))?;
    Ok(stream)
}

/// 在独立线程里打开指定设备并持续消费 PCM 数据块。
/// 设备就绪（或失败）通过 `ready` 通知调用方；接收端全部断开后线程退出并释放设备。
pub fn spawn_session(
    device_name: String,
    stream_rate: u32,
    rx: std::sync::mpsc::Receiver<Vec<f32>>,
    ready: tokio::sync::oneshot::Sender<Result<u32, String>>,
) {
    std::thread::spawn(move || {
        let host = cpal::default_host();
        let device = match host.output_devices() {
            Ok(mut it) => it.find(|d| d.name().map(|n| n == device_name).unwrap_or(false)),
            Err(e) => {
                let _ = ready.send(Err(format!("枚举输出设备失败: {e}")));
                return;
            }
        };
        let Some(device) = device else {
            let _ = ready.send(Err(format!("未找到输出设备: {device_name}")));
            return;
        };

        let rate = stream_rate.clamp(8000, 192000);
        let shared = Arc::new(Mutex::new(Playback::new(rate)));
        let stream = match build_stream(&device, rate, Arc::clone(&shared)) {
            Ok(s) => s,
            Err(e) => {
                let _ = ready.send(Err(e));
                return;
            }
        };
        if let Err(e) = stream.play() {
            let _ = ready.send(Err(format!("启动输出失败: {e}")));
            return;
        }
        let dev_rate = shared.lock().map(|g| g.dev_rate as u32).unwrap_or(rate);
        SESSIONS.fetch_add(1, Ordering::Relaxed);
        if ready.send(Ok(dev_rate)).is_err() {
            return;
        }

        while let Ok(chunk) = rx.recv() {
            CHUNKS_IN.fetch_add(1, Ordering::Relaxed);
            FRAMES_IN.fetch_add((chunk.len() / SRC_CHANNELS) as u64, Ordering::Relaxed);
            if let Ok(mut pb) = shared.lock() {
                pb.push(&chunk);
            }
        }
        drop(stream);
        tracing::info!("定向音频输出会话结束: {device_name}");
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playback_passes_through_same_rate() {
        let mut pb = Playback::new(48000);
        let samples: Vec<f32> = (0..8).map(|i| i as f32).collect();
        pb.push(&samples);
        assert_eq!(pb.next_frame(), Some((0.0, 1.0)));
        assert_eq!(pb.next_frame(), Some((2.0, 3.0)));
        assert_eq!(pb.next_frame(), Some((4.0, 5.0)));
        assert_eq!(pb.next_frame(), Some((6.0, 7.0)));
        assert_eq!(pb.next_frame(), None);
    }

    #[test]
    fn playback_interpolates_when_rates_differ() {
        // 48k 源 -> 24k 设备：每输出一帧步进 2 帧
        let mut pb = Playback::new(48000);
        pb.dev_rate = 24000.0;
        pb.push(&[0.0, 0.0, 10.0, 10.0, 20.0, 20.0, 30.0, 30.0]);
        assert_eq!(pb.next_frame(), Some((0.0, 0.0)));
        let (l, _) = pb.next_frame().unwrap();
        assert!((l - 20.0).abs() < 1e-3, "got {l}");
    }

    #[test]
    fn queue_is_bounded() {
        let mut pb = Playback::new(48000);
        let big = vec![0.5f32; 48000 * 2 * 6];
        pb.push(&big);
        assert!(pb.queue.len() <= 48000 * 3 * 2 + 2);
    }
}
