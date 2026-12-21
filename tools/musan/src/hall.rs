//! A hall for the summed mix (`musan mixdown --reverb rt:wet`), so that the ends of notes and the
//! silences ring in a room.
//!
//! The stems already carry a small room: MuseScore sends each part to its own Muse Reverb. On Noon
//! v3's sopranos the return sits 9 dB under the voice and falls about 27 dB a second (2.2 s), so a
//! note's end is gone within a second. The command-line export takes that send's level from an
//! .mscz project (`audiosettings.json`), but not the reverb's own settings, so it can make the room
//! wetter, not longer. This adds one more room, shared by every part:
//! - a pre-delay of 18 ms, the gap before a large hall's first reflections;
//! - a diffuser, four stages of sixteen delays (up to 62 ms in all) and a Hadamard mix: the early
//!   sound, which also feeds the late reverberation;
//! - a feedback delay network of sixteen lines, 45 to 100 ms long, mixed by a Hadamard matrix, each
//!   line slowly modulated so no single resonance rings, and filtered so the highs die sooner, as
//!   air absorbs them in a large hall;
//! - a high-pass at 80 Hz on everything the hall adds, so the basses' low notes stay clean.
//!
//! `rt` is the reverberation time at mid frequencies, the time a sound takes to fall 60 dB after it
//! stops. Measured on a click at 3.2 s: 3.25 s at 500 Hz, 3.15 at 1 kHz, 2.3 at 4 kHz, 1.8 at
//! 8 kHz, and 3.4 at 125-250 Hz. `wet` is the hall's level against the dry sound in a sustained
//! passage, at mid frequencies (250 Hz to 2 kHz): 0.18 puts it 15 dB under, 0.32 10 dB. The dry
//! sound is left as it is. The hall is the same in every build: its random choices come from a
//! fixed seed.

use std::f64::consts::PI;

const N: usize = 16;
const PRE_DELAY: f64 = 0.018;
/// the diffuser's four stages: each channel's delay is spread across its range
const DIFFUSION: [f64; 4] = [0.005, 0.009, 0.017, 0.031];
/// the feedback lines' shortest and longest delays
const LINES: (f64, f64) = (0.045, 0.100);
/// the lines' slow modulation: depth (seconds) and the range of rates (Hz)
const MOD_DEPTH: f64 = 0.00012;
const MOD_RATES: (f64, f64) = (0.13, 0.6);
/// the reverberation time at the top of the range, against the mid-frequency one: a first-order
/// shelf that turns over near HIGH_FREQ (at 3.2 s: 2.3 s at 4 kHz, 1.8 s at 8 kHz)
const HIGH_RATIO: f64 = 0.5;
const HIGH_FREQ: f64 = 4000.0;
/// the early sound's energy against the late reverberation's
const EARLY: f64 = 0.4;
/// the brightness of what enters the hall (one pole), and the high-pass on what it adds
const INPUT_LOWPASS: f64 = 9000.0;
const HIGH_PASS: f64 = 80.0;

/// xorshift64*, from a fixed seed
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11) as f64 / (1u64 << 53) as f64
    }
    fn sign(&mut self) -> f64 {
        if self.next() < 0.5 { -1.0 } else { 1.0 }
    }
}

/// in place, scaled by 1/4 so that it stays orthonormal (it keeps the energy)
fn hadamard(x: &mut [f64; N]) {
    let mut h = 1;
    while h < N {
        for i in (0..N).step_by(2 * h) {
            for j in i..i + h {
                let (a, b) = (x[j], x[j + h]);
                x[j] = a + b;
                x[j + h] = a - b;
            }
        }
        h *= 2;
    }
    for v in x.iter_mut() {
        *v *= 0.25;
    }
}

/// a circular delay line: `at(d)` is the sample written d writes ago
struct Line {
    buf: Vec<f64>,
    mask: usize,
    w: usize,
}

impl Line {
    fn new(max: usize) -> Self {
        let len = (max + 4).next_power_of_two();
        Line { buf: vec![0.0; len], mask: len - 1, w: 0 }
    }
    fn write(&mut self, x: f64) {
        self.buf[self.w] = x;
        self.w = (self.w + 1) & self.mask;
    }
    fn at(&self, d: usize) -> f64 {
        self.buf[self.w.wrapping_sub(d) & self.mask]
    }
    /// a fractional delay (d >= 2), cubic (Catmull-Rom)
    fn read(&self, d: f64) -> f64 {
        let i = d as usize;
        let t = d - i as f64;
        let (p0, p1, p2, p3) = (self.at(i - 1), self.at(i), self.at(i + 1), self.at(i + 2));
        p1 + 0.5 * t * (p2 - p0 + t * (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3 + t * (3.0 * (p1 - p2) + p3 - p0)))
    }
}

/// a first-order shelf: gain `lo` at DC and `hi` at Nyquist, turning over near f (bilinear)
#[derive(Clone, Copy)]
struct Shelf {
    b0: f64,
    b1: f64,
    a1: f64,
    x1: f64,
    y1: f64,
}

impl Shelf {
    fn new(lo: f64, hi: f64, f: f64, sr: f64) -> Self {
        let w = (PI * f / sr).tan();
        Shelf { b0: (hi + lo * w) / (1.0 + w), b1: (lo * w - hi) / (1.0 + w), a1: (w - 1.0) / (1.0 + w), x1: 0.0, y1: 0.0 }
    }
    fn run(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.b1 * self.x1 - self.a1 * self.y1;
        self.x1 = x;
        self.y1 = y;
        y
    }
    /// its gain at f
    fn gain(&self, f: f64, sr: f64) -> f64 {
        let w = 2.0 * PI * f / sr;
        let (c, s) = (w.cos(), w.sin());
        ((self.b0 + self.b1 * c).powi(2) + (self.b1 * s).powi(2)).sqrt() / ((1.0 + self.a1 * c).powi(2) + (self.a1 * s).powi(2)).sqrt()
    }
}

/// a second-order Butterworth high-pass (RBJ)
struct HighPass {
    b: [f64; 3],
    a: [f64; 2],
    s: [f64; 2],
}

impl HighPass {
    fn new(f: f64, sr: f64) -> Self {
        let w = 2.0 * PI * f / sr;
        let (c, al) = (w.cos(), w.sin() / 2f64.sqrt());
        let a0 = 1.0 + al;
        HighPass { b: [(1.0 + c) / 2.0 / a0, -(1.0 + c) / a0, (1.0 + c) / 2.0 / a0], a: [-2.0 * c / a0, (1.0 - al) / a0], s: [0.0; 2] }
    }
    /// transposed direct form II
    fn run(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.s[0];
        self.s[0] = self.b[1] * x - self.a[0] * y + self.s[1];
        self.s[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

struct Hall {
    pre: [Line; 2],
    pre_d: usize,
    lp: [f64; 2],
    lp_c: f64,
    spread: [f64; N],
    diff: Vec<[Line; N]>,
    diff_d: Vec<[usize; N]>,
    flip: Vec<[f64; N]>,
    lines: [Line; N],
    len: [f64; N],
    gain: [f64; N],
    high: [Shelf; N],
    depth: f64,
    lfo: [(f64, f64); N],
    step: [(f64, f64); N],
    t: usize,
    out: [[f64; N]; 2],
}

impl Hall {
    fn new(sr: u32, rt: f64) -> Self {
        let fs = sr as f64;
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
        let spread: [f64; N] = std::array::from_fn(|_| rng.sign());
        let mut diff = Vec::new();
        let mut diff_d = Vec::new();
        let mut flip = Vec::new();
        for range in DIFFUSION {
            // stratified: channel i's delay falls in the i-th sixteenth of the range, shuffled
            let mut d: [usize; N] = std::array::from_fn(|i| ((range * (i as f64 + rng.next()) / N as f64 * fs) as usize).max(1));
            shuffle(&mut d, &mut rng);
            diff.push(std::array::from_fn(|i| Line::new(d[i])));
            diff_d.push(d);
            flip.push(std::array::from_fn(|_| rng.sign()));
        }
        // the lines: spread evenly on a log scale, each a prime number of samples, shuffled
        let mut len: [f64; N] = std::array::from_fn(|i| {
            let s = LINES.0 * (LINES.1 / LINES.0).powf(i as f64 / (N - 1) as f64);
            next_prime((s * fs) as usize) as f64
        });
        shuffle(&mut len, &mut rng);
        let depth = MOD_DEPTH * fs;
        let lines = std::array::from_fn(|i| Line::new(len[i] as usize + depth as usize + 4));
        // per pass, a line loses what the reverberation time asks for its length: 60 dB in rt
        // seconds at mid frequencies (1 kHz, where the shelf already takes a little), and in
        // HIGH_RATIO * rt at the top
        let high: [Shelf; N] = std::array::from_fn(|i| Shelf::new(1.0, 10f64.powf(-3.0 * len[i] / fs * (1.0 / (HIGH_RATIO * rt) - 1.0 / rt)), HIGH_FREQ, fs));
        let gain: [f64; N] = std::array::from_fn(|i| 10f64.powf(-3.0 * len[i] / (fs * rt)) / high[i].gain(1000.0, fs));
        let mut rates: [f64; N] = std::array::from_fn(|i| MOD_RATES.0 + (MOD_RATES.1 - MOD_RATES.0) * i as f64 / (N - 1) as f64);
        shuffle(&mut rates, &mut rng);
        let lfo = std::array::from_fn(|_| {
            let p = 2.0 * PI * rng.next();
            (p.cos(), p.sin())
        });
        let step = std::array::from_fn(|i| {
            let w = 2.0 * PI * rates[i] / fs;
            (w.cos(), w.sin())
        });
        // two orthogonal sets of signs take the sixteen channels to the left and the right
        let left: [f64; N] = std::array::from_fn(|_| rng.sign());
        let right = std::array::from_fn(|i| if i < N / 2 { left[i] } else { -left[i] });
        let pre_d = ((PRE_DELAY * fs) as usize).max(1);
        Hall {
            pre: [Line::new(pre_d), Line::new(pre_d)],
            pre_d,
            lp: [0.0; 2],
            lp_c: 1.0 - (-2.0 * PI * INPUT_LOWPASS / fs).exp(),
            spread,
            diff,
            diff_d,
            flip,
            lines,
            len,
            gain,
            high,
            depth,
            lfo,
            step,
            t: 0,
            out: [left, right],
        }
    }

    /// one stereo sample in; the early sound and the late reverberation out, each stereo
    fn run(&mut self, l: f64, r: f64) -> ([f64; 2], [f64; 2]) {
        let mut x = [0.0; 2];
        for (c, v) in [l, r].into_iter().enumerate() {
            let d = self.pre[c].at(self.pre_d);
            self.pre[c].write(v);
            self.lp[c] += self.lp_c * (d - self.lp[c]);
            x[c] = self.lp[c];
        }
        // the left channel into the first eight channels, the right into the last eight
        let mut u: [f64; N] = std::array::from_fn(|i| self.spread[i] * x[i * 2 / N]);
        for k in 0..self.diff.len() {
            for (i, v) in u.iter_mut().enumerate() {
                let d = self.diff[k][i].at(self.diff_d[k][i]);
                self.diff[k][i].write(*v);
                *v = d * self.flip[k][i];
            }
            hadamard(&mut u);
        }
        let mut y = [0.0; N];
        for (i, v) in y.iter_mut().enumerate() {
            *v = self.lines[i].read(self.len[i] + self.depth * self.lfo[i].1);
        }
        let mut z: [f64; N] = std::array::from_fn(|i| self.gain[i] * self.high[i].run(y[i]));
        hadamard(&mut z);
        for i in 0..N {
            self.lines[i].write(z[i] + u[i]);
            let (c, s) = self.lfo[i];
            let (cw, sw) = self.step[i];
            self.lfo[i] = (c * cw - s * sw, s * cw + c * sw);
        }
        self.t += 1;
        if self.t % 4096 == 0 {
            for p in self.lfo.iter_mut() {
                let m = (p.0 * p.0 + p.1 * p.1).sqrt();
                *p = (p.0 / m, p.1 / m);
            }
        }
        let dot = |o: &[f64; N], v: &[f64; N]| o.iter().zip(v).map(|(a, b)| a * b).sum::<f64>() * 0.25;
        ([dot(&self.out[0], &u), dot(&self.out[1], &u)], [dot(&self.out[0], &y), dot(&self.out[1], &y)])
    }
}

fn shuffle<T>(v: &mut [T], rng: &mut Rng) {
    for i in (1..v.len()).rev() {
        let j = ((rng.next() * (i + 1) as f64) as usize).min(i);
        v.swap(i, j);
    }
}

fn next_prime(mut n: usize) -> usize {
    let is_prime = |n: usize| n > 1 && (2..).take_while(|d| d * d <= n).all(|d| n % d != 0);
    while !is_prime(n) {
        n += 1;
    }
    n
}

/// The mean power gain of an impulse response from 250 Hz to 2 kHz, each octave weighted alike.
fn mid_power(sr: u32, h: &[f64]) -> f64 {
    let n = h.len().next_power_of_two();
    let mut re: Vec<f32> = h.iter().map(|&v| v as f32).collect();
    re.resize(n, 0.0);
    let mut im = vec![0.0f32; n];
    crate::fft(&mut re, &mut im);
    let (mut num, mut den) = (0.0, 0.0);
    for k in 1..n / 2 {
        let f = k as f64 * sr as f64 / n as f64;
        if (250.0..=2000.0).contains(&f) {
            num += ((re[k] as f64).powi(2) + (im[k] as f64).powi(2)) / f;
            den += 1.0 / f;
        }
    }
    num / den
}

/// Add the hall to the stereo mix, after making room at the end for its tail (rt seconds: the
/// time it takes to fall another 60 dB once everything has stopped).
pub fn add(sr: u32, acc: &mut [Vec<f32>], rt: f64, wet: f64) {
    assert!(rt > 0.0 && wet > 0.0, "--reverb rt_s:wet, both above 0");
    // the hall's answer to a click in the middle: the early sound's and the late reverberation's
    // power at mid frequencies, to set the early sound against the late, and the whole against
    // the dry sound
    let mut probe = Hall::new(sr, rt);
    let len = ((PRE_DELAY + 0.1 + rt * 80.0 / 60.0) * sr as f64) as usize;
    let mut ir = [[vec![0.0; len], vec![0.0; len]], [vec![0.0; len], vec![0.0; len]]];
    for t in 0..len {
        let v = if t == 0 { 1.0 } else { 0.0 };
        let (e, l) = probe.run(v, v);
        for c in 0..2 {
            ir[0][c][t] = e[c];
            ir[1][c][t] = l[c];
        }
    }
    let early = (mid_power(sr, &ir[0][0]) + mid_power(sr, &ir[0][1])) / 2.0;
    let late = (mid_power(sr, &ir[1][0]) + mid_power(sr, &ir[1][1])) / 2.0;
    let ge = (EARLY * late / early).sqrt();
    let scale = wet / (ge * ge * early + late).sqrt();

    let tail = (rt * sr as f64) as usize;
    for c in acc.iter_mut() {
        c.resize(c.len() + tail, 0.0);
    }
    let mut hall = Hall::new(sr, rt);
    let mut hp = [HighPass::new(HIGH_PASS, sr as f64), HighPass::new(HIGH_PASS, sr as f64)];
    for i in 0..acc[0].len() {
        let (e, l) = hall.run(acc[0][i] as f64, acc[1][i] as f64);
        for c in 0..2 {
            acc[c][i] += (scale * hp[c].run(ge * e[c] + l[c])) as f32;
        }
    }
}
