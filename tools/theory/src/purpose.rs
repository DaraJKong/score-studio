//! Every line's reason to be. A part earns its place by doing something a listener can hear that
//! no other part already does: a line, a colour, a rhythm, a register. A doubling is a choice (of
//! weight or colour). A part that only doubles, or that the mix covers wherever it plays, changes
//! nothing; it should go, or be given a job. The stated reasons come from the plan
//! (`<base>.purpose.tsv`: "part  reason").

use crate::audio;
use crate::xml::Score;
use std::collections::HashMap;

pub struct Line {
    pub part: usize,
    pub reason: Option<String>,
    pub secs: f64,                    // time it sounds
    pub doubled: f64,                 // share of that time doubled by another part (same pitch class, onset and length)
    pub partners: Vec<(usize, f64)>,  // who doubles it, by share of its time
    pub heard: Option<f64>,           // median dB of it against everything else in its own band
    pub covered: Option<(usize, usize)>, // bars more than 15 dB under the rest of its band, of the bars it plays
}

pub fn load_reasons(path: Option<&str>) -> HashMap<String, String> {
    let mut m = HashMap::new();
    if let Some(t) = path.and_then(|p| std::fs::read_to_string(p).ok()) {
        for l in t.lines() {
            if l.trim_start().starts_with('#') {
                continue;
            }
            if let Some((id, why)) = l.split_once('\t') {
                if !why.trim().is_empty() {
                    m.insert(id.trim().to_string(), why.trim().to_string());
                }
            }
        }
    }
    m
}

pub fn lines(sc: &Score, label: &dyn Fn(usize) -> String, reasons: &HashMap<String, String>, stems: Option<&str>, gains: &dyn Fn(usize) -> Vec<f64>) -> Vec<Line> {
    let np = sc.parts.len();
    let nb = sc.measures.len();
    // notes by onset (in 1/48 quarters) to find doublings quickly
    let mut at: HashMap<i64, Vec<usize>> = HashMap::new();
    for (i, n) in sc.notes.iter().enumerate() {
        if !n.unpitched {
            at.entry((n.start * 48.0).round() as i64).or_default().push(i);
        }
    }
    let mut out: Vec<Line> = (0..np).map(|p| Line { part: p, reason: reasons.get(&label(p)).cloned(), secs: 0.0, doubled: 0.0, partners: Vec::new(), heard: None, covered: None }).collect();
    let mut with: Vec<HashMap<usize, f64>> = vec![HashMap::new(); np];
    for n in sc.notes.iter().filter(|n| !n.unpitched) {
        let d = n.t1 - n.t0;
        out[n.part].secs += d;
        let mut by: Vec<usize> = at
            .get(&((n.start * 48.0).round() as i64))
            .map(|v| v.iter().map(|&j| &sc.notes[j]).filter(|m| m.part != n.part && m.pc() == n.pc() && (m.end() - n.end()).abs() < 0.26).map(|m| m.part).collect())
            .unwrap_or_default();
        by.sort();
        by.dedup();
        if !by.is_empty() {
            out[n.part].doubled += d;
        }
        for q in by {
            *with[n.part].entry(q).or_default() += d;
        }
    }
    for p in 0..np {
        let s = out[p].secs.max(1e-9);
        out[p].doubled /= s;
        let mut v: Vec<(usize, f64)> = with[p].iter().map(|(&q, &d)| (q, d / s)).collect();
        // ties in score order: the map's own order changes from run to run
        v.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap().then(a.0.cmp(&b.0)));
        out[p].partners = v;
    }
    // how much of each part reaches the ear: its energy against all the others in its own band
    if let Some(dir) = stems {
        let spectra: Vec<Option<Vec<[f64; audio::NBANDS]>>> = (0..np).map(|p| audio::bar_spectra(sc, &format!("{dir}/{}.wav", label(p)), &gains(p))).collect();
        if spectra.iter().any(|s| s.is_some()) {
            for p in 0..np {
                let Some(mine) = &spectra[p] else { continue };
                let mut ratios = Vec::new();
                for b in 0..nb {
                    let notes: Vec<&crate::xml::Note> = sc.notes.iter().filter(|n| n.part == p && n.bar == b).collect();
                    if notes.is_empty() {
                        continue;
                    }
                    let (lo, hi) = if notes.iter().all(|n| n.unpitched) {
                        (40.0, 8000.0)
                    } else {
                        let f = |m: i32| 440.0 * 2f64.powf((m - 69) as f64 / 12.0);
                        let lo = notes.iter().filter(|n| !n.unpitched).map(|n| f(n.midi)).fold(f64::MAX, f64::min);
                        let hi = notes.iter().filter(|n| !n.unpitched).map(|n| f(n.midi)).fold(0.0, f64::max);
                        (lo * 0.94, hi * 2.0 * 1.06)
                    };
                    let e = audio::band_sum(&mine[b], lo, hi);
                    let o: f64 = (0..np).filter(|&q| q != p).filter_map(|q| spectra[q].as_ref()).map(|s| audio::band_sum(&s[b], lo, hi)).sum();
                    if e > 0.0 && o > 0.0 {
                        ratios.push(10.0 * (e / o).log10());
                    }
                }
                if !ratios.is_empty() {
                    let covered = ratios.iter().filter(|&&r| r < -15.0).count();
                    let mut s = ratios.clone();
                    s.sort_by(|a, b| a.partial_cmp(b).unwrap());
                    out[p].heard = Some(s[s.len() / 2]);
                    out[p].covered = Some((covered, ratios.len()));
                }
            }
        }
    }
    out
}
