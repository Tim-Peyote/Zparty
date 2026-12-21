#![cfg(any(target_arch = "wasm32", test))]
//! 48 kHz mono voice path. Fixed storage, no allocation or locks per block.
//! The caller supplies the GTCRN model. Music and stereo screen audio bypass it.
const FRAME: usize = 768;
// GTCRN 0.0.3 STFT/resampler delay measured at 48 kHz, plus a work frame.
const LATENCY: usize = FRAME + 890;
const BLOCK: usize = 1024;

#[derive(Default)]
struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}
impl Biquad {
    fn new(hz: f64, q: f64, peak_db: Option<f64>) -> Self {
        let w = std::f64::consts::TAU * hz / 48000.;
        let c = w.cos();
        let alpha = w.sin() / (2. * q);
        let a = 10f64.powf(peak_db.unwrap_or_default() / 40.);
        let a0 = 1. + alpha / a;
        let a1 = -2. * c / a0;
        let a2 = (1. - alpha / a) / a0;
        let (b0, b1, b2) = if peak_db.is_some() {
            ((1. + alpha * a) / a0, a1, (1. - alpha * a) / a0)
        } else {
            let b = (1. + c) / (2. * a0);
            (b, -2. * b, b)
        };
        Self {
            b0,
            b1,
            b2,
            a1,
            a2,
            ..Self::default()
        }
    }
    #[inline]
    fn run(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}
#[derive(Default)]
struct Envelope {
    value: f64,
    attack: f64,
    release: f64,
}
impl Envelope {
    fn new(attack: f64, release: f64) -> Self {
        let coeff = |ms: f64| 1. - (-1. / (48. * ms)).exp();
        Self {
            value: 0.,
            attack: coeff(attack),
            release: coeff(release),
        }
    }
    #[inline]
    fn follow(&mut self, level: f64) -> f64 {
        self.value += (level - self.value)
            * if level > self.value {
                self.attack
            } else {
                self.release
            };
        self.value
    }
}
struct Studio {
    eq: [Biquad; 4],
    sibilance: Biquad,
    hiss: Envelope,
    env: Envelope,
}
impl Studio {
    fn new() -> Self {
        Self {
            eq: [
                Biquad::new(75., std::f64::consts::FRAC_1_SQRT_2, None),
                Biquad::new(145., 0.82, Some(1.8)),
                Biquad::new(320., 1.1, Some(-2.4)),
                Biquad::new(3250., 0.85, Some(2.1)),
            ],
            sibilance: Biquad::new(4900., std::f64::consts::FRAC_1_SQRT_2, None),
            hiss: Envelope::new(1., 55.),
            env: Envelope::new(5., 115.),
        }
    }
    fn run(&mut self, mut x: f64) -> f64 {
        for band in &mut self.eq {
            x = band.run(x);
        }
        let high = self.sibilance.run(x);
        x -= high * ((self.hiss.follow(high.abs()) - 0.023) * 7.).clamp(0., 0.55);
        let level = self.env.follow(x.abs());
        // 3:1 compressor, -18 dBFS threshold, 4 dB makeup, soft limiter.
        let gain = if level > 0.126 {
            (0.126 / level).powf(2. / 3.)
        } else {
            1.
        };
        let y = x * gain * 1.585;
        if y.abs() < 0.72 {
            y
        } else {
            y.signum() * (0.72 + 0.16 * ((y.abs() - 0.72) / 0.16).tanh())
        }
    }
}
fn mix(level: u32) -> f64 {
    match level {
        1 => 0.68,
        2 => 0.92,
        _ => 1.,
    }
}
struct Voice {
    samples: [f32; BLOCK],
    input: [f32; FRAME],
    clean: [f32; FRAME],
    delay: [f32; LATENCY],
    cursor: usize,
    head: usize,
    neural: bool,
    strength: f64,
    studio: Studio,
    blend: f64,
}
impl Voice {
    fn new(neural: bool, level: u32, studio: bool) -> Self {
        Self {
            samples: [0.; BLOCK],
            input: [0.; FRAME],
            clean: [0.; FRAME],
            delay: [0.; LATENCY],
            cursor: 0,
            head: 0,
            neural,
            strength: mix(level),
            studio: Studio::new(),
            blend: studio as u8 as f64,
        }
    }
    fn render(
        &mut self,
        n: usize,
        level: u32,
        studio: bool,
        mut denoise: impl FnMut(&[f32; FRAME], &mut [f32; FRAME]),
    ) {
        let target = studio as u8 as f64;
        let strength = mix(level);
        for sample in &mut self.samples[..n] {
            let raw = if sample.is_finite() { *sample } else { 0. };
            let mut x = raw as f64;
            if self.neural {
                self.input[self.cursor] = raw;
                let dry = self.delay[self.head] as f64;
                self.delay[self.head] = raw;
                self.head = (self.head + 1) % LATENCY;
                self.strength += (strength - self.strength).clamp(-1. / 1024., 1. / 1024.);
                let clean = self.clean[self.cursor] as f64;
                x = if clean.is_finite() {
                    dry + (clean - dry) * self.strength
                } else {
                    dry
                };
                self.cursor += 1;
                if self.cursor == FRAME {
                    denoise(&self.input, &mut self.clean);
                    self.cursor = 0;
                }
            }
            self.blend += (target - self.blend).clamp(-1. / 512., 1. / 512.);
            if self.blend > 0. {
                x += (self.studio.run(x) - x) * self.blend;
            }
            *sample = x.clamp(-1., 1.) as f32;
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod worklet {
    use super::*;
    use std::cell::RefCell;
    thread_local! {static STATE:RefCell<Option<Voice>>=const{RefCell::new(None)};}
    #[link(wasm_import_module = "model")]
    unsafe extern "C" {
        fn process(input: *const f32, output: *mut f32, len: usize);
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn init(neural: bool, level: u32, studio: bool) -> *mut f32 {
        STATE.with_borrow_mut(|s| {
            s.insert(Voice::new(neural, level, studio))
                .samples
                .as_mut_ptr()
        })
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn render(n: usize, level: u32, studio: bool) {
        STATE.with_borrow_mut(|s| {
            s.as_mut().unwrap().render(n, level, studio, |input, out| {
                // SAFETY: the worklet copies exactly FRAME samples synchronously.
                // Neither pointer escapes the call or aliases the other buffer.
                unsafe { process(input.as_ptr(), out.as_mut_ptr(), FRAME) }
            })
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bypass_is_exact_and_studio_stays_bounded() {
        let mut v = Voice::new(false, 3, false);
        for (i, x) in v.samples.iter_mut().enumerate() {
            *x = (i as f32 / 8.).sin();
        }
        let orig = v.samples;
        v.render(BLOCK, 3, false, |_, _| panic!());
        assert_eq!(orig, v.samples);
        v.samples[3] = f32::NAN;
        v.render(BLOCK, 3, true, |_, _| panic!());
        assert!(v.samples.iter().all(|x| x.is_finite() && x.abs() <= 1.));
        assert!(v.samples[512..].iter().all(|x| x.abs() <= 0.88));
    }
    #[test]
    fn arbitrary_quanta_keep_dry_and_model_aligned() {
        for level in 1..=3 {
            let mut v = Voice::new(true, level, false);
            let mut samples = Vec::new();
            let mut frame = 0;
            v.samples[0] = 1.;
            for n in [97, 128, 1000, 256, 512, 30, 777] {
                v.render(n, level, false, |_, clean| {
                    clean.fill(0.);
                    if frame == 1 {
                        clean[890 - FRAME] = 1.;
                    }
                    frame += 1;
                });
                samples.extend_from_slice(&v.samples[..n]);
                v.samples.fill(0.);
            }
            assert_eq!(samples[LATENCY], 1.);
            assert_eq!(samples.iter().filter(|x| **x != 0.).count(), 1);
        }
    }
}
