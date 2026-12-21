//! Motifs: how a melody's ideas come back and change.
//!
//! The melody is one line: at each moment the highest note of the parts the roles mark melody (a
//! part's top voice), through every hand-over from one instrument to another. Its phrases break at
//! rests of 0.4 s or more, at breaths, at section boundaries, and after a long note that ends a
//! phrase of five notes or more. Each phrase is cut into overlapping cells of four notes: three
//! steps of the scale and three note lengths. A cell comes back when a later one has the same
//! steps and rhythm (repeated, an octave away, or at another pitch: transposed, or a sequence
//! within one phrase), the same steps in another rhythm (augmented or diminished when every length
//! is scaled alike), the steps upside down (inverted), or the same rhythm and shape with each step
//! changed by one at most (intervals changed). Each phrase is then placed against the phrases
//! before it: mostly heard before (a return of an idea), partly (a new idea drawing on an older
//! one), or hardly at all (a new idea). Phrases shorter than a cell are fragments.

use crate::form::Section;
use crate::journeys;
use crate::lines::{Lane, Role};
use crate::xml::{self, Score};
use std::collections::BTreeMap;
use std::fmt::Write as _;

const LEN: usize = 4; // notes in a cell
const RETURN: f64 = 0.5; // share of a phrase heard in one earlier phrase for it to be that idea again
const DRAWS: f64 = 0.25; // ... for a new idea to draw on it

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Kind {
    Repeat,
    Octave,
    Transposed,
    Scaled,
    Rhythm,
    Inverted,
    Intervals,
}

impl Kind {
    const ALL: [Kind; 7] = [Kind::Repeat, Kind::Octave, Kind::Transposed, Kind::Scaled, Kind::Rhythm, Kind::Inverted, Kind::Intervals];
    fn name(self) -> &'static str {
        match self {
            Kind::Repeat => "repeated",
            Kind::Octave => "an octave away",
            Kind::Transposed => "at another pitch",
            Kind::Scaled => "augmented or diminished",
            Kind::Rhythm => "in another rhythm",
            Kind::Inverted => "inverted",
            Kind::Intervals => "with its intervals changed",
        }
    }
}

/// a phrase of the melody's line
struct Ph {
    notes: Vec<usize>, // in time order
    parts: Vec<usize>, // the parts its notes come from, then the parts doubling them
    tonic: i32,
    minor: bool,
    home: i32, // the tonic at or below the phrase's middle
}

fn diat(sc: &Score, i: usize) -> i32 {
    let n = &sc.notes[i];
    n.oct * 7 + n.step
}

/// a note's name as written: D♭5, F♯4
fn spell(sc: &Score, i: usize) -> String {
    let n = &sc.notes[i];
    let acc = match n.alter {
        -2 => "𝄫",
        -1 => "♭",
        1 => "♯",
        2 => "𝄪",
        _ => "",
    };
    format!("{}{acc}{}", ["C", "D", "E", "F", "G", "A", "B"][n.step.rem_euclid(7) as usize], n.oct)
}

/// the steps and lengths of the cell starting at note k of a phrase
fn cell(sc: &Score, p: &Ph, k: usize) -> ([i32; 3], [f64; 3]) {
    let (mut ints, mut iois) = ([0; 3], [0.0; 3]);
    for j in 0..3 {
        let (a, b) = (p.notes[k + j], p.notes[k + j + 1]);
        ints[j] = diat(sc, b) - diat(sc, a);
        iois[j] = sc.notes[b].start - sc.notes[a].start;
    }
    (ints, iois)
}

/// how the cell at kb of phrase pb brings back the cell at ka of phrase pa, if it does
fn relation(sc: &Score, pa: &Ph, ka: usize, pb: &Ph, kb: usize) -> Option<Kind> {
    let (ia, ra) = cell(sc, pa, ka);
    let (ib, rb) = cell(sc, pb, kb);
    // repeated notes say nothing about an idea; a plain scale, or a figure moving a step at a
    // time within a third, comes back only note for note
    if ia.iter().all(|&x| x == 0) {
        return None;
    }
    let plain = ia.iter().map(|x| x.abs()).sum::<i32>() < 4 || ia.iter().all(|&x| x == 1) || ia.iter().all(|&x| x == -1);
    let same_int = ia == ib;
    let same_rh = ra.iter().zip(&rb).all(|(x, y)| (x - y).abs() < 1e-3);
    let ratio = rb[0] / ra[0].max(1e-9);
    let scaled = !same_rh && ra.iter().zip(&rb).all(|(x, y)| (y - x * ratio).abs() < 1e-3) && [0.25, 1.0 / 3.0, 0.5, 2.0 / 3.0, 1.5, 2.0, 3.0, 4.0].iter().any(|r| (ratio - r).abs() < 1e-3);
    if same_int && same_rh {
        let (ma, mb) = (sc.notes[pa.notes[ka]].midi, sc.notes[pb.notes[kb]].midi);
        let (da, db) = (diat(sc, pa.notes[ka]), diat(sc, pb.notes[kb]));
        return Some(if ma == mb {
            Kind::Repeat
        } else if (db - da) % 7 == 0 && (mb - ma) % 12 == 0 {
            Kind::Octave
        } else {
            Kind::Transposed
        });
    }
    if plain {
        return None;
    }
    if same_int {
        return Some(if scaled { Kind::Scaled } else { Kind::Rhythm });
    }
    let inv = ia.iter().zip(&ib).all(|(x, y)| *x == -*y);
    if inv && (same_rh || scaled) {
        return Some(Kind::Inverted);
    }
    let shape = ia.iter().zip(&ib).all(|(x, y)| x.signum() == y.signum() && (x - y).abs() <= 1);
    if shape && same_rh {
        return Some(Kind::Intervals);
    }
    None
}

/// the melody's line and its phrases
fn line(sc: &Score, lanes: &[Lane], role: &dyn Fn(usize) -> Role, keys: &[(i32, bool)], secs: &[Section]) -> Vec<Ph> {
    let mut all: Vec<usize> = lanes.iter().filter(|l| l.rank == 0).flat_map(|l| l.notes.iter().copied()).filter(|&i| role(i) == Role::Melody).collect();
    all.sort_by(|&a, &b| sc.notes[a].start.partial_cmp(&sc.notes[b].start).unwrap().then(sc.notes[b].midi.cmp(&sc.notes[a].midi)));
    // the highest note at each onset, and nothing that starts under a higher melody note held over
    // it, within a bar of that note's start (a note held longer, like Noon's E6 of light, colours
    // what comes under it rather than standing for the melody)
    let mut mel: Vec<usize> = Vec::new();
    for &i in &all {
        let n = &sc.notes[i];
        if mel.last().map_or(false, |&j| (sc.notes[j].start - n.start).abs() < 1e-3) {
            continue;
        }
        let bar = sc.measures[n.bar].len;
        if mel.iter().rev().take(8).any(|&j| sc.notes[j].end() > n.start + 1e-3 && sc.notes[j].midi > n.midi && n.start - sc.notes[j].start < bar) {
            continue;
        }
        mel.push(i);
    }
    let section_of = |bar: usize| secs.iter().position(|s| (s.bar0..s.bar1).contains(&bar));
    let mut out: Vec<Ph> = Vec::new();
    let mut cur: Vec<usize> = Vec::new();
    let mut flush = |cur: &mut Vec<usize>| {
        if cur.is_empty() {
            return;
        }
        let last = &sc.notes[*cur.last().unwrap()];
        let (tonic, minor) = keys[last.bar];
        let mut ms: Vec<i32> = cur.iter().map(|&i| sc.notes[i].midi).collect();
        ms.sort();
        let median = ms[ms.len() / 2];
        let mut parts: Vec<usize> = Vec::new();
        for &i in cur.iter() {
            if !parts.contains(&sc.notes[i].part) {
                parts.push(sc.notes[i].part);
            }
        }
        // the parts doubling it: the same pitch classes at the same moments, for most of its notes
        let mut counts: BTreeMap<usize, usize> = BTreeMap::new();
        for &i in cur.iter() {
            let n = &sc.notes[i];
            for &j in &all {
                let m = &sc.notes[j];
                if m.part != n.part && (m.start - n.start).abs() < 1e-3 && m.pc() == n.pc() {
                    *counts.entry(m.part).or_insert(0) += 1;
                }
            }
        }
        for (p, c) in counts {
            if c * 10 >= cur.len() * 8 && !parts.contains(&p) {
                parts.push(p);
            }
        }
        out.push(Ph { notes: std::mem::take(cur), parts, tonic, minor, home: median - (median - tonic).rem_euclid(12) });
    };
    for &i in &mel {
        if let Some(&p) = cur.last() {
            let (a, b) = (&sc.notes[p], &sc.notes[i]);
            let iois: Vec<f64> = cur.windows(2).map(|w| sc.notes[w[1]].start - sc.notes[w[0]].start).collect();
            let mut sorted = iois.clone();
            sorted.sort_by(|x, y| x.partial_cmp(y).unwrap());
            let median_ioi = sorted.get(sorted.len() / 2).copied().unwrap_or(1.0);
            let long_end = cur.len() >= 5 && a.dur >= 2.0 && a.dur >= 3.0 * median_ioi;
            if b.t0 - a.t1 >= 0.4 || a.arts & xml::BREATH != 0 || section_of(a.bar) != section_of(b.bar) || long_end {
                flush(&mut cur);
            }
        }
        cur.push(i);
    }
    flush(&mut cur);
    out
}

fn mmss(s: f64) -> String {
    format!("{}:{:02}", (s / 60.0) as u32, (s % 60.0).floor() as u32)
}
fn pct(x: f64) -> String {
    format!("{:.0}%", 100.0 * x + 0.0)
}

pub fn report(sc: &Score, lanes: &[Lane], role: &dyn Fn(usize) -> Role, keys: &[(i32, bool)], secs: &[Section], label: &dyn Fn(usize) -> String) -> String {
    let owned = line(sc, lanes, role, keys, secs);
    let phs: &[Ph] = &owned;
    let n = phs.len();
    let wins = |p: &Ph| p.notes.len().saturating_sub(LEN - 1);
    let dur = |p: &Ph| sc.notes[*p.notes.last().unwrap()].t1 - sc.notes[p.notes[0]].t0;
    let start = |p: &Ph| sc.notes[p.notes[0]].start;
    let fragment = |q: usize| phs[q].notes.len() < LEN;

    // which notes of phrase q the cells of an earlier phrase p bring back, and how (the closest way
    // for each of q's cells)
    let against = |q: usize, p: usize| -> (Vec<bool>, BTreeMap<Kind, usize>) {
        let (pq, pp) = (&phs[q], &phs[p]);
        let mut covered = vec![false; pq.notes.len()];
        let mut kinds = BTreeMap::new();
        for kb in 0..wins(pq) {
            if let Some(k) = (0..wins(pp)).filter_map(|ka| relation(sc, pp, ka, pq, kb)).min() {
                for c in covered.iter_mut().skip(kb).take(LEN) {
                    *c = true;
                }
                *kinds.entry(k).or_insert(0) += 1;
            }
        }
        (covered, kinds)
    };
    struct Place {
        src: Option<(usize, f64, BTreeMap<Kind, usize>)>, // the closest earlier phrase, its share, how
        heard: f64,                                        // share of the notes heard in any earlier phrase
        sequence: bool,
        repeat_inside: bool,
    }
    let mut places: Vec<Place> = Vec::with_capacity(n);
    let (mut cell_total, mut cell_heard) = (0usize, 0usize);
    let mut cell_kinds: BTreeMap<Kind, usize> = BTreeMap::new();
    for q in 0..n {
        let earlier: Vec<usize> = (0..n).filter(|&p| p != q && !fragment(p) && start(&phs[p]) < start(&phs[q]) - 1e-6).collect();
        let mut any = vec![false; phs[q].notes.len()];
        let mut src: Option<(usize, f64, BTreeMap<Kind, usize>)> = None;
        for &p in &earlier {
            let (covered, kinds) = against(q, p);
            for (x, c) in any.iter_mut().zip(&covered) {
                *x |= *c;
            }
            let share = covered.iter().filter(|&&c| c).count() as f64 / phs[q].notes.len() as f64;
            if share > 0.0 && src.as_ref().map_or(true, |s| share > s.1 + 1e-9) {
                src = Some((p, share, kinds));
            }
        }
        for kb in 0..wins(&phs[q]) {
            cell_total += 1;
            let best = earlier.iter().flat_map(|&p| (0..wins(&phs[p])).filter_map(move |ka| relation(sc, &phs[p], ka, &phs[q], kb))).min();
            if let Some(k) = best {
                cell_heard += 1;
                *cell_kinds.entry(k).or_insert(0) += 1;
            }
        }
        let pq = &phs[q];
        let (mut sequence, mut repeat_inside) = (false, false);
        for ka in 0..wins(pq) {
            for kb in ka + LEN - 1..wins(pq) {
                match relation(sc, pq, ka, pq, kb) {
                    Some(Kind::Transposed) => sequence = true,
                    Some(Kind::Repeat) | Some(Kind::Octave) => repeat_inside = true,
                    _ => {}
                }
            }
        }
        places.push(Place { src, heard: any.iter().filter(|&&c| c).count() as f64 / pq.notes.len().max(1) as f64, sequence, repeat_inside });
    }

    // the ideas: a letter for each new one, primes for each return; fragments get none
    let mut names: Vec<String> = Vec::with_capacity(n);
    let mut root: Vec<Option<usize>> = Vec::with_capacity(n); // the phrase that first stated the idea
    let mut letters = 0u32;
    for q in 0..n {
        if fragment(q) {
            names.push("·".into());
            root.push(None);
            continue;
        }
        match &places[q].src {
            Some((p, share, _)) if *share >= RETURN && root[*p].is_some() => {
                let r = root[*p].unwrap();
                let primes = (0..q).filter(|&x| root[x] == Some(r)).count();
                names.push(format!("{}{}", names[r], "′".repeat(primes)));
                root.push(Some(r));
            }
            _ => {
                let l = letters as u8;
                names.push(if letters < 26 { ((b'A' + l) as char).to_string() } else { format!("Z{}", letters - 25) });
                letters += 1;
                root.push(Some(q));
            }
        }
    }
    let how = |m: &BTreeMap<Kind, usize>| -> String {
        let total: usize = m.values().sum();
        let mut v: Vec<(&Kind, &usize)> = m.iter().collect();
        v.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
        v.iter().take(2).map(|(k, c)| format!("{} {}", k.name(), pct(**c as f64 / total.max(1) as f64))).collect::<Vec<_>>().join(", ")
    };

    let mut o = String::new();
    let title = if sc.title.is_empty() { "untitled".to_string() } else { sc.title.clone() };
    let full: Vec<usize> = (0..n).filter(|&q| !fragment(q)).collect();
    let total_t: f64 = full.iter().map(|&q| dur(&phs[q])).sum::<f64>().max(1e-9);
    let mut lens: Vec<usize> = full.iter().map(|&q| phs[q].notes.len()).collect();
    lens.sort();
    let mut durs: Vec<f64> = full.iter().map(|&q| dur(&phs[q])).collect();
    durs.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let _ = writeln!(o, "# Motifs: {title}\n");
    let _ = writeln!(
        o,
        "The melody's line in {} phrases and {} fragments shorter than a cell; {} notes and {:.1} s a phrase at the median. Cells of {LEN} notes. A phrase returns when at least {} of its notes come back from one earlier phrase; it draws on one from {}.",
        full.len(),
        n - full.len(),
        lens.get(lens.len() / 2).copied().unwrap_or(0),
        durs.get(durs.len() / 2).copied().unwrap_or(0.0),
        pct(RETURN),
        pct(DRAWS)
    );

    let _ = writeln!(o, "\n## The whole piece\n\n| measure | value |\n|---|---|");
    let row = |o: &mut String, k: &str, v: String| {
        let _ = writeln!(o, "| {k} | {v} |");
    };
    let is_new = |q: usize| root[q] == Some(q);
    let draws = |q: usize| places[q].src.as_ref().map_or(false, |s| s.1 >= DRAWS);
    row(&mut o, "phrases", format!("{}", full.len()));
    row(&mut o, "new ideas", format!("{}", full.iter().filter(|&&q| is_new(q)).count()));
    let t_of = |f: &dyn Fn(usize) -> bool| -> f64 { full.iter().filter(|&&q| f(q)).map(|&q| dur(&phs[q])).sum::<f64>() / total_t };
    row(&mut o, "the melody's time in returns of an idea", pct(t_of(&|q| !is_new(q))));
    row(&mut o, "... in new ideas drawing on an older one", pct(t_of(&|q| is_new(q) && draws(q))));
    row(&mut o, "... in new ideas", pct(t_of(&|q| is_new(q) && !draws(q))));
    row(&mut o, "cells heard before", format!("{} of {} ({})", cell_heard, cell_total, pct(cell_heard as f64 / cell_total.max(1) as f64)));
    let ck: usize = cell_kinds.values().sum();
    for k in Kind::ALL {
        if let Some(c) = cell_kinds.get(&k) {
            row(&mut o, &format!("... coming back {}", k.name()), pct(*c as f64 / ck.max(1) as f64));
        }
    }
    let nf = full.len().max(1) as f64;
    row(&mut o, "phrases with a sequence inside them (a cell again at another pitch)", pct(full.iter().filter(|&&q| places[q].sequence).count() as f64 / nf));
    row(&mut o, "phrases repeating a cell inside them", pct(full.iter().filter(|&&q| places[q].repeat_inside).count() as f64 / nf));
    row(&mut o, "phrases ending at home", pct(full.iter().filter(|&&q| journeys::ending(sc.notes[*phs[q].notes.last().unwrap()].midi, phs[q].tonic, phs[q].minor) == "home").count() as f64 / nf));
    let piece = sc.total_secs().max(1e-9);
    let mut quarters = String::new();
    for k in 0..4 {
        let (a, b) = (piece * k as f64 / 4.0, piece * (k + 1) as f64 / 4.0);
        let here: Vec<usize> = full.iter().copied().filter(|&q| (a..b).contains(&sc.notes[phs[q].notes[0]].t0)).collect();
        let t: f64 = here.iter().map(|&q| dur(&phs[q])).sum();
        let fresh: f64 = here.iter().filter(|&&q| is_new(q)).map(|&q| dur(&phs[q])).sum();
        let _ = write!(quarters, "{}{}", if k > 0 { ", " } else { "" }, if t > 0.0 { pct(fresh / t) } else { "–".into() });
    }
    row(&mut o, "the melody's time in new ideas, by quarter of the piece", quarters);

    let _ = writeln!(o, "\n## The ideas\n\n| idea | first heard | in | its notes | returns | how they come back |\n|---|---|---|---|---|---|");
    for &q in full.iter().filter(|&&q| is_new(q)) {
        let p = &phs[q];
        let rets: Vec<usize> = (0..n).filter(|&x| x != q && root[x] == Some(q)).collect();
        let mut kinds: BTreeMap<Kind, usize> = BTreeMap::new();
        for &x in &rets {
            if let Some((_, _, m)) = &places[x].src {
                for (k, c) in m {
                    *kinds.entry(*k).or_insert(0) += c;
                }
            }
        }
        let notes: Vec<String> = p.notes.iter().take(12).map(|&i| spell(sc, i)).collect();
        let more = if p.notes.len() > 12 { " …" } else { "" };
        let drawn = match &places[q].src {
            Some((s, share, _)) if *share >= DRAWS => format!(" (draws on {}, {})", names[*s], pct(*share)),
            _ => String::new(),
        };
        let _ = writeln!(
            o,
            "| {}{drawn} | bar {} ({}) | {} | {}{more} | {} | {} |",
            names[q],
            sc.notes[p.notes[0]].bar + 1,
            mmss(sc.notes[p.notes[0]].t0),
            label(p.parts[0]),
            notes.join(" "),
            rets.len(),
            if rets.is_empty() { "—".into() } else { how(&kinds) }
        );
    }

    let _ = writeln!(o, "\n## Phrase by phrase\n\n| # | bars | time | parts | notes | range | peak above home | ends | idea | heard before | closest earlier phrase | how |\n|---|---|---|---|---|---|---|---|---|---|---|---|");
    for q in 0..n {
        let p = &phs[q];
        let (b0, b1) = (sc.notes[p.notes[0]].bar + 1, sc.notes[*p.notes.last().unwrap()].bar + 1);
        let lo = *p.notes.iter().min_by_key(|&&i| sc.notes[i].midi).unwrap();
        let hi = *p.notes.iter().max_by_key(|&&i| sc.notes[i].midi).unwrap();
        let last = sc.notes[*p.notes.last().unwrap()].midi;
        let parts: Vec<String> = p.parts.iter().map(|&x| label(x)).collect();
        let (from, how_) = match &places[q].src {
            Some((s, share, m)) if *share >= DRAWS => (format!("{} ({})", names[*s], pct(*share)), how(m)),
            _ => ("—".into(), "—".into()),
        };
        let inside = match (places[q].sequence, places[q].repeat_inside) {
            (true, true) => "; a sequence and a repeated cell inside",
            (true, false) => "; a sequence inside",
            (false, true) => "; a repeated cell inside",
            _ => "",
        };
        let _ = writeln!(
            o,
            "| {} | {} | {} | {} | {} | {}–{} | {:+} | {} | {} | {} | {} | {how_}{inside} |",
            q + 1,
            if b0 == b1 { b0.to_string() } else { format!("{b0}–{b1}") },
            mmss(sc.notes[p.notes[0]].t0),
            parts.join(" + "),
            p.notes.len(),
            spell(sc, lo),
            spell(sc, hi),
            sc.notes[hi].midi - p.home,
            journeys::ending(last, p.tonic, p.minor),
            names[q],
            if fragment(q) { "–".into() } else { pct(places[q].heard) },
            from
        );
    }

    let _ = writeln!(o, "\n## Section by section\n\n| section | bars | phrases | new ideas | returns | the highest note above home |\n|---|---|---|---|---|---|");
    for s in secs {
        let here: Vec<usize> = full.iter().copied().filter(|&q| (s.bar0..s.bar1).contains(&sc.notes[phs[q].notes[0]].bar)).collect();
        if here.is_empty() {
            let _ = writeln!(o, "| {} | {}–{} | – | – | – | – |", s.name, s.bar0 + 1, s.bar1);
            continue;
        }
        let ids: Vec<String> = here.iter().map(|&q| names[q].clone()).collect();
        let peak = here.iter().map(|&q| phs[q].notes.iter().map(|&i| sc.notes[i].midi).max().unwrap() - phs[q].home).max().unwrap();
        let _ = writeln!(o, "| {} | {}–{} | {} | {} | {} | {:+} |", s.name, s.bar0 + 1, s.bar1, ids.join(" "), here.iter().filter(|&&q| is_new(q)).count(), here.iter().filter(|&&q| !is_new(q)).count(), peak);
    }
    o
}
