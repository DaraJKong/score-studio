//! Instrument-specific playability: harp pedals, piano hand spans, guitar strings and frets,
//! solo string double stops, timpani tuning, percussion players, choir text.

use crate::inst::{Family, Inst};
use crate::xml::{self, Score};

pub struct Issue {
    pub part: usize,
    pub bar: usize,
    pub text: String,
}

/// harp: seven pedals (C D E F G A B), each flat, natural or sharp. A string cannot sound two
/// alterations at once; a pedal change needs a moment after that string was last played, and
/// each foot (left: D C B, right: E F G A) moves one pedal at a time.
pub fn harp(sc: &Score, p: usize) -> (Vec<Issue>, usize) {
    let mut out = Vec::new();
    let mut pedal: [Option<i32>; 7] = [None; 7];
    let mut last_used = [f64::NEG_INFINITY; 7];
    let mut last_change = [f64::NEG_INFINITY; 2];
    let mut changes = 0;
    let notes: Vec<&xml::Note> = sc.notes.iter().filter(|n| n.part == p).collect();
    let mut i = 0;
    while i < notes.len() {
        let t = notes[i].t0;
        let mut group = Vec::new();
        while i < notes.len() && (notes[i].t0 - t).abs() < 1e-4 {
            group.push(notes[i]);
            i += 1;
        }
        // all notes of a chord at once
        let mut want: [Option<i32>; 7] = [None; 7];
        for n in &group {
            let s = n.step as usize;
            match want[s] {
                Some(a) if a != n.alter => out.push(Issue { part: p, bar: n.bar, text: format!("string {} needed both {} and {} at once", "CDEFGAB".as_bytes()[s] as char, a, n.alter) }),
                _ => want[s] = Some(n.alter),
            }
        }
        for s in 0..7 {
            if let Some(a) = want[s] {
                if let Some(cur) = pedal[s] {
                    if cur != a {
                        changes += 1;
                        let foot = if matches!(s, 0 | 1 | 6) { 0 } else { 1 };
                        if t - last_used[s] < 0.5 {
                            out.push(Issue { part: p, bar: group[0].bar, text: format!("{} pedal change {:.2} s after the string sounded", "CDEFGAB".as_bytes()[s] as char, t - last_used[s]) });
                        }
                        if t - last_change[foot] < 0.4 {
                            out.push(Issue { part: p, bar: group[0].bar, text: format!("two pedal changes for the {} foot within {:.2} s", if foot == 0 { "left" } else { "right" }, t - last_change[foot]) });
                        }
                        last_change[foot] = t;
                    }
                }
                pedal[s] = Some(a);
                last_used[s] = t;
            }
        }
    }
    (out, changes)
}

/// piano: one hand (one staff) spans at most a ninth comfortably, a tenth with large hands
pub fn piano(sc: &Score, p: usize) -> Vec<Issue> {
    let mut out = Vec::new();
    let notes: Vec<&xml::Note> = sc.notes.iter().filter(|n| n.part == p).collect();
    let mut i = 0;
    while i < notes.len() {
        let t = notes[i].start;
        let mut by_staff: [Vec<&xml::Note>; 3] = [Vec::new(), Vec::new(), Vec::new()];
        while i < notes.len() && (notes[i].start - t).abs() < 1e-6 {
            by_staff[(notes[i].staff as usize).min(2)].push(notes[i]);
            i += 1;
        }
        for g in by_staff.iter().filter(|g| g.len() > 1) {
            let lo = g.iter().map(|n| n.midi).min().unwrap();
            let hi = g.iter().map(|n| n.midi).max().unwrap();
            let rolled = g.iter().any(|n| n.arts & xml::ARP != 0);
            if hi - lo > 16 && !rolled {
                out.push(Issue { part: p, bar: g[0].bar, text: format!("one hand spans {} semitones", hi - lo) });
            } else if hi - lo > 14 && !rolled {
                out.push(Issue { part: p, bar: g[0].bar, text: format!("a tenth ({} semitones) in one hand: large hands only", hi - lo) });
            }
        }
    }
    out
}

/// timpani: four pedal drums (32", 29", 26", 23"). A new pitch takes a free drum or retunes
/// the drum used longest ago; retuning within ~2.5 s of that drum's last stroke is risky.
/// Returns the issues, the number of retunes, the number of pitches overall, and the most
/// pitches heard within any 20 seconds.
pub fn timpani(sc: &Score, p: usize) -> (Vec<Issue>, usize, usize, usize) {
    let ranges = [(38, 45), (41, 48), (46, 53), (50, 57)];
    let centre = [41.5, 44.5, 49.5, 53.5];
    let mut tuned: [Option<i32>; 4] = [None; 4];
    let mut last = [f64::NEG_INFINITY; 4];
    let mut out = Vec::new();
    let mut retunes = 0;
    let mut pitches: Vec<i32> = Vec::new();
    let notes: Vec<&xml::Note> = sc.notes.iter().filter(|n| n.part == p).collect();
    let mut window_max = 0;
    for n in &notes {
        let mut w: Vec<i32> = notes.iter().filter(|m| m.t0 <= n.t0 && m.t0 > n.t0 - 20.0).map(|m| m.midi).collect();
        w.sort();
        w.dedup();
        window_max = window_max.max(w.len());
    }
    for n in notes {
        if !pitches.contains(&n.midi) {
            pitches.push(n.midi);
        }
        if let Some(d) = (0..4).find(|&d| tuned[d] == Some(n.midi)) {
            last[d] = n.t1;
            continue;
        }
        let cands: Vec<usize> = (0..4).filter(|&d| ranges[d].0 <= n.midi && n.midi <= ranges[d].1).collect();
        if cands.is_empty() {
            out.push(Issue { part: p, bar: n.bar, text: format!("{} is outside the four drums", crate::inst::midi_name(n.midi)) });
            continue;
        }
        // like a timpanist: the drum whose sweet spot is nearest, sparing drums just played
        let cost = |d: usize| -> f64 {
            (n.midi as f64 - centre[d]).abs()
                + match tuned[d] {
                    None => 0.0,
                    Some(_) if n.t0 - last[d] < 2.5 => 100.0,
                    Some(_) => 5.0,
                }
        };
        let d = *cands.iter().min_by(|&&a, &&b| cost(a).partial_cmp(&cost(b)).unwrap()).unwrap();
        if tuned[d].is_some() {
            retunes += 1;
            let gap = n.t0 - last[d];
            if gap < 2.5 {
                out.push(Issue { part: p, bar: n.bar, text: format!("retune to {} only {:.1} s after that drum last sounded", crate::inst::midi_name(n.midi), gap) });
            }
        }
        tuned[d] = Some(n.midi);
        last[d] = n.t1;
    }
    (out, retunes, pitches.len(), window_max)
}

/// the most unpitched percussion parts sounding within the same 2 s (one player each)
pub fn percussion_players(sc: &Score, inst: &[Inst]) -> (usize, usize) {
    let total = sc.total_secs();
    let mut best = (0, 0);
    let mut t = 0.0;
    while t < total {
        let mut active: Vec<usize> = sc
            .notes
            .iter()
            .filter(|n| inst[n.part].family == Family::Percussion && n.t0 < t + 2.0 && n.t1 > t)
            .map(|n| n.part)
            .collect();
        active.sort();
        active.dedup();
        if active.len() > best.0 {
            best = (active.len(), sc.bar_at(sc.measures.iter().find(|m| m.t0 >= t).map_or(0.0, |m| m.start)));
        }
        t += 1.0;
    }
    best
}

/// What a guitarist's hands make of a part (see `guitar`).
pub struct Fingering {
    pub issues: Vec<Issue>,
    pub onsets: usize,
    pub chords: usize,       // onsets with two notes or more sounding
    pub widest: (i32, usize), // the widest stretch of the fretting hand (frets) and its bar
    pub positions: (i32, i32), // the lowest and highest hand positions used
    pub open_share: f64,     // share of the notes on open strings
}

const GUITAR: [i32; 6] = [40, 45, 50, 55, 59, 64]; // E2 A2 D3 G3 B3 E4
const FRETS: i32 = 19;

#[derive(Clone)]
struct Hand {
    strings: Vec<(usize, usize, i32)>, // sounding notes: (note, string, fret)
    pos: Option<i32>,                  // the lowest fretted fret: where the hand is
    cost: f64,
    back: usize, // index of the state it came from at the onset before
}

/// the fretting hand's stretch and the fingers a set of fretted notes needs: one finger per fret,
/// the first finger may bar across its fret
fn reach(fretted: &[i32]) -> (i32, usize) {
    if fretted.is_empty() {
        return (0, 0);
    }
    let lo = *fretted.iter().min().unwrap();
    let hi = *fretted.iter().max().unwrap();
    let above = fretted.iter().filter(|&&f| f > lo).count();
    (hi - lo, above + 1)
}

/// guitar: six strings in standard tuning (E2 A2 D3 G3 B3 E4), 19 frets. Every note sounding at
/// once needs its own string; a fretted note that is held keeps its finger down, an open string
/// rings by itself. The fretting hand covers four frets (one finger each), a fifth with a
/// stretch, which is easier high up the neck where the frets are closer. Strings are chosen the
/// way a guitarist would, as the easiest path through the whole part (few and slow shifts, small
/// stretches, low positions, open strings welcome), and what that path cannot avoid is reported.
pub fn guitar(sc: &Score, p: usize) -> Fingering {
    let notes: Vec<usize> = {
        let mut v: Vec<usize> = (0..sc.notes.len()).filter(|&i| sc.notes[i].part == p && !sc.notes[i].unpitched).collect();
        v.sort_by(|&a, &b| sc.notes[a].start.partial_cmp(&sc.notes[b].start).unwrap().then(sc.notes[a].midi.cmp(&sc.notes[b].midi)));
        v
    };
    let mut out = Fingering { issues: Vec::new(), onsets: 0, chords: 0, widest: (0, 0), positions: (99, 0), open_share: 0.0 };
    // onsets: the notes starting together
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for &i in &notes {
        match groups.last_mut() {
            Some(g) if (sc.notes[g[0]].start - sc.notes[i].start).abs() < 1e-6 => g.push(i),
            _ => groups.push(vec![i]),
        }
    }
    let mut layers: Vec<Vec<Hand>> = vec![vec![Hand { strings: Vec::new(), pos: None, cost: 0.0, back: 0 }]];
    let mut last_t = f64::NEG_INFINITY;
    for g in &groups {
        let t = sc.notes[g[0]].start;
        let secs = sc.notes[g[0]].t0;
        let dt = (secs - last_t).max(0.05);
        last_t = secs;
        let bar = sc.notes[g[0]].bar;
        let new: Vec<usize> = g.iter().copied().filter(|&i| (GUITAR[0]..=GUITAR[5] + FRETS).contains(&sc.notes[i].midi)).collect();
        let prev = layers.last().unwrap();
        let mut next: Vec<Hand> = Vec::new();
        for (pi, h) in prev.iter().enumerate() {
            let held: Vec<(usize, usize, i32)> = h.strings.iter().copied().filter(|&(n, _, _)| sc.notes[n].end() > t + 1e-6).collect();
            // every way to put the new notes on free strings
            let mut stack: Vec<(usize, Vec<(usize, usize, i32)>)> = vec![(0, held.clone())];
            while let Some((k, cur)) = stack.pop() {
                if k == new.len() {
                    let fretted: Vec<i32> = cur.iter().map(|x| x.2).filter(|&f| f > 0).collect();
                    let (span, fingers) = reach(&fretted);
                    let pos = fretted.iter().min().copied();
                    let hp = pos.unwrap_or(0);
                    let mut c = match span {
                        0..=3 => 0.0,
                        4 => if hp >= 5 { 0.5 } else { 2.0 },
                        5 => if hp >= 7 { 3.0 } else { 8.0 },
                        _ => 60.0,
                    };
                    if fingers > 4 {
                        c += 60.0;
                    }
                    if let (Some(a), Some(b)) = (h.pos, pos) {
                        c += (a - b).abs() as f64 * (0.15 + 0.2 / dt);
                    }
                    for &(n, _, f) in cur.iter().filter(|x| new.contains(&x.0)) {
                        let _ = n;
                        c += if f == 0 { -0.1 } else { 0.04 * f as f64 } + if f > 12 { 0.5 } else { 0.0 };
                    }
                    next.push(Hand { strings: cur, pos: pos.or(h.pos), cost: h.cost + c, back: pi });
                    continue;
                }
                let n = new[k];
                for s in 0..6 {
                    let f = sc.notes[n].midi - GUITAR[s];
                    if (0..=FRETS).contains(&f) && !cur.iter().any(|x| x.1 == s) {
                        let mut c2 = cur.clone();
                        c2.push((n, s, f));
                        stack.push((k + 1, c2));
                    }
                }
            }
        }
        if next.is_empty() {
            // no way with the held notes still down: report it, and let them go
            let held = prev[0].strings.iter().filter(|&&(n, _, _)| sc.notes[n].end() > t + 1e-6).count();
            let names: Vec<String> = new.iter().map(|&n| crate::inst::midi_name(sc.notes[n].midi)).collect();
            out.issues.push(Issue {
                part: p,
                bar,
                text: if new.len() + held > 6 {
                    format!("{} notes at once on six strings", new.len() + held)
                } else if held > 0 {
                    format!("the {held} notes still held leave no string for {}", names.join("+"))
                } else {
                    format!("{} cannot each have a string of their own", names.join("+"))
                },
            });
            let best = prev.iter().enumerate().min_by(|a, b| a.1.cost.partial_cmp(&b.1.cost).unwrap()).map(|x| x.0).unwrap_or(0);
            let mut cur = Vec::new();
            for &n in &new {
                if let Some(s) = (0..6).rev().find(|&s| (0..=FRETS).contains(&(sc.notes[n].midi - GUITAR[s])) && !cur.iter().any(|x: &(usize, usize, i32)| x.1 == s)) {
                    cur.push((n, s, sc.notes[n].midi - GUITAR[s]));
                }
            }
            next.push(Hand { strings: cur, pos: prev[best].pos, cost: prev[best].cost + 60.0, back: best });
        }
        next.sort_by(|a, b| a.cost.partial_cmp(&b.cost).unwrap());
        next.truncate(48);
        layers.push(next);
        out.onsets += 1;
    }
    // the cheapest path, followed back
    let mut path: Vec<&Hand> = Vec::new();
    let mut k = 0;
    for l in (1..layers.len()).rev() {
        let h = &layers[l][k];
        path.push(h);
        k = h.back;
    }
    path.reverse();
    let (mut open, mut total) = (0, 0);
    let mut prev_pos: Option<i32> = None;
    let mut prev_t = f64::NEG_INFINITY;
    for (h, g) in path.iter().zip(&groups) {
        let bar = sc.notes[g[0]].bar;
        let t0 = sc.notes[g[0]].t0;
        if h.strings.len() >= 2 {
            out.chords += 1;
        }
        let fretted: Vec<i32> = h.strings.iter().map(|x| x.2).filter(|&f| f > 0).collect();
        let (span, fingers) = reach(&fretted);
        if span > out.widest.0 {
            out.widest = (span, bar);
        }
        if let Some(pos) = fretted.iter().min() {
            out.positions = (out.positions.0.min(*pos), out.positions.1.max(*pos));
        }
        let hp = fretted.iter().min().copied().unwrap_or(0);
        if span >= 6 || (span == 5 && hp < 7) {
            out.issues.push(Issue { part: p, bar, text: format!("a stretch of {span} frets (from fret {hp})") });
        }
        if fingers > 4 {
            out.issues.push(Issue { part: p, bar, text: format!("{fingers} fingers needed at once") });
        }
        for &(n, _, f) in h.strings.iter().filter(|x| g.contains(&x.0)) {
            let _ = n;
            total += 1;
            if f == 0 {
                open += 1;
            }
        }
        let pos = fretted.iter().min().copied();
        if let (Some(a), Some(b)) = (prev_pos, pos) {
            if (a - b).abs() >= 5 && t0 - prev_t < 0.25 {
                out.issues.push(Issue { part: p, bar, text: format!("the hand jumps {} frets in {:.2} s", (a - b).abs(), t0 - prev_t) });
            }
        }
        let plucked: Vec<usize> = g.iter().copied().collect();
        if plucked.len() >= 5 && !plucked.iter().any(|&i| sc.notes[i].arts & xml::ARP != 0) {
            out.issues.push(Issue { part: p, bar, text: format!("{} strings plucked at once: roll or strum it (arpeggio)", plucked.len()) });
        }
        if pos.is_some() {
            prev_pos = pos;
        }
        prev_t = t0;
    }
    out.open_share = open as f64 / total.max(1) as f64;
    if out.positions.0 == 99 {
        out.positions = (0, 0);
    }
    out
}

/// solo strings: the open strings of the instrument, from its sound id
pub fn open_strings(sound: &str) -> Option<&'static [i32]> {
    match sound {
        "strings.violin" => Some(&[55, 62, 69, 76]),
        "strings.viola" => Some(&[48, 55, 62, 69]),
        "strings.cello" => Some(&[36, 43, 50, 57]),
        "strings.contrabass" => Some(&[28, 33, 38, 43]),
        _ => None,
    }
}

/// a solo string player's double stops: the notes sounding together (a held drone and the moving
/// line included) lie on neighbouring strings, each at or above its string's open note and
/// within an octave of it, with the stopped notes close enough for one hand position (a perfect
/// fourth between fingers on neighbouring strings at most). Returns the issues and the number of onsets with two or more
/// notes sounding.
pub fn double_stops(sc: &Score, p: usize, open: &[i32]) -> (Vec<Issue>, usize) {
    let notes: Vec<usize> = {
        let mut v: Vec<usize> = (0..sc.notes.len()).filter(|&i| sc.notes[i].part == p && !sc.notes[i].unpitched).collect();
        v.sort_by(|&a, &b| sc.notes[a].start.partial_cmp(&sc.notes[b].start).unwrap());
        v
    };
    let mut issues = Vec::new();
    let mut count = 0;
    let mut seen: Vec<f64> = Vec::new();
    for &i in &notes {
        let t = sc.notes[i].start;
        if seen.last().map_or(false, |&x| (x - t).abs() < 1e-6) {
            continue;
        }
        seen.push(t);
        let mut sounding: Vec<i32> = notes.iter().filter(|&&j| sc.notes[j].start <= t + 1e-6 && sc.notes[j].end() > t + 1e-6).map(|&j| sc.notes[j].midi).collect();
        sounding.sort();
        sounding.dedup();
        if sounding.len() < 2 {
            continue;
        }
        count += 1;
        let n = sounding.len();
        // neighbouring strings from the lowest, low note on the low string
        let ok = n <= open.len()
            && (0..=open.len() - n).any(|s0| {
                let pos: Vec<i32> = (0..n).map(|k| sounding[k] - open[s0 + k]).collect();
                let stopped: Vec<i32> = pos.iter().copied().filter(|&x| x > 0).collect();
                pos.iter().all(|&x| (0..=12).contains(&x)) && stopped.iter().max().zip(stopped.iter().min()).map_or(true, |(a, b)| a - b <= 5)
            });
        if !ok {
            let names: Vec<String> = sounding.iter().map(|&m| crate::inst::midi_name(m)).collect();
            issues.push(Issue { part: p, bar: sc.notes[i].bar, text: format!("{} cannot sound together on neighbouring strings", names.join("+")) });
        }
    }
    (issues, count)
}
