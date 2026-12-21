//! Studies: a recording measured against its score.
//!
//!   musan align <score.musicxml> <audio.wav> <out_prefix>
//!       aligns every pitched part of the score to the recording (chroma, dynamic time warping)
//!       and writes <out_prefix>-bars.tsv: each bar's start in the recording, its length and tempo,
//!       its loudness, and the nearest onset as a check of the alignment
//!   musan spectrum <audio.wav> <from_s> <to_s> <out.png> [mark_s ...]
//!       a log-frequency spectrogram of one stretch, 80 Hz to 8 kHz, with marks
//!   musan bands <audio.wav> <t_s> [t_s ...]
//!       how much each third-octave band changes from just before each time to just after it
//!   musan tone <audio.wav> <from_s> <to_s>
//!       a solo line, note by note: pitch against equal temperament, vibrato, harmonics, roughness,
//!       the glide between notes, and how much of the previous note still sounds
//!   musan survey <audio.wav> [window_s]
//!       a recording without its score: the notes and scale it uses, its bass, its loudness,
//!       brightness and pulse, window by window

use crate::mix::{loudness_curve, read_wav_channels};
use crate::{cmap, fft, hz_to_midi, midi_name, save_png, yin, Audio, Canvas};
use std::f32::consts::PI;
use std::fmt::Write as _;

const H: f64 = 0.05; // alignment hop (s)

// ---------------------------------------------------------------- the whole score

struct Ev {
    on: f64,
    off: f64,
    midi: i32,
    onset: bool, // false for the continuation of a tied note
}

struct Full {
    notes: Vec<Ev>,
    hits: Vec<f64>,                // unpitched onsets (s)
    bars: Vec<(String, f64, f64)>, // number, start (s), length (quarters)
    end: f64,
}

/// Every pitched note of every part, voice and chord, at sounding pitch, in seconds at the
/// written tempo. Unpitched notes count as onsets only.
fn parse_full(path: &str) -> Full {
    let txt = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let opts = roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() };
    let doc = roxmltree::Document::parse_with_options(&txt, opts).expect("bad MusicXML");
    fn el<'a, 'i>(n: roxmltree::Node<'a, 'i>, t: &str) -> Option<roxmltree::Node<'a, 'i>> {
        n.children().find(|c| c.has_tag_name(t))
    }
    let text_of = |n: Option<roxmltree::Node>| n.and_then(|c| c.text()).unwrap_or("").trim().to_string();
    let num = |n: Option<roxmltree::Node>| text_of(n).parse::<f64>().unwrap_or(0.0);

    let mut tempos: Vec<(f64, f64)> = Vec::new(); // (quarter, bpm)
    let mut raw: Vec<(f64, f64, i32, bool)> = Vec::new(); // start q, length q, midi, tie stop
    let mut hits_q: Vec<f64> = Vec::new();
    let mut bars: Vec<(String, f64, f64)> = Vec::new();
    let mut total = 0.0f64;
    for (pi, part) in doc.descendants().filter(|n| n.has_tag_name("part")).enumerate() {
        let (mut div, mut tr) = (1.0f64, 0i32);
        let mut mstart = 0.0f64;
        for m in part.children().filter(|c| c.has_tag_name("measure")) {
            let (mut pos, mut maxpos, mut last_on) = (0.0f64, 0.0f64, 0.0f64);
            for e in m.children().filter(|c| c.is_element()) {
                match e.tag_name().name() {
                    "attributes" => {
                        if let Ok(d) = text_of(el(e, "divisions")).parse::<f64>() {
                            div = d;
                        }
                        if let Some(t) = el(e, "transpose") {
                            tr = num(el(t, "chromatic")) as i32 + 12 * num(el(t, "octave-change")) as i32;
                        }
                    }
                    "direction" | "sound" => {
                        let s = if e.has_tag_name("sound") { Some(e) } else { el(e, "sound") };
                        if let Some(tp) = s.and_then(|s| s.attribute("tempo")).and_then(|v| v.parse::<f64>().ok()) {
                            let off = if e.has_tag_name("direction") { num(el(e, "offset")) / div } else { 0.0 };
                            tempos.push((mstart + pos + off, tp));
                        }
                    }
                    "backup" => pos -= num(el(e, "duration")) / div,
                    "forward" => pos += num(el(e, "duration")) / div,
                    "note" => {
                        if el(e, "grace").is_some() || el(e, "cue").is_some() {
                            continue;
                        }
                        let d = num(el(e, "duration")) / div;
                        let chord = el(e, "chord").is_some();
                        if !chord {
                            last_on = pos;
                        }
                        if let Some(p) = el(e, "pitch") {
                            let pc = match text_of(el(p, "step")).as_str() {
                                "C" => 0, "D" => 2, "E" => 4, "F" => 5, "G" => 7, "A" => 9, _ => 11,
                            };
                            let midi = (num(el(p, "octave")) as i32 + 1) * 12 + pc + num(el(p, "alter")).round() as i32 + tr;
                            let tie_stop = e.children().any(|c| c.has_tag_name("tie") && c.attribute("type") == Some("stop"));
                            raw.push((mstart + last_on, d, midi, tie_stop));
                        } else if el(e, "unpitched").is_some() {
                            hits_q.push(mstart + last_on);
                        }
                        if !chord {
                            pos += d;
                        }
                    }
                    _ => {}
                }
                maxpos = maxpos.max(pos);
            }
            if pi == 0 {
                bars.push((m.attribute("number").unwrap_or("?").to_string(), mstart, maxpos));
            }
            mstart += maxpos;
        }
        total = total.max(mstart);
    }
    tempos.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    tempos.dedup_by(|a, b| (a.0 - b.0).abs() < 1e-9);
    let to_sec = |q: f64| -> f64 {
        let (mut t, mut prev, mut bpm) = (0f64, 0f64, tempos.first().map_or(120.0, |x| if x.0 <= 0.0 { x.1 } else { 120.0 }));
        for &(at, v) in &tempos {
            if at >= q {
                break;
            }
            t += (at - prev) * 60.0 / bpm;
            prev = at;
            bpm = v;
        }
        t + (q - prev) * 60.0 / bpm
    };
    Full {
        notes: raw.iter().map(|&(s, d, m, ts)| Ev { on: to_sec(s), off: to_sec(s + d), midi: m, onset: !ts }).collect(),
        hits: hits_q.iter().map(|&q| to_sec(q)).collect(),
        bars: bars.iter().map(|(n, s, l)| (n.clone(), to_sec(*s), *l)).collect(),
        end: to_sec(total),
    }
}

// ---------------------------------------------------------------- features

fn unit(v: &mut [f32; 12]) {
    let n = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if n > 1e-9 {
        v.iter_mut().for_each(|x| *x /= n);
    } else {
        v.iter_mut().for_each(|x| *x = 1.0 / 12f32.sqrt());
    }
}

/// Chroma of the score at hop H, with the first harmonics of each note, as an instrument sounds.
fn score_chroma(f: &Full, n: usize) -> Vec<[f32; 12]> {
    const HARM: [(i32, f32); 6] = [(0, 1.0), (12, 0.5), (19, 0.33), (24, 0.25), (28, 0.2), (31, 0.17)];
    let mut ch = vec![[0f32; 12]; n];
    for e in &f.notes {
        let a = (e.on / H).round() as usize;
        let b = ((e.off / H).round() as usize).max(a + 1);
        for row in ch.iter_mut().take(b.min(n)).skip(a) {
            for &(iv, w) in &HARM {
                row[(e.midi + iv).rem_euclid(12) as usize] += w;
            }
        }
    }
    ch.iter_mut().for_each(unit);
    ch
}

fn hann(n: usize) -> Vec<f32> {
    (0..n).map(|i| 0.5 - 0.5 * (2.0 * PI * i as f32 / n as f32).cos()).collect()
}

/// Power spectrum of an n-point Hann window centred at sample c.
fn power_at(x: &[f32], c: isize, n: usize, win: &[f32]) -> Vec<f32> {
    let mut re: Vec<f32> = (0..n)
        .map(|i| {
            let k = c - (n / 2) as isize + i as isize;
            if k >= 0 && (k as usize) < x.len() { x[k as usize] * win[i] } else { 0.0 }
        })
        .collect();
    let mut im = vec![0.0; n];
    fft(&mut re, &mut im);
    (0..n / 2).map(|k| re[k] * re[k] + im[k] * im[k]).collect()
}

/// Onset strength of the score at hop H: note and drum onsets per frame, against the local level.
fn score_onsets(f: &Full, n: usize) -> Vec<f32> {
    let mut o = vec![0f32; n];
    for t in f.notes.iter().filter(|e| e.onset).map(|e| e.on).chain(f.hits.iter().copied()) {
        let i = (t / H).round() as usize;
        if i < n {
            o[i] += 1.0;
        }
    }
    let o: Vec<f32> = o.iter().map(|v| (1.0 + v).ln()).collect();
    local_norm(&o)
}

/// Each value against the mean of the 4 s around it, clipped to 3, scaled to 0..1.
fn local_norm(x: &[f32]) -> Vec<f32> {
    let w = (2.0 / H) as usize;
    let mut pre = vec![0f64; x.len() + 1];
    for (i, v) in x.iter().enumerate() {
        pre[i + 1] = pre[i] + *v as f64;
    }
    (0..x.len())
        .map(|i| {
            let (lo, hi) = (i.saturating_sub(w), (i + w + 1).min(x.len()));
            let mean = ((pre[hi] - pre[lo]) / (hi - lo) as f64) as f32;
            (x[i] / mean.max(1e-6)).min(3.0) / 3.0
        })
        .collect()
}

/// Chroma of the recording at hop H (log-compressed energy per pitch, 70 Hz to 5 kHz), its energy,
/// its spectral centroid, and its onset strength (spectral flux against the local level).
fn audio_chroma(a: &Audio) -> (Vec<[f32; 12]>, Vec<f32>, Vec<f32>, Vec<f32>) {
    let n = 8192usize;
    let hop = (a.sr as f64 * H).round() as usize;
    let win = hann(n);
    let win2 = hann(2048);
    let frames = a.x.len() / hop;
    let df = a.sr as f32 / n as f32;
    let (kmin, kmax) = ((70.0 / df).ceil() as usize, (5000.0 / df) as usize);
    let (c0, c1) = ((50.0 / df) as usize, (10000.0 / df) as usize);
    let pitch: Vec<usize> = (0..n / 2).map(|k| hz_to_midi((k as f32 * df).max(1.0)).round().clamp(0.0, 127.0) as usize).collect();
    let mut pe = vec![[0f32; 128]; frames];
    let mut energy = vec![0f32; frames];
    let mut centroid = vec![0f32; frames];
    let mut flux = vec![0f32; frames];
    let mut prev = vec![0f32; 1024];
    for f in 0..frames {
        let p = power_at(&a.x, (f * hop) as isize, n, &win);
        for k in kmin..=kmax {
            pe[f][pitch[k]] += p[k];
        }
        energy[f] = (kmin..=kmax).map(|k| p[k]).sum();
        let tot: f32 = (c0..=c1).map(|k| p[k]).sum();
        centroid[f] = (c0..=c1).map(|k| k as f32 * df * p[k]).sum::<f32>() / tot.max(1e-20);
        let q = power_at(&a.x, (f * hop) as isize, 2048, &win2);
        let lm: Vec<f32> = q.iter().map(|v| (1.0 + 1000.0 * v.sqrt()).ln()).collect();
        flux[f] = lm.iter().zip(&prev).map(|(c, d)| (c - d).max(0.0)).sum();
        prev = lm;
    }
    let flux = local_norm(&flux);
    let emax = pe.iter().flat_map(|r| r.iter()).cloned().fold(0f32, f32::max).max(1e-20);
    let etot = energy.iter().cloned().fold(0f32, f32::max).max(1e-20);
    let chroma = pe
        .iter()
        .zip(&energy)
        .map(|(r, e)| {
            let mut c = [0f32; 12];
            if *e > etot * 1e-5 {
                for (p, v) in r.iter().enumerate() {
                    c[p % 12] += (1.0 + 1e4 * v / emax).ln();
                }
            }
            unit(&mut c);
            c
        })
        .collect();
    (chroma, energy, centroid, flux)
}

/// Spectral flux at a 5 ms hop: how much new energy arrives in each frame.
fn flux_envelope(a: &Audio) -> Vec<f32> {
    let hop = (a.sr as f32 * 0.005) as usize;
    let n = 1024usize;
    let win = hann(n);
    let frames = a.x.len() / hop;
    let mut prev = vec![0f32; n / 2];
    let mut flux = vec![0f32; frames];
    for (f, fl) in flux.iter_mut().enumerate() {
        let p = power_at(&a.x, (f * hop) as isize, n, &win);
        let lm: Vec<f32> = p.iter().map(|v| (1.0 + 1000.0 * v.sqrt()).ln()).collect();
        *fl = lm.iter().zip(&prev).map(|(c, q)| (c - q).max(0.0)).sum();
        prev = lm;
    }
    flux
}

/// Onsets (s) with their strength against the local level, from spectral flux at a 5 ms hop.
fn onset_times(a: &Audio) -> Vec<(f64, f32)> {
    let flux = flux_envelope(a);
    let mut out = Vec::new();
    for i in 2..flux.len().saturating_sub(2) {
        let lo = i.saturating_sub(40);
        let hi = (i + 40).min(flux.len());
        let local = flux[lo..hi].iter().sum::<f32>() / (hi - lo) as f32;
        if flux[i] > 1.5 * local && (i - 2..=i + 2).all(|j| flux[j] <= flux[i]) {
            out.push((i as f64 * 0.005, flux[i] / local.max(1e-9)));
        }
    }
    out
}

fn mono(path: &str) -> (u32, Vec<Vec<f32>>, Audio) {
    let (sr, chans) = read_wav_channels(path);
    let n = chans[0].len();
    let x = (0..n).map(|i| chans.iter().map(|c| c[i]).sum::<f32>() / chans.len() as f32).collect();
    (sr, chans, Audio { sr, x })
}

// ---------------------------------------------------------------- align

pub fn align(score_path: &str, wav: &str, out: &str) {
    let full = parse_full(score_path);
    let (sr, chans, a) = mono(wav);
    let (ach, energy, centroid, aon) = audio_chroma(&a);
    let n = (full.end / H).ceil() as usize + 1;
    let sch = score_chroma(&full, n);
    let son = score_onsets(&full, n);
    let m = ach.len();

    // the recording starts at its first sound (-40 dB re the loudest frame) and may end in a tail
    let emax = energy.iter().cloned().fold(0f32, f32::max);
    let m0 = energy.iter().position(|e| *e > emax * 1e-4).unwrap_or(0).saturating_sub(1);
    let span = m - m0;
    let ratio = span as f64 / n as f64;
    let band = ((0.12 * span as f64) as isize).max(60);
    // the onset weight was set against four downbeats of Fear Brought Me This Far that the
    // recording marks unmistakably (studies/first-study); a bass-line term made them worse
    const ONSET_W: f32 = 0.4;
    let cost = |i: usize, j: usize| -> f32 {
        let chroma = 1.0 - sch[i].iter().zip(&ach[m0 + j]).map(|(x, y)| x * y).sum::<f32>();
        chroma + ONSET_W * (son[i] - aon[m0 + j]).abs()
    };
    // dynamic time warping, symmetric with slopes between 1/2 and 2 (each bar keeps between half
    // and twice its written length)
    const INF: f32 = f32::INFINITY;
    let idx = |i: usize, j: usize| i * span + j;
    let mut d = vec![INF; n * span];
    let mut step = vec![0u8; n * span]; // 0: (i-1, j-1); 1: (i-2, j-1); 2: (i-1, j-2)
    let inband = |i: usize, j: usize| ((j as isize) - (i as f64 * ratio) as isize).abs() <= band;
    d[0] = cost(0, 0);
    for i in 1..n {
        let c0 = (i as f64 * ratio) as isize;
        let (lo, hi) = ((c0 - band).max(1) as usize, ((c0 + band) as usize).min(span - 1));
        for j in lo..=hi {
            let c = cost(i, j);
            let mut best = (INF, 0u8);
            let v = d[idx(i - 1, j - 1)];
            if v.is_finite() && v + 2.0 * c < best.0 {
                best = (v + 2.0 * c, 0);
            }
            if i >= 2 && inband(i - 1, j) {
                let v = d[idx(i - 2, j - 1)];
                if v.is_finite() {
                    let t = v + 2.0 * cost(i - 1, j) + c;
                    if t < best.0 {
                        best = (t, 1);
                    }
                }
            }
            if j >= 2 && inband(i, j - 1) {
                let v = d[idx(i - 1, j - 2)];
                if v.is_finite() {
                    let t = v + 2.0 * cost(i, j - 1) + c;
                    if t < best.0 {
                        best = (t, 2);
                    }
                }
            }
            d[idx(i, j)] = best.0;
            step[idx(i, j)] = best.1;
        }
    }
    // open end: the score's last frame may meet the recording anywhere in its last quarter
    let jstart = (span as f64 * 0.75) as usize;
    let jend = (jstart..span)
        .filter(|&j| d[idx(n - 1, j)].is_finite())
        .min_by(|&x, &y| {
            let fx = d[idx(n - 1, x)] / (n + x) as f32;
            let fy = d[idx(n - 1, y)] / (n + y) as f32;
            fx.partial_cmp(&fy).unwrap()
        })
        .expect("no alignment path: the score and the recording are too different in length");
    let mut path = vec![(n - 1, jend)];
    let (mut i, mut j) = (n - 1, jend);
    while i > 0 || j > 0 {
        match step[idx(i, j)] {
            0 => {
                i -= 1;
                j -= 1;
            }
            1 => {
                path.push((i - 1, j));
                i -= 2;
                j -= 1;
            }
            _ => {
                path.push((i, j - 1));
                i -= 1;
                j -= 2;
            }
        }
        path.push((i, j));
    }
    let mut sum = vec![0f64; n];
    let mut cnt = vec![0f64; n];
    for &(i, j) in &path {
        sum[i] += (m0 + j) as f64;
        cnt[i] += 1.0;
    }
    let raw: Vec<f64> = (0..n).map(|i| sum[i] / cnt[i].max(1.0) * H).collect();
    // a light smoothing, over 0.25 s on each side
    let jt: Vec<f64> = (0..n)
        .map(|i| {
            let (lo, hi) = (i.saturating_sub(5), (i + 5).min(n - 1));
            raw[lo..=hi].iter().sum::<f64>() / (hi - lo + 1) as f64
        })
        .collect();
    let audio_at = |t: f64| -> f64 {
        let x = (t / H).clamp(0.0, (n - 1) as f64);
        let (k, fr) = (x.floor() as usize, x.fract());
        if k + 1 < n { jt[k] * (1.0 - fr) + jt[k + 1] * fr } else { jt[n - 1] }
    };
    let path_cost: f32 = path.iter().map(|&(i, j)| cost(i, j)).sum::<f32>() / path.len() as f32;

    // per bar: start, length, tempo, loudness, brightness, the nearest onset
    let mom = loudness_curve(sr, &chans, 0.4, 0.01);
    let ons = onset_times(&a);
    let mut starts: Vec<f64> = full.bars.iter().map(|b| audio_at(b.1)).collect();
    starts.push(audio_at(full.end));
    let mut tsv = String::from("bar\tscore_s\taudio_s\tlength_s\tquarters\ttempo_qpm\tloudness_lufs\tpeak_lufs\tcentroid_hz\tonset_offset_s\tonset_strength\n");
    #[derive(Clone)]
    struct Row {
        bar: String,
        start: f64,
        len: f64,
        tempo: f64,
        mean: f64,
        peak: f64,
        bright: f64,
        near: Option<(f64, f32)>,
    }
    let mut rows: Vec<Row> = Vec::new();
    for (k, b) in full.bars.iter().enumerate() {
        let (s, e) = (starts[k], starts[k + 1]);
        let ws: Vec<f64> = mom
            .iter()
            .enumerate()
            .filter(|(w, _)| {
                let c = *w as f64 * 0.01 + 0.2;
                c >= s && c < e
            })
            .map(|(_, l)| *l)
            .collect();
        let mean = if ws.is_empty() { -120.0 } else { 10.0 * (ws.iter().map(|l| 10f64.powf(l / 10.0)).sum::<f64>() / ws.len() as f64).log10() };
        let peak = ws.iter().cloned().fold(-120.0, f64::max);
        let (f0, f1) = ((s / H) as usize, ((e / H) as usize).min(m));
        let ew: f64 = (f0..f1).map(|f| energy[f] as f64).sum();
        let bright = (f0..f1).map(|f| centroid[f] as f64 * energy[f] as f64).sum::<f64>() / ew.max(1e-20);
        let near = ons.iter().filter(|o| (o.0 - s).abs() <= 0.25).max_by(|x, y| x.1.partial_cmp(&y.1).unwrap()).map(|o| (o.0 - s, o.1));
        let tempo = b.2 * 60.0 / (e - s).max(1e-6);
        let _ = writeln!(
            tsv,
            "{}\t{:.2}\t{:.2}\t{:.2}\t{}\t{:.1}\t{:.1}\t{:.1}\t{:.0}\t{}\t{}",
            b.0, b.1, s, e - s, b.2, tempo, mean, peak, bright,
            near.map_or("-".into(), |o| format!("{:+.2}", o.0)),
            near.map_or("-".into(), |o| format!("{:.1}", o.1))
        );
        rows.push(Row { bar: b.0.clone(), start: s, len: e - s, tempo, mean, peak, bright, near });
    }
    std::fs::write(format!("{out}-bars.tsv"), &tsv).unwrap();

    // report
    let mut tempos: Vec<f64> = rows.iter().map(|r| r.tempo).collect();
    tempos.sort_by(|x, y| x.partial_cmp(y).unwrap());
    let med = tempos[tempos.len() / 2];
    println!(
        "{}: {} bars, {:.1} s at the written tempo, aligned to {:.1}-{:.1} s of {} ({:.1} s long); mean cost on the path {:.2}",
        score_path, rows.len(), full.end, m0 as f64 * H, starts[rows.len()], wav, a.x.len() as f64 / a.sr as f64, path_cost
    );
    println!("tempo: median {:.1} quarters per minute; 10th-90th percentile {:.1}-{:.1}", med, tempos[tempos.len() / 10], tempos[tempos.len() * 9 / 10]);
    let mut checked: Vec<f64> = rows.iter().filter_map(|r| r.near.filter(|o| o.1 > 1.8).map(|o| o.0.abs())).collect();
    if !checked.is_empty() {
        checked.sort_by(|x, y| x.partial_cmp(y).unwrap());
        println!("check: {} of {} bar starts have an onset within 0.25 s; median distance {:.2} s", checked.len(), rows.len(), checked[checked.len() / 2]);
    }
    println!("\nbar  starts  length  tempo  loudness   peak  centroid  onset");
    for r in &rows {
        let flag = if (r.tempo - med).abs() > 0.08 * med { if r.tempo < med { " slower" } else { " faster" } } else { "" };
        println!(
            "{:>3}  {:>6.2}  {:>5.2}  {:>5.1}  {:>7.1}  {:>6.1}  {:>7.0}  {}{}",
            r.bar, r.start, r.len, r.tempo, r.mean, r.peak, r.bright,
            r.near.map_or("-".to_string(), |o| format!("{:+.2} ({:.1})", o.0, o.1)),
            flag
        );
    }
    let mut by = rows.clone();
    by.sort_by(|x, y| y.mean.partial_cmp(&x.mean).unwrap());
    println!("\nloudest bars (mean): {}", by.iter().take(6).map(|r| format!("{} ({:.1})", r.bar, r.mean)).collect::<Vec<_>>().join(", "));
    by.sort_by(|x, y| y.peak.partial_cmp(&x.peak).unwrap());
    println!("loudest moments (peak momentary): {}", by.iter().take(6).map(|r| format!("{} ({:.1})", r.bar, r.peak)).collect::<Vec<_>>().join(", "));
    by.sort_by(|x, y| y.bright.partial_cmp(&x.bright).unwrap());
    println!("brightest bars (centroid): {}", by.iter().take(6).map(|r| format!("{} ({:.0} Hz)", r.bar, r.bright)).collect::<Vec<_>>().join(", "));
    println!("wrote {out}-bars.tsv");
}

// ---------------------------------------------------------------- spectrum

pub fn spectrum(wav: &str, t0: f64, t1: f64, out: &str, marks: &[f64]) {
    let (_, _, a) = mono(wav);
    let n = 8192usize;
    let win = hann(n);
    let hop = 0.01;
    let frames = ((t1 - t0) / hop) as usize;
    let (h, fmin, fmax) = (480usize, 80f32, 8000f32);
    let df = a.sr as f32 / n as f32;
    let mut cols: Vec<Vec<f32>> = Vec::with_capacity(frames);
    for f in 0..frames {
        let c = ((t0 + f as f64 * hop) * a.sr as f64) as isize;
        let p = power_at(&a.x, c, n, &win);
        cols.push(
            (0..h)
                .map(|y| {
                    let fr = fmin * (fmax / fmin).powf(1.0 - y as f32 / (h - 1) as f32);
                    let k = (fr / df).round() as usize;
                    10.0 * (p[k.min(p.len() - 1)] + 1e-20).log10()
                })
                .collect(),
        );
    }
    let top = cols.iter().flat_map(|c| c.iter()).cloned().fold(-300f32, f32::max);
    let mut cv = Canvas::new(frames, h, [0, 0, 0]);
    for (x, c) in cols.iter().enumerate() {
        for (y, v) in c.iter().enumerate() {
            let col = cmap((v - (top - 70.0)) / 70.0);
            cv.blend(x as isize, y as isize, col, 1.0);
        }
    }
    // B flat in each octave, faint; the marks, white
    let mut f = 116.54f32;
    while f < fmax {
        if f > fmin {
            let y = ((1.0 - (f / fmin).ln() / (fmax / fmin).ln()) * (h - 1) as f32) as isize;
            cv.rect(0, y, frames as isize - 1, y, [90, 160, 255], 0.35);
        }
        f *= 2.0;
    }
    for &t in marks {
        let x = ((t - t0) / hop) as isize;
        cv.rect(x, 0, x, h as isize - 1, [255, 255, 255], 0.8);
    }
    save_png(out, frames, h, &cv.px);
    println!("wrote {out}: {:.2}-{:.2} s, 80 Hz-8 kHz on a log scale, B flats marked in blue, {} marks", t0, t1, marks.len());
}

// ---------------------------------------------------------------- bands

const THIRDS: [f32; 16] = [250.0, 315.0, 400.0, 500.0, 630.0, 800.0, 1000.0, 1250.0, 1600.0, 2000.0, 2500.0, 3150.0, 4000.0, 5000.0, 6300.0, 8000.0];

fn mean_power(a: &Audio, from: f64, to: f64, n: usize, win: &[f32]) -> Vec<f32> {
    let mut acc = vec![0f32; n / 2];
    let mut k = 0;
    let mut t = from;
    while t < to {
        let p = power_at(&a.x, (t * a.sr as f64) as isize, n, win);
        acc.iter_mut().zip(&p).for_each(|(x, y)| *x += y);
        k += 1;
        t += 0.01;
    }
    acc.iter_mut().for_each(|x| *x /= k.max(1) as f32);
    acc
}

pub fn bands(wav: &str, times: &[f64]) {
    let (_, _, a) = mono(wav);
    let n = 8192usize;
    let win = hann(n);
    let df = a.sr as f32 / n as f32;
    let band_db = |p: &[f32], fc: f32| -> f32 {
        let (lo, hi) = ((fc / 2f32.powf(1.0 / 6.0) / df) as usize, (fc * 2f32.powf(1.0 / 6.0) / df) as usize);
        10.0 * (p[lo..=hi.min(p.len() - 1)].iter().sum::<f32>() + 1e-20).log10()
    };
    println!("change in dB, from 0.05-0.35 s before each time to 0.03-0.33 s after it, per third-octave band");
    println!("{:>8} {}  max", "time", THIRDS.iter().map(|f| format!("{:>5}", if *f >= 1000.0 { format!("{}k", f / 1000.0) } else { format!("{f}") })).collect::<Vec<_>>().join(""));
    for &t in times {
        let before = mean_power(&a, t - 0.35, t - 0.05, n, &win);
        let after = mean_power(&a, t + 0.03, t + 0.33, n, &win);
        let ch: Vec<f32> = THIRDS.iter().map(|&fc| band_db(&after, fc) - band_db(&before, fc)).collect();
        let mx = ch.iter().cloned().fold(-99f32, f32::max);
        println!("{:>8.2} {}  {:+.1}", t, ch.iter().map(|v| format!("{v:>+5.1}")).collect::<String>(), mx);
    }
}

// ---------------------------------------------------------------- tone

/// Roughness of a set of partials (Sethares 1993, after Plomp and Levelt 1965), amplitudes
/// normalised to the strongest.
fn roughness(partials: &[(f32, f32)]) -> f32 {
    let amax = partials.iter().map(|p| p.1).fold(0f32, f32::max).max(1e-12);
    let mut r = 0f32;
    for (i, &(f1, a1)) in partials.iter().enumerate() {
        for &(f2, a2) in &partials[i + 1..] {
            let (lo, hi) = if f1 < f2 { (f1, f2) } else { (f2, f1) };
            let s = 0.24 / (0.0207 * lo + 18.96);
            let x = s * (hi - lo);
            r += (a1 / amax).min(a2 / amax) * ((-3.5 * x).exp() - (-5.75 * x).exp());
        }
    }
    r
}

/// Roughness of what is actually sounding: the 30 strongest spectral peaks from 100 Hz to 5 kHz,
/// within 40 dB of the loudest.
fn measured_roughness(p: &[f32], df: f32) -> f32 {
    let (lo, hi) = ((100.0 / df) as usize, ((5000.0 / df) as usize).min(p.len() - 2));
    let top = p[lo..=hi].iter().cloned().fold(0f32, f32::max);
    let mut peaks: Vec<(f32, f32)> = (lo..=hi)
        .filter(|&k| p[k] > p[k - 1] && p[k] >= p[k + 1] && p[k] > top * 1e-4)
        .map(|k| (k as f32 * df, p[k].sqrt()))
        .collect();
    peaks.sort_by(|x, y| y.1.partial_cmp(&x.1).unwrap());
    peaks.truncate(30);
    roughness(&peaks)
}

fn peak_near(p: &[f32], f: f32, df: f32, tol: f32) -> f32 {
    let (lo, hi) = (((f * (1.0 - tol)) / df) as usize, ((f * (1.0 + tol)) / df).ceil() as usize);
    p[lo.min(p.len() - 1)..=hi.min(p.len() - 1)].iter().cloned().fold(0f32, f32::max)
}

pub fn tone(wav: &str, t0: f64, t1: f64) {
    let (sr, _, a) = mono(wav);
    let (s0, s1) = ((t0 * sr as f64) as usize, ((t1 * sr as f64) as usize).min(a.x.len()));
    let seg = Audio { sr, x: a.x[s0..s1].to_vec() };
    let hop_s = 0.005f64;
    let track = yin(&seg, (sr as f64 * hop_s) as usize, 150.0, 1500.0);
    let cents = |f: f32| 1200.0 * (f / 440.0).log2();

    // notes: runs of voiced frames that stay within 60 cents of where they began
    let mut notes: Vec<(usize, usize, f32)> = Vec::new(); // first frame, last frame, median Hz
    let mut cur: Vec<(usize, f32)> = Vec::new();
    let close = |cur: &mut Vec<(usize, f32)>, notes: &mut Vec<(usize, usize, f32)>| {
        if cur.len() as f64 * hop_s >= 0.06 {
            let mut fs: Vec<f32> = cur.iter().map(|c| c.1).collect();
            fs.sort_by(|x, y| x.partial_cmp(y).unwrap());
            notes.push((cur[0].0, cur[cur.len() - 1].0, fs[fs.len() / 2]));
        }
        cur.clear();
    };
    for (k, &(f, _)) in track.iter().enumerate() {
        if f <= 0.0 {
            close(&mut cur, &mut notes);
            continue;
        }
        if let Some(&(_, f0)) = cur.first() {
            let mut fs: Vec<f32> = cur.iter().map(|c| c.1).collect();
            fs.sort_by(|x, y| x.partial_cmp(y).unwrap());
            let ref_f = if cur.len() > 8 { fs[fs.len() / 2] } else { f0 };
            if (cents(f) - cents(ref_f)).abs() > 60.0 {
                close(&mut cur, &mut notes);
            }
        }
        cur.push((k, f));
    }
    close(&mut cur, &mut notes);

    let n = 8192usize;
    let win = hann(n);
    let df = sr as f32 / n as f32;
    let at = |k: usize| t0 + k as f64 * hop_s;
    println!("{wav}, {:.2}-{:.2} s: {} notes", t0, t1, notes.len());
    println!("  roughness: of the note's own harmonics; of what sounds in its middle; of what sounds 20-320 ms after it begins");
    println!("  start   len  note   cents  vibrato(c,Hz)  centroid  rough: own  mid  start   harmonics 1-10 (dB re the strongest)                previous note");
    let mut wsum = 0f64;
    let mut csum = 0f64;
    for (i, &(f0, f1, hz)) in notes.iter().enumerate() {
        let (on, off) = (at(f0), at(f1));
        let len = off - on;
        let m = hz_to_midi(hz);
        let near = m.round() as i32;
        let dev = 100.0 * (m - near as f32);
        wsum += len;
        csum += dev as f64 * len;
        // vibrato in the middle 60%
        let (v0, v1) = (f0 + (f1 - f0) / 5, f1 - (f1 - f0) / 5);
        let c: Vec<f32> = (v0..=v1).filter(|&k| track[k].0 > 0.0).map(|k| cents(track[k].0)).collect();
        let (depth, rate) = if c.len() > 20 {
            let w = 30usize.min(c.len() / 3);
            let trend: Vec<f32> = (0..c.len()).map(|k| {
                let (lo, hi) = (k.saturating_sub(w), (k + w).min(c.len() - 1));
                c[lo..=hi].iter().sum::<f32>() / (hi - lo + 1) as f32
            }).collect();
            let r: Vec<f32> = c.iter().zip(&trend).map(|(x, t)| x - t).collect();
            let sd = (r.iter().map(|v| v * v).sum::<f32>() / r.len() as f32).sqrt();
            let zc = r.windows(2).filter(|p| p[0].signum() != p[1].signum()).count();
            (sd, zc as f64 / 2.0 / (c.len() as f64 * hop_s))
        } else {
            (0.0, 0.0)
        };
        // spectrum over the middle of the note
        let (mid0, mid1) = (at(v0), at(v1).max(at(v0) + 0.05));
        let p = mean_power(&a, mid0, mid1, n, &win);
        let amp: Vec<f32> = (1..=10).map(|h| peak_near(&p, hz * h as f32, df, 0.03).sqrt()).collect();
        let amax = amp.iter().cloned().fold(0f32, f32::max).max(1e-12);
        let partials: Vec<(f32, f32)> = (1..=16).map(|h| (hz * h as f32, peak_near(&p, hz * h as f32, df, 0.03).sqrt())).collect();
        let lo_k = (50.0 / df) as usize;
        let hi_k = ((10000.0 / df) as usize).min(p.len() - 1);
        let centroid = (lo_k..=hi_k).map(|k| k as f32 * df * p[k]).sum::<f32>() / (lo_k..=hi_k).map(|k| p[k]).sum::<f32>().max(1e-20);
        // the previous note, 20-320 ms into this one, against this note's own fundamental
        let prev = if i > 0 {
            let ph = notes[i - 1].2;
            let after = mean_power(&a, on + 0.02, on + 0.32, n, &win);
            let before = mean_power(&a, on - 0.32, on - 0.02, n, &win);
            let lvl = |q: &[f32], f: f32| 10.0 * (peak_near(q, f, df, 0.015) + 1e-20).log10();
            format!(
                "{} {:+.0} dB re this note, {:+.0} dB since; gap {:.0} ms",
                midi_name(hz_to_midi(ph).round() as i32),
                lvl(&after, ph) - lvl(&after, hz),
                lvl(&after, ph) - lvl(&before, ph),
                (on - at(notes[i - 1].1)) * 1000.0
            )
        } else {
            String::new()
        };
        let start_p = mean_power(&a, on + 0.02, on + 0.32, n, &win);
        println!(
            "{:>7.2} {:>5.2}  {:<5} {:>+6.0}  {:>5.1} {:>4.1}  {:>8.0}  {:>10.3} {:>5.3} {:>5.3}  {}  {}",
            on, len, midi_name(near), dev, depth, rate, centroid,
            roughness(&partials), measured_roughness(&p, df), measured_roughness(&start_p, df),
            amp.iter().map(|v| format!("{:>5.0}", 20.0 * (v / amax).log10())).collect::<String>(),
            prev
        );
    }
    if wsum > 0.0 {
        let off = csum / wsum;
        println!("  tuning: {:+.0} cents from A = 440 on average (A = {:.1} Hz)", off, 440.0 * 2f64.powf(off / 1200.0));
    }
}

// ---------------------------------------------------------------- survey

const FLATS: [&str; 12] = ["C", "Db", "D", "Eb", "E", "F", "Gb", "G", "Ab", "A", "Bb", "B"];
const SHARPS: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
const MAJOR: [usize; 7] = [0, 2, 4, 5, 7, 9, 11];
/// the key signature of the major scale on each pitch class, in fifths (G flat rather than F sharp)
const FIFTHS: [i32; 12] = [0, -5, 2, -3, 4, -1, -6, 1, -4, 3, -2, 5];
// Krumhansl and Kessler's probe-tone profiles, from the tonic up
const KK_MAJOR: [f32; 12] = [6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88];
const KK_MINOR: [f32; 12] = [6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17];

/// the seven notes of the major scale on `r`, named by their key signature
fn collection(r: usize) -> String {
    let names = if FIFTHS[r] > 0 { SHARPS } else { FLATS };
    let sig = match FIFTHS[r] {
        0 => "no sharps or flats".to_string(),
        1 => "1 sharp".to_string(),
        -1 => "1 flat".to_string(),
        f if f > 0 => format!("{f} sharps"),
        f => format!("{} flats", -f),
    };
    format!("{sig} ({} major, {} minor)", names[r], names[(r + 9) % 12])
}

fn pearson(x: &[f32], y: &[f32]) -> f32 {
    let n = x.len() as f32;
    let (mx, my) = (x.iter().sum::<f32>() / n, y.iter().sum::<f32>() / n);
    let (mut sxy, mut sxx, mut syy) = (0f32, 0f32, 0f32);
    for (a, b) in x.iter().zip(y) {
        sxy += (a - mx) * (b - my);
        sxx += (a - mx) * (a - mx);
        syy += (b - my) * (b - my);
    }
    sxy / (sxx * syy).sqrt().max(1e-12)
}

/// The periods at which onsets repeat in flux[i0..i1] (5 ms frames): the autocorrelation of the
/// flux above its local mean, at tempos from 40 to 200 a minute. The best two local maxima, as
/// (beats a minute, correlation).
fn pulse(flux: &[f32], i0: usize, i1: usize) -> Vec<(f64, f32)> {
    let i1 = i1.min(flux.len());
    if i1 < i0 + 800 {
        return Vec::new();
    }
    let seg = &flux[i0..i1];
    let w = 50; // the local mean over 0.25 s on each side
    let mut pre = vec![0f64; seg.len() + 1];
    for (i, v) in seg.iter().enumerate() {
        pre[i + 1] = pre[i] + *v as f64;
    }
    let e: Vec<f32> = (0..seg.len())
        .map(|i| {
            let (lo, hi) = (i.saturating_sub(w), (i + w + 1).min(seg.len()));
            (seg[i] - ((pre[hi] - pre[lo]) / (hi - lo) as f64) as f32).max(0.0)
        })
        .collect();
    let m = e.len();
    let e0 = e.iter().map(|v| v * v).sum::<f32>().max(1e-12) / m as f32;
    let (lmin, lmax) = (60usize, 300usize); // 200 and 40 beats a minute
    let r: Vec<f32> = (lmin - 1..=lmax + 1).map(|l| e[..m - l].iter().zip(&e[l..]).map(|(a, b)| a * b).sum::<f32>() / (m - l) as f32 / e0).collect();
    let mut peaks: Vec<(f64, f32)> = Vec::new();
    for k in 1..r.len() - 1 {
        if r[k] > r[k - 1] && r[k] >= r[k + 1] {
            let den = r[k - 1] - 2.0 * r[k] + r[k + 1];
            let d = if den < -1e-9 { 0.5 * (r[k - 1] - r[k + 1]) / den } else { 0.0 };
            peaks.push((60.0 / (((lmin - 1 + k) as f64 + d as f64) * 0.005), r[k]));
        }
    }
    peaks.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap());
    peaks.truncate(2);
    peaks
}

/// A recording on its own, without its score: the notes it uses, where its bass sits, how loud,
/// bright and full it is, and how clearly it pulses, window by window.
pub fn survey(wav: &str, win_s: f64) {
    let (sr, chans, a) = mono(wav);
    let dur = a.x.len() as f64 / sr as f64;
    let n = 16384usize;
    let hop_s = 0.1;
    let hop = (sr as f64 * hop_s).round() as usize;
    let win = hann(n);
    let df = sr as f32 / n as f32;
    let frames = a.x.len() / hop;
    let top = ((10000.0 / df) as usize).min(n / 2 - 2);
    // every 0.1 s: each spectral peak gives its energy to its pitch class, between 70 Hz and
    // 2 kHz for the notes and between 40 and 200 Hz for the bass
    let (mut pitch, mut bass) = (vec![[0f32; 12]; frames], vec![[0f32; 12]; frames]);
    let (mut energy, mut low, mut cen) = (vec![0f32; frames], vec![0f32; frames], vec![0f32; frames]);
    for f in 0..frames {
        let p = power_at(&a.x, (f * hop) as isize, n, &win);
        let (mut tot, mut c) = (0f32, 0f32);
        for k in 1..=top {
            let hz = k as f32 * df;
            tot += p[k];
            c += hz * p[k];
            if hz < 200.0 {
                low[f] += p[k];
            }
            if k >= 2 && p[k] > p[k - 1] && p[k] >= p[k + 1] {
                let (l0, l1, l2) = ((p[k - 1] + 1e-30).ln(), (p[k] + 1e-30).ln(), (p[k + 1] + 1e-30).ln());
                let den = l0 - 2.0 * l1 + l2;
                let d = if den < -1e-9 { 0.5 * (l0 - l2) / den } else { 0.0 };
                let fz = (k as f32 + d) * df;
                let pc = (hz_to_midi(fz).round() as i32).rem_euclid(12) as usize;
                let e = p[k - 1] + p[k] + p[k + 1];
                if (70.0..2000.0).contains(&fz) {
                    pitch[f][pc] += e;
                }
                if (40.0..200.0).contains(&fz) {
                    bass[f][pc] += e;
                }
            }
        }
        energy[f] = tot;
        cen[f] = c / tot.max(1e-20);
    }
    let emax = energy.iter().cloned().fold(0f32, f32::max);
    let valid: Vec<bool> = energy.iter().map(|e| *e > emax * 1e-4).collect();
    // the notes' shares, each frame counting once
    let share = |f0: usize, f1: usize| -> [f32; 12] {
        let mut acc = [0f32; 12];
        let mut k = 0;
        for f in f0..f1.min(frames) {
            let s: f32 = pitch[f].iter().sum();
            if valid[f] && s > 0.0 {
                acc.iter_mut().zip(&pitch[f]).for_each(|(x, v)| *x += v / s);
                k += 1;
            }
        }
        acc.iter_mut().for_each(|x| *x /= k.max(1) as f32);
        acc
    };
    let inside = |c: &[f32; 12], r: usize| MAJOR.iter().map(|d| c[(r + d) % 12]).sum::<f32>();
    let rank = |c: &[f32; 12]| {
        let mut v: Vec<usize> = (0..12).collect();
        v.sort_by(|&x, &y| inside(c, y).partial_cmp(&inside(c, x)).unwrap());
        v
    };
    let bass_of = |f0: usize, f1: usize| -> Option<usize> {
        let mut acc = [0f32; 12];
        for f in f0..f1.min(frames) {
            if valid[f] {
                acc.iter_mut().zip(&bass[f]).for_each(|(x, v)| *x += v);
            }
        }
        (acc.iter().sum::<f32>() > 0.0).then(|| (0..12).max_by(|&x, &y| acc[x].partial_cmp(&acc[y]).unwrap()).unwrap())
    };

    let all = share(0, frames);
    let order = rank(&all);
    let best = order[0];
    let names = if FIFTHS[best] > 0 { SHARPS } else { FLATS };
    let set: Vec<usize> = MAJOR.iter().map(|d| (best + d) % 12).collect();
    println!("{wav}: {dur:.1} s");
    println!("notes (share of the pitched energy, 70 Hz-2 kHz, from spectral peaks):");
    println!("  {}", (0..12).map(|i| format!("{} {:.1}", names[i], 100.0 * all[i])).collect::<Vec<_>>().join("  "));
    println!(
        "the scale that fits best: {}, with {:.1}% inside; then {} {:.1}%, {} {:.1}%",
        collection(best),
        100.0 * inside(&all, best),
        collection(order[1]),
        100.0 * inside(&all, order[1]),
        collection(order[2]),
        100.0 * inside(&all, order[2])
    );
    let mut out: Vec<usize> = (0..12).filter(|i| !set.contains(i)).collect();
    out.sort_by(|&x, &y| all[y].partial_cmp(&all[x]).unwrap());
    println!("the notes outside it: {}", out.iter().map(|&i| format!("{} {:.1}", names[i], 100.0 * all[i])).collect::<Vec<_>>().join(", "));
    let mut keys: Vec<(String, f32)> = Vec::new();
    for t in 0..12 {
        let x: Vec<f32> = (0..12).map(|i| all[(t + i) % 12]).collect();
        keys.push((format!("{} major", names[t]), pearson(&x, &KK_MAJOR)));
        keys.push((format!("{} minor", names[t]), pearson(&x, &KK_MINOR)));
    }
    keys.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap());
    println!("the key profiles that fit best (Krumhansl-Kessler): {}", keys.iter().take(3).map(|(k, r)| format!("{k} {r:.2}")).collect::<Vec<_>>().join(", "));
    let mut hist = [0usize; 12];
    let mut nb = 0;
    for f in 0..frames {
        if valid[f] && bass[f].iter().sum::<f32>() > 0.0 {
            hist[(0..12).max_by(|&x, &y| bass[f][x].partial_cmp(&bass[f][y]).unwrap()).unwrap()] += 1;
            nb += 1;
        }
    }
    let mut hb: Vec<usize> = (0..12).collect();
    hb.sort_by(|&x, &y| hist[y].cmp(&hist[x]));
    let last = (0..frames).rev().find(|&f| valid[f]).unwrap_or(0);
    println!(
        "the bass (40-200 Hz) most often on: {}; in the last 3 s, {}",
        hb.iter().take(5).map(|&i| format!("{} {:.0}%", names[i], 100.0 * hist[i] as f64 / nb.max(1) as f64)).collect::<Vec<_>>().join(", "),
        bass_of(last.saturating_sub((3.0 / hop_s) as usize), last + 1).map_or("-", |i| names[i])
    );
    let flux = flux_envelope(&a);
    let whole = pulse(&flux, 0, flux.len());
    println!("the pulse over the whole track: {}", whole.iter().map(|(b, r)| format!("{b:.1} a minute ({r:.2})")).collect::<Vec<_>>().join(", "));

    let lc = loudness_curve(sr, &chans, 0.4, hop_s);
    println!("\nwindows of {win_s:.0} s. loudness: mean and loudest 0.4 s (LUFS); centroid (Hz); bass: energy under 200 Hz;");
    println!("inside: the notes' share inside the track's scale, with the strongest notes outside it and, when another scale fits");
    println!("this window better, that scale; bass: its strongest note; pulse: the best periods, a minute (correlation)\n");
    println!(" from  loudness   peak  centroid  bass  inside  outside           bass  pulse");
    let mut t0 = 0.0;
    while t0 < dur - 0.5 {
        let t1 = (t0 + win_s).min(dur);
        let (f0, f1) = ((t0 / hop_s) as usize, ((t1 / hop_s) as usize).min(frames));
        let ws: Vec<f64> = lc.iter().enumerate().filter(|(i, _)| { let c = *i as f64 * hop_s + 0.2; c >= t0 && c < t1 }).map(|(_, l)| *l).collect();
        let mean = if ws.is_empty() { -120.0 } else { 10.0 * (ws.iter().map(|l| 10f64.powf(l / 10.0)).sum::<f64>() / ws.len() as f64).log10() };
        let peak = ws.iter().cloned().fold(-120.0, f64::max);
        let ew: f64 = (f0..f1).map(|f| energy[f] as f64).sum();
        let bright = (f0..f1).map(|f| (cen[f] * energy[f]) as f64).sum::<f64>() / ew.max(1e-20);
        let bshare = 100.0 * (f0..f1).map(|f| low[f] as f64).sum::<f64>() / ew.max(1e-20);
        let c = share(f0, f1);
        let mut o: Vec<usize> = out.clone();
        o.sort_by(|&x, &y| c[y].partial_cmp(&c[x]).unwrap());
        let mut outside = o.iter().take(2).filter(|&&i| c[i] >= 0.01).map(|&i| format!("{} {:.0}", names[i], 100.0 * c[i])).collect::<Vec<_>>().join(" ");
        let own = rank(&c)[0];
        if own != best && inside(&c, own) > inside(&c, best) + 0.02 {
            outside.push_str(&format!(" ({})", collection(own).split(' ').take(2).collect::<Vec<_>>().join(" ")));
        }
        let pl = pulse(&flux, (t0 / 0.005) as usize, (t1 / 0.005) as usize);
        println!(
            "{:>2}:{:02}  {:>7.1}  {:>6.1}  {:>7.0}  {:>3.0}%  {:>5.1}%  {:<16}  {:<4}  {}",
            (t0 as usize) / 60,
            (t0 as usize) % 60,
            mean,
            peak,
            bright,
            bshare,
            100.0 * inside(&c, best),
            outside,
            bass_of(f0, f1).map_or("-", |i| names[i]),
            pl.iter().map(|(b, r)| format!("{b:.0} ({r:.2})")).collect::<Vec<_>>().join("  ")
        );
        t0 += win_s;
    }
}
