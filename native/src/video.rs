//! One capture and encode pipeline per publication. Consumers never wait for
//! capture on the network executor, and slow viewers cannot grow a frame queue.
use anyhow::{Context, Result, ensure};
use image::{RgbaImage, imageops};
use openh264::{
    OpenH264API, Timestamp,
    encoder::{
        BitRate, Complexity, Encoder, EncoderConfig, FrameRate, IntraFramePeriod, RateControlMode,
    },
    formats::{RgbaSliceU8, YUVBuffer, YUVSource},
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use tokio::sync::mpsc;
use xcap::{Monitor, Window};

#[derive(Debug, Clone)]
pub enum Source {
    Camera(u32),
    Monitor(u32),
    Window(u32, u32),
    #[cfg(test)]
    Pattern,
}
pub fn sources() -> Result<Vec<(Source, String)>> {
    let mut list = Vec::new();
    for (i, d) in Monitor::all()?.into_iter().enumerate() {
        if let (Ok(id), Ok(w), Ok(h)) = (d.id(), d.width(), d.height()) {
            list.push((Source::Monitor(id), format!("Экран {} · {w} × {h}", i + 1)));
        }
    }
    for w in Window::all()? {
        if let (Ok(id), Ok(pid), Ok(title)) = (w.id(), w.pid(), w.title())
            && pid != std::process::id()
            && !title.trim().is_empty()
            && !w.is_minimized().unwrap_or(true)
        {
            list.push((Source::Window(id, pid), title));
        }
    }
    Ok(list)
}

pub fn camera_list() -> Vec<(u32, String)> {
    nokhwa::query(nokhwa::utils::ApiBackend::Auto)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|device| Some((device.index().as_index().ok()?, device.human_name())))
        .collect()
}

fn reader(source: Source) -> Result<Box<dyn FnMut() -> Result<RgbaImage>>> {
    Ok(match source {
        Source::Camera(index) => return camera_reader(index),
        Source::Monitor(id) => {
            let m = Monitor::all()?
                .into_iter()
                .find(|m| m.id().ok() == Some(id))
                .context("Экран отключён")?;
            Box::new(move || Ok(m.capture_image()?))
        }
        Source::Window(id, pid) => {
            let w = Window::all()?
                .into_iter()
                .find(|w| w.id().ok() == Some(id) && w.pid().ok() == Some(pid))
                .context("Окно закрыто")?;
            Box::new(move || {
                ensure!(
                    w.pid().ok() == Some(pid) && !w.is_minimized()?,
                    "Окно закрыто или свёрнуто"
                );
                Ok(w.capture_image()?)
            })
        }
        #[cfg(test)]
        Source::Pattern => Box::new(|| {
            Ok(RgbaImage::from_pixel(
                320,
                180,
                image::Rgba([26, 200, 140, 255]),
            ))
        }),
    })
}
/// A single still for the confirmation dialog, never sent to any peer.
pub fn thumbnail(source: Source, height: u32) -> Result<RgbaImage> {
    let frame = reader(source)?()?;
    fit(frame.width(), frame.height(), height)?;
    let scale = (760.0 / frame.width() as f32)
        .min(430.0 / frame.height() as f32)
        .min(1.0);
    let mut image = imageops::thumbnail(
        &frame,
        ((frame.width() as f32 * scale) as u32).max(1),
        ((frame.height() as f32 * scale) as u32).max(1),
    );
    for pixel in image.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Ok(image)
}

#[derive(Clone, Debug)]
pub struct Share {
    pub source: Source,
    pub audio: Option<String>,
    pub height: u32,
    pub fps: u32,
}
pub(crate) enum Packet {
    Ready,
    Encoded(Vec<u8>, Duration),
    End(String),
}
pub(crate) struct Broadcast {
    pub token: String,
    pub ready: bool,
    pub surface: &'static str,
    running: Arc<AtomicBool>,
    enabled: Arc<AtomicBool>,
    refresh: Arc<AtomicBool>,
}
impl Drop for Broadcast {
    fn drop(&mut self) {
        self.running.store(false, Ordering::Release)
    }
}
impl Broadcast {
    pub fn viewers(&self, n: usize) {
        self.refresh.store(true, Ordering::Release);
        self.enabled.store(n != 0, Ordering::Release);
    }
    pub fn start(share: Share, tx: mpsc::Sender<(String, Packet)>) -> Result<Self> {
        Self::open(share, tx, None)
    }
    fn open(
        share: Share,
        tx: mpsc::Sender<(String, Packet)>,
        preview: Option<Sink>,
    ) -> Result<Self> {
        ensure!(
            matches!(share.fps, 30 | 60)
                && matches!(share.height, 0 | 480 | 720 | 1080 | 1440 | 2160),
            "Неверное качество видео"
        );
        let token = crate::protocol::random_code()?;
        let running = Arc::new(AtomicBool::new(true));
        let enabled = Arc::new(AtomicBool::new(false));
        let refresh = Arc::new(AtomicBool::new(true));
        let this = Self {
            token: token.clone(),
            running: running.clone(),
            ready: false,
            surface: if matches!(share.source, Source::Window(..)) {
                "window"
            } else {
                "monitor"
            },
            enabled: enabled.clone(),
            refresh: refresh.clone(),
        };
        thread::Builder::new()
            .name("screen".into())
            .spawn(move || {
                let result = (|| -> Result<()> {
                    let mut read = reader(share.source)?;
                    // Check access before advertising the publication. Discard this
                    // frame: a late viewer must only see what is on screen now.
                    let first = read()?;
                    let (_, encoded_height) = fit(first.width(), first.height(), share.height)?;
                    drop(first);
                    let mut encoder = Encoder::with_api_config(
                        OpenH264API::from_source(),
                        EncoderConfig::new()
                            .max_frame_rate(FrameRate::from_hz(share.fps as f32))
                            .bitrate(BitRate::from_bps(
                                (encoded_height * encoded_height * share.fps / 6)
                                    .clamp(1_000_000, 42_000_000),
                            ))
                            .skip_frames(true)
                            .rate_control_mode(RateControlMode::Bitrate)
                            .intra_frame_period(IntraFramePeriod::from_num_frames(share.fps * 2))
                            .num_threads(3)
                            .complexity(Complexity::Low),
                    )?;
                    tx.blocking_send((token.clone(), Packet::Ready))?;
                    let period = Duration::from_secs_f64(1. / share.fps as f64);
                    let start = Instant::now();
                    let mut last = None;
                    let mut initialized = false;
                    while running.load(Ordering::Acquire) && !tx.is_closed() {
                        if preview.is_none() && !enabled.load(Ordering::Acquire) {
                            last = None;
                            thread::sleep(Duration::from_millis(40));
                            continue;
                        }
                        let now = Instant::now();
                        let raw = read()?;
                        if let Some(ref sink) = preview {
                            if !sink.is_full() && !sink.is_closed() {
                                let mut bgra = imageops::thumbnail(&raw, 480, 270);
                                for pixel in bgra.pixels_mut() {
                                    pixel.0.swap(0, 2);
                                }
                                let _ = sink.try_send(Picture {
                                    key: ":local".into(),
                                    bgra,
                                });
                            }
                            if !enabled.load(Ordering::Acquire) {
                                thread::sleep(period.saturating_sub(now.elapsed()));
                                continue;
                            }
                        }
                        let (w, h) = fit(raw.width(), raw.height(), share.height)?;
                        let pixels = if raw.dimensions() == (w, h) {
                            raw
                        } else {
                            imageops::resize(&raw, w, h, imageops::FilterType::Nearest)
                        };
                        let yuv = YUVBuffer::from_rgba8_source(RgbaSliceU8::new(
                            &pixels,
                            (w as usize, h as usize),
                        ));
                        if refresh.swap(false, Ordering::AcqRel) && initialized {
                            encoder.force_intra_frame()
                        }
                        let bytes = encoder
                            .encode_at(
                                &yuv,
                                Timestamp::from_millis(start.elapsed().as_millis() as u64),
                            )?
                            .to_vec();
                        initialized = true;
                        if !bytes.is_empty() {
                            let duration = last.map_or(period, |t| {
                                now.duration_since(t).min(Duration::from_millis(200))
                            });
                            if tx
                                .try_send((token.clone(), Packet::Encoded(bytes, duration)))
                                .is_err()
                            {
                                refresh.store(true, Ordering::Release)
                            } else {
                                last = Some(now)
                            }
                        }
                        thread::sleep(period.saturating_sub(now.elapsed()));
                    }
                    Ok(())
                })();
                if let Err(e) = result {
                    let _ = tx.blocking_send((token, Packet::End(e.to_string())));
                }
            })?;
        Ok(this)
    }
}
#[cfg(not(test))]
fn camera_reader(index: u32) -> Result<Box<dyn FnMut() -> Result<RgbaImage>>> {
    use nokhwa::{
        Camera,
        pixel_format::RgbAFormat,
        utils::{CameraFormat, CameraIndex, FrameFormat, RequestedFormat, RequestedFormatType},
    };
    if !nokhwa::nokhwa_check() {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        nokhwa::nokhwa_initialize(move |ok| {
            let _ = tx.try_send(ok);
        });
        ensure!(
            rx.recv_timeout(Duration::from_secs(40)).unwrap_or(false),
            "Разрешите доступ к камере в настройках системы"
        );
    }
    let mut device = [FrameFormat::NV12, FrameFormat::YUYV, FrameFormat::MJPEG]
        .into_iter()
        .map(|fmt| RequestedFormatType::Closest(CameraFormat::new_from(1280, 720, fmt, 30)))
        .chain([RequestedFormatType::None])
        .find_map(|fmt| {
            Camera::new(
                CameraIndex::Index(index),
                RequestedFormat::new::<RgbAFormat>(fmt),
            )
            .ok()
        })
        .context("Камера недоступна")?;
    device.open_stream().context("Не удалось включить камеру")?;
    Ok(Box::new(move || {
        Ok(device.frame()?.decode_image::<RgbAFormat>()?)
    }))
}
#[cfg(test)]
fn camera_reader(_: u32) -> Result<Box<dyn FnMut() -> Result<RgbaImage>>> {
    reader(Source::Pattern)
}

/// Move the same capture handle into the room on join. The preview has no
/// connection to the network and encoding stays off until a peer is present.
pub struct Camera {
    pub(crate) capture: Broadcast,
    pub(crate) packets: mpsc::Receiver<(String, Packet)>,
}
impl Camera {
    pub async fn open(index: u32, preview: async_channel::Sender<Picture>) -> Result<Self> {
        let (tx, mut packets) = mpsc::channel(3);
        let mut capture = Broadcast::open(
            Share {
                source: Source::Camera(index),
                height: 720,
                fps: 30,
                audio: None,
            },
            tx,
            Some(preview),
        )?;
        match packets.recv().await {
            Some((_, Packet::Ready)) => capture.ready = true,
            Some((_, Packet::End(error))) => anyhow::bail!(error),
            _ => anyhow::bail!("Камера недоступна"),
        }
        Ok(Self { capture, packets })
    }
}
fn fit(w: u32, h: u32, limit: u32) -> Result<(u32, u32)> {
    ensure!(w >= 2 && h >= 2, "Пустой кадр");
    if limit == 0 {
        ensure!(
            w <= 4096 && h <= 4096 && w as u64 * h as u64 <= 4096 * 2160,
            "Источник больше 4K. Выберите ограничение разрешения."
        );
        return Ok((w & !1, h & !1));
    }
    let scale = (limit as f64 / h as f64)
        .min((limit * 16 / 9) as f64 / w as f64)
        .min(1.);
    Ok((
        (((w as f64 * scale) as u32) & !1).max(2),
        (((h as f64 * scale) as u32) & !1).max(2),
    ))
}
#[derive(Debug)]
pub struct Picture {
    pub key: String,
    pub bgra: RgbaImage,
}
pub(crate) type Sink = async_channel::Sender<Picture>;
pub(crate) type Selection = Arc<std::sync::Mutex<Option<String>>>;

pub(crate) async fn receive(
    track: Arc<webrtc::track::track_remote::TrackRemote>,
    key: Selection,
    sink: Sink,
    pc: std::sync::Weak<webrtc::peer_connection::RTCPeerConnection>,
) {
    use webrtc::rtcp::payload_feedbacks::picture_loss_indication::PictureLossIndication;
    let (sender, mut frames) = mpsc::channel::<(String, Vec<u8>)>(3);
    let watch = key.clone();
    tokio::task::spawn_blocking(move || {
        let Ok(mut decoder) = openh264::decoder::Decoder::new() else {
            return;
        };
        while let Some((id, sample)) = frames.blocking_recv() {
            if watch.lock().unwrap().as_ref() != Some(&id) {
                continue;
            }
            let Ok(Some(image)) = decoder.decode(&sample) else {
                continue;
            };
            let (w, h) = image.dimensions();
            if w > 4096 || h > 4096 || w * h > 4096 * 2160 || sink.is_full() {
                continue;
            }
            let mut bgra = RgbaImage::new(w as u32, h as u32);
            image.write_rgba8(&mut bgra);
            for p in bgra.pixels_mut() {
                p.0.swap(0, 2);
            }
            if sink.try_send(Picture { key: id, bgra }).is_err() && sink.is_closed() {
                break;
            }
        }
    });
    let mut frame = AccessUnit::default();
    let mut seen = None;
    let mut feed = None;
    let mut last_request = None;
    while let Ok((packet, _)) = track.read_rtp().await {
        let selected = key.lock().unwrap().clone();
        if selected != feed {
            feed = selected;
            frame = AccessUnit::default();
            seen = None;
        }
        let Some(id) = &feed else { continue };
        let seq = packet.header.sequence_number;
        let delta = seen.map_or(1, |n| seq.wrapping_sub(n));
        if delta == 0 || delta > 32768 {
            continue;
        }
        seen = Some(seq);
        let mut lost = delta != 1;
        if lost {
            frame = AccessUnit::default();
        }
        // Chrome sends padding probes between video packets, sharing the
        // sequence counter. They are never part of an H.264 access unit.
        if !packet.payload.is_empty() {
            match frame.push(
                packet.header.timestamp,
                packet.header.marker,
                &packet.payload,
            ) {
                Ok(Some(bytes)) => lost |= sender.try_send((id.clone(), bytes)).is_err(),
                Ok(None) => {}
                Err(()) => {
                    frame = AccessUnit::default();
                    lost = true;
                }
            }
        }
        if lost
            && last_request.is_none_or(|t: Instant| t.elapsed() > Duration::from_millis(500))
            && let Some(pc) = pc.upgrade()
        {
            let _ = pc
                .write_rtcp(&[Box::new(PictureLossIndication {
                    sender_ssrc: 0,
                    media_ssrc: track.ssrc(),
                })])
                .await;
            last_request = Some(Instant::now());
        }
    }
}

// RFC 6184 packetization-mode 1, converted to Annex B without waiting for
// the following frame. Limit accumulation even when the marker never arrives.
#[derive(Default)]
struct AccessUnit {
    bytes: Vec<u8>,
    timestamp: u32,
    fragment: bool,
}
impl AccessUnit {
    fn push(&mut self, ts: u32, end: bool, payload: &[u8]) -> Result<Option<Vec<u8>>, ()> {
        if self.timestamp != ts {
            self.timestamp = ts;
            self.fragment = false;
            self.bytes.clear();
        }
        if self.bytes.len() + payload.len() * 2 > 8 * 1024 * 1024 {
            return Err(());
        }
        const START: &[u8] = &[0, 0, 0, 1];
        match payload.first().ok_or(())? & 31 {
            1..=23 if !self.fragment => {
                self.bytes.extend_from_slice(START);
                self.bytes.extend_from_slice(payload);
            }
            24 if !self.fragment => {
                let mut rest = &payload[1..];
                while !rest.is_empty() {
                    let prefix = rest.get(..2).ok_or(())?;
                    let n = u16::from_be_bytes([prefix[0], prefix[1]]) as usize;
                    if n == 0 || n > rest.len() - 2 {
                        return Err(());
                    }
                    self.bytes.extend_from_slice(START);
                    self.bytes.extend_from_slice(&rest[2..2 + n]);
                    rest = &rest[n + 2..];
                }
            }
            28 if payload.len() > 2 => {
                let start = payload[1] & 128 != 0;
                if self.fragment == start {
                    return Err(());
                }
                if start {
                    self.bytes.extend_from_slice(START);
                    self.bytes.push(payload[0] & 224 | payload[1] & 31);
                }
                self.bytes.extend_from_slice(&payload[2..]);
                self.fragment = payload[1] & 64 == 0;
            }
            _ => return Err(()),
        }
        if !end {
            return Ok(None);
        }
        if self.fragment || self.bytes.is_empty() {
            return Err(());
        }
        Ok(Some(std::mem::take(&mut self.bytes)))
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn joins_fragments_and_validates_stap_lengths() {
        let mut unit = super::AccessUnit::default();
        assert_eq!(unit.push(1, false, &[0x7c, 0x85, 9]), Ok(None));
        assert_eq!(
            unit.push(1, true, &[0x7c, 0x45, 8]),
            Ok(Some(vec![0, 0, 0, 1, 0x65, 9, 8]))
        );
        assert!(unit.push(2, true, &[24, 0]).is_err());
        assert!(unit.push(3, true, &[24, 0, 9, 4]).is_err());
        assert!(unit.push(4, true, &[0x7c, 0x45, 8]).is_err());
        assert_eq!(
            unit.push(5, true, &[24, 0, 1, 7, 0, 1, 8]),
            Ok(Some(vec![0, 0, 0, 1, 7, 0, 0, 0, 1, 8]))
        );
    }
    #[test]
    fn fits_without_upscaling_or_distorting() {
        assert_eq!(super::fit(3840, 2160, 1080).unwrap(), (1920, 1080));
        assert_eq!(super::fit(3440, 1440, 1080).unwrap(), (1920, 802));
        assert_eq!(super::fit(601, 801, 1080).unwrap(), (600, 800));
        assert!(super::fit(0, 0, 1080).is_err());
        assert_eq!(super::fit(3440, 1440, 0).unwrap(), (3440, 1440));
        assert!(super::fit(5120, 2880, 0).is_err());
    }
}
