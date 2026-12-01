//! Sokoban's procedural sound on `lib/audio`: a crate scraping one cell, a crate
//! settling onto a goal, the level solved, the bot giving up.
//!
//! Synthesized once at startup; triggered when a move is *applied* (the start of its
//! animation), which is the committed decision. Randomness is `audio::Rng`, never
//! `macroquad::rand`.

use audio::filter::{one_pole_highpass, one_pole_lowpass};
use audio::mix::normalize_peak;
use audio::pitch::note_freq;
use audio::{Clip, Rng, SAMPLE_RATE};
use std::f32::consts::TAU;

const SR: f32 = SAMPLE_RATE as f32;

fn secs(n: f32) -> usize {
    (n * SR) as usize
}

fn add_at(dst: &mut Vec<f32>, src: &[f32], at: f32, gain: f32) {
    let o = secs(at);
    if dst.len() < o + src.len() {
        dst.resize(o + src.len(), 0.0);
    }
    for (d, s) in dst[o..].iter_mut().zip(src) {
        *d += s * gain;
    }
}

fn ring(len: f32, f: f32, tau: f32) -> Vec<f32> {
    (0..secs(len))
        .map(|i| {
            let t = i as f32 / SR;
            (t * f * TAU).sin() * (t / 0.003).min(1.0) * (-t / tau).exp()
        })
        .collect()
}

/// Mallet on wood: a damped low partial plus a couple of quick inharmonic ones.
fn wood(f: f32, tau: f32) -> Vec<f32> {
    let len = tau * 6.0;
    let mut out = ring(len, f, tau);
    add_at(&mut out, &ring(len, f * 2.3, tau * 0.5), 0.0, 0.4);
    add_at(&mut out, &ring(len, f * 3.9, tau * 0.3), 0.0, 0.2);
    out
}

/// A crate dragged one cell: band-limited noise with a slow swell and a soft stop.
fn scrape(len: f32, rng: &mut Rng) -> Vec<f32> {
    let n = secs(len);
    let mut b: Vec<f32> = (0..n)
        .map(|i| {
            let t = i as f32 / n as f32;
            let env = (t / 0.25).min(1.0) * (1.0 - t).powf(1.5);
            // Stick-slip grain: amplitude flutters rather than hissing evenly.
            let grain = 0.6 + 0.4 * (i as f32 / SR * 90.0 * TAU).sin().abs();
            rng.range(-1.0, 1.0) * env * grain
        })
        .collect();
    one_pole_highpass(&mut b, 120.0, SAMPLE_RATE);
    one_pole_lowpass(&mut b, 900.0, SAMPLE_RATE);
    add_at(&mut b, &wood(110.0, 0.03), len * 0.8, 0.5);
    normalize_peak(&mut b, 0.9);
    b
}

fn note(midi: i32, tau: f32) -> Vec<f32> {
    let f = note_freq(midi as f32 - 69.0);
    let mut out = ring(tau * 5.0, f, tau);
    add_at(&mut out, &ring(tau * 5.0, f * 2.0, tau * 0.6), 0.0, 0.25);
    out
}

/// `steps` pentatonic notes climbing from `base` — one per goal filled, so a level's
/// goals ring up a scale as they fill.
fn goal_tick(degree: usize) -> Vec<f32> {
    const PENTA: [i32; 5] = [0, 2, 4, 7, 9];
    let midi = 72 + PENTA[degree % 5] + 12 * (degree / 5).min(2) as i32;
    let mut out = wood(note_freq(midi as f32 - 69.0 - 24.0), 0.04);
    add_at(&mut out, &note(midi, 0.18), 0.0, 0.6);
    normalize_peak(&mut out, 0.8);
    out
}

fn solved() -> Vec<f32> {
    let mut out = Vec::new();
    for (i, m) in [72, 76, 79, 84].iter().enumerate() {
        add_at(&mut out, &note(*m, 0.35), i as f32 * 0.09, 0.6);
    }
    normalize_peak(&mut out, 0.85);
    out
}

fn stumped() -> Vec<f32> {
    let mut out = Vec::new();
    add_at(&mut out, &note(67, 0.3), 0.0, 0.6);
    add_at(&mut out, &note(62, 0.5), 0.22, 0.6);
    normalize_peak(&mut out, 0.7);
    out
}

pub struct Sound {
    scrape: [Clip; 3],
    goal: Vec<Clip>,
    solved: Clip,
    stumped: Clip,
}

impl Sound {
    /// `push_len`: seconds a push animation lasts.
    pub async fn load(push_len: f32) -> Sound {
        let mut rng = Rng::new(0x50C0_BA11);
        let s0 = Clip::from_samples(&scrape(push_len, &mut rng)).await;
        let s1 = Clip::from_samples(&scrape(push_len, &mut rng)).await;
        let s2 = Clip::from_samples(&scrape(push_len, &mut rng)).await;
        let mut goal = Vec::new();
        for d in 0..15 {
            goal.push(Clip::from_samples(&goal_tick(d)).await);
        }
        Sound {
            scrape: [s0, s1, s2],
            goal,
            solved: Clip::from_samples(&solved()).await,
            stumped: Clip::from_samples(&stumped()).await,
        }
    }

    pub fn push(&self, n: u32) {
        self.scrape[n as usize % 3].play_once(0.35);
    }

    /// A box just landed on a goal; `filled` = goals now covered (1-based).
    pub fn goal(&self, filled: usize) {
        let i = filled.saturating_sub(1).min(self.goal.len() - 1);
        self.goal[i].play_once(0.45);
    }

    pub fn solved(&self) {
        self.solved.play_once(0.5);
    }

    pub fn stumped(&self) {
        self.stumped.play_once(0.5);
    }
}
