//! Dialogue and solos: where a listener hears every detail.
//!
//! Dialogue (`<base>.dialogue.tsv`: "call_part  call_bars  answer_part  answer_bars  kind"): a
//! call and its answer should talk the way people do. The answer comes once the call has had its
//! say: a breath after it, not on top of it, not so long after that the thread breaks. It is a
//! phrase answering a phrase, of a similar length. It is recognisably related (imitation, echo,
//! variation), or it finishes the call's thought (completion, consequent: the call ends open and
//! the answer closes). And its dynamics answer the call's: an echo is softer, an imitation or a
//! completion about as loud, an argument stronger.
//!
//! Solos: a melody with little or nothing else sounding. Each phrase needs an arch (its dynamics
//! move, and its highest note is not its softest). The passage needs some rubato (tempo that
//! breathes at the ends of phrases). Consecutive phrases should not repeat identically. A piano
//! needs its pedal, and a wind, voice or string solo its slurs.

use crate::harm::{self, Seg};
use crate::inst::{Family, Inst};
use crate::lines::Role;
use crate::xml::{Score, BREATH};

pub struct Exchange {
    pub call: (usize, usize, usize), // part, first bar, end bar (exclusive)
    pub answer: Option<(usize, usize, usize)>,
    pub kind: String,
    pub text: String, // the comment, if any
}

fn bar_range(s: &str, nb: usize) -> Option<(usize, usize)> {
    let (a, b) = s.split_once('-').unwrap_or((s, s));
    let (a, b) = (a.trim().parse::<usize>().ok()?, b.trim().parse::<usize>().ok()?);
    (a >= 1 && b >= a).then_some((a - 1, b.min(nb)))
}

/// "call_part  call_bars  answer_part  answer_bars  kind  # comment"; an answer part of "-" marks
/// a call left unanswered on purpose
pub fn load_dialogue(path: Option<&str>, ids: &[String], nb: usize) -> (Vec<Exchange>, Vec<String>) {
    let mut v = Vec::new();
    let mut errs = Vec::new();
    let Some(t) = path.and_then(|p| std::fs::read_to_string(p).ok()) else { return (v, errs) };
    for (ln, l) in t.lines().enumerate() {
        let (body, comment) = l.split_once('#').map_or((l, ""), |(a, b)| (a, b.trim()));
        let f: Vec<&str> = body.split_whitespace().collect();
        if f.is_empty() {
            continue;
        }
        if f.len() < 5 {
            errs.push(format!("dialogue line {}: needs call_part call_bars answer_part answer_bars kind", ln + 1));
            continue;
        }
        let part = |id: &str| ids.iter().position(|x| x == id);
        let (Some(cp), Some(cb)) = (part(f[0]), bar_range(f[1], nb)) else {
            errs.push(format!("dialogue line {}: unknown part or bars '{} {}'", ln + 1, f[0], f[1]));
            continue;
        };
        let answer = if f[2] == "-" {
            None
        } else {
            match (part(f[2]), bar_range(f[3], nb)) {
                (Some(ap), Some(ab)) => Some((ap, ab.0, ab.1)),
                _ => {
                    errs.push(format!("dialogue line {}: unknown part or bars '{} {}'", ln + 1, f[2], f[3]));
                    continue;
                }
            }
        };
        v.push(Exchange { call: (cp, cb.0, cb.1), answer, kind: f[4].to_string(), text: comment.to_string() });
    }
    (v, errs)
}

/// the highest note at each onset of a part within bars [b0, b1), in time order: of the notes that
/// carry a line (melody, counter-melody) when it has any, so a pianist's left hand is not taken for
/// part of the answer
fn top_line(sc: &Score, part: usize, b0: usize, b1: usize, role: &dyn Fn(usize) -> Role) -> Vec<usize> {
    let all: Vec<usize> = (0..sc.notes.len()).filter(|&i| sc.notes[i].part == part && !sc.notes[i].unpitched && sc.notes[i].bar >= b0 && sc.notes[i].bar < b1).collect();
    let lines: Vec<usize> = all.iter().copied().filter(|&i| matches!(role(i), Role::Melody | Role::Counter)).collect();
    let mut v = if lines.is_empty() { all } else { lines };
    v.sort_by(|&a, &b| sc.notes[a].start.partial_cmp(&sc.notes[b].start).unwrap().then(sc.notes[b].midi.cmp(&sc.notes[a].midi)));
    v.dedup_by(|b, a| (sc.notes[*a].start - sc.notes[*b].start).abs() < 1e-6);
    v
}

pub struct ExchangeReport {
    pub gap: f64,
    pub ratio: f64,
    pub pitch: f64,
    pub inversion: f64,
    pub rhythm: f64,
    pub levels: (f64, f64),
    pub ends: (&'static str, &'static str),
    pub issues: Vec<String>,
}

pub fn dialogue(sc: &Score, segs: &[Seg], keys: &[(i32, bool)], exs: &[Exchange], label: &dyn Fn(usize) -> String, role: &dyn Fn(usize) -> Role) -> Vec<ExchangeReport> {
    let lvl = |v: &[usize]| v.iter().map(|&i| sc.level(sc.notes[i].part, sc.notes[i].staff, sc.notes[i].start)).sum::<f64>() / v.len().max(1) as f64;
    let end_kind = |i: usize| -> &'static str {
        let n = &sc.notes[i];
        let (t, minor) = keys[n.bar];
        let root_ok = harm::seg_at(segs, n.start).map_or(true, |s| segs[s].chord.root == t);
        let third = if minor { 3 } else { 4 };
        if root_ok && (n.pc() == t || n.pc() == (t + third) % 12) {
            "closed"
        } else {
            "open"
        }
    };
    // when a line starts and ends: its own notes (the top line), not the accompaniment around it
    let span = |v: &[usize]| -> (f64, f64) { (v.iter().map(|&i| sc.notes[i].t0).fold(f64::MAX, f64::min), v.iter().map(|&i| sc.notes[i].t1).fold(f64::MIN, f64::max)) };
    let mut out = Vec::new();
    for e in exs {
        let c = top_line(sc, e.call.0, e.call.1, e.call.2, role);
        let mut rep = ExchangeReport { gap: 0.0, ratio: 0.0, pitch: 0.0, inversion: 0.0, rhythm: 0.0, levels: (lvl(&c), 0.0), ends: ("—", "—"), issues: Vec::new() };
        if c.is_empty() {
            rep.issues.push(format!("{} plays nothing in the call's bars", label(e.call.0)));
            out.push(rep);
            continue;
        }
        let (c0, c1) = span(&c);
        rep.ends.0 = end_kind(*c.last().unwrap());
        let Some(ans) = e.answer else {
            // a call left unanswered on purpose: nothing to compare
            out.push(rep);
            continue;
        };
        let a = top_line(sc, ans.0, ans.1, ans.2, role);
        if a.is_empty() {
            rep.issues.push(format!("{} plays nothing in the answer's bars", label(ans.0)));
            out.push(rep);
            continue;
        }
        let (a0, a1) = span(&a);
        rep.gap = a0 - c1;
        rep.ratio = (a1 - a0) / (c1 - c0).max(1e-6);
        rep.levels.1 = lvl(&a);
        rep.ends.1 = end_kind(*a.last().unwrap());
        let iv = |v: &[usize]| v.windows(2).map(|w| sc.notes[w[1]].midi - sc.notes[w[0]].midi).collect::<Vec<i32>>();
        let (ci, ai) = (iv(&c), iv(&a));
        let n = ci.len().min(ai.len()).min(6);
        if n > 0 {
            rep.pitch = (0..n).filter(|&i| (ci[i] - ai[i]).abs() <= 1).count() as f64 / n as f64;
            rep.inversion = (0..n).filter(|&i| (ci[i] + ai[i]).abs() <= 1).count() as f64 / n as f64;
        }
        let du = |v: &[usize]| v.iter().map(|&i| sc.notes[i].dur).collect::<Vec<f64>>();
        let (cd, ad) = (du(&c), du(&a));
        let m = cd.len().min(ad.len()).min(7);
        if m > 0 {
            rep.rhythm = (0..m).filter(|&i| ((cd[i] / cd[0]) / (ad[i] / ad[0]) - 1.0).abs() < 0.3).count() as f64 / m as f64;
        }
        let k = e.kind.as_str();
        // a step, allowing the answer to take it up in another octave
        let first_step = { let d = (sc.notes[a[0]].midi - sc.notes[*c.last().unwrap()].midi).rem_euclid(12); d.min(12 - d) };
        let overlap_ok = k == "stretto";
        let late_ok = k == "delayed";
        if rep.gap < -0.3 && !overlap_ok {
            rep.issues.push(format!("the answer starts {:.1} s before the call has finished: it talks over it", -rep.gap));
        }
        if rep.gap > 2.5 && !late_ok {
            rep.issues.push(format!("the answer comes {:.1} s after the call: the thread breaks", rep.gap));
        }
        match k {
            "imitation" | "echo" | "variation" | "stretto" => {
                if !(0.4..=2.5).contains(&rep.ratio) {
                    rep.issues.push(format!("the answer is {:.1}× the call's length: not a phrase answering a phrase", rep.ratio));
                }
            }
            "consequent" => {
                if !(0.7..=1.45).contains(&rep.ratio) {
                    rep.issues.push(format!("a consequent {:.1}× the length of its antecedent: periods balance", rep.ratio));
                }
            }
            _ => {}
        }
        let related = rep.pitch.max(rep.inversion);
        match k {
            "imitation" | "stretto" if related < 0.6 || rep.rhythm < 0.5 => rep.issues.push(format!("an imitation should be recognisable: intervals match {:.0}%, rhythm {:.0}%", related * 100.0, rep.rhythm * 100.0)),
            "echo" if rep.pitch < 0.7 => rep.issues.push(format!("an echo repeats what it heard: intervals match only {:.0}%", rep.pitch * 100.0)),
            "variation" if related.max(rep.rhythm) < 0.4 => rep.issues.push(format!("a variation should keep something of the call: intervals match {:.0}%, rhythm {:.0}%", related * 100.0, rep.rhythm * 100.0)),
            "completion" if first_step > 5 => rep.issues.push(format!("a completion picks up where the call stopped, but it starts {first_step} semitones away")),
            _ => {}
        }
        if matches!(k, "completion" | "consequent") {
            if rep.ends.0 == "closed" {
                rep.issues.push("the call already ends closed: it asks nothing for the answer to finish".into());
            }
            if rep.ends.1 == "open" {
                rep.issues.push("the answer ends open: it does not finish the thought".into());
            }
        }
        let dl = rep.levels.1 - rep.levels.0;
        match k {
            "echo" if dl > -0.75 => rep.issues.push(format!("an echo should be softer than its call ({} → {})", crate::dynamics::name_of(rep.levels.0), crate::dynamics::name_of(rep.levels.1))),
            "argument" if dl < 0.0 => rep.issues.push("an argument answers louder, not softer".into()),
            "imitation" | "completion" | "consequent" | "variation" if dl.abs() > 1.25 => rep.issues.push(format!("the answer is {} steps {} than the call ({} → {}): it doesn't sound like the same conversation", dl.abs().round(), if dl > 0.0 { "louder" } else { "softer" }, crate::dynamics::name_of(rep.levels.0), crate::dynamics::name_of(rep.levels.1))),
            _ => {}
        }
        out.push(rep);
    }
    out
}

pub struct Solo {
    pub part: usize,
    pub bars: (usize, usize),
    pub secs: f64,
    pub phrases: usize,
    pub shaped: usize,
    pub tempo_changes: usize,
    pub pedal: Option<bool>,
    pub slurred: Option<f64>,
    pub issues: Vec<String>,
}

/// exposed melody passages and how carefully they are shaped
pub fn solos(sc: &Score, inst: &[Inst], role: &dyn Fn(usize) -> Role) -> Vec<Solo> {
    let lv = |i: usize| sc.level(sc.notes[i].part, sc.notes[i].staff, sc.notes[i].start);
    let mut out = Vec::new();
    for p in 0..sc.parts.len() {
        // the part's melody line: its highest note at each onset where it carries the melody
        let mut line: Vec<usize> = (0..sc.notes.len()).filter(|&i| sc.notes[i].part == p && !sc.notes[i].unpitched && role(i) == Role::Melody).collect();
        line.sort_by(|&a, &b| sc.notes[a].start.partial_cmp(&sc.notes[b].start).unwrap().then(sc.notes[b].midi.cmp(&sc.notes[a].midi)));
        line.dedup_by(|b, a| (sc.notes[*a].start - sc.notes[*b].start).abs() < 1e-6);
        // exposed: nothing else sounds, or at most three parts a step or more under it
        let exposed: Vec<usize> = line
            .iter()
            .copied()
            .filter(|&i| {
                let n = &sc.notes[i];
                let others: Vec<usize> = (0..sc.notes.len()).filter(|&j| sc.notes[j].part != p && !sc.notes[j].unpitched && sc.notes[j].start <= n.start + 1e-6 && sc.notes[j].end() > n.start + 1e-6).collect();
                let mut parts: Vec<usize> = others.iter().map(|&j| sc.notes[j].part).collect();
                parts.sort();
                parts.dedup();
                let loudest = others.iter().map(|&j| lv(j)).fold(f64::NEG_INFINITY, f64::max);
                parts.is_empty() || (parts.len() <= 3 && loudest <= lv(i) - 1.0 + 1e-6)
            })
            .collect();
        // passages: exposed notes less than 2.5 s apart
        let mut passages: Vec<Vec<usize>> = Vec::new();
        for &i in &exposed {
            match passages.last_mut() {
                Some(v) if sc.notes[i].t0 - sc.notes[*v.last().unwrap()].t1 < 2.5 => v.push(i),
                _ => passages.push(vec![i]),
            }
        }
        let fam = inst[p].family;
        // slur state of every note of the part
        let mut in_slur = vec![false; sc.notes.len()];
        {
            let mut v: Vec<usize> = (0..sc.notes.len()).filter(|&i| sc.notes[i].part == p).collect();
            v.sort_by(|&a, &b| sc.notes[a].start.partial_cmp(&sc.notes[b].start).unwrap());
            let mut on = false;
            for i in v {
                if sc.notes[i].slur_start {
                    on = true;
                }
                in_slur[i] = on || sc.notes[i].slur_stop;
                if sc.notes[i].slur_stop {
                    on = false;
                }
            }
        }
        for v in passages {
            let (s0, s1) = (sc.notes[v[0]].t0, sc.notes[*v.last().unwrap()].t1);
            if s1 - s0 < 4.0 || v.len() < 4 {
                continue;
            }
            let (q0, q1) = (sc.notes[v[0]].start, sc.notes[*v.last().unwrap()].end());
            let mut solo = Solo { part: p, bars: (sc.notes[v[0]].bar, sc.notes[*v.last().unwrap()].bar), secs: s1 - s0, phrases: 0, shaped: 0, tempo_changes: 0, pedal: None, slurred: None, issues: Vec::new() };
            // phrases: split at rests of 0.3 s, breath marks, or one slur ending where the next begins
            let mut phrases: Vec<Vec<usize>> = vec![vec![v[0]]];
            for w in v.windows(2) {
                let (a, b) = (&sc.notes[w[0]], &sc.notes[w[1]]);
                if b.t0 - a.t1 >= 0.3 || a.arts & BREATH != 0 || (a.slur_stop && b.slur_start) {
                    phrases.push(vec![w[1]]);
                } else {
                    phrases.last_mut().unwrap().push(w[1]);
                }
            }
            let mut flat_bars = Vec::new();
            let mut soft_peaks = Vec::new();
            let mut prev: Option<(Vec<i32>, Vec<i64>, Vec<i64>)> = None;
            let mut repeats = Vec::new();
            for ph in &phrases {
                let (t0, t1) = (sc.notes[ph[0]].t0, sc.notes[*ph.last().unwrap()].t1);
                let sig = (
                    ph.iter().map(|&i| sc.notes[i].midi).collect::<Vec<i32>>(),
                    ph.iter().map(|&i| (sc.notes[i].dur * 48.0).round() as i64).collect::<Vec<i64>>(),
                    ph.iter().map(|&i| (lv(i) * 4.0).round() as i64).collect::<Vec<i64>>(),
                );
                if prev.as_ref() == Some(&sig) {
                    repeats.push(sc.notes[ph[0]].bar);
                }
                prev = Some(sig);
                if ph.len() < 3 || t1 - t0 < 1.5 {
                    continue;
                }
                solo.phrases += 1;
                let levels: Vec<f64> = ph.iter().map(|&i| lv(i)).collect();
                let (lo, hi) = levels.iter().fold((f64::MAX, f64::MIN), |(a, b), &x| (a.min(x), b.max(x)));
                let (pq0, pq1) = (sc.notes[ph[0]].start, sc.notes[*ph.last().unwrap()].end());
                let wedge = sc.parts[p].wedges.iter().any(|&(a, b, _, _)| a < pq1 - 1e-6 && b > pq0 + 1e-6);
                if hi - lo >= 0.4 || wedge {
                    solo.shaped += 1;
                } else {
                    flat_bars.push(sc.notes[ph[0]].bar);
                }
                let top = ph.iter().copied().max_by_key(|&i| (sc.notes[i].midi, -(sc.notes[i].start * 48.0) as i64)).unwrap();
                let mean = levels.iter().sum::<f64>() / levels.len() as f64;
                if lv(top) < mean - 0.3 {
                    soft_peaks.push(sc.notes[top].bar);
                }
            }
            solo.tempo_changes = sc.tempo.iter().filter(|&&(q, _)| q > q0 + 1e-6 && q < q1 + 4.0).count();
            if fam == Family::Keyboard || fam == Family::Harp {
                let ped = &sc.parts[p].pedals;
                let down_at_start = ped.iter().filter(|x| x.0 <= q0 + 1e-6).last().map_or(false, |x| x.2 != 'e');
                solo.pedal = Some(down_at_start || ped.iter().any(|x| x.0 > q0 && x.0 < q1));
            } else if matches!(fam, Family::Woodwind | Family::Brass | Family::Voice | Family::StringSolo | Family::StringSection) {
                solo.slurred = Some(v.iter().filter(|&&i| in_slur[i]).count() as f64 / v.len() as f64);
            }
            if !flat_bars.is_empty() {
                solo.issues.push(format!("{} of {} phrases keep one dynamic from start to end (bars {})", flat_bars.len(), solo.phrases, flat_bars.iter().map(|b| (b + 1).to_string()).collect::<Vec<_>>().join(", ")));
            }
            if !soft_peaks.is_empty() {
                solo.issues.push(format!("the phrase's highest note is softer than the rest of it (bars {})", soft_peaks.iter().map(|b| (b + 1).to_string()).collect::<Vec<_>>().join(", ")));
            }
            if solo.tempo_changes == 0 && solo.secs >= 8.0 {
                solo.issues.push("the tempo never moves: no rubato at the ends of phrases".into());
            }
            if !repeats.is_empty() {
                solo.issues.push(format!("a phrase repeats the one before note for note, at the same dynamics (bars {})", repeats.iter().map(|b| (b + 1).to_string()).collect::<Vec<_>>().join(", ")));
            }
            if solo.pedal == Some(false) {
                solo.issues.push("no pedal: a piano solo without it sounds dry and broken up".into());
            }
            if solo.slurred.map_or(false, |s| s < 0.3) {
                solo.issues.push(format!("only {:.0}% of the notes are slurred: each one is attacked separately", solo.slurred.unwrap() * 100.0));
            }
            out.push(solo);
        }
    }
    out
}
