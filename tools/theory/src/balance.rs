//! The balance before the render. Each part's level while it plays, per section, estimated from
//! the score: every note's written dynamic (hairpins included) at its pitch, looked up in the
//! calibration of Muse Sounds (tools/calibrate), plus the mix's gain and rides at that moment,
//! ramps included. Like `musan balance`, a part's level is the one of its sound while it plays,
//! gated as BS.1770 gates a programme, so the estimate reads what the render's table measures.
//!
//! The calibration holds one note per instrument at every dynamic, the same instruments on five
//! notes across their range (the register table), and what a way of playing adds to a single
//! note (the run table). Swift v1 showed what register alone can miss: the clarinet's lowest
//! notes measured about 9 dB under its calibration note, the basses' low B flat several dB over
//! theirs. Noon v1 showed the rest:
//! - a held sound follows a hairpin while it lasts: its wait's basses held one G1 for four bars
//!   of a crescendo from pp, so each held note of a sustaining instrument is read slice by slice;
//! - notes that run together, with no rest between, are louder than single notes: up to 14 dB on
//!   the solo cello at p, and along a curve of their own across the range. A note longer than
//!   four seconds at the end of a run gets the run table's "long" gain instead, and a staccato,
//!   pizzicato or chord note never runs;
//! - a roll sounds 10-27 dB over a single stroke;
//! - Muse Choir sings f in its forte tone, so its register curve there is the one of its ff.
//!
//! Open Strings showed what a drum's 3-s average misses: a stroke rings on after its written
//! note, loud at first, so a pattern sounds louder than one stroke held. A drum's stroke is
//! placed as it was measured, step by step from the moment it is struck (the hit table). A
//! piano's, a celesta's or a guitar's note is placed the same way, but only until its key or
//! string is let go, or the pedal holding it is: the older renders read the piano 7.7 dB low
//! when its short notes were held at a single note's 3-s average.
//!
//! A previous render corrects what is left. Given the last version's folder (`--prior`), each
//! part's estimate in each section is moved by what that render measured, minus the same
//! estimate made for that version's own score and mix.

use crate::dynamics::{Calib, Mix};
use crate::form::Section;
use crate::inst::{family_of, Family};
use crate::xml::{Note, Score, ACC, ST, TREM};
use std::collections::{HashMap, HashSet};

/// the longest note, in seconds, that still sounds as part of a run (connected.cms: four beats
/// at 70 bpm, 3.4 s, kept the run's gain; five beats, 4.3 s, lost it)
const RUN_NOTE_MAX: f64 = 4.0;

/// whether "pizz." is in force for a part at quarter q, until an "arco"
fn pizz_at(sc: &Score, part: usize, q: f64) -> bool {
    let is = |w: &str, k: &str| w.to_lowercase().contains(k);
    sc.parts[part].words.iter().filter(|(wq, w)| *wq <= q + 1e-6 && (is(w, "pizz") || is(w, "arco"))).max_by(|a, b| a.0.partial_cmp(&b.0).unwrap()).map_or(false, |(_, w)| is(w, "pizz"))
}

/// for every note, whether it runs together with another of its line (same part, staff and
/// voice): one starts as it ends, or ends as it starts. Staccato and pizzicato notes are
/// detached, and rolls are measured on their own. A chord or a double stop does not run: on the
/// solo violin, the solo cello and the violin section its runs measured within 2 dB of its
/// single strokes, where single notes gained 2-19 dB.
pub fn runs(sc: &Score) -> Vec<bool> {
    let key = |n: &crate::xml::Note, q: f64| (n.part, n.staff, n.voice, (q * 960.0).round() as i64);
    let mut onsets: HashMap<(usize, u8, u8, i64), usize> = HashMap::new();
    for n in &sc.notes {
        *onsets.entry(key(n, n.start)).or_default() += 1;
    }
    let joins = |i: usize| -> bool {
        let n = &sc.notes[i];
        n.dur > 1e-6 && n.arts & (ST | TREM) == 0 && !n.unpitched && onsets[&key(n, n.start)] == 1 && !pizz_at(sc, n.part, n.start)
    };
    let (mut starts, mut ends) = (HashSet::new(), HashSet::new());
    for (i, n) in sc.notes.iter().enumerate() {
        if joins(i) {
            starts.insert(key(n, n.start));
            ends.insert(key(n, n.end()));
        }
    }
    sc.notes.iter().enumerate().map(|(i, n)| joins(i) && (starts.contains(&key(n, n.end())) || ends.contains(&key(n, n.start)))).collect()
}

/// adds a sound measured in steps of 0.1 s (as powers), starting at time t, to a timeline of the
/// same steps: each measured step falls across two of the timeline's
fn place(t: f64, p: &[f64], power: &mut [f64]) {
    for (j, &x) in p.iter().enumerate() {
        let a = t / 0.1 + j as f64;
        if x <= 0.0 || a < 0.0 {
            continue;
        }
        let (s, f) = (a.floor() as usize, a - a.floor());
        if s < power.len() {
            power[s] += x * (1.0 - f);
        }
        if s + 1 < power.len() {
            power[s + 1] += x * f;
        }
    }
}

/// when a key or a string is damped, in quarters: when the note is let go, or, on a keyboard
/// (`pedal`), when the sustain pedal holding it then is changed or lifted; at the latest when the
/// same key or string is struck again
fn release(sc: &Score, n: &Note, pedal: bool, again: Option<f64>) -> f64 {
    let end = n.end();
    let mut at = end;
    if pedal {
        let p = &sc.parts[n.part].pedals;
        let down = p.iter().filter(|x| x.0 < end - 1e-6).max_by(|a, b| a.0.partial_cmp(&b.0).unwrap()).map_or(false, |x| x.2 != 'e');
        if down {
            at = p.iter().filter(|x| x.0 >= end - 1e-6 && x.2 != 's').map(|x| x.0).fold(f64::MAX, f64::min);
        }
    }
    again.map_or(at, |a| at.min(a))
}

/// a keyboard's or guitar's note: its measured sound, starting `start` s from the onset,
/// while it is held, then its release as the calibration measured it, which held each note 3 s:
/// what sounded in the half second after it was let go there, worth so many seconds of the level
/// just before
fn held(sc: &Score, n: &Note, until: f64, start: f64, p: &[f64], power: &mut [f64]) {
    const HELD: f64 = 3.0;
    let held = sc.secs(until) - n.t0;
    if held >= HELD {
        place(n.t0 + start, p, power);
        return;
    }
    let k_rel = (((HELD - start) / 0.1).round() as usize).min(p.len());
    let before = if k_rel > 0 { p[k_rel - 1] } else { 0.0 };
    let tail = if before > 0.0 { p[k_rel..(k_rel + 5).min(p.len())].iter().sum::<f64>() * 0.1 / before } else { 0.0 };
    // steps until the release, and the level there, kept for the release's length
    let k = (held - start) / 0.1;
    let kf = k.floor() as usize;
    let at = p.get(kf).copied().unwrap_or(0.0);
    let mut q: Vec<f64> = p.iter().take(kf).copied().collect();
    let (a, b) = (k, k + tail / 0.1);
    for s in kf..(b.ceil() as usize).max(kf + 1) {
        let own = if s == kf { p.get(kf).copied().unwrap_or(0.0) * (k - kf as f64) } else { 0.0 };
        let cover = (b.min(s as f64 + 1.0) - a.max(s as f64)).max(0.0);
        q.push(own + at * cover);
    }
    place(n.t0 + start, &q, power);
}

/// each section's name and start time, as the mix's rides name them
pub fn section_times(sc: &Score, secs: &[Section]) -> Vec<(String, f64)> {
    secs.iter().map(|s| (s.name.clone(), sc.measures[s.bar0].t0)).collect()
}

/// the energy mean of loudness values, in LUFS
fn energy_mean(v: &[f64]) -> f64 {
    10.0 * (v.iter().map(|l| 10f64.powf(l / 10.0)).sum::<f64>() / v.len().max(1) as f64).log10()
}

/// levels (LUFS while playing) and shares of the section played, per group and section. `group`
/// puts a note in a group, or leaves it out; `extra` adds dB per part and section (corrections).
/// Like `musan balance`, each group's sound is followed in blocks of 0.4 s every 0.1 s, and a
/// section keeps only the blocks over -70 LUFS and within 10 LU of their mean, so a loud run
/// sets the level of a section where it is followed by a soft held note.
pub fn estimate(
    sc: &Score,
    secs: &[Section],
    calib: &Calib,
    mix: &Mix,
    label: &dyn Fn(usize) -> String,
    groups: usize,
    group: &dyn Fn(usize) -> Option<usize>,
    extra: &dyn Fn(usize, usize) -> f64,
) -> (Vec<Vec<Option<f64>>>, Vec<Vec<f64>>) {
    const HOP: f64 = 0.1;
    let st = section_times(sc, secs);
    let ns = secs.len();
    let run = runs(sc);
    // when each key or string is struck again, in quarters
    let mut next_same: HashMap<usize, f64> = HashMap::new();
    let mut by_key: HashMap<(usize, i32), Vec<usize>> = HashMap::new();
    for (i, n) in sc.notes.iter().enumerate() {
        by_key.entry((n.part, n.midi)).or_default().push(i);
    }
    for v in by_key.values_mut() {
        v.sort_by(|&a, &b| sc.notes[a].start.partial_cmp(&sc.notes[b].start).unwrap());
        // from the last onset back: the onset of the group after the one being read
        let (mut later, mut group): (Option<f64>, Option<f64>) = (None, None);
        for k in (0..v.len()).rev() {
            let q = sc.notes[v[k]].start;
            if group.map_or(true, |g| (g - q).abs() > 1e-6) {
                later = group;
                group = Some(q);
            }
            if let Some(l) = later {
                next_same.insert(v[k], l);
            }
        }
    }
    // the section sounding at time t
    let sec_at = |t: f64| -> Option<usize> { st.iter().rposition(|s| s.1 <= t + 1e-9) };
    // each group's power (LUFS as energy) per step of 0.1 s
    let steps = (sc.total_secs() / HOP).ceil() as usize + 5;
    let mut power = vec![vec![0.0f64; steps]; groups];
    for (i, n) in sc.notes.iter().enumerate() {
        let Some(g) = group(i) else { continue };
        let inst = &sc.parts[n.part].inst;
        let fam = family_of(&sc.parts[n.part]);
        if calib.level(inst, n.dynamic, n.midi, fam == Family::Voice, None).is_none() {
            continue;
        }
        let roll = n.arts & TREM != 0;
        // a struck or plucked note sounds as it was measured, from the moment it is struck, an
        // accent's gain louder when accented. A drum rings out whatever the note's written
        // length; a keyboard's, harp's or guitar's note is damped when it is let go, or when the
        // pedal is, and then rings on only as long as its own release was measured to
        // The harp keeps the single note's level held: read this way, it measured 6 dB too loud
        // on the older renders, where Muse Sounds' harp is soft on alternate re-plucks and in
        // registers its calibration does not see (tools/calibrate/README.md, Keys)
        if let Some((start, env)) = calib.hit(inst, n.dynamic).filter(|_| !roll && fam != Family::Harp) {
            let Some(si) = sec_at(n.t0) else { continue };
            let accent = if n.arts & ACC != 0 { calib.gain(inst, "accent", n.dynamic).unwrap_or(0.0) } else { 0.0 };
            let gain = calib.register(inst, n.dynamic, n.midi, false, None) + accent + mix.at(&label(n.part), &st, n.t0) + extra(n.part, si);
            let p: Vec<f64> = env.iter().map(|l| if *l > -100.0 { 10f64.powf((l + gain) / 10.0) } else { 0.0 }).collect();
            if matches!(fam, Family::Keyboard | Family::Guitar) {
                let again = next_same.get(&i).copied();
                held(sc, n, release(sc, n, fam == Family::Keyboard, again), start, &p, &mut power[g]);
            } else {
                place(n.t0 + start, &p, &mut power[g]);
            }
            continue;
        }
        // what the way it is played adds: a roll, a run, or a long note ending a run
        let tech = if roll {
            Some("roll")
        } else if run[i] {
            Some(if n.t1 - n.t0 <= RUN_NOTE_MAX { "run" } else { "long" })
        } else {
            None
        };
        // a run or a roll moves across the range along its own curve; a long note ending a run
        // sounds like a single note there
        let curve = tech.filter(|t| *t != "long");
        // a held sound grows and fades with every hairpin while it lasts, so it is read in
        // slices of half a beat; a struck or plucked note keeps the dynamic it was played at
        let held = roll || matches!(fam, Family::Woodwind | Family::Brass | Family::Voice | Family::StringSection | Family::StringSolo) && !pizz_at(sc, n.part, n.start);
        let k = if held { (n.dur / 0.5).ceil().max(1.0) as usize } else { 1 };
        // a staccato note sounds for about half its written length, and the rest of it is
        // silence inside the time the part plays
        let sounding = if n.arts & ST != 0 { 0.5 } else { 1.0 };
        for j in 0..k {
            let (qa, qb) = (n.start + n.dur * j as f64 / k as f64, n.start + n.dur * (j + 1) as f64 / k as f64);
            let lv = if k == 1 { n.dynamic } else { sc.level(n.part, n.staff, (qa + qb) / 2.0) };
            let Some(l) = calib.level(inst, lv, n.midi, fam == Family::Voice, curve) else { continue };
            let l = l + tech.and_then(|t| calib.gain(inst, t, lv)).unwrap_or(0.0);
            let (ta, tb) = if k == 1 { (n.t0, n.t1) } else { (sc.secs(qa), sc.secs(qb)) };
            let Some(si) = sec_at((ta + tb) / 2.0) else { continue };
            let gain = mix.at(&label(n.part), &st, (ta + tb) / 2.0) + extra(n.part, si);
            let p = 10f64.powf((l + gain) / 10.0) * sounding;
            let (a, b) = (ta / HOP, tb / HOP);
            for s in (a.floor() as usize)..(b.ceil() as usize).min(steps) {
                power[g][s] += p * (b.min(s as f64 + 1.0) - a.max(s as f64)).max(0.0);
            }
        }
    }
    let mut level = vec![vec![None; ns]; groups];
    let mut share = vec![vec![0.0; ns]; groups];
    for g in 0..groups {
        for s in 0..ns {
            let t0 = sc.measures[secs[s].bar0].t0;
            let t1 = sc.measures[secs[s].bar1 - 1].t1;
            let (a, b) = (((t0 / HOP) as usize).min(steps), ((t1 / HOP) as usize).min(steps));
            if b <= a {
                continue;
            }
            // blocks of 0.4 s, gated as BS.1770 gates a programme
            let blocks: Vec<f64> = (a..b).map(|i| power[g][i..(i + 4).min(steps)].iter().sum::<f64>() / 4.0).map(|e| if e > 0.0 { 10.0 * e.log10() } else { -120.0 }).collect();
            let abs: Vec<f64> = blocks.iter().copied().filter(|&l| l > -70.0).collect();
            if abs.is_empty() {
                continue;
            }
            let rel = energy_mean(&abs) - 10.0;
            let gated: Vec<f64> = abs.into_iter().filter(|&l| l > rel).collect();
            level[g][s] = Some(energy_mean(&gated));
            share[g][s] = gated.len() as f64 / blocks.len() as f64;
        }
    }
    (level, share)
}

/// the "while each stem plays" table of a `musan balance` report: its section columns (cut to
/// eight letters) and each stem's level per column
pub fn read_measured(path: &str) -> Option<(Vec<String>, HashMap<String, Vec<Option<f64>>>)> {
    let t = std::fs::read_to_string(path).ok()?;
    let mut lines = t.lines().skip_while(|l| !l.starts_with("while each stem plays"));
    lines.next()?;
    let cols: Vec<String> = lines.next()?.split_whitespace().skip(3).map(str::to_string).collect();
    let mut rows = HashMap::new();
    for l in lines {
        let f: Vec<&str> = l.split_whitespace().collect();
        if f.len() < 2 {
            break;
        }
        rows.insert(f[0].to_string(), f[1..].iter().map(|v| v.split('/').next().and_then(|x| x.parse::<f64>().ok())).collect());
    }
    Some((cols, rows))
}

/// the column of a measured table that holds a section (musan cuts the names to eight letters)
pub fn column(cols: &[String], name: &str) -> Option<usize> {
    cols.iter().position(|c| c == name || (c.chars().count() >= 8 && name.starts_with(c.as_str())))
}
