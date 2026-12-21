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
pub struct Mixer(Arc<Mutex<Vec<Weak<ArrayQueue<[f32; 2]>>>>>);
impl Mixer {
    pub fn source(&self) -> Pcm {
        let queue = Arc::new(ArrayQueue::new(4800));
        let mut sources = self.0.lock().unwrap();
        sources.retain(|w| w.strong_count() > 0);
        sources.push(Arc::downgrade(&queue));
        queue
    }
    pub fn open(&self) -> Result<Stream> {
        let device = cpal::default_host()
            .default_output_device()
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
                    for weak in sources.iter() {
                        let Some(q) = weak.upgrade() else { continue };
                        for row in buf.chunks_exact_mut(channels) {
                            let Some(pair) = q.pop() else { break };
                            for (dst, s) in row.iter_mut().zip(pair) {
                                *dst = T::from_sample((dst.to_sample::<f32>() + s).clamp(-1., 1.));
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
pub struct Frame {
    pub generation: u64,
    pub music: bool,
    pub bytes: Vec<u8>,
}
pub struct Input {
    pub name: String,
    _stream: Stream,
}
pub fn input(
    name: &str,
    music: bool,
    generation: u64,
    options: Arc<AtomicU8>,
    tx: mpsc::Sender<Frame>,
) -> Result<Input> {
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
    fn open<T: cpal::SizedSample>(
        device: &cpal::Device,
        config: &StreamConfig,
        channels: usize,
        music: bool,
        blocks: mpsc::Sender<[f32; 960]>,
    ) -> Result<Stream>
    where
        f32: FromSample<T>,
    {
        let mut pcm = [0f32; 960];
        let mut index = 0;
        Ok(device.build_input_stream(
            config,
            move |samples: &[T], _| {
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
        SampleFormat::F32 => open::<f32>(&device, &config, channels, music, blocks)?,
        SampleFormat::I16 => open::<i16>(&device, &config, channels, music, blocks)?,
        SampleFormat::U16 => open::<u16>(&device, &config, channels, music, blocks)?,
        _ => bail!("Формат входа не поддерживается"),
    };
    stream.play()?;
    tokio::spawn(async move {
        let mut denoise = (!music).then(nnnoiseless::DenoiseState::new);
        let mut studio = Studio::new();
        while let Some(mut pcm) = pending.recv().await {
            let flags = options.load(Ordering::Relaxed);
            if let Some(model) = &mut denoise {
                let mic = &mut pcm[..480];
                if flags & 3 != 0 {
                    let mut clean = [0f32; 480];
                    for x in mic.iter_mut() {
                        *x *= 32768.;
                    }
                    model.process_frame(&mut clean, mic);
                    let amount = [0., 0.65, 0.9, 1.][(flags & 3) as usize];
                    for (x, y) in mic.iter_mut().zip(clean) {
                        *x = (*x + amount * (y - *x)) / 32768.;
                    }
                }
                if flags & 4 != 0 {
                    for x in mic {
                        *x = studio.run(*x as f64) as f32;
                    }
                }
            }
            if let Ok(bytes) = codec.encode_vec_float(&pcm[..if music { 960 } else { 480 }], 1275) {
                let _ = tx.try_send(Frame {
                    generation,
                    music,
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
