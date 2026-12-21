use wasm_bindgen::prelude::*;
use web_sys::{AudioBuffer, AudioContext};
type Note = (u32, f64, u32, f64, f64);
fn score(cue: &str) -> &'static [Note] {
    match cue {
        "join" => &[
            (0, 392.0, 124, 0.69, 1.08),
            (64, 587.0, 178, 0.66, 1.0),
            (110, 784.0, 200, 0.38, 1.0),
        ],
        "leave" => &[(0, 523.0, 115, 0.58, 1.0), (65, 349.0, 155, 0.53, 0.98)],
        "arrive" => &[(0, 587.0, 85, 0.4, 1.0), (42, 784.0, 120, 0.32, 1.0)],
        "depart" => &[(0, 494.0, 85, 0.37, 1.0), (45, 392.0, 106, 0.32, 1.0)],
        "micOn" => &[(0, 460.0, 80, 0.72, 1.34), (24, 690.0, 66, 0.31, 1.0)],
        "micOff" => &[(0, 310.0, 82, 0.74, 1.58), (17, 155.0, 64, 0.28, 1.0)],
        "cameraOn" => &[(0, 275.0, 44, 0.68, 1.6), (38, 550.0, 78, 0.48, 1.26)],
        "cameraOff" => &[(0, 390.0, 48, 0.5, 1.5), (30, 245.0, 65, 0.58, 1.23)],
        "live" => &[
            (0, 440.0, 108, 0.56, 1.0),
            (44, 659.0, 116, 0.55, 1.0),
            (88, 880.0, 161, 0.41, 1.0),
        ],
        "stop" => &[(0, 659.0, 88, 0.42, 1.0), (46, 440.0, 135, 0.57, 1.05)],
        "listen" => &[(0, 523.0, 93, 0.52, 1.0), (39, 659.0, 95, 0.42, 1.0)],
        "quiet" => &[(0, 392.0, 79, 0.54, 1.25)],
        "sent" => &[(0, 480.0, 60, 0.32, 0.64)],
        "message" => &[(0, 659.0, 125, 0.52, 1.0), (55, 988.0, 150, 0.36, 1.0)],
        "saved" => &[(0, 554.0, 75, 0.41, 1.0), (36, 830.0, 110, 0.37, 1.0)],
        "error" => &[(0, 247.0, 84, 0.58, 1.0), (86, 220.0, 110, 0.48, 1.0)],
        "switch" => &[(0, 395.0, 46, 0.38, 1.9)],
        _ => &[],
    }
}
fn synthesize(cue: &str, rate: f64) -> Vec<f32> {
    let notes = score(cue);
    let duration = notes
        .iter()
        .map(|(at, _, ms, _, _)| at + ms)
        .max()
        .unwrap_or_default();
    let mut samples = vec![0.; (f64::from(duration) * rate / 1000.).ceil() as usize];
    for &(at, freq, ms, level, bend) in notes {
        let from = (f64::from(at) * rate / 1000.) as usize;
        let count = (f64::from(ms) * rate / 1000.) as usize;
        for (i, sample) in samples[from..from + count].iter_mut().enumerate() {
            let t = i as f64 / rate;
            let phase = std::f64::consts::TAU
                * freq
                * (t + (bend - 1.) * 0.012 * (1. - (-t / 0.012).exp()));
            let transient = (-100. * t).exp();
            let env = (t / 0.0025).min(1.)
                * (-4.3 * i as f64 / count as f64).exp()
                * ((count - i) as f64 / (0.008 * rate)).min(1.);
            *sample += (level
                * env
                * (phase.sin()
                    + transient * (0.19 * (2.01 * phase).sin() + 0.09 * (4.17 * phase).sin())))
                as f32;
        }
    }
    samples
}
#[wasm_bindgen]
pub fn render_cue(ctx: &AudioContext, name: &str) -> Result<AudioBuffer, JsValue> {
    let rate = ctx.sample_rate();
    let pcm = synthesize(name, rate.into());
    let buffer = ctx.create_buffer(1, pcm.len() as u32, rate)?;
    buffer.copy_to_channel(&pcm, 0)?;
    Ok(buffer)
}
#[test]
fn cues_have_headroom() {
    for name in ["join", "leave", "micOn", "micOff", "live", "stop"] {
        let samples = synthesize(name, 48000.);
        let peak = samples.iter().map(|x| x.abs()).fold(0f32, f32::max);
        assert!(peak > 0.1 && peak < 1.);
    }
}
