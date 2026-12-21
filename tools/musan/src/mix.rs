//! Mix-level analysis: K-weighted loudness (BS.1770 style), labelled loudness curve and
//! spectrogram with section markers, per-stem balance tables, onset listing.

use crate::{cmap, save_png, stft, Audio, Canvas};
use std::fmt::Write as _;
use std::path::Path;

// ---------------------------------------------------------------- tiny 5x7 font

const FONT: &[(char, [u8; 7])] = &[
    ('0', [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110]),
    ('1', [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110]),
    ('2', [0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b01000, 0b11111]),
    ('3', [0b11111, 0b00010, 0b00100, 0b00010, 0b00001, 0b10001, 0b01110]),
    ('4', [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010]),
    ('5', [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110]),
    ('6', [0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110]),
    ('7', [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000]),
    ('8', [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110]),
    ('9', [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100]),
    ('A', [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001]),
    ('B', [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110]),
    ('C', [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110]),
    ('D', [0b11100, 0b10010, 0b10001, 0b10001, 0b10001, 0b10010, 0b11100]),
    ('E', [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111]),
    ('F', [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000]),
    ('G', [0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01111]),
    ('H', [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001]),
    ('I', [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110]),
    ('J', [0b00111, 0b00010, 0b00010, 0b00010, 0b00010, 0b10010, 0b01100]),
    ('K', [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001]),
    ('L', [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111]),
    ('M', [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001]),
    ('N', [0b10001, 0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001]),
    ('O', [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110]),
    ('P', [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000]),
    ('Q', [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101]),
    ('R', [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001]),
    ('S', [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110]),
    ('T', [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100]),
    ('U', [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110]),
    ('V', [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100]),
    ('W', [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b10101, 0b01010]),
    ('X', [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001]),
    ('Y', [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100]),
    ('Z', [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111]),
    ('.', [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b01100, 0b01100]),
    (':', [0b00000, 0b01100, 0b01100, 0b00000, 0b01100, 0b01100, 0b00000]),
    ('-', [0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000]),
    ('+', [0b00000, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0b00000]),
    ('/', [0b00000, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b00000]),
    ('%', [0b11000, 0b11001, 0b00010, 0b00100, 0b01000, 0b10011, 0b00011]),
    ('(', [0b00010, 0b00100, 0b01000, 0b01000, 0b01000, 0b00100, 0b00010]),
    (')', [0b01000, 0b00100, 0b00010, 0b00010, 0b00010, 0b00100, 0b01000]),
    ('_', [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b11111]),
    ('=', [0b00000, 0b00000, 0b11111, 0b00000, 0b11111, 0b00000, 0b00000]),
    ('#', [0b01010, 0b01010, 0b11111, 0b01010, 0b11111, 0b01010, 0b01010]),
    ('>', [0b01000, 0b00100, 0b00010, 0b00001, 0b00010, 0b00100, 0b01000]),
    ('<', [0b00010, 0b00100, 0b01000, 0b10000, 0b01000, 0b00100, 0b00010]),
    ('\'', [0b00100, 0b00100, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000]),
];

fn glyph(c: char) -> Option<[bool; 35]> {
    let c = c.to_ascii_uppercase();
    let rows = FONT.iter().find(|(k, _)| *k == c)?.1;
    let mut g = [false; 35];
    for r in 0..7 {
        for col in 0..5 {
            g[r * 5 + col] = rows[r] & (1 << (4 - col)) != 0;
        }
    }
    Some(g)
}

pub fn draw_text(cv: &mut Canvas, x: isize, y: isize, text: &str, color: [u8; 3], scale: isize) {
    let mut cx = x;
    for ch in text.chars() {
        if let Some(g) = glyph(ch) {
            for r in 0..7 {
                for c in 0..5 {
                    if g[r * 5 + c] {
                        cv.rect(cx + c as isize * scale, y + r as isize * scale, cx + c as isize * scale + scale - 1, y + r as isize * scale + scale - 1, color, 1.0);
                    }
                }
            }
        }
        cx += 6 * scale;
    }
}

// ---------------------------------------------------------------- audio with channels

pub fn read_wav_channels(path: &str) -> (u32, Vec<Vec<f32>>) {
    let mut r = hound::WavReader::open(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let spec = r.spec();
    let ch = spec.channels as usize;
    let inter: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => r.samples::<f32>().map(|s| s.unwrap()).collect(),
        hound::SampleFormat::Int => {
            let scale = 1.0 / (1u64 << (spec.bits_per_sample - 1)) as f32;
            r.samples::<i32>().map(|s| s.unwrap() as f32 * scale).collect()
        }
    };
    let mut chans = vec![Vec::with_capacity(inter.len() / ch); ch];
    for frame in inter.chunks(ch) {
        for (c, v) in frame.iter().enumerate() {
            chans[c].push(*v);
        }
    }
    (spec.sample_rate, chans)
}

fn biquad(x: &[f32], b: [f64; 3], a: [f64; 3]) -> Vec<f32> {
    let (mut x1, mut x2, mut y1, mut y2) = (0f64, 0f64, 0f64, 0f64);
    x.iter()
        .map(|&v| {
            let v = v as f64;
            let y = b[0] * v + b[1] * x1 + b[2] * x2 - a[1] * y1 - a[2] * y2;
            x2 = x1;
            x1 = v;
            y2 = y1;
            y1 = y;
            y as f32
        })
        .collect()
}

/// K-weighting filter (ITU-R BS.1770) for any sample rate.
fn k_weight(x: &[f32], fs: f64) -> Vec<f32> {
    let pi = std::f64::consts::PI;
    // high shelf
    let (f0, g, q) = (1681.974450955533, 3.999843853973347, 0.7071752369554196);
    let k = (pi * f0 / fs).tan();
    let vh = 10f64.powf(g / 20.0);
    let vb = vh.powf(0.4996667741545416);
    let a0 = 1.0 + k / q + k * k;
    let b = [(vh + vb * k / q + k * k) / a0, 2.0 * (k * k - vh) / a0, (vh - vb * k / q + k * k) / a0];
    let a = [1.0, 2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0];
    let y = biquad(x, b, a);
    // high pass
    let (f0, q) = (38.13547087602444, 0.5003270373238773);
    let k = (pi * f0 / fs).tan();
    let a0 = 1.0 + k / q + k * k;
    let a = [1.0, 2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0];
    biquad(&y, [1.0, -2.0, 1.0], a)
}

/// Loudness (LUFS, ungated) of windows of `win` seconds every `hop` seconds.
pub fn loudness_curve(sr: u32, chans: &[Vec<f32>], win: f64, hop: f64) -> Vec<f64> {
    let kw: Vec<Vec<f32>> = chans.iter().map(|c| k_weight(c, sr as f64)).collect();
    let n = kw[0].len();
    // prefix sums of squares per channel
    let pre: Vec<Vec<f64>> = kw
        .iter()
        .map(|c| {
            let mut p = Vec::with_capacity(n + 1);
            let mut acc = 0f64;
            p.push(0.0);
            for v in c {
                acc += (*v as f64) * (*v as f64);
                p.push(acc);
            }
            p
        })
        .collect();
    let (w, h) = ((win * sr as f64) as usize, (hop * sr as f64) as usize);
    let mut out = Vec::new();
    let mut s = 0usize;
    while s < n {
        let e = (s + w).min(n);
        let st = e.saturating_sub(w);
        let ms: f64 = pre.iter().map(|p| (p[e] - p[st]) / (e - st).max(1) as f64).sum();
        out.push(if ms > 0.0 { -0.691 + 10.0 * ms.log10() } else { -120.0 });
        s += h;
    }
    out
}

/// Gated integrated loudness (BS.1770-4: -70 LUFS absolute gate, -10 LU relative gate).
pub fn integrated(sr: u32, chans: &[Vec<f32>]) -> f64 {
    let blocks = loudness_curve(sr, chans, 0.4, 0.1);
    let abs: Vec<f64> = blocks.iter().copied().filter(|&l| l > -70.0).collect();
    if abs.is_empty() {
        return -120.0;
    }
    let mean_e = |v: &[f64]| v.iter().map(|l| 10f64.powf((l + 0.691) / 10.0)).sum::<f64>() / v.len() as f64;
    let rel = -0.691 + 10.0 * mean_e(&abs).log10() - 10.0;
    let gated: Vec<f64> = abs.into_iter().filter(|&l| l > rel).collect();
    -0.691 + 10.0 * mean_e(&gated).log10()
}

pub fn read_sections(path: &str) -> Vec<(String, f64)> {
    let txt = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    txt.lines()
        .skip(1)
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            Some((f.first()?.to_string(), f.get(2)?.parse().ok()?))
        })
        .collect()
}

fn fmt_time(t: f64) -> String {
    format!("{}:{:02}", (t / 60.0) as u32, (t % 60.0) as u32)
}

// ---------------------------------------------------------------- mix report

pub fn mix(wav: &str, sections_tsv: &str, out: &str) {
    let (sr, chans) = read_wav_channels(wav);
    let n = chans[0].len();
    let dur = n as f64 / sr as f64;
    let secs = read_sections(sections_tsv);
    let hop = 0.1;
    let momentary = loudness_curve(sr, &chans, 0.4, hop);
    let short = loudness_curve(sr, &chans, 3.0, hop);
    let peak = chans.iter().flat_map(|c| c.iter()).fold(0f32, |m, v| m.max(v.abs()));
    let clipped = chans.iter().flat_map(|c| c.iter()).filter(|v| v.abs() >= 0.999).count();
    let integ = integrated(sr, &chans);
    let mut rep = String::new();
    let _ = writeln!(rep, "musan mix: {wav}");
    let _ = writeln!(
        rep,
        "  length {} ({:.1} s), integrated {:.1} LUFS, sample peak {:.1} dBFS, clipped samples {}, loudness range (short-term p10..p95) {:.1}..{:.1} LUFS",
        fmt_time(dur), dur, integ, 20.0 * (peak as f64).log10(), clipped,
        percentile(&short, 10.0), percentile(&short, 95.0)
    );
    // per-section table
    let mono = Audio { sr, x: (0..n).map(|i| chans.iter().map(|c| c[i]).sum::<f32>() / chans.len() as f32).collect() };
    let spec = stft(&mono, 4096, (sr as f64 * hop) as usize);
    let _ = writeln!(rep, "\n  section            start   dur   mean-ST  max-M   centroid   <200Hz%  >4kHz%");
    let mut bounds: Vec<(String, f64, f64)> = Vec::new();
    for (i, (name, start)) in secs.iter().enumerate() {
        if name == "END" {
            continue;
        }
        let end = secs.get(i + 1).map_or(dur, |s| s.1);
        bounds.push((name.clone(), *start, end));
    }
    if let Some(last) = bounds.last_mut() {
        last.2 = dur; // include the release tail in the last section
    }
    for (name, s, e) in &bounds {
        let (a, b) = (((*s / hop) as usize).min(short.len()), ((*e / hop) as usize).min(short.len()));
        if b <= a {
            continue;
        }
        let st_mean = energy_mean(&momentary[a..b]);
        let m_max = momentary[a..b].iter().cloned().fold(-120.0, f64::max);
        let (mut num, mut den, mut lo, mut hi) = (0f64, 0f64, 0f64, 0f64);
        for col in &spec[a.min(spec.len())..b.min(spec.len())] {
            for (k, m) in col.iter().enumerate() {
                let f = k as f64 * sr as f64 / 4096.0;
                let en = (*m as f64).powi(2);
                num += f * en;
                den += en;
                if f < 200.0 { lo += en }
                if f > 4000.0 { hi += en }
            }
        }
        let _ = writeln!(
            rep,
            "  {:<17} {:>6} {:>5.1}  {:>7.1} {:>6.1}   {:>6.0}Hz  {:>6.1}  {:>6.2}",
            name, fmt_time(*s), e - s, st_mean, m_max, num / den.max(1e-12), 100.0 * lo / den.max(1e-12), 100.0 * hi / den.max(1e-12)
        );
    }
    // silences inside the piece
    let mut gaps = Vec::new();
    let mut run_start: Option<usize> = None;
    let last_sound = momentary.iter().rposition(|&l| l > -60.0).unwrap_or(0);
    for (i, &l) in momentary.iter().enumerate().take(last_sound) {
        if l < -60.0 {
            run_start.get_or_insert(i);
        } else if let Some(s) = run_start.take() {
            if (i - s) as f64 * hop >= 1.0 {
                gaps.push((s as f64 * hop, (i - s) as f64 * hop));
            }
        }
    }
    let _ = writeln!(rep, "\n  silent gaps (< -60 LUFS momentary, >= 1 s) inside the piece: {}", if gaps.is_empty() { "none".into() } else { gaps.iter().map(|(t, d)| format!("{} for {:.1}s", fmt_time(*t), d)).collect::<Vec<_>>().join(", ") });

    // ---- loudness curve image
    let (w, h) = (1800usize, 520usize);
    let (l_top, l_bot) = (0.0f64, -60.0f64);
    let (ml, mr, mt, mb) = (60isize, 20isize, 40isize, 40isize);
    let pw = w as isize - ml - mr;
    let ph = h as isize - mt - mb;
    let mut cv = Canvas::new(w, h, [252, 252, 250]);
    let tx = |t: f64| ml + (t / dur * pw as f64) as isize;
    let ly = |l: f64| mt + ((l_top - l.clamp(l_bot, l_top)) / (l_top - l_bot) * ph as f64) as isize;
    for db in (-60..=0).step_by(10) {
        let y = ly(db as f64);
        cv.rect(ml, y, ml + pw, y, [215, 215, 215], 1.0);
        draw_text(&mut cv, 8, y - 7, &format!("{db}"), [90, 90, 90], 2);
    }
    let mut t = 0.0;
    while t <= dur {
        let x = tx(t);
        cv.rect(x, mt + ph, x, mt + ph + 6, [90, 90, 90], 1.0);
        draw_text(&mut cv, x - 15, mt + ph + 12, &fmt_time(t), [90, 90, 90], 2);
        t += 30.0;
    }
    let palette = [[235, 240, 250], [250, 244, 232]];
    for (i, (name, s, e)) in bounds.iter().enumerate() {
        cv.rect(tx(*s), mt, tx(*e), mt + ph, palette[i % 2], 1.0);
        cv.rect(tx(*s), mt - 30, tx(*s), mt + ph, [150, 150, 170], 1.0);
        draw_text(&mut cv, tx(*s) + 4, mt - 26 + (i % 2) as isize * 12, name, [60, 60, 110], 1);
    }
    for db in (-60..=0).step_by(10) {
        let y = ly(db as f64);
        cv.rect(ml, y, ml + pw, y, [215, 215, 215], 0.6);
    }
    for (i, &l) in momentary.iter().enumerate() {
        let x = tx(i as f64 * hop);
        cv.rect(x, ly(l), x, ly(l) + 1, [150, 170, 210], 0.8);
    }
    for i in 1..short.len() {
        let (x0, x1) = (tx((i - 1) as f64 * hop), tx(i as f64 * hop));
        let (y0, y1) = (ly(short[i - 1]), ly(short[i]));
        for x in x0..=x1 {
            let y = if x1 == x0 { y1 } else { y0 + (y1 - y0) * (x - x0) / (x1 - x0) };
            cv.rect(x, y - 1, x, y + 1, [200, 40, 50], 1.0);
        }
    }
    draw_text(&mut cv, ml, h as isize - 14, "LUFS  RED = SHORT-TERM 3S  BLUE = MOMENTARY 0.4S", [120, 120, 120], 1);
    save_png(&format!("{out}-loudness.png"), w, h, &cv.px);

    // ---- labelled spectrogram (log f 40 Hz .. 16 kHz)
    let (sw, sh) = (1800usize, 560usize);
    let (fmin, fmax) = (40f32, 16000f32);
    let maxmag = spec.iter().flat_map(|c| c.iter()).fold(1e-9f32, |a, &b| a.max(b));
    let nb = spec[0].len();
    let mut sv = Canvas::new(sw, sh, [0, 0, 0]);
    let plot_h = sh - 30;
    for x in 0..sw {
        let col = &spec[(x * spec.len() / sw).min(spec.len() - 1)];
        for y in 0..plot_h {
            let fa = fmin * (fmax / fmin).powf(1.0 - (y as f32 + 0.5) / plot_h as f32);
            let fb = fmin * (fmax / fmin).powf(1.0 - (y as f32 - 0.5) / plot_h as f32);
            let (ba, bb) = (((fa / sr as f32) * 4096.0) as usize, (((fb / sr as f32) * 4096.0) as usize).min(nb - 1));
            let m = col[ba.min(nb - 1)..=bb.max(ba).min(nb - 1)].iter().fold(0f32, |a, &b| a.max(b));
            let db = 20.0 * (m / maxmag).max(1e-6).log10();
            sv.rect(x as isize, y as isize, x as isize, y as isize, cmap((db + 90.0) / 90.0), 1.0);
        }
    }
    let fy = |f: f32| ((1.0 - (f / fmin).ln() / (fmax / fmin).ln()) * plot_h as f32) as isize;
    for (f, label) in [(100.0, "100"), (1000.0, "1K"), (10000.0, "10K")] {
        sv.rect(0, fy(f), sw as isize, fy(f), [120, 120, 120], 0.5);
        draw_text(&mut sv, 4, fy(f) - 16, label, [200, 200, 200], 2);
    }
    let sx = |t: f64| (t / dur * sw as f64) as isize;
    for (i, (name, s, _)) in bounds.iter().enumerate() {
        sv.rect(sx(*s), 0, sx(*s), plot_h as isize, [200, 200, 255], 0.7);
        draw_text(&mut sv, sx(*s) + 3, plot_h as isize + 4 + (i % 2) as isize * 12, name, [220, 220, 240], 1);
    }
    save_png(&format!("{out}-spectrogram.png"), sw, sh, &sv.px);

    let _ = writeln!(rep, "\n  images: {out}-loudness.png, {out}-spectrogram.png");
    std::fs::write(format!("{out}-mix.txt"), &rep).unwrap();
    print!("{rep}");
}

fn percentile(v: &[f64], p: f64) -> f64 {
    let mut s: Vec<f64> = v.iter().copied().filter(|l| *l > -70.0).collect();
    if s.is_empty() {
        return -120.0;
    }
    s.sort_by(|a, b| a.partial_cmp(b).unwrap());
    s[((p / 100.0) * (s.len() - 1) as f64).round() as usize]
}

fn energy_mean(v: &[f64]) -> f64 {
    let e: f64 = v.iter().map(|l| 10f64.powf((l + 0.691) / 10.0)).sum::<f64>() / v.len().max(1) as f64;
    if e > 0.0 { -0.691 + 10.0 * e.log10() } else { -120.0 }
}

// ---------------------------------------------------------------- stem balance

pub fn balance(sections_tsv: &str, wavs: &[String]) {
    let secs = read_sections(sections_tsv);
    let names: Vec<&str> = secs.iter().filter(|s| s.0 != "END").map(|s| s.0.as_str()).collect();
    let header = |title: &str, w: usize| {
        print!("{:<12}", title);
        for n in &names {
            print!(" {:>w$}", n.chars().take(8).collect::<String>());
        }
    };
    // per stem: its label, its mean over each section, its level while it plays there (and the
    // share of the section it plays), and its integrated loudness over the whole piece
    let mut rows: Vec<(String, Vec<f64>, Vec<Option<(f64, f64)>>, f64)> = Vec::new();
    for arg in wavs {
        // the stem's gain and its rides through the sections, as in mixdown, so the table
        // measures each stem as the mix plays it
        let (w, g, rides) = parse_stem(arg);
        let w = &w;
        let (sr, mut chans) = read_wav_channels(w);
        let env = stem_env(w, g, &rides, &secs, sr, chans[0].len());
        for c in chans.iter_mut() {
            for (v, e) in c.iter_mut().zip(&env) {
                *v *= 10f32.powf(*e as f32 / 20.0);
            }
        }
        let dur = chans[0].len() as f64 / sr as f64;
        let m = loudness_curve(sr, &chans, 0.4, 0.1);
        let label = std::path::Path::new(w).file_stem().unwrap().to_string_lossy().to_string();
        let (mut mean, mut playing) = (Vec::new(), Vec::new());
        for (i, (name, s)) in secs.iter().enumerate() {
            if name == "END" {
                continue;
            }
            let e = secs.get(i + 1).map_or(dur, |x| x.1);
            let (a, b) = (((s / 0.1) as usize).min(m.len()), ((e / 0.1) as usize).min(m.len()));
            let blocks = if b > a { &m[a..b] } else { &m[0..0] };
            mean.push(if blocks.is_empty() { -120.0 } else { energy_mean(blocks) });
            // while it plays: gated as BS.1770 gates a programme (-70 LUFS, then 10 LU under the
            // mean of what is left), so the rests and the dying tails drop out
            let abs: Vec<f64> = blocks.iter().copied().filter(|&l| l > -70.0).collect();
            playing.push(if abs.is_empty() {
                None
            } else {
                let rel = energy_mean(&abs) - 10.0;
                let gated: Vec<f64> = abs.into_iter().filter(|&l| l > rel).collect();
                Some((energy_mean(&gated), gated.len() as f64 / blocks.len() as f64))
            });
        }
        rows.push((label, mean, playing, integrated(sr, &chans)));
    }
    header("stem \\ LUFS", 8);
    println!("    whole");
    for (label, mean, _, whole) in &rows {
        print!("{:<12}", label.chars().take(12).collect::<String>());
        for v in mean {
            if *v < -70.0 { print!(" {:>8}", "--") } else { print!(" {:>8.1}", v) }
        }
        println!("    {:>5.1}", whole);
    }
    println!("\n(means over each whole section, rests included: a part that plays one bar of ten reads 10 dB low)");
    println!("\nwhile each stem plays (gated like BS.1770), and the share of the section it plays:");
    header("stem \\ LUFS", 10);
    println!();
    for (label, _, playing, _) in &rows {
        print!("{:<12}", label.chars().take(12).collect::<String>());
        for v in playing {
            match v {
                Some((l, share)) => print!(" {:>10}", format!("{l:.1}/{:.0}%", share * 100.0)),
                None => print!(" {:>10}", "--"),
            }
        }
        println!();
    }
}

// ---------------------------------------------------------------- onsets

pub fn onsets(wav: &str) {
    let (sr, chans) = read_wav_channels(wav);
    let n = chans[0].len();
    let mono = Audio { sr, x: (0..n).map(|i| chans.iter().map(|c| c[i]).sum::<f32>() / chans.len() as f32).collect() };
    let hop = (sr as f32 * 0.005) as usize;
    let spec = stft(&mono, 1024, hop);
    let mut flux = vec![0f32; spec.len()];
    for i in 1..spec.len() {
        flux[i] = spec[i].iter().zip(&spec[i - 1]).map(|(c, p)| ((1.0 + 1000.0 * c).ln() - (1.0 + 1000.0 * p).ln()).max(0.0)).sum();
    }
    let maxf = flux.iter().cloned().fold(0f32, f32::max);
    let mut out = Vec::new();
    for i in 2..flux.len().saturating_sub(2) {
        let lo = i.saturating_sub(40);
        let local = flux[lo..(i + 40).min(flux.len())].iter().sum::<f32>() / (i + 40 - lo) as f32;
        if flux[i] > maxf * 0.15 && flux[i] > 2.0 * local && (i - 2..=i + 2).all(|j| flux[j] <= flux[i]) {
            if out.last().map_or(true, |&t: &f32| i as f32 * 0.005 - t > 0.05) {
                out.push(i as f32 * 0.005);
            }
        }
    }
    println!("{} onsets: {}", out.len(), out.iter().map(|t| format!("{t:.3}")).collect::<Vec<_>>().join(" "));
}

// ---------------------------------------------------------------- mixdown

fn write_wav_f32(path: &str, sr: u32, chans: &[Vec<f32>]) {
    let spec = hound::WavSpec { channels: chans.len() as u16, sample_rate: sr, bits_per_sample: 32, sample_format: hound::SampleFormat::Float };
    let mut w = hound::WavWriter::create(path, spec).unwrap_or_else(|e| panic!("{path}: {e}"));
    for i in 0..chans[0].len() {
        for c in chans {
            w.write_sample(c[i]).unwrap();
        }
    }
    w.finalize().unwrap();
}

/// Sum stems with per-stem gain (`file.wav:+2.5` / `file.wav:-6`), then scale so the
/// integrated loudness hits `lufs` without letting the sample peak exceed `peak` dBFS.
/// A fader's path through the sections. `targets[k]` is its gain (dB) in section k; the move into
/// section k happens over [start + delay, start + delay + ramp] from `moves[k]`, or by default the
/// second before the section for a rise and the second after its start for a fall.
fn fader(secs: &[(String, f64)], targets: &[f64], moves: &[Option<(f64, f64)>], sr: u32, n: usize) -> Vec<f64> {
    let mut tr: Vec<(f64, f64, f64)> = Vec::new(); // (from time, to time, target)
    for k in 1..secs.len() {
        let (from, to) = (targets[k - 1], targets[k]);
        if (to - from).abs() < 1e-9 {
            continue;
        }
        let (ramp, delay) = moves[k].unwrap_or(if to > from { (1.0, -1.0) } else { (1.0, 0.0) });
        let a = secs[k].1 + delay;
        tr.push((a, a + ramp.max(1e-3), to));
    }
    tr.sort_by(|x, y| x.0.partial_cmp(&y.0).unwrap());
    let mut out = vec![0.0; n];
    let (mut j, mut cur) = (0usize, targets.first().copied().unwrap_or(0.0));
    for (i, o) in out.iter_mut().enumerate() {
        let t = i as f64 / sr as f64;
        while j < tr.len() && t >= tr[j].1 {
            cur = tr[j].2;
            j += 1;
        }
        *o = if j < tr.len() && t >= tr[j].0 { cur + (tr[j].2 - cur) * (t - tr[j].0) / (tr[j].1 - tr[j].0) } else { cur };
    }
    out
}

/// a stem's rides: (section, gain, optional (ramp, delay))
type Rides = Vec<(String, f64, Option<(f64, f64)>)>;

/// "stem.wav[:gain_db][@section=gain_db[:ramp[:delay]] ...]" -> (path, gain, rides)
fn parse_stem(a: &str) -> (String, f64, Rides) {
    let mut it = a.split('@');
    let head = it.next().unwrap_or(a);
    let rides: Rides = it
        .map(|r| {
            let (s, v) = r.split_once('=').expect("ride: section=gain[:ramp[:delay]]");
            let (g, m) = gain_spec(v);
            (s.to_string(), g, m)
        })
        .collect();
    let (f, g) = match head.rsplit_once(':') {
        Some((f, g)) if g.parse::<f64>().is_ok() => (f.to_string(), g.parse().unwrap()),
        _ => (head.to_string(), 0.0),
    };
    (f, g, rides)
}

/// the stem's fader in dB, sample by sample: its gain, ridden to another gain through the named
/// sections (each section not named returns to the stem's own gain)
fn stem_env(f: &str, g: f64, rides: &Rides, secs: &[(String, f64)], sr: u32, n: usize) -> Vec<f64> {
    if rides.is_empty() {
        return vec![g; n];
    }
    for (name, _, _) in rides {
        assert!(secs.iter().any(|(s, _)| s == name), "{f}: no section {name} in the sections file");
    }
    let targets: Vec<f64> = secs.iter().map(|(s, _)| rides.iter().find(|r| &r.0 == s).map_or(g, |x| x.1)).collect();
    let moves: Vec<Option<(f64, f64)>> = secs.iter().map(|(s, _)| rides.iter().find(|r| &r.0 == s).and_then(|x| x.2)).collect();
    fader(secs, &targets, &moves, sr, n)
}

/// "gain[:ramp[:delay]]" -> (gain, optional (ramp, delay))
fn gain_spec(v: &str) -> (f64, Option<(f64, f64)>) {
    let p: Vec<&str> = v.split(':').collect();
    let g = p[0].parse().expect("gain");
    let m = p.get(1).map(|r| (r.parse().expect("ramp seconds"), p.get(2).map_or(0.0, |d| d.parse().expect("delay seconds"))));
    (g, m)
}

pub fn mixdown(args: &[String]) {
    let mut out = String::new();
    let (mut lufs, mut peak_lim, mut raw) = (None::<f64>, -1.0f64, false);
    let (mut level, mut level_max) = (None::<f64>, 9.0f64);
    let mut limit = false;
    let mut reverb: Option<(f64, f64)> = None;
    let mut sections: Option<String> = None;
    let mut master: Vec<(String, f64, (f64, f64))> = Vec::new();
    // stem path, gain, and per-section gains ("stem.wav:-3@morning5=+1@coda=0")
    let mut stems: Vec<(String, f64, Rides)> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-o" => { out = args[i + 1].clone(); i += 1; }
            "--lufs" => { lufs = Some(args[i + 1].parse().expect("--lufs N")); i += 1; }
            "--peak" => { peak_lim = args[i + 1].parse().expect("--peak N"); i += 1; }
            "--raw" => raw = true,
            "--level" => { level = Some(args[i + 1].parse().expect("--level ratio")); i += 1; }
            "--level-max" => { level_max = args[i + 1].parse().expect("--level-max dB"); i += 1; }
            "--limit" => limit = true,
            "--reverb" => {
                // a hall (see hall.rs): its reverberation time in seconds, and its level against
                // the dry sound ("3.2:0.32")
                let (rt, wet) = args[i + 1].split_once(':').expect("--reverb rt_s:wet");
                reverb = Some((rt.parse().expect("--reverb: rt seconds"), wet.parse().expect("--reverb: wet level")));
                i += 1;
            }
            "--sections" => { sections = Some(args[i + 1].clone()); i += 1; }
            "--master" => {
                // the master fader per section: "name=gain[:ramp seconds]", reached over the first
                // seconds of that section (default 1 s) and held through it
                for spec in args[i + 1].split(',').filter(|x| !x.is_empty()) {
                    let (name, v) = spec.split_once('=').expect("--master section=gain[:ramp[:delay]]");
                    let (g, m) = gain_spec(v);
                    master.push((name.to_string(), g, m.unwrap_or((1.0, 0.0))));
                }
                i += 1;
            }
            a => stems.push(parse_stem(a)),
        }
        i += 1;
    }
    assert!(!out.is_empty() && !stems.is_empty(), "usage: musan mixdown -o out.wav [--lufs -16] [--peak -1] [--sections s.tsv] [--reverb rt_s:wet] stem.wav[:gain_db][@section=gain_db ...] ...");
    let mut sr0 = 0;
    let mut acc: Vec<Vec<f32>> = vec![Vec::new(), Vec::new()];
    let secs = sections.as_deref().map(read_sections).unwrap_or_default();
    for (f, g, rides) in &stems {
        let (sr, ch) = read_wav_channels(f);
        sr0 = sr;
        let n = ch[0].len();
        // the fader: the stem's gain, ridden to another gain through named sections, moving
        // over the second before a section starts and the second after it ends
        for (name, gs, _) in rides {
            println!("{}: {:+.1} dB through {name} ({:+.1} dB elsewhere)", Path::new(f).file_stem().map_or(f.clone(), |s| s.to_string_lossy().to_string()), gs, g);
        }
        let env = stem_env(f, *g, rides, &secs, sr, n);
        for c in 0..2 {
            if acc[c].len() < n {
                acc[c].resize(n, 0.0);
            }
            let src = &ch[c.min(ch.len() - 1)];
            if rides.is_empty() {
                let lin = 10f32.powf(*g as f32 / 20.0);
                for (a, s) in acc[c].iter_mut().zip(src) {
                    *a += s * lin;
                }
            } else {
                for ((a, s), e) in acc[c].iter_mut().zip(src).zip(&env) {
                    *a += s * 10f32.powf(*e as f32 / 20.0);
                }
            }
        }
    }
    // the hall takes the stems as their faders play them, as post-fader sends do, and rings on
    // after the last note; the master fader, the leveller and the normalisation act on the room too
    if let Some((rt, wet)) = reverb {
        crate::hall::add(sr0, &mut acc, rt, wet);
        println!("hall: reverberation {rt} s at mid frequencies, {:.1} dB under the dry sound, its tail adds {rt} s", -20.0 * wet.log10());
    }
    if !master.is_empty() {
        let secs = sections.as_deref().map(read_sections).unwrap_or_default();
        for (name, _, _) in &master {
            assert!(secs.iter().any(|(s, _)| s == name), "--master: no section {name}");
        }
        // a section not named keeps the gain before it; each named one is reached over its ramp,
        // from its start plus its delay
        let mut targets = Vec::new();
        let mut g = 0.0;
        for (s, _) in &secs {
            g = master.iter().find(|m| &m.0 == s).map_or(g, |m| m.1);
            targets.push(g);
        }
        let moves: Vec<Option<(f64, f64)>> = secs.iter().map(|(s, _)| Some(master.iter().find(|m| &m.0 == s).map_or((1.0, 0.0), |m| m.2))).collect();
        let n = acc[0].len();
        let env = fader(&secs, &targets, &moves, sr0, n);
        for (i, v) in env.iter().enumerate() {
            let lin = 10f32.powf(*v as f32 / 20.0);
            for c in acc.iter_mut() {
                c[i] *= lin;
            }
        }
        println!("master: {}", master.iter().map(|(s, g, (r, d))| format!("{s} {g:+.1} dB ({r} s{})", if *d != 0.0 { format!(" from {d:+} s") } else { String::new() })).collect::<Vec<_>>().join(", "));
    }
    if let Some(ratio) = level {
        let (lo, hi) = level_mix(sr0, &mut acc, ratio, level_max);
        println!("leveller: ratio {ratio}, gain ride {lo:+.1}..{hi:+.1} dB");
    }
    let peak = acc.iter().flat_map(|c| c.iter()).fold(0f32, |m, v| m.max(v.abs())) as f64;
    let peak_db = 20.0 * peak.log10();
    let integ = integrated(sr0, &acc);
    let mut gain = peak_lim - peak_db;
    if let Some(t) = lufs {
        gain = if limit { t - integ } else { (t - integ).min(peak_lim - peak_db) };
    }
    if raw {
        gain = 0.0;
    }
    let lin = 10f32.powf(gain as f32 / 20.0);
    for c in acc.iter_mut() {
        for v in c.iter_mut() {
            *v *= lin;
        }
    }
    let mut limited = 0.0;
    if limit && !raw {
        limited = limiter(sr0, &mut acc, peak_lim);
    }
    let out_peak = 20.0 * (acc.iter().flat_map(|c| c.iter()).fold(0f32, |m, v| m.max(v.abs())) as f64).log10();
    let out_lufs = integrated(sr0, &acc);
    write_wav_f32(&out, sr0, &acc);
    println!(
        "mixdown {} stems -> {out}: raw peak {:+.1} dBFS, raw {:.1} LUFS; gain {:+.1} dB{} -> peak {:+.1} dBFS, {:.1} LUFS",
        stems.len(), peak_db, integ, gain,
        if limit { format!(", limiter max reduction {limited:.1} dB") } else { String::new() },
        out_peak, out_lufs
    );
}

/// Level difference between two renders of the same thing (residual relative to a).
pub fn compare(a: &str, b: &str) {
    let (_, ca) = read_wav_channels(a);
    let (_, cb) = read_wav_channels(b);
    let n = ca[0].len().min(cb[0].len());
    let (mut ea, mut ed) = (0f64, 0f64);
    for c in 0..ca.len().min(cb.len()) {
        for i in 0..n {
            let (x, y) = (ca[c][i] as f64, cb[c][i] as f64);
            ea += x * x;
            ed += (x - y) * (x - y);
        }
    }
    println!("residual (b - a) relative to a: {:.1} dB  (lengths {} / {} samples)", 10.0 * (ed / ea.max(1e-20)).log10(), ca[0].len(), cb[0].len());
}

/// Slow "fader ride": pull short-term loudness toward the programme loudness by
/// (1 - 1/ratio) of the difference, boosting quiet passages by at most `max_boost` dB.
/// Gains are smoothed forwards and backwards (zero phase, ~1.2 s) so nothing pumps.
fn level_mix(sr: u32, acc: &mut [Vec<f32>], ratio: f64, max_boost: f64) -> (f64, f64) {
    let hop = 0.1;
    let win = 3.0;
    let st = loudness_curve(sr, acc, win, hop); // window [k*hop, k*hop + win]
    let pivot = integrated(sr, acc);
    let k = 1.0 - 1.0 / ratio;
    let mut g = Vec::with_capacity(st.len());
    let mut last = 0.0;
    for &l in &st {
        let v = if l < -70.0 { last } else { (k * (pivot - l)).min(max_boost) };
        g.push(v);
        last = v;
    }
    let a = (-hop / 1.2f64).exp();
    for i in 1..g.len() {
        g[i] = a * g[i - 1] + (1.0 - a) * g[i];
    }
    for i in (0..g.len().saturating_sub(1)).rev() {
        g[i] = a * g[i + 1] + (1.0 - a) * g[i];
    }
    let (lo, hi) = g.iter().fold((f64::MAX, f64::MIN), |(a, b), &v| (a.min(v), b.max(v)));
    let n = acc[0].len();
    for i in 0..n {
        let t = i as f64 / sr as f64 - win / 2.0; // curve value k is centred at k*hop + win/2
        let x = (t / hop).max(0.0);
        let k0 = (x as usize).min(g.len() - 1);
        let k1 = (k0 + 1).min(g.len() - 1);
        let f = x - k0 as f64;
        let gd = g[k0] * (1.0 - f) + g[k1] * f;
        let lin = 10f64.powf(gd / 20.0) as f32;
        for c in acc.iter_mut() {
            c[i] *= lin;
        }
    }
    (lo, hi)
}

/// Look-ahead peak limiter: gain never lets a sample exceed `ceiling_db`; 5 ms look-ahead
/// (the gain is already down when the peak arrives), ~150 ms release. Returns the deepest
/// gain reduction in dB.
fn limiter(sr: u32, acc: &mut [Vec<f32>], ceiling_db: f64) -> f64 {
    let ceil = 10f32.powf(ceiling_db as f32 / 20.0);
    let n = acc[0].len();
    let look = (sr as f64 * 0.005) as usize;
    let rel_step = 1.0 / (sr as f32 * 0.15);
    // required gain per sample
    let need: Vec<f32> = (0..n)
        .map(|i| {
            let p = acc.iter().map(|c| c[i].abs()).fold(0f32, f32::max);
            if p > ceil { ceil / p } else { 1.0 }
        })
        .collect();
    // sliding minimum over the look-ahead window (monotonic deque)
    let mut target = vec![1f32; n];
    let mut dq: std::collections::VecDeque<usize> = std::collections::VecDeque::new();
    for j in 0..n + look {
        if j < n {
            while let Some(&b) = dq.back() {
                if need[b] >= need[j] { dq.pop_back(); } else { break; }
            }
            dq.push_back(j);
        }
        if j >= look {
            let i = j - look;
            while let Some(&f) = dq.front() {
                if f < i { dq.pop_front(); } else { break; }
            }
            target[i] = dq.front().map_or(1.0, |&f| need[f]);
        }
    }
    // attack: ramp down over the look-ahead so the gain is low before the peak
    let mut g = vec![1f32; n];
    let mut cur = 1f32;
    let mut deepest = 1f32;
    for i in 0..n {
        let t = target[i];
        if t < cur {
            cur = (cur - (cur - t) / look.max(1) as f32 * 4.0).max(t);
        } else {
            cur = (cur + rel_step).min(t);
        }
        // never exceed what this very sample needs
        cur = cur.min(need[i]);
        g[i] = cur;
        deepest = deepest.min(cur);
    }
    for c in acc.iter_mut() {
        for (v, gi) in c.iter_mut().zip(&g) {
            *v *= gi;
        }
    }
    -20.0 * (deepest as f64).log10()
}

// ---------------------------------------------------------------- transitions

/// How abruptly the loudness changes: for every section boundary, the loudness of the 3 s
/// before and after it and the steepest change (dB between 1 s windows 1 s apart) within
/// 6 s of it; then the steepest drops and rises anywhere in the piece.
pub fn transitions(wav: &str, sections_tsv: &str) {
    let (sr, chans) = read_wav_channels(wav);
    let secs = read_sections(sections_tsv);
    let hop = 0.1;
    let l1 = loudness_curve(sr, &chans, 1.0, hop); // value i covers (i*hop - 1, i*hop]
    let at = |t: f64| -> f64 { l1[((t / hop).round().max(0.0) as usize).min(l1.len() - 1)] };
    let mean = |a: f64, b: f64| -> f64 {
        let (i, j) = (((a / hop) as usize).min(l1.len() - 1), ((b / hop) as usize).min(l1.len() - 1));
        let v: Vec<f64> = l1[i..=j].to_vec();
        -0.691 + 10.0 * (v.iter().map(|l| 10f64.powf((l + 0.691) / 10.0)).sum::<f64>() / v.len() as f64).log10()
    };
    // slope at t: loudness of the second ending at t+1 minus that of the second ending at t, with
    // anything under -70 LUFS read as silence (as profile does): a hall's tail after the last note
    // falls far below it, where the curve's rounding would read as drops and rises
    let slope = |t: f64| -> f64 { at(t + 1.0).max(-70.0) - at(t).max(-70.0) };
    let dur = chans[0].len() as f64 / sr as f64;
    println!("boundary           at     3 s before  3 s after   steepest change within 6 s");
    for w in secs.windows(2) {
        let (name, t) = (&w[1].0, w[1].1);
        if name == "END" {
            continue;
        }
        let mut best = (0.0f64, t);
        let mut x = (t - 6.0).max(1.0);
        while x < (t + 6.0).min(dur - 1.0) {
            let s = slope(x);
            if s.abs() > best.0.abs() {
                best = (s, x);
            }
            x += hop;
        }
        println!(
            "{:<10} -> {:<9} {}  {:>7.1}    {:>7.1}     {:>+6.1} dB/s at {}",
            w[0].0, name, fmt_time(t), mean((t - 3.0).max(0.0), t), mean(t, (t + 3.0).min(dur)), best.0, fmt_time(best.1)
        );
    }
    let mut all: Vec<(f64, f64)> = Vec::new();
    let mut x = 1.0;
    while x < dur - 1.0 {
        all.push((slope(x), x));
        x += hop;
    }
    for (label, sign) in [("steepest drops", -1.0), ("steepest rises", 1.0)] {
        let mut v: Vec<(f64, f64)> = all.iter().copied().filter(|(s, _)| s * sign > 0.0).collect();
        v.sort_by(|a, b| (b.0 * sign).partial_cmp(&(a.0 * sign)).unwrap());
        let mut picked: Vec<(f64, f64)> = Vec::new();
        for (s, t) in v {
            if picked.iter().all(|(_, u)| (u - t).abs() > 3.0) {
                picked.push((s, t));
            }
            if picked.len() == 6 {
                break;
            }
        }
        let list: Vec<String> = picked.iter().map(|(s, t)| format!("{:+.1} at {}", s, fmt_time(*t))).collect();
        println!("{label} (dB/s): {}", list.join(", "));
    }
}

// ---------------------------------------------------------------- profile (for comparing with references)

/// Energy-weighted spectral centroid (Hz) of a mono signal, over 4096-point Hann frames.
fn centroid(sr: u32, mono: &[f32]) -> f64 {
    let nfft = 4096;
    let win: Vec<f32> = (0..nfft).map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / nfft as f32).cos()).collect();
    let (mut cw, mut ew) = (0.0f64, 0.0f64);
    let mut s0 = 0;
    while s0 + nfft <= mono.len() {
        let mut re: Vec<f32> = (0..nfft).map(|i| mono[s0 + i] * win[i]).collect();
        let mut im = vec![0.0f32; nfft];
        crate::fft(&mut re, &mut im);
        for k in 1..nfft / 2 {
            let p = (re[k] as f64).powi(2) + (im[k] as f64).powi(2);
            cw += p * k as f64 * sr as f64 / nfft as f64;
            ew += p;
        }
        s0 += nfft / 2;
    }
    cw / ew.max(1e-12)
}

/// Level and brightness of fixed windows: window k spans [k*period, k*period + len] seconds.
/// One row per window: gated loudness, sample peak and spectral centroid. Used to measure how a
/// sample library answers each written dynamic (tools/calibrate).
pub fn segments(wav: &str, period: f64, len: f64, count: usize, start: f64) {
    let (sr, chans) = read_wav_channels(wav);
    println!("window\tstart (s)\tloudness (LUFS)\tpeak (dBFS)\tcentroid (Hz)");
    for k in 0..count {
        let t0 = start + k as f64 * period;
        let (a, b) = ((t0 * sr as f64) as usize, ((t0 + len) * sr as f64) as usize);
        let seg: Vec<Vec<f32>> = chans.iter().map(|c| c[a.min(c.len())..b.min(c.len())].to_vec()).collect();
        let n = seg[0].len();
        let mono: Vec<f32> = (0..n).map(|i| seg.iter().map(|c| c[i]).sum::<f32>() / seg.len() as f32).collect();
        let peak = mono.iter().fold(0f32, |m, &x| m.max(x.abs())).max(1e-9);
        println!("{k}\t{t0:.2}\t{:.1}\t{:.1}\t{:.0}", integrated(sr, &seg), 20.0 * (peak as f64).log10(), centroid(sr, &mono));
    }
}

pub const PROFILE_HEAD: &str = "track\tlength (s)\tintegrated loudness (LUFS)\tloudness range (LU)\tdeepest quiet stretch (dB under the loud level)\tclimax position (% of length)\tsteepest drop (dB/s)\tsteepest rise (dB/s)\tsteep changes (> 8 dB/s) per minute\tspectral centroid (Hz)\tbass share (% below 200 Hz)\tair share (% above 4 kHz)\tonsets per second";

/// One row of measurements for a track (see PROFILE_HEAD).
pub fn profile(name: &str, wav: &str) {
    let (sr, chans) = read_wav_channels(wav);
    let n = chans[0].len();
    let dur = n as f64 / sr as f64;
    let integ = integrated(sr, &chans);
    let hop = 0.1;
    let short = loudness_curve(sr, &chans, 3.0, hop); // value i: window starting at i*hop
    let l1 = loudness_curve(sr, &chans, 1.0, hop);
    let to_e = |l: f64| 10f64.powf((l + 0.691) / 10.0);
    // loudness range after EBU Tech 3342: absolute gate -70, relative gate -20 LU, 10th..95th percentile
    let abs: Vec<f64> = short.iter().copied().filter(|&l| l > -70.0).collect();
    let mean = -0.691 + 10.0 * (abs.iter().map(|&l| to_e(l)).sum::<f64>() / abs.len().max(1) as f64).log10();
    let mut gated: Vec<f64> = abs.iter().copied().filter(|&l| l > mean - 20.0).collect();
    gated.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let pct = |v: &[f64], p: f64| if v.is_empty() { f64::NAN } else { v[((v.len() - 1) as f64 * p).round() as usize] };
    let lra = pct(&gated, 0.95) - pct(&gated, 0.10);
    let loud = pct(&gated, 0.90);
    // moving averages of the short-term curve (in dB), over whole windows only
    let usable = ((dur - 3.0) / hop).max(1.0) as usize;
    let avg = |k: usize| -> Vec<f64> {
        (0..usable.saturating_sub(k)).map(|i| short[i..i + k].iter().map(|v| v.max(-70.0)).sum::<f64>() / k as f64).collect()
    };
    let six = avg(60);
    let (a, b) = ((six.len() as f64 * 0.15) as usize, (six.len() as f64 * 0.85) as usize);
    let valley = six[a..b.max(a + 1).min(six.len())].iter().cloned().fold(f64::INFINITY, f64::min);
    let eight = avg(80);
    let peak_i = eight.iter().enumerate().fold((0, f64::MIN), |m, (i, &v)| if v > m.1 { (i, v) } else { m }).0;
    let climax = 100.0 * (peak_i as f64 * hop + 4.0 + 1.5) / dur;
    // slopes between 1 s windows one second apart, away from the very start and end
    let (mut drop, mut rise) = (0.0f64, 0.0f64);
    let mut events: Vec<f64> = Vec::new();
    let step = (1.0 / hop) as usize;
    for i in ((3.0 / hop) as usize)..l1.len().saturating_sub(step + (4.0 / hop) as usize) {
        let s = l1[i + step].max(-70.0) - l1[i].max(-70.0);
        drop = drop.min(s);
        rise = rise.max(s);
        let t = i as f64 * hop;
        if s.abs() > 8.0 && events.last().map_or(true, |&u| t - u > 3.0) {
            events.push(t);
        }
    }
    // spectrum
    let mono: Vec<f32> = (0..n).map(|i| chans.iter().map(|c| c[i]).sum::<f32>() / chans.len() as f32).collect();
    let nfft = 4096;
    let win: Vec<f32> = (0..nfft).map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / nfft as f32).cos()).collect();
    let (mut cw, mut ew, mut low, mut high, mut tot) = (0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64);
    let mut s0 = 0;
    while s0 + nfft <= mono.len() {
        let mut re: Vec<f32> = (0..nfft).map(|i| mono[s0 + i] * win[i]).collect();
        let mut im = vec![0.0f32; nfft];
        crate::fft(&mut re, &mut im);
        let (mut e, mut c) = (0.0f64, 0.0f64);
        for k in 1..nfft / 2 {
            let p = (re[k] as f64).powi(2) + (im[k] as f64).powi(2);
            let f = k as f64 * sr as f64 / nfft as f64;
            e += p;
            c += p * f;
            if f < 200.0 {
                low += p;
            }
            if f > 4000.0 {
                high += p;
            }
        }
        tot += e;
        if e > 0.0 {
            cw += c;
            ew += e;
        }
        s0 += nfft / 2;
    }
    // onsets: positive spectral flux peaks (5 ms hop)
    let a_mono = crate::Audio { sr, x: mono };
    let ohop = (sr as f32 * 0.005) as usize;
    let spec = crate::stft(&a_mono, 1024, ohop);
    let mut flux = vec![0f32; spec.len()];
    for i in 1..spec.len() {
        flux[i] = spec[i].iter().zip(&spec[i - 1]).map(|(c, p)| ((1.0 + 1000.0 * c).ln() - (1.0 + 1000.0 * p).ln()).max(0.0)).sum();
    }
    let maxf = flux.iter().cloned().fold(0f32, f32::max);
    let mut onsets = 0usize;
    let mut last = f32::NEG_INFINITY;
    for i in 2..flux.len().saturating_sub(2) {
        let lo = i.saturating_sub(40);
        let local = flux[lo..(i + 40).min(flux.len())].iter().sum::<f32>() / (i + 40 - lo) as f32;
        if flux[i] > maxf * 0.15 && flux[i] > 2.0 * local && (i - 2..=i + 2).all(|j| flux[j] <= flux[i]) && i as f32 * 0.005 - last > 0.05 {
            onsets += 1;
            last = i as f32 * 0.005;
        }
    }
    println!(
        "{name}\t{dur:.1}\t{integ:.1}\t{lra:.1}\t{:.1}\t{climax:.0}\t{drop:.1}\t{rise:.1}\t{:.2}\t{:.0}\t{:.1}\t{:.2}\t{:.2}",
        loud - valley,
        events.len() as f64 / (dur / 60.0),
        cw / ew.max(1e-12),
        100.0 * low / tot.max(1e-12),
        100.0 * high / tot.max(1e-12),
        onsets as f64 / dur
    );
}
