//! Melodic journeys. A melody leaves home (the tonic), travels to its peaks, the highest note and
//! the lowest, and comes back. Each phrase of a melody part is read as such a trip, measured from
//! the local tonic in the part's own register. Across the piece: the melody's ceiling, each new
//! highest note and how long the climb stalls between them, and a chart of the melody's register
//! over time.

use crate::form::Section;
use crate::inst::midi_name;
use crate::lines::{Lane, Role};
use crate::xml::{self, Score};

pub struct Phrase {
    pub part: usize,
    pub notes: Vec<usize>, // in time order
    pub tonic: i32,        // pitch class of the local tonic where the phrase ends
    pub minor: bool,
    pub home: i32, // that tonic in the part's own register (midi)
}

impl Phrase {
    pub fn t0(&self, sc: &Score) -> f64 {
        sc.notes[self.notes[0]].t0
    }
    pub fn t1(&self, sc: &Score) -> f64 {
        sc.notes[*self.notes.last().unwrap()].t1
    }
    pub fn hi(&self, sc: &Score) -> usize {
        // the first note at the peak
        let top = self.notes.iter().map(|&i| sc.notes[i].midi).max().unwrap();
        *self.notes.iter().find(|&&i| sc.notes[i].midi == top).unwrap()
    }
    pub fn lo(&self, sc: &Score) -> i32 {
        self.notes.iter().map(|&i| sc.notes[i].midi).min().unwrap()
    }
    /// seconds spent within a minor third of the phrase's peak: how long it stays high
    pub fn near_peak(&self, sc: &Score) -> f64 {
        let top = sc.notes[self.hi(sc)].midi;
        self.notes.iter().map(|&i| &sc.notes[i]).filter(|n| n.midi >= top - 3).map(|n| n.t1 - n.t0).sum()
    }
}

/// the scale degree of a note above the tonic
pub fn degree(midi: i32, tonic: i32, minor: bool) -> &'static str {
    const MAJ: [&str; 12] = ["1", "♭2", "2", "♭3", "3", "4", "♯4", "5", "♭6", "6", "♭7", "7"];
    const MIN: [&str; 12] = ["1", "♭2", "2", "3", "♯3", "4", "♭5", "5", "6", "♯6", "7", "♯7"];
    let d = (midi - tonic).rem_euclid(12) as usize;
    if minor {
        MIN[d]
    } else {
        MAJ[d]
    }
}

/// home (the tonic), stable (the tonic chord's third or fifth) or open
pub fn ending(midi: i32, tonic: i32, minor: bool) -> &'static str {
    match ((midi - tonic).rem_euclid(12), minor) {
        (0, _) => "home",
        (4, false) | (3, true) | (7, _) => "stable",
        _ => "open",
    }
}

/// the melody parts' phrases: the top line of each melody lane, broken at rests of 0.4 s or more,
/// at breath marks and wherever the part stops being the melody. A part's home is the tonic its
/// phrases come back to most often, or else the tonic at or below the middle of its register.
pub fn phrases(sc: &Score, lanes: &[Lane], role: &dyn Fn(usize) -> Role, keys: &[(i32, bool)]) -> Vec<Phrase> {
    let mut out: Vec<Phrase> = Vec::new();
    for lane in lanes.iter().filter(|l| l.rank == 0) {
        let mel: Vec<usize> = lane.notes.iter().copied().filter(|&i| role(i) == Role::Melody).collect();
        if mel.is_empty() {
            continue;
        }
        // the part's own register: the duration-weighted median of its melody notes
        let mut w: Vec<(i32, f64)> = mel.iter().map(|&i| (sc.notes[i].midi, sc.notes[i].t1 - sc.notes[i].t0)).collect();
        w.sort_by_key(|x| x.0);
        let total: f64 = w.iter().map(|x| x.1).sum();
        let (mut acc, mut median) = (0.0, w[0].0);
        for (m, d) in &w {
            acc += d;
            if acc >= total / 2.0 {
                median = *m;
                break;
            }
        }
        let mut flush = |cur: &mut Vec<usize>| {
            if cur.len() >= 2 {
                let last = &sc.notes[*cur.last().unwrap()];
                let (tonic, minor) = keys[last.bar];
                let home = median - (median - tonic).rem_euclid(12);
                out.push(Phrase { part: lane.part, notes: std::mem::take(cur), tonic, minor, home });
            }
            cur.clear();
        };
        let mut cur: Vec<usize> = Vec::new();
        for &i in &lane.notes {
            if role(i) != Role::Melody {
                flush(&mut cur);
                continue;
            }
            if let Some(&p) = cur.last() {
                let (a, b) = (&sc.notes[p], &sc.notes[i]);
                if b.t0 - a.t1 >= 0.4 || a.arts & xml::BREATH != 0 {
                    flush(&mut cur);
                }
            }
            cur.push(i);
        }
        flush(&mut cur);
    }
    // home where the phrases come back: per part and tonic, the octave they end on most often
    let mut ends: std::collections::HashMap<(usize, i32), std::collections::HashMap<i32, usize>> = std::collections::HashMap::new();
    for p in &out {
        let m = sc.notes[*p.notes.last().unwrap()].midi;
        if (m - p.tonic).rem_euclid(12) == 0 {
            *ends.entry((p.part, p.tonic)).or_default().entry(m).or_default() += 1;
        }
    }
    for p in out.iter_mut() {
        if let Some(c) = ends.get(&(p.part, p.tonic)) {
            p.home = c.iter().max_by_key(|(m, k)| (**k, -**m)).map(|(m, _)| *m).unwrap();
        }
    }
    out.sort_by(|a, b| a.t0(sc).partial_cmp(&b.t0(sc)).unwrap().then(a.part.cmp(&b.part)));
    out
}

/// the melody's ceiling: the first phrase's peak, then each new highest note, in time order
pub fn climb(sc: &Score, phrases: &[Phrase]) -> Vec<usize> {
    let Some(first) = phrases.first() else { return Vec::new() };
    let mut out = vec![first.hi(sc)];
    let mut all: Vec<usize> = phrases[1..].iter().flat_map(|p| p.notes.iter().copied()).collect();
    all.sort_by(|&a, &b| sc.notes[a].t0.partial_cmp(&sc.notes[b].t0).unwrap());
    for i in all {
        if sc.notes[i].midi > sc.notes[*out.last().unwrap()].midi {
            out.push(i);
        }
    }
    out
}

/// SVG: the melody's notes over time, one colour per part, with the home tonic of each section
/// dashed, each phrase's peak dotted, and the section lines
pub fn chart(sc: &Score, phrases: &[Phrase], secs: &[Section], keys: &[(i32, bool)], label: &dyn Fn(usize) -> String, path: &str) {
    if phrases.is_empty() {
        return;
    }
    let (w, h, l, r, t, b) = (1200.0, 420.0, 50.0, 20.0, 70.0, 40.0);
    let total = sc.total_secs().max(1.0);
    let notes: Vec<usize> = phrases.iter().flat_map(|p| p.notes.iter().copied()).collect();
    let lo = notes.iter().map(|&i| sc.notes[i].midi).min().unwrap() - 2;
    let hi = notes.iter().map(|&i| sc.notes[i].midi).max().unwrap() + 2;
    let x = |s: f64| l + (w - l - r) * s / total;
    let y = |m: f64| t + (h - t - b) * (1.0 - (m - lo as f64) / (hi - lo) as f64);
    let mut s = format!("<svg xmlns='http://www.w3.org/2000/svg' width='{w}' height='{h}' font-family='sans-serif' font-size='11'>\n<rect width='100%' height='100%' fill='white'/>\n");
    // octave lines at every C, labelled
    for m in lo..=hi {
        if m.rem_euclid(12) == 0 {
            s += &format!("<line x1='{l}' y1='{:.1}' x2='{}' y2='{:.1}' stroke='#eee'/><text x='{}' y='{:.1}' fill='#999' text-anchor='end'>{}</text>\n", y(m as f64), w - r, y(m as f64), l - 6.0, y(m as f64) + 4.0, midi_name(m));
        }
    }
    for sec in secs {
        let (x0, x1) = (x(sc.measures[sec.bar0].t0), x(sc.measures[sec.bar1.saturating_sub(1).max(sec.bar0)].t1));
        s += &format!("<line x1='{x0:.1}' y1='{t}' x2='{x0:.1}' y2='{}' stroke='#bbb'/><text x='{:.1}' y='{}' fill='#555' transform='rotate(-30 {:.1} {})'>{}</text>\n", h - b, x0 + 2.0, t - 4.0, x0 + 2.0, t - 4.0, sec.name);
        // home: the section's tonic, dashed at every octave in range
        let (tonic, _) = keys[sec.bar0];
        for m in lo..=hi {
            if (m - tonic).rem_euclid(12) == 0 {
                s += &format!("<line x1='{x0:.1}' y1='{:.1}' x2='{x1:.1}' y2='{:.1}' stroke='#2e8b57' stroke-dasharray='5,4' stroke-width='1'/><text x='{:.1}' y='{:.1}' fill='#2e8b57' font-size='9'>{}</text>\n", y(m as f64), y(m as f64), x0 + 3.0, y(m as f64) - 3.0, midi_name(m));
            }
        }
    }
    const COLOURS: [&str; 6] = ["#c0392b", "#2c6fbb", "#8e44ad", "#d35400", "#16a085", "#7f8c8d"];
    let mut parts: Vec<usize> = phrases.iter().map(|p| p.part).collect();
    parts.sort();
    parts.dedup();
    let colour = |p: usize| COLOURS[parts.iter().position(|&q| q == p).unwrap_or(0) % COLOURS.len()];
    for ph in phrases {
        let c = colour(ph.part);
        let mut pts = String::new();
        for &i in &ph.notes {
            let n = &sc.notes[i];
            pts += &format!("{:.1},{:.1} {:.1},{:.1} ", x(n.t0), y(n.midi as f64), x(n.t1), y(n.midi as f64));
        }
        s += &format!("<polyline points='{pts}' fill='none' stroke='{c}' stroke-width='2.5' stroke-opacity='0.8'/>\n");
        let p = &sc.notes[ph.hi(sc)];
        s += &format!("<circle cx='{:.1}' cy='{:.1}' r='3' fill='{c}'/>\n", x(p.t0), y(p.midi as f64));
    }
    if let Some(&top) = climb(sc, phrases).last() {
        let n = &sc.notes[top];
        s += &format!("<text x='{:.1}' y='{:.1}' fill='#333' text-anchor='middle'>{} at {}:{:02}</text>\n", x(n.t0), y(n.midi as f64) - 8.0, midi_name(n.midi), (n.t0 / 60.0) as u32, (n.t0 % 60.0) as u32);
    }
    let mut tm = 0.0;
    while tm <= total {
        s += &format!("<text x='{:.1}' y='{}' fill='#333'>{}:{:02}</text>\n", x(tm) - 12.0, h - b + 16.0, (tm / 60.0) as u32, (tm % 60.0) as u32);
        tm += 30.0;
    }
    let mut lx = l;
    for &p in &parts {
        s += &format!("<rect x='{lx:.1}' y='{}' width='14' height='4' fill='{}'/><text x='{:.1}' y='{}' fill='#333'>{}</text>\n", h - 12.0, colour(p), lx + 18.0, h - 8.0, label(p));
        lx += 80.0;
    }
    s += &format!("<text x='{lx:.1}' y='{}' fill='#2e8b57'>home: the local tonic, dashed</text>\n</svg>\n", h - 8.0);
    let _ = std::fs::write(path, s);
}
