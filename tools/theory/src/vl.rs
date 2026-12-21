//! Voice leading across all parts: parallel perfect intervals between independent voices
//! (doublings excluded), low-interval limits, hollow spacing, and tendency-tone resolution.

use crate::harm::{seg_at, Seg};
use crate::lines::{Lane, Role};
use crate::xml::Score;

pub struct Parallel {
    pub bar: usize,
    pub a: usize, // lane indices
    pub b: usize,
    pub fifths: bool,
    pub planing: bool, // across a section boundary with a new key signature
}

/// both voices move at once, from a perfect fifth (or octave/unison) to the same interval,
/// in the same direction. Runs of 3+ octaves/unisons in a row are doublings and are skipped.
pub fn parallels(sc: &Score, lanes: &[Lane], role: &dyn Fn(usize) -> Role, sec_of_bar: &[usize]) -> Vec<Parallel> {
    let mut out = Vec::new();
    let usable: Vec<usize> = (0..lanes.len()).filter(|&l| !lanes[l].notes.is_empty()).collect();
    for (x, &la) in usable.iter().enumerate() {
        for &lb in &usable[x + 1..] {
            let (a, b) = (&lanes[la], &lanes[lb]);
            if a.part == b.part && a.staff == b.staff {
                continue; // divisi / chord members of one part: a voicing, not counterpoint
            }
            // common attacks with both voices moving out of contiguous notes
            let mut moves: Vec<(usize, usize, usize, usize)> = Vec::new(); // (prev a, cur a, prev b, cur b)
            let (mut i, mut j) = (1usize, 1usize);
            while i < a.notes.len() && j < b.notes.len() {
                let (na, nb) = (&sc.notes[a.notes[i]], &sc.notes[b.notes[j]]);
                if (na.start - nb.start).abs() < 1e-6 {
                    let (pa, pb) = (&sc.notes[a.notes[i - 1]], &sc.notes[b.notes[j - 1]]);
                    if (pa.end() - na.start).abs() < 0.05 && (pb.end() - nb.start).abs() < 0.05 {
                        moves.push((a.notes[i - 1], a.notes[i], b.notes[j - 1], b.notes[j]));
                    }
                    i += 1;
                    j += 1;
                } else if na.start < nb.start {
                    i += 1;
                } else {
                    j += 1;
                }
            }
            let class = |p: usize, q: usize| (sc.notes[p].midi - sc.notes[q].midi).abs() % 12;
            // doubling runs: 3+ consecutive moves in octaves/unisons
            let oct: Vec<bool> = moves.iter().map(|m| class(m.1, m.3) == 0 && class(m.0, m.2) == 0).collect();
            // or a pair that moves in octaves at least half the time within a section
            let mut per_sec: std::collections::HashMap<usize, (usize, usize)> = std::collections::HashMap::new();
            for (k, m) in moves.iter().enumerate() {
                let e = per_sec.entry(sec_of_bar[sc.notes[m.1].bar]).or_insert((0, 0));
                e.0 += 1;
                if oct[k] {
                    e.1 += 1;
                }
            }
            for (k, m) in moves.iter().enumerate() {
                let rl = [role(m.1), role(m.3)];
                if rl.iter().any(|r| !matches!(r, Role::Melody | Role::Counter | Role::Bass | Role::Pad)) {
                    continue;
                }
                let (c0, c1) = (class(m.0, m.2), class(m.1, m.3));
                let da = sc.notes[m.1].midi - sc.notes[m.0].midi;
                let db = sc.notes[m.3].midi - sc.notes[m.2].midi;
                if da == 0 || db == 0 || da.signum() != db.signum() || c0 != c1 || !(c0 == 0 || c0 == 7) {
                    continue;
                }
                if c0 == 0 {
                    let run = |s: usize, e: usize| (s..e).all(|t| oct[t]);
                    let lo = k.saturating_sub(2);
                    let in_run = (lo..=k).any(|s| s + 3 <= moves.len() && run(s, s + 3));
                    let (all, octs) = per_sec[&sec_of_bar[sc.notes[m.1].bar]];
                    if in_run || (all >= 2 && octs * 2 >= all) {
                        continue;
                    }
                }
                let (b0, b1) = (sc.notes[m.0].bar, sc.notes[m.1].bar);
                let planing = sec_of_bar[b0] != sec_of_bar[b1] && sc.measures[b0].fifths != sc.measures[b1].fifths;
                out.push(Parallel { bar: b1, a: la, b: lb, fifths: c0 == 7, planing });
            }
        }
    }
    out
}

/// lowest recommended bottom note for each interval (semitones -> midi), after the usual
/// arranging table: m2 E3, M2 Eb3, m3 C3, M3 Bb2, P4 A2, tritone B2, P5 Bb1, m6 G2,
/// M6/m7/M7 F2, m9 E2, M9 Eb2. Below these a chord interval turns to mud.
pub fn low_limit(iv: i32) -> Option<i32> {
    Some(match iv {
        1 => 52,
        2 => 51,
        3 => 48,
        4 => 46,
        5 => 45,
        6 => 47,
        7 => 34,
        8 => 43,
        9..=11 => 41,
        13 => 40,
        14 => 39,
        _ => return None,
    })
}

pub struct Spacing {
    pub muddy: Vec<(usize, i32, i32)>, // (bar, low note, interval)
    pub hollow_s: Vec<f64>,            // per bar: seconds with a gap of > 19 semitones above the bass line
}

pub fn spacing(sc: &Score) -> Spacing {
    let mut starts: Vec<f64> = sc.notes.iter().filter(|n| !n.unpitched).map(|n| n.start).collect();
    starts.sort_by(|a, b| a.partial_cmp(b).unwrap());
    starts.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    let mut muddy = Vec::new();
    let mut hollow = vec![0.0; sc.measures.len()];
    let pitched: Vec<&crate::xml::Note> = sc.notes.iter().filter(|n| !n.unpitched).collect();
    let mut lo_i = 0;
    for (k, &t) in starts.iter().enumerate() {
        let next = starts.get(k + 1).copied().unwrap_or(t + 1.0);
        while lo_i < pitched.len() && pitched[lo_i].end() <= t - 16.0 {
            lo_i += 1;
        }
        let mut ps: Vec<i32> = pitched[lo_i..].iter().take_while(|n| n.start <= t + 1e-6).filter(|n| n.end() > t + 1e-6).map(|n| n.midi).collect();
        ps.sort();
        ps.dedup();
        if ps.len() < 2 {
            continue;
        }
        let bar = sc.bar_at(t + 1e-6);
        // open spacing that follows the bass's own overtones (root, fifth, octave, twelfth...) is fine
        let series = [0, 7, 12, 19, 24, 28, 31, 36];
        for w in ps.windows(2) {
            if series.contains(&(w[0] - ps[0])) && series.contains(&(w[1] - ps[0])) {
                continue;
            }
            let iv = w[1] - w[0];
            if let Some(lim) = low_limit(iv) {
                if w[0] < lim {
                    muddy.push((bar, w[0], iv));
                }
            }
        }
        // a hole of more than an octave and a fifth between adjacent voices above the bass
        if ps.len() >= 3 && ps[1..].windows(2).any(|w| w[1] - w[0] > 19) {
            hollow[bar] += sc.secs(next) - sc.secs(t);
        }
    }
    muddy.dedup();
    Spacing { muddy, hollow_s: hollow }
}

pub struct Tendency {
    pub bar: usize,
    pub lane: usize,
    pub what: &'static str,
}

/// sevenths (and flat ninths) of dominant chords should fall by step or stay; the leading
/// tone in an outer voice should rise to the tonic
pub fn tendencies(sc: &Score, segs: &[Seg], lanes: &[Lane], keys: &[(i32, bool)], role: &dyn Fn(usize) -> Role) -> Vec<Tendency> {
    let mut out = Vec::new();
    for (li, lane) in lanes.iter().enumerate() {
        for k in 0..lane.notes.len().saturating_sub(1) {
            let (i, j) = (lane.notes[k], lane.notes[k + 1]);
            let (n, m) = (&sc.notes[i], &sc.notes[j]);
            let r = role(i);
            if !matches!(r, Role::Melody | Role::Counter | Role::Bass | Role::Pad) || m.t0 - n.t1 > 0.5 {
                continue;
            }
            let (Some(sa), Some(sb)) = (seg_at(segs, n.end() - 1e-3), seg_at(segs, m.start)) else { continue };
            if sa == sb {
                continue; // not at a chord change
            }
            let ch = &segs[sa].chord;
            if !matches!(ch.quality.as_str(), "7" | "7b9") {
                continue;
            }
            let step = m.midi - n.midi;
            match ch.degree(n.pc()) {
                Some("7") | Some("b9") if !(step == 0 || step == -1 || step == -2) => {
                    out.push(Tendency { bar: m.bar, lane: li, what: if step > 0 { "dominant seventh rises" } else { "dominant seventh leaps down" } })
                }
                Some("3") => {
                    let (tonic, _) = keys[m.bar];
                    let is_v = (ch.root - tonic).rem_euclid(12) == 7;
                    if is_v && matches!(r, Role::Melody | Role::Bass) && step != 1 && step != 0 {
                        out.push(Tendency { bar: m.bar, lane: li, what: "leading tone in an outer voice does not rise" });
                    }
                }
                _ => {}
            }
        }
    }
    out
}
