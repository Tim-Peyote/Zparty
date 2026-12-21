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
pub struct Studio {
    eq: [Biquad; 4],
    sibilance: Biquad,
    hiss: Envelope,
    env: Envelope,
}
impl Default for Studio {
    fn default() -> Self {
        Self::new()
    }
}
impl Studio {
    pub fn new() -> Self {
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
    pub fn run(&mut self, mut x: f64) -> f64 {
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
