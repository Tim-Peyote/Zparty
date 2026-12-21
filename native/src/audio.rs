//! CPAL owns the device callbacks. Never block those callbacks on network I/O.
//! Music stays stereo and bypasses both the voice model and the studio chain.
use anyhow::{Context, Result, bail};
use cpal::{
    FromSample, SampleFormat, Stream, StreamConfig,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use crossbeam_queue::ArrayQueue;
use opus::{Application, Bitrate, Channels, Encoder};
use std::sync::{
    Arc, Mutex, Weak,
    atomic::{AtomicU8, Ordering},
};
use tokio::sync::mpsc;
use zparty_voice::Studio;

pub type Pcm = Arc<ArrayQueue<[f32; 2]>>;
#[derive(Default, Clone)]
#[allow(clippy::type_complexity)]
pub struct Mixer(
    Arc<Mutex<Vec<Weak<ArrayQueue<[f32; 2]>>>>>,
    pub Arc<std::sync::atomic::AtomicBool>,
    pub Arc<AtomicU8>,
);
impl Mixer {
    pub fn source(&self) -> Pcm {
        self.queue(4800)
    }
    pub fn queue(&self, capacity: usize) -> Pcm {
        let queue = Arc::new(ArrayQueue::new(capacity));
        let mut sources = self.0.lock().unwrap();
        sources.retain(|w| w.strong_count() > 0);
        sources.push(Arc::downgrade(&queue));
        queue
    }
    pub fn open(&self, name: &str) -> Result<Stream> {
        let host = cpal::default_host();
        let device = if name.is_empty() {
            host.default_output_device()
        } else {
            host.output_devices()?
                .find(|d| d.name().as_deref().ok() == Some(name))
        }
        .context("Нет устройства вывода")?;
        let (config, format) = config(&device, false)?;
        let mixer = self.clone();
        let channels = config.channels as usize;
        fn output<T: cpal::SizedSample + FromSample<f32>>(
            device: &cpal::Device,
            config: &StreamConfig,
            channels: usize,
            mixer: Mixer,
        ) -> Result<Stream>
        where
            f32: FromSample<T>,
        {
            Ok(device.build_output_stream(
                config,
                move |buf: &mut [T], _| {
                    buf.fill(T::EQUILIBRIUM);
                    let Ok(sources) = mixer.0.try_lock() else {
                        return;
                    };
                    let muted = mixer.1.load(Ordering::Acquire);
                    let volume = 1. - mixer.2.load(Ordering::Acquire) as f32 / 100.;
                    for weak in sources.iter() {
                        let Some(q) = weak.upgrade() else { continue };
                        for row in buf.chunks_exact_mut(channels) {
                            let Some(pair) = q.pop() else { break };
                            if muted {
                                continue;
                            }
                            for (dst, s) in row.iter_mut().zip(pair) {
                                *dst = T::from_sample(
                                    (dst.to_sample::<f32>() + s * volume).clamp(-1., 1.),
                                );
                            }
                        }
                    }
                },
                |_| {},
                None,
            )?)
        }
        let stream = match format {
            SampleFormat::F32 => output::<f32>(&device, &config, channels, mixer)?,
            SampleFormat::I16 => output::<i16>(&device, &config, channels, mixer)?,
            SampleFormat::U16 => output::<u16>(&device, &config, channels, mixer)?,
            _ => bail!("Формат выхода не поддерживается"),
        };
        stream.play()?;
        Ok(stream)
    }
}
fn config(device: &cpal::Device, input: bool) -> Result<(StreamConfig, SampleFormat)> {
    let list: Vec<_> = if input {
        device.supported_input_configs()?.collect()
    } else {
        device.supported_output_configs()?.collect()
    };
    let c = list
        .into_iter()
        .filter(|c| {
            c.min_sample_rate().0 <= 48000
                && c.max_sample_rate().0 >= 48000
                && matches!(
                    c.sample_format(),
                    SampleFormat::F32 | SampleFormat::I16 | SampleFormat::U16
                )
        })
        .min_by_key(|c| {
            (
                c.channels().abs_diff(2),
                c.sample_format() != SampleFormat::F32,
            )
        })
        .context("Устройство не поддерживает 48 кГц")?
        .with_sample_rate(cpal::SampleRate(48000));
    Ok((c.config(), c.sample_format()))
}
pub fn outputs() -> Vec<String> {
    cpal::default_host()
        .output_devices()
        .into_iter()
        .flatten()
        .filter_map(|d| d.name().ok())
        .collect()
}
pub fn inputs() -> Vec<String> {
    cpal::default_host()
        .input_devices()
        .into_iter()
        .flatten()
        .filter_map(|d| d.name().ok())
        .collect()
}
pub fn input_name(name: &str) -> Result<String> {
    Ok(device(name)?.name()?)
}
fn device(name: &str) -> Result<cpal::Device> {
    let host = cpal::default_host();
    if name.is_empty() {
        host.default_input_device()
    } else {
        host.input_devices()?
            .find(|d| d.name().ok().as_deref() == Some(name))
    }
    .context("Нет доступа к аудиовходу")
}
#[derive(Copy, Clone, PartialEq, Eq)]
pub enum Slot {
    Mic,
    Party,
    System,
}
impl Slot {
    pub fn sends_to(self, mask: u8) -> bool {
        match self {
            Self::Mic => true,
            Self::Party => mask & 2 != 0,
            Self::System => mask & 1 != 0,
        }
    }
}
pub struct Frame {
    pub generation: u64,
    pub slot: Slot,
    pub bytes: Vec<u8>,
}
pub struct Input {
    pub name: String,
    _stream: Stream,
}
pub fn input(
    name: &str,
    slot: Slot,
    generation: u64,
    options: Arc<AtomicU8>,
    tx: mpsc::Sender<Frame>,
    gate: Arc<crate::session::VoiceGate>,
) -> Result<Input> {
    let music = slot != Slot::Mic;
    let device = device(name)?;
    let (config, format) = config(&device, true)?;
    let channels = config.channels as usize;
    let (blocks, mut pending) = mpsc::channel::<[f32; 960]>(4);
    let mut codec = Encoder::new(
        48000,
        if music {
            Channels::Stereo
        } else {
            Channels::Mono
        },
        if music {
            Application::LowDelay
        } else {
            Application::Voip
        },
    )?;
    codec.set_bitrate(Bitrate::Bits(if music { 192000 } else { 64000 }))?;
    if !music {
        codec.set_inband_fec(true)?;
        codec.set_packet_loss_perc(5)?;
    }
    fn open<T: cpal::SizedSample>(
        device: &cpal::Device,
        config: &StreamConfig,
        channels: usize,
        slot: Slot,
        gate: Arc<crate::session::VoiceGate>,
        blocks: mpsc::Sender<[f32; 960]>,
    ) -> Result<Stream>
    where
        f32: FromSample<T>,
    {
        let music = slot != Slot::Mic;
        let mut pcm = [0f32; 960];
        let mut index = 0;
        Ok(device.build_input_stream(
            config,
            move |samples: &[T], _| {
                if !gate.allows(slot) {
                    index = 0;
                    return;
                }
                for frame in samples.chunks_exact(channels) {
                    pcm[index] = frame[0].to_sample();
                    index += 1;
                    if music {
                        pcm[index] = frame.get(1).unwrap_or(&frame[0]).to_sample();
                        index += 1;
                    }
                    if index == if music { 960 } else { 480 } {
                        let _ = blocks.try_send(pcm);
                        index = 0;
                    }
                }
            },
            |_| {},
            None,
        )?)
    }
    let stream = match format {
        SampleFormat::F32 => open::<f32>(&device, &config, channels, slot, gate, blocks)?,
        SampleFormat::I16 => open::<i16>(&device, &config, channels, slot, gate, blocks)?,
        SampleFormat::U16 => open::<u16>(&device, &config, channels, slot, gate, blocks)?,
        _ => bail!("Формат входа не поддерживается"),
    };
    stream.play()?;
    tokio::task::spawn_blocking(move || {
        let mut voice = (!music).then(Voice::default);
        while let Some(mut pcm) = pending.blocking_recv() {
            if let Some(voice) = &mut voice {
                voice.process(&mut pcm[..480], options.load(Ordering::Relaxed));
            }
            if let Ok(bytes) = codec.encode_vec_float(&pcm[..if music { 960 } else { 480 }], 1275) {
                let _ = tx.try_send(Frame {
                    generation,
                    slot,
                    bytes,
                });
            }
        }
    });
    Ok(Input {
        name: device.name()?,
        _stream: stream,
    })
}

#[cfg(test)]
impl Mixer {
    pub fn heard(&self) -> bool {
        self.0
            .lock()
            .unwrap()
            .iter()
            .filter_map(Weak::upgrade)
            .any(|q| {
                while let Some([l, r]) = q.pop() {
                    if l.abs() + r.abs() > 0.05 {
                        return true;
                    }
                }
                false
            })
    }
}

struct Voice {
    model: Option<Box<nnnoiseless::DenoiseState<'static>>>,
    delayed: [f32; 480],
    studio: Studio,
}
impl Default for Voice {
    fn default() -> Self {
        Self {
            model: None,
            delayed: [0.; 480],
            studio: Studio::new(),
        }
    }
}
impl Voice {
    fn process(&mut self, mic: &mut [f32], flags: u8) {
        if flags & 3 != 0 {
            // RNNoise reconstructs the previous 10 ms block by overlap-add.
            // Blending with the next block would introduce a comb filter.
            let model = self
                .model
                .get_or_insert_with(nnnoiseless::DenoiseState::new);
            let mut clean = [0f32; 480];
            for x in mic.iter_mut() {
                *x *= 32768.;
            }
            model.process_frame(&mut clean, mic);
            let amount = [0., 0.65, 0.9, 1.][(flags & 3) as usize];
            for ((x, y), dry) in mic.iter_mut().zip(clean).zip(&mut self.delayed) {
                let prior = std::mem::replace(dry, *x);
                *x = (prior + amount * (y - prior)) / 32768.;
            }
        } else if self.model.take().is_some() {
            self.delayed.fill(0.);
        }
        if flags & 4 != 0 {
            for x in mic {
                *x = self.studio.run(*x as f64) as f32;
            }
        }
    }
}
#[test]
fn suppression_aligns_dry_audio_and_drops_history_on_bypass() {
    let mut soft = Voice::default();
    let mut wet = Voice::default();
    let mut previous = [0.; 480];
    for frame in 0..5 {
        let mut raw = [0.; 480];
        raw[frame * 23] = 0.5;
        let mut a = raw;
        let mut b = raw;
        soft.process(&mut a, 1);
        wet.process(&mut b, 3);
        for i in 0..480 {
            assert!((a[i] - (0.35 * previous[i] + 0.65 * b[i])).abs() < 1e-5);
        }
        previous = raw;
    }
    let mut bypass = [0.1; 480];
    soft.process(&mut bypass, 0);
    assert_eq!(bypass, [0.1; 480]);
    let mut silence = [0.; 480];
    soft.process(&mut silence, 1);
    assert_eq!(silence, [0.; 480]);
}

pub struct MicPreview {
    _stream: Stream,
    pub peak: Arc<AtomicU8>,
}
pub fn monitor(name: &str) -> Result<MicPreview> {
    let d = device(name)?;
    let (cfg, format) = config(&d, true)?;
    let peak = Arc::new(AtomicU8::new(0));
    fn open<T: cpal::SizedSample>(
        d: &cpal::Device,
        cfg: &StreamConfig,
        peak: Arc<AtomicU8>,
    ) -> Result<Stream>
    where
        f32: FromSample<T>,
    {
        let channels = cfg.channels as usize;
        Ok(d.build_input_stream(
            cfg,
            move |samples: &[T], _| {
                let value = samples
                    .iter()
                    .step_by(channels)
                    .map(|s| f32::from_sample_(*s).abs())
                    .fold(0., f32::max);
                peak.fetch_max((value * 100.).clamp(0., 100.) as u8, Ordering::Relaxed);
            },
            |_| {},
            None,
        )?)
    }
    let stream = match format {
        SampleFormat::F32 => open::<f32>(&d, &cfg, peak.clone())?,
        SampleFormat::I16 => open::<i16>(&d, &cfg, peak.clone())?,
        SampleFormat::U16 => open::<u16>(&d, &cfg, peak.clone())?,
        _ => bail!("Формат входа не поддерживается"),
    };
    stream.play()?;
    Ok(MicPreview {
        _stream: stream,
        peak,
    })
}
