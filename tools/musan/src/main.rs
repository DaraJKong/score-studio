//! musan — score-aware audio analysis for the MusicXML -> MuseScore -> WAV loop.
//!
//!   musan analyze <score.musicxml> <audio.wav> <out_prefix>
//!       writes <out_prefix>-spectrogram.png, <out_prefix>-pitch.png, <out_prefix>-report.txt
//!   musan stats <a.wav> [b.wav ...]
//!       timbre/level summary, for comparing renders (e.g. Muse Sounds vs MuseScore Basic)
//!   musan mix <mix.wav> <sections.tsv> <out_prefix>
//!       loudness (LUFS) curve + labelled spectrogram + per-section table
//!   musan balance <sections.tsv> <stem.wav>[:gain_db][@section=gain_db[:ramp[:delay]] ...] [...]
//!       per-section loudness of each stem, after its gain and section rides (as mixdown plays
//!       them): its mean over the section, and its level while it plays
//!   musan onsets <audio.wav>
//!       list detected note onsets (s)
//!   musan mixdown -o out.wav [--lufs -16] [--peak -1] [--reverb rt_s:wet] stem.wav[:gain_db] ...
//!       sum stems with gains, normalise loudness under a peak ceiling; --reverb puts the sum in a
//!       hall first (off unless given; see hall.rs)
//!   musan compare <a.wav> <b.wav>
//!       residual level of b against a
//!   musan align | spectrum | bands | tone | survey
//!       a recording measured against its score, or on its own (see study.rs)

mod hall;
mod mix;
mod study;

use std::f32::consts::PI;
use std::fmt::Write as _;

// ---------------------------------------------------------------- audio

struct Audio {
    sr: u32,
    x: Vec<f32>, // mono
}

fn read_wav(path: &str) -> Audio {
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
    let x = inter.chunks(ch).map(|c| c.iter().sum::<f32>() / ch as f32).collect();
    Audio { sr: spec.sample_rate, x }
}

fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = -2.0 * PI / len as f32;
        let (wr, wi) = (ang.cos(), ang.sin());
        for start in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1.0f32, 0.0f32);
            for k in 0..len / 2 {
                let (a, b) = (start + k, start + k + len / 2);
                let tr = re[b] * cr - im[b] * ci;
                let ti = re[b] * ci + im[b] * cr;
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
                let nr = cr * wr - ci * wi;
                ci = cr * wi + ci * wr;
                cr = nr;
            }
        }
        len <<= 1;
    }
}

/// Magnitude STFT, frames centred at k*hop.
fn stft(a: &Audio, n: usize, hop: usize) -> Vec<Vec<f32>> {
    let win: Vec<f32> = (0..n).map(|i| 0.5 - 0.5 * (2.0 * PI * i as f32 / n as f32).cos()).collect();
    let frames = a.x.len() / hop;
    (0..frames)
        .map(|f| {
            let c = (f * hop) as isize - (n / 2) as isize;
            let mut re: Vec<f32> = (0..n)
                .map(|i| {
                    let k = c + i as isize;
                    if k >= 0 && (k as usize) < a.x.len() { a.x[k as usize] * win[i] } else { 0.0 }
                })
                .collect();
            let mut im = vec![0.0; n];
            fft(&mut re, &mut im);
            (0..n / 2).map(|k| (re[k] * re[k] + im[k] * im[k]).sqrt()).collect()
        })
        .collect()
}

/// YIN f0 per frame (centred at k*hop). Returns (f0 Hz or 0 if unvoiced, rms).
fn yin(a: &Audio, hop: usize, fmin: f32, fmax: f32) -> Vec<(f32, f32)> {
    let w = 1536usize;
    let tmin = (a.sr as f32 / fmax) as usize;
    let tmax = (a.sr as f32 / fmin) as usize;
    let frames = a.x.len() / hop;
    let peak_rms = {
        let mut m = 0f32;
        for f in 0..frames {
            let s = (f * hop).saturating_sub(w / 2);
            let seg = &a.x[s..(s + w).min(a.x.len())];
            let r = (seg.iter().map(|v| v * v).sum::<f32>() / seg.len().max(1) as f32).sqrt();
            m = m.max(r);
        }
        m
    };
    (0..frames)
        .map(|f| {
            let s = (f * hop).saturating_sub(w / 2);
            if s + w + tmax >= a.x.len() {
                return (0.0, 0.0);
            }
            let x = &a.x[s..s + w + tmax];
            let rms = (x[..w].iter().map(|v| v * v).sum::<f32>() / w as f32).sqrt();
            if rms < peak_rms * 0.003 {
                return (0.0, rms); // < -50 dB re loudest frame
            }
            let mut d = vec![0f32; tmax + 1];
            for tau in 1..=tmax {
                let mut acc = 0f32;
                for i in 0..w {
                    let v = x[i] - x[i + tau];
                    acc += v * v;
                }
                d[tau] = acc;
            }
            // cumulative mean normalised difference
            let mut cm = vec![1f32; tmax + 1];
            let mut run = 0f32;
            for tau in 1..=tmax {
                run += d[tau];
                cm[tau] = if run > 0.0 { d[tau] * tau as f32 / run } else { 1.0 };
            }
            let mut best = None;
            let mut tau = tmin.max(2);
            while tau < tmax {
                if cm[tau] < 0.15 {
                    while tau + 1 < tmax && cm[tau + 1] < cm[tau] {
                        tau += 1;
                    }
                    best = Some(tau);
                    break;
                }
                tau += 1;
            }
            match best {
                Some(t) => {
                    let (a0, b0, c0) = (cm[t - 1], cm[t], cm[t + 1]);
                    let den = a0 + c0 - 2.0 * b0;
                    let shift = if den.abs() > 1e-9 { 0.5 * (a0 - c0) / den } else { 0.0 };
                    (a.sr as f32 / (t as f32 + shift), rms)
                }
                None => (0.0, rms),
            }
        })
        .collect()
}

fn hz_to_midi(f: f32) -> f32 {
    69.0 + 12.0 * (f / 440.0).log2()
}
fn midi_to_hz(m: f32) -> f32 {
    440.0 * 2f32.powf((m - 69.0) / 12.0)
}
fn midi_name(m: i32) -> String {
    const N: [&str; 12] = ["C", "C#", "D", "Eb", "E", "F", "F#", "G", "G#", "A", "Bb", "B"];
    format!("{}{}", N[m.rem_euclid(12) as usize], m.div_euclid(12) - 1)
}

// ---------------------------------------------------------------- score

#[derive(Clone)]
struct Note {
    measure: String,
    midi: i32,
    on: f32,
    dur: f32,
    lyric: String,
}

struct Score {
    notes: Vec<Note>,
    bars: Vec<f32>, // bar start times
}

fn child<'a, 'i>(n: roxmltree::Node<'a, 'i>, t: &str) -> Option<roxmltree::Node<'a, 'i>> {
    n.children().find(|c| c.has_tag_name(t))
}
fn text(n: Option<roxmltree::Node>) -> String {
    n.and_then(|c| c.text()).unwrap_or("").trim().to_string()
}

fn parse_score(path: &str) -> Score {
    let txt = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let opts = roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() };
    let doc = roxmltree::Document::parse_with_options(&txt, opts).expect("bad MusicXML");
    let part = doc.descendants().find(|n| n.has_tag_name("part")).expect("no <part>");

    // pass 1: everything in divisions (staff 1, voice 1 only; first note of chords)
    struct Raw {
        measure: String,
        midi: i32,
        start: i64,
        dur: i64,
        lyric: String,
        tie_start: bool,
        tie_stop: bool,
    }
    let num = |n: Option<roxmltree::Node>| text(n).parse::<f64>().unwrap_or(0.0);
    let (mut divisions, mut transpose) = (1.0f64, 0i32);
    let mut raw: Vec<Raw> = Vec::new();
    let mut tempos: Vec<(i64, f64)> = vec![(0, 120.0)];
    let mut bar_divs = Vec::new();
    let mut mstart = 0i64;
    for m in part.children().filter(|c| c.has_tag_name("measure")) {
        bar_divs.push(mstart);
        let mnum = m.attribute("number").unwrap_or("?").to_string();
        let (mut pos, mut maxpos) = (0i64, 0i64);
        for e in m.children().filter(|c| c.is_element()) {
            match e.tag_name().name() {
                "attributes" => {
                    if let Ok(d) = text(child(e, "divisions")).parse() {
                        divisions = d;
                    }
                    if let Some(tr) = child(e, "transpose") {
                        transpose = num(child(tr, "chromatic")) as i32 + 12 * num(child(tr, "octave-change")) as i32;
                    }
                }
                "direction" | "sound" => {
                    let s = if e.has_tag_name("sound") { Some(e) } else { child(e, "sound") };
                    if let Some(tp) = s.and_then(|s| s.attribute("tempo")).and_then(|v| v.parse().ok()) {
                        let off = if e.has_tag_name("direction") { num(child(e, "offset")) as i64 } else { 0 };
                        tempos.push((mstart + pos + off, tp));
                    }
                }
                "backup" => pos -= num(child(e, "duration")) as i64,
                "forward" => pos += num(child(e, "duration")) as i64,
                "note" => {
                    if child(e, "chord").is_some() || child(e, "grace").is_some() {
                        continue;
                    }
                    let d = num(child(e, "duration")) as i64;
                    let staff = text(child(e, "staff"));
                    let voice = text(child(e, "voice"));
                    let first_voice = (staff.is_empty() || staff == "1") && (voice.is_empty() || voice == "1");
                    if let (Some(p), true) = (child(e, "pitch"), first_voice) {
                        let pc = match text(child(p, "step")).as_str() {
                            "C" => 0, "D" => 2, "E" => 4, "F" => 5, "G" => 7, "A" => 9, _ => 11,
                        };
                        let midi = (num(child(p, "octave")) as i32 + 1) * 12 + pc + num(child(p, "alter")).round() as i32 + transpose;
                        let ties: Vec<_> = e.children().filter(|c| c.has_tag_name("tie")).collect();
                        raw.push(Raw {
                            measure: mnum.clone(),
                            midi,
                            start: mstart + pos,
                            dur: d,
                            lyric: child(e, "lyric").map(|l| text(child(l, "text"))).unwrap_or_default(),
                            tie_start: ties.iter().any(|c| c.attribute("type") == Some("start")),
                            tie_stop: ties.iter().any(|c| c.attribute("type") == Some("stop")),
                        });
                    }
                    pos += d;
                }
                _ => {}
            }
            maxpos = maxpos.max(pos);
        }
        mstart += maxpos;
    }
    bar_divs.push(mstart);

    // pass 2: divisions -> seconds through the tempo map
    tempos.sort_by_key(|t| t.0);
    let to_sec = |d: i64| -> f32 {
        let (mut t, mut prev, mut bpm) = (0f64, 0i64, 120f64);
        for &(at, v) in &tempos {
            if at >= d {
                break;
            }
            t += (at - prev) as f64 / divisions * 60.0 / bpm;
            prev = at;
            bpm = v;
        }
        (t + (d - prev) as f64 / divisions * 60.0 / bpm) as f32
    };
    let mut notes: Vec<Note> = Vec::new();
    let mut tie_open = false;
    for r in &raw {
        let (on, off) = (to_sec(r.start), to_sec(r.start + r.dur));
        if r.tie_stop && tie_open && notes.last().map(|n| n.midi) == Some(r.midi) {
            let last = notes.last_mut().unwrap();
            last.dur = off - last.on;
        } else {
            notes.push(Note { measure: r.measure.clone(), midi: r.midi, on, dur: off - on, lyric: r.lyric.clone() });
        }
        tie_open = r.tie_start;
    }
    Score { notes, bars: bar_divs.iter().map(|&d| to_sec(d)).collect() }
}

// ---------------------------------------------------------------- images

fn save_png(path: &str, w: usize, h: usize, rgb: &[u8]) {
    let f = std::fs::File::create(path).unwrap();
    let mut enc = png::Encoder::new(std::io::BufWriter::new(f), w as u32, h as u32);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().unwrap().write_image_data(rgb).unwrap();
}

/// Approximate "inferno" colormap, v in 0..1.
fn cmap(v: f32) -> [u8; 3] {
    const S: [[f32; 3]; 6] = [
        [0.0, 0.0, 4.0], [40.0, 11.0, 84.0], [101.0, 21.0, 110.0],
        [188.0, 55.0, 84.0], [249.0, 142.0, 9.0], [252.0, 255.0, 164.0],
    ];
    let v = v.clamp(0.0, 1.0) * 5.0;
    let i = (v as usize).min(4);
    let f = v - i as f32;
    let c = |k: usize| (S[i][k] * (1.0 - f) + S[i + 1][k] * f) as u8;
    [c(0), c(1), c(2)]
}

struct Canvas {
    w: usize,
    h: usize,
    px: Vec<u8>,
}
impl Canvas {
    fn new(w: usize, h: usize, bg: [u8; 3]) -> Self {
        Canvas { w, h, px: bg.iter().copied().cycle().take(w * h * 3).collect() }
    }
    fn blend(&mut self, x: isize, y: isize, c: [u8; 3], a: f32) {
        if x < 0 || y < 0 || x as usize >= self.w || y as usize >= self.h {
            return;
        }
        let i = (y as usize * self.w + x as usize) * 3;
        for k in 0..3 {
            self.px[i + k] = (self.px[i + k] as f32 * (1.0 - a) + c[k] as f32 * a) as u8;
        }
    }
    fn rect(&mut self, x0: isize, y0: isize, x1: isize, y1: isize, c: [u8; 3], a: f32) {
        for y in y0..=y1 {
            for x in x0..=x1 {
                self.blend(x, y, c, a);
            }
        }
    }
}

// ---------------------------------------------------------------- analysis

const HOP_S: f32 = 0.01; // 10 ms analysis hop

fn expected_midi_at(score: &Score, t: f32) -> Option<i32> {
    score.notes.iter().find(|n| t >= n.on && t < n.on + n.dur).map(|n| n.midi)
}

fn median(v: &mut [f32]) -> Option<f32> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    Some(v[v.len() / 2])
}

fn analyze(score_path: &str, wav_path: &str, out: &str) {
    let score = parse_score(score_path);
    let a = read_wav(wav_path);
    let sr = a.sr as f32;
    let dur = a.x.len() as f32 / sr;
    let hop = (sr * HOP_S) as usize;
    let mut rep = String::new();
    let _ = writeln!(rep, "musan analyze\n  score: {score_path}\n  audio: {wav_path}");
    let score_end = score.bars.last().copied().unwrap_or(0.0);
    let _ = writeln!(
        rep,
        "  audio length {:.2} s, score length {:.2} s ({} notes, {} bars); tail after score {:.2} s",
        dur, score_end, score.notes.len(), score.bars.len() - 1, dur - score_end
    );

    // pitch track
    let lo = score.notes.iter().map(|n| n.midi).min().unwrap_or(60);
    let hi = score.notes.iter().map(|n| n.midi).max().unwrap_or(72);
    let f0 = yin(&a, hop, midi_to_hz(lo as f32 - 7.0).max(50.0), midi_to_hz(hi as f32 + 7.0));
    let fmidi: Vec<Option<f32>> = f0.iter().map(|&(f, _)| (f > 0.0).then(|| hz_to_midi(f))).collect();

    // global offset: maximise frames whose f0 lies within 50 c of the score pitch
    let (mut best_off, mut best_hits) = (0.0f32, 0usize);
    for k in -50..=150 {
        let off = k as f32 * HOP_S;
        let hits = fmidi
            .iter()
            .enumerate()
            .filter(|(i, m)| {
                m.zip(expected_midi_at(&score, *i as f32 * HOP_S - off))
                    .map_or(false, |(m, e)| (m - e as f32).abs() < 0.5)
            })
            .count();
        if hits > best_hits {
            best_hits = hits;
            best_off = off;
        }
    }
    let voiced = fmidi.iter().filter(|m| m.is_some()).count();
    let in_score = fmidi.iter().enumerate()
        .filter(|(i, _)| expected_midi_at(&score, *i as f32 * HOP_S - best_off).is_some()).count();
    let _ = writeln!(
        rep,
        "  best global offset audio-vs-score: {:+.0} ms; frames on target (±50c): {}/{} in-score frames ({:.0}%), voiced frames total {}",
        best_off * 1000.0, best_hits, in_score, 100.0 * best_hits as f32 / in_score.max(1) as f32, voiced
    );

    // spectral-flux onsets
    let spec = stft(&a, 2048, hop);
    let mut flux = vec![0f32; spec.len()];
    for i in 1..spec.len() {
        flux[i] = spec[i].iter().zip(&spec[i - 1]).take(512)
            .map(|(c, p)| ((1.0 + 100.0 * c).ln() - (1.0 + 100.0 * p).ln()).max(0.0)).sum();
    }
    let mut onsets = Vec::new();
    for i in 3..flux.len().saturating_sub(3) {
        let local: f32 = flux[i.saturating_sub(20)..(i + 20).min(flux.len())].iter().sum::<f32>() / 40.0;
        if flux[i] > local * 1.5 + 1.0 && (i - 3..=i + 3).all(|j| flux[j] <= flux[i]) {
            onsets.push(i as f32 * HOP_S);
        }
    }

    let _ = writeln!(rep, "\nper note (times in score frame; audio time = score time {:+.0} ms)", best_off * 1000.0);
    let _ = writeln!(rep, "  #  bar  note  lyric     on(s)  dur   sung    dev(c)  vib±c  voiced  arrive(ms)  flux-onset(ms)");
    let (mut devs, mut arrivals, mut misses) = (Vec::new(), Vec::new(), 0);
    for (i, n) in score.notes.iter().enumerate() {
        let on = n.on + best_off;
        let frame = |t: f32| ((t / HOP_S).round().max(0.0) as usize).min(fmidi.len().saturating_sub(1));
        let (s, e) = (frame(on + 0.25 * n.dur), frame(on + 0.85 * n.dur));
        let mut vals: Vec<f32> = fmidi[s..e.max(s + 1)].iter().flatten().copied().collect();
        let vf = vals.len() as f32 / (e.max(s + 1) - s) as f32;
        let med = median(&mut vals);
        let vib = med.map(|m| {
            // ignore octave/outlier frames (>1 semitone off the median) so they don't swamp the spread
            let near: Vec<f32> = vals.iter().copied().filter(|v| (v - m).abs() < 1.0).collect();
            (near.iter().map(|v| (v - m) * (v - m)).sum::<f32>() / near.len().max(1) as f32).sqrt() * 100.0
        });
        // pitch arrival: first frame from on-300ms where f0 is within 50c of target for 3 frames
        let mut arrive = None;
        let start = frame((on - 0.3).max(if i > 0 { score.notes[i - 1].on + best_off + 0.5 * score.notes[i - 1].dur } else { 0.0 }));
        for j in start..frame(on + 0.6 * n.dur) {
            if (j..j + 3).all(|k| fmidi.get(k).copied().flatten().map_or(false, |m| (m - n.midi as f32).abs() < 0.5)) {
                arrive = Some(j as f32 * HOP_S - on);
                break;
            }
        }
        let flux_on = onsets.iter().map(|&o| o - on).filter(|d| d.abs() < 0.2)
            .min_by(|a, b| a.abs().partial_cmp(&b.abs()).unwrap());
        let sung = med.map_or("--".into(), |m| midi_name(m.round() as i32));
        let dev = med.map(|m| (m - n.midi as f32) * 100.0);
        if let Some(d) = dev { devs.push(d) }
        match arrive { Some(t) => arrivals.push(t), None => misses += 1 }
        let fmt = |o: Option<f32>, k: f32| o.map_or("   --".into(), |v| format!("{:+5.0}", v * k));
        let flag = if dev.map_or(true, |d| d.abs() > 50.0) || arrive.is_none() { "  <-- check" } else { "" };
        let _ = writeln!(
            rep,
            "{:3}  {:>3}  {:<4}  {:<8} {:6.2} {:5.2}  {:<5} {}  {}  {:5.0}%  {}       {}{}",
            i + 1, n.measure, midi_name(n.midi), n.lyric.chars().take(8).collect::<String>(), n.on, n.dur,
            sung, fmt(dev, 1.0), med.and(vib).map_or("  --".into(), |v| format!("{:4.0}", v)), vf * 100.0,
            fmt(arrive, 1000.0), fmt(flux_on, 1000.0), flag
        );
    }
    let mean = |v: &[f32]| v.iter().sum::<f32>() / v.len().max(1) as f32;
    let _ = writeln!(
        rep,
        "\nsummary: median-pitch deviation mean {:+.1} c, mean |dev| {:.1} c, worst {:+.0} c; notes with no pitch arrival: {}; mean arrival {:+.0} ms; flux onsets detected {}",
        mean(&devs), mean(&devs.iter().map(|d| d.abs()).collect::<Vec<_>>()),
        devs.iter().copied().fold(0f32, |a, b| if b.abs() > a.abs() { b } else { a }),
        misses, mean(&arrivals) * 1000.0, onsets.len()
    );

    // ---- spectrogram PNG (log-frequency 50 Hz..10 kHz), with score fundamentals overlaid
    let (w, h) = (spec.len().min(3000), 600usize);
    let (fmin, fmax) = (50f32, 10000f32);
    let maxmag = spec.iter().flat_map(|c| c.iter()).fold(1e-9f32, |a, &b| a.max(b));
    let nbins = spec[0].len();
    let mut cv = Canvas::new(w, h, [0, 0, 0]);
    let col_of = |x: usize| x * spec.len() / w;
    let row_freq = |y: f32| fmin * (fmax / fmin).powf(1.0 - y / h as f32);
    let freq_row = |f: f32| ((1.0 - (f / fmin).ln() / (fmax / fmin).ln()) * h as f32) as isize;
    for x in 0..w {
        let c = &spec[col_of(x)];
        for y in 0..h {
            let (fa, fb) = (row_freq(y as f32 + 0.5), row_freq(y as f32 - 0.5));
            let (ba, bb) = ((fa / sr * 2048.0) as usize, ((fb / sr * 2048.0) as usize).min(nbins - 1));
            let m = c[ba.min(nbins - 1)..=bb.max(ba).min(nbins - 1)].iter().fold(0f32, |a, &b| a.max(b));
            let db = 20.0 * (m / maxmag).max(1e-6).log10();
            let px = cmap((db + 80.0) / 80.0);
            cv.rect(x as isize, y as isize, x as isize, y as isize, px, 1.0);
        }
    }
    let tx = |t: f32| (t / dur * w as f32) as isize;
    for oct in 1..9 {
        let y = freq_row(midi_to_hz((oct * 12 + 12) as f32)); // C1..C8
        cv.rect(0, y, w as isize, y, [90, 90, 90], 0.6);
    }
    for &b in &score.bars {
        let x = tx(b + best_off);
        cv.rect(x, 0, x, h as isize, [120, 120, 120], 0.5);
    }
    for n in &score.notes {
        let y = freq_row(midi_to_hz(n.midi as f32));
        cv.rect(tx(n.on + best_off), y - 1, tx(n.on + n.dur + best_off) - 2, y + 1, [0, 255, 140], 0.55);
    }
    save_png(&format!("{out}-spectrogram.png"), w, h, &cv.px);

    // ---- pitch-roll PNG: score notes (grey boxes) vs detected f0 (red)
    let (plo, phi) = (lo - 4, hi + 4);
    let row_h = 24usize;
    let ph = (phi - plo) as usize * row_h;
    let mut pv = Canvas::new(w, ph, [250, 250, 250]);
    let my = |m: f32| ((phi as f32 - m) * row_h as f32) as isize;
    for m in plo..=phi {
        let y = my(m as f32 + 0.5);
        let black = matches!(m.rem_euclid(12), 1 | 3 | 6 | 8 | 10);
        if black { pv.rect(0, y, w as isize, y + row_h as isize - 1, [232, 232, 236], 1.0) }
        if m.rem_euclid(12) == 0 { pv.rect(0, y + row_h as isize - 1, w as isize, y + row_h as isize - 1, [150, 150, 200], 1.0) }
    }
    for &b in &score.bars {
        let x = tx(b + best_off);
        pv.rect(x, 0, x, ph as isize, [170, 170, 170], 1.0);
    }
    for n in &score.notes {
        let y = my(n.midi as f32);
        pv.rect(tx(n.on + best_off) + 1, y - (row_h as isize) / 2 + 3, tx(n.on + n.dur + best_off) - 2, y + (row_h as isize) / 2 - 3, [120, 120, 130], 0.45);
    }
    for (i, m) in fmidi.iter().enumerate() {
        if let Some(m) = m {
            let x = (i as f32 * HOP_S / dur * w as f32) as isize;
            let y = my(*m);
            pv.rect(x - 1, y - 1, x + 1, y + 1, [220, 30, 40], 0.9);
        }
    }
    for &o in &onsets {
        let x = tx(o);
        pv.rect(x, ph as isize - 12, x, ph as isize, [30, 90, 220], 1.0);
    }
    save_png(&format!("{out}-pitch.png"), w, ph, &pv.px);

    let _ = writeln!(
        rep,
        "\nimages: {out}-spectrogram.png (log f 50 Hz-10 kHz, -80..0 dB, green = score fundamentals, grey = bars, C-lines)\n        {out}-pitch.png (grey = score notes, red = detected f0, blue ticks = flux onsets; rows = semitones {}..{})",
        midi_name(plo), midi_name(phi)
    );
    std::fs::write(format!("{out}-report.txt"), &rep).unwrap();
    print!("{rep}");
}

fn stats(paths: &[String]) {
    println!("{:<40} {:>7} {:>8} {:>8} {:>10} {:>8} {:>8}", "file", "len s", "peak dB", "rms dB", "centroid", ">3k %", "<150 %");
    for p in paths {
        let a = read_wav(p);
        let spec = stft(&a, 4096, 2048);
        let peak = a.x.iter().fold(0f32, |m, v| m.max(v.abs()));
        let rms = (a.x.iter().map(|v| v * v).sum::<f32>() / a.x.len() as f32).sqrt();
        let (mut num, mut den, mut hi, mut lo) = (0f64, 0f64, 0f64, 0f64);
        for c in &spec {
            for (k, m) in c.iter().enumerate() {
                let f = k as f64 * a.sr as f64 / 4096.0;
                let e = (*m as f64).powi(2);
                num += f * e;
                den += e;
                if f > 3000.0 { hi += e }
                if f < 150.0 { lo += e }
            }
        }
        println!(
            "{:<40} {:7.2} {:8.1} {:8.1} {:8.0}Hz {:8.2} {:8.2}",
            p, a.x.len() as f32 / a.sr as f32, 20.0 * peak.log10(), 20.0 * rms.log10(),
            num / den, 100.0 * hi / den, 100.0 * lo / den
        );
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("analyze") if args.len() == 5 => analyze(&args[2], &args[3], &args[4]),
        Some("stats") if args.len() > 2 => stats(&args[2..]),
        Some("mix") if args.len() == 5 => mix::mix(&args[2], &args[3], &args[4]),
        Some("balance") if args.len() > 3 => mix::balance(&args[2], &args[3..]),
        Some("onsets") if args.len() == 3 => mix::onsets(&args[2]),
        Some("mixdown") => mix::mixdown(&args[2..]),
        Some("compare") if args.len() == 4 => mix::compare(&args[2], &args[3]),
        Some("transitions") if args.len() == 4 => mix::transitions(&args[2], &args[3]),
        Some("profile") if args.len() == 3 && args[2] == "--header" => println!("{}", mix::PROFILE_HEAD),
        Some("profile") if args.len() == 4 => mix::profile(&args[2], &args[3]),
        Some("segments") if args.len() == 6 || args.len() == 7 => mix::segments(&args[2], args[3].parse().expect("period"), args[4].parse().expect("length"), args[5].parse().expect("count"), args.get(6).map_or(0.0, |s| s.parse().expect("start"))),
        Some("align") if args.len() == 5 => study::align(&args[2], &args[3], &args[4]),
        Some("spectrum") if args.len() >= 6 => {
            let marks: Vec<f64> = args[6..].iter().map(|s| s.parse().expect("mark")).collect();
            study::spectrum(&args[2], args[3].parse().expect("from"), args[4].parse().expect("to"), &args[5], &marks)
        }
        Some("bands") if args.len() >= 4 => {
            let times: Vec<f64> = args[3..].iter().map(|s| s.parse().expect("time")).collect();
            study::bands(&args[2], &times)
        }
        Some("tone") if args.len() == 5 => study::tone(&args[2], args[3].parse().expect("from"), args[4].parse().expect("to")),
        Some("survey") if args.len() == 3 || args.len() == 4 => study::survey(&args[2], args.get(3).map_or(10.0, |s| s.parse().expect("window"))),
        _ => {
            eprintln!("usage:\n  musan analyze <score.musicxml> <audio.wav> <out_prefix>\n  musan stats <a.wav> [b.wav ...]\n  musan mix <mix.wav> <sections.tsv> <out_prefix>\n  musan balance <sections.tsv> <stem.wav>[:gain][@section=gain[:ramp[:delay]]...] [...]\n  musan onsets <audio.wav>\n  musan mixdown -o <out.wav> [--lufs N] [--peak N] [--sections s.tsv] [--master ...] [--level ratio] [--limit] [--reverb rt_s:wet] <stem.wav>[:gain][@section=gain[:ramp[:delay]]...] [...]\n  musan transitions <mix.wav> <sections.tsv>\n  musan profile --header | musan profile <name> <audio.wav>\n  musan segments <audio.wav> <period_s> <length_s> <count> [start_s]\n  musan align <score.musicxml> <audio.wav> <out_prefix>\n  musan spectrum <audio.wav> <from_s> <to_s> <out.png> [mark_s ...]\n  musan bands <audio.wav> <t_s> [t_s ...]\n  musan tone <audio.wav> <from_s> <to_s>\n  musan survey <audio.wav> [window_s]");
            std::process::exit(2);
        }
    }
}
