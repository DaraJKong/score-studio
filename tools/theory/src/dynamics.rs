//! Dynamics and mood. Each written dynamic is judged as a player reads it: does it fit the mood
//! of the passage and the part's role, does it contradict its own expression mark, does the
//! part burst in above everything around it, do hairpins and builds arrive where they point?
//!
//! The dynamics come before the mix. A sample library answers a dynamic with a different tone
//! (a harder attack, a brighter layer), which no fader can undo, so a dynamic chosen to fix a
//! level is a wrong dynamic. The calibration table (tools/calibrate) says how each Muse Sounds
//! instrument answers each dynamic; it shows where a written dynamic barely sounds at all.

use crate::form::Section;
use crate::inst::{Family, Inst};
use crate::lines::Role;
use crate::xml::Score;
use std::collections::{BTreeMap, HashMap};

pub const SOFT_WORDS: [&str; 12] = ["dolce", "tranquill", "calm", "sotto voce", "humming", "lontano", "delicat", "teneramente", "morendo", "sussurr", "lullaby", "dolciss"];
pub const LOUD_WORDS: [&str; 7] = ["marcato", "feroce", "con forza", "pesante", "furioso", "con fuoco", "brillante"];

pub fn level_of(name: &str) -> Option<f64> {
    let names = ["pppp", "ppp", "pp", "p", "mp", "mf", "f", "ff", "fff", "ffff"];
    names.iter().position(|n| *n == name).map(|i| i as f64)
}
pub fn name_of(l: f64) -> &'static str {
    let names = ["pppp", "ppp", "pp", "p", "mp", "mf", "f", "ff", "fff", "ffff"];
    names[(l.round().clamp(0.0, 9.0)) as usize]
}

/// The mood of a stretch of bars and the dynamics it asks for (`<base>.mood.tsv`:
/// "bars  mood  lowest-highest", e.g. "40-47  tender: he listens  pp-p").
pub struct Mood {
    pub bar0: usize,
    pub bar1: usize, // exclusive
    pub text: String,
    pub lo: f64,
    pub hi: f64,
}

pub fn load_moods(path: Option<&str>, nb: usize) -> Vec<Mood> {
    let mut v = Vec::new();
    let Some(t) = path.and_then(|p| std::fs::read_to_string(p).ok()) else { return v };
    for l in t.lines() {
        let l = l.split('#').next().unwrap_or("").trim_end();
        let f: Vec<&str> = l.split('\t').map(str::trim).filter(|s| !s.is_empty()).collect();
        if f.len() < 3 {
            continue;
        }
        let (a, b) = f[0].split_once('-').unwrap_or((f[0], f[0]));
        let (Ok(a), Ok(b)) = (a.parse::<usize>(), b.parse::<usize>()) else { continue };
        let (lo, hi) = f[2].split_once('-').unwrap_or((f[2], f[2]));
        let (Some(lo), Some(hi)) = (level_of(lo), level_of(hi)) else { continue };
        v.push(Mood { bar0: a - 1, bar1: b.min(nb), text: f[1].to_string(), lo, hi });
    }
    v
}

/// The mix file: a gain per part, and the fader ridden to other gains through named sections
/// ("pno -3 morning5=+1", "vc 0 climb=8:25:0": +8 reached over 25 s from the climb's start).
#[derive(Default)]
pub struct Mix {
    pub base: HashMap<String, f64>,
    /// per part: (section, gain, optional (ramp seconds, delay seconds))
    pub rides: HashMap<String, Vec<(String, f64, Option<(f64, f64)>)>>,
}

pub fn load_mix(path: Option<&str>) -> Mix {
    let mut m = Mix::default();
    let Some(t) = path.and_then(|p| std::fs::read_to_string(p).ok()) else { return m };
    for l in t.lines() {
        let l = l.split('#').next().unwrap_or("");
        let f: Vec<&str> = l.split_whitespace().collect();
        let (Some(id), Some(g)) = (f.first(), f.get(1).and_then(|g| g.parse::<f64>().ok())) else { continue };
        m.base.insert(id.to_string(), g);
        // "section=gain[:ramp[:delay]]": the gain held through the section
        let rides: Vec<(String, f64, Option<(f64, f64)>)> = f[2..]
            .iter()
            .filter_map(|r| r.split_once('='))
            .filter_map(|(s, g)| {
                let mut v = g.split(':');
                let gain = v.next()?.parse().ok()?;
                let ramp = v.next().and_then(|r| r.parse().ok()).map(|r| (r, v.next().and_then(|d| d.parse().ok()).unwrap_or(0.0)));
                Some((s.to_string(), gain, ramp))
            })
            .collect();
        if !rides.is_empty() {
            m.rides.insert(id.to_string(), rides);
        }
    }
    m
}

impl Mix {
    pub fn gain(&self, id: &str) -> f64 {
        *self.base.get(id).unwrap_or(&0.0)
    }
    /// the gain in force in each bar
    pub fn per_bar(&self, id: &str, secs: &[Section], nb: usize) -> Vec<f64> {
        let mut v = vec![self.gain(id); nb];
        for (name, g, _) in self.rides.get(id).map(|r| r.as_slice()).unwrap_or(&[]) {
            for s in secs.iter().filter(|s| &s.name == name) {
                for x in &mut v[s.bar0..s.bar1.min(nb)] {
                    *x = *g;
                }
            }
        }
        v
    }
    /// the gain at time t, ramps included, as tools/musan rides the fader: into each section the
    /// fader moves to that section's gain over its ramp, from its start plus the delay (by
    /// default a rise starts a second early and a fall on the section, both over a second).
    /// `secs` holds each section's name and start time.
    pub fn at(&self, id: &str, secs: &[(String, f64)], t: f64) -> f64 {
        let base = self.gain(id);
        let Some(rides) = self.rides.get(id) else { return base };
        let target = |s: &str| rides.iter().find(|r| r.0 == s).map_or(base, |r| r.1);
        let mut cur = secs.first().map_or(base, |s| target(&s.0));
        for k in 1..secs.len() {
            let (from, to) = (target(&secs[k - 1].0), target(&secs[k].0));
            if (to - from).abs() < 1e-9 {
                continue;
            }
            let (ramp, delay) = rides.iter().find(|r| r.0 == secs[k].0).and_then(|r| r.2).unwrap_or(if to > from { (1.0, -1.0) } else { (1.0, 0.0) });
            let a = secs[k].1 + delay;
            let b = a + ramp.max(1e-3);
            if t < a {
                break;
            }
            cur = if t >= b { to } else { from + (to - from) * (t - a) / (b - a) };
        }
        cur
    }
}

/// How the sample library answers each dynamic: instrument name -> loudness (LUFS) per level,
/// measured on one comfortable note (tools/calibrate/dynamics.cms). When the register table
/// exists (tools/calibrate/registers.cms), the same instrument measured on several notes at pp,
/// mf and ff: (midi, level, loudness, whether it is the main table's note). When the run table
/// exists (tools/calibrate/connected.cms), what a way of playing adds to a single note:
/// (instrument, technique) -> (level, dB) for "run" (notes of up to four seconds that run
/// together), "long" (a longer note at the end of a run), "roll" and "accent"; and runs and
/// rolls on the register table's notes, as the register table holds single notes. When the hit
/// table exists, the sound of one stroke on each drum at every dynamic: its loudness in steps of
/// 0.1 s from the stroke.
pub struct Calib {
    rows: HashMap<String, [Option<f64>; 10]>,
    reg: HashMap<String, Vec<(i32, f64, f64, bool)>>,
    tech: HashMap<(String, String), Vec<(f64, f64)>>,
    tech_reg: HashMap<(String, String), Vec<(i32, f64, f64, bool)>>,
    hits: HashMap<String, Vec<(f64, f64, Vec<f64>)>>,
}

pub fn load_calib(path: &str) -> Option<Calib> {
    let t = std::fs::read_to_string(path).ok()?;
    let mut rows: HashMap<String, [Option<f64>; 10]> = HashMap::new();
    for l in t.lines().skip(1) {
        let f: Vec<&str> = l.split('\t').collect();
        if f.len() < 4 {
            continue;
        }
        if let (Some(lv), Ok(lufs)) = (level_of(f[2]), f[3].parse::<f64>()) {
            rows.entry(f[1].to_string()).or_insert([None; 10])[lv as usize] = Some(lufs);
        }
    }
    // the register table, beside the main one
    let mut reg: HashMap<String, Vec<(i32, f64, f64, bool)>> = HashMap::new();
    if let Ok(t) = std::fs::read_to_string(path.replace("muse-dynamics.tsv", "muse-registers.tsv")) {
        for l in t.lines().skip(1) {
            let f: Vec<&str> = l.split('\t').collect();
            if f.len() < 7 {
                continue;
            }
            // part, instrument, note, midi, reference, dynamic, loudness, ...
            if let (Ok(midi), Some(lv), Ok(lufs)) = (f[3].parse::<i32>(), level_of(f[5]), f[6].parse::<f64>()) {
                reg.entry(f[1].to_string()).or_default().push((midi, lv, lufs, f[4] == "yes"));
            }
        }
    }
    // the run table: part, instrument, dynamic, technique, single, loudness, gain
    let mut tech: HashMap<(String, String), Vec<(f64, f64)>> = HashMap::new();
    if let Ok(t) = std::fs::read_to_string(path.replace("muse-dynamics.tsv", "muse-runs.tsv")) {
        for l in t.lines().skip(1) {
            let f: Vec<&str> = l.split('\t').collect();
            if f.len() < 7 {
                continue;
            }
            if let (Some(lv), Ok(db)) = (level_of(f[2]), f[6].parse::<f64>()) {
                tech.entry((f[1].to_string(), f[3].to_string())).or_default().push((lv, db));
            }
        }
        for v in tech.values_mut() {
            v.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
        }
    }
    // runs and rolls across the range: part, instrument, note, midi, reference, dynamic, loudness, technique
    let mut tech_reg: HashMap<(String, String), Vec<(i32, f64, f64, bool)>> = HashMap::new();
    if let Ok(t) = std::fs::read_to_string(path.replace("muse-dynamics.tsv", "muse-run-registers.tsv")) {
        for l in t.lines().skip(1) {
            let f: Vec<&str> = l.split('\t').collect();
            if f.len() < 8 {
                continue;
            }
            if let (Ok(midi), Some(lv), Ok(lufs)) = (f[3].parse::<i32>(), level_of(f[5]), f[6].parse::<f64>()) {
                tech_reg.entry((f[1].to_string(), f[7].to_string())).or_default().push((midi, lv, lufs, f[4] == "yes"));
            }
        }
    }
    // the hit table: part, instrument, dynamic, time, loudness, in steps of 0.1 s
    let mut hits: HashMap<String, Vec<(f64, f64, Vec<f64>)>> = HashMap::new();
    if let Ok(t) = std::fs::read_to_string(path.replace("muse-dynamics.tsv", "muse-hits.tsv")) {
        for l in t.lines().skip(1) {
            let f: Vec<&str> = l.split('\t').collect();
            if f.len() < 5 {
                continue;
            }
            if let (Some(lv), Ok(time), Ok(lufs)) = (level_of(f[2]), f[3].parse::<f64>(), f[4].parse::<f64>()) {
                let v = hits.entry(f[1].to_string()).or_default();
                match v.iter_mut().find(|x| (x.0 - lv).abs() < 1e-9) {
                    Some(x) => x.2.push(lufs),
                    None => v.push((lv, time, vec![lufs])),
                }
            }
        }
        for v in hits.values_mut() {
            v.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
        }
    }
    Some(Calib { rows, reg, tech, tech_reg, hits })
}

impl Calib {
    /// the loudness (LUFS) of one held note of `inst` at dynamic level `lv` (hairpins give
    /// fractions) and pitch `midi`: the main table at its own note, moved by the register table's
    /// difference between `midi` and that note, at the measured dynamic nearest `lv`. `forte`
    /// marks a voice of Muse Choir, whose brighter forte tone starts at f. A note played in a run
    /// or a roll (`tech`) moves along that technique's own curve across the range, where it was
    /// measured.
    pub fn level(&self, inst: &str, lv: f64, midi: i32, forte: bool, tech: Option<&str>) -> Option<f64> {
        let r = self.rows.get(inst)?;
        let at = |i: usize| -> Option<f64> { r.get(i).copied().flatten() };
        let lv = lv.clamp(0.0, 9.0);
        let (lo, hi) = (lv.floor() as usize, (lv.ceil() as usize).min(9));
        // below the quietest measured step, 6 dB per step
        let get = |i: usize| -> Option<f64> { at(i).or_else(|| (i + 1..10).find_map(|j| at(j).map(|x| x - 6.0 * (j - i) as f64))) };
        let (a, b) = (get(lo)?, get(hi)?);
        let base = a + (b - a) * (lv - lo as f64);
        Some(base + self.register(inst, lv, midi, forte, tech))
    }
    /// how far pitch `midi` sounds from the main table's note, along the register curve of the
    /// way it is played (`tech`) where it was measured, else of single notes
    pub fn register(&self, inst: &str, lv: f64, midi: i32, forte: bool, tech: Option<&str>) -> f64 {
        let curve = tech.and_then(|t| self.tech_reg.get(&(inst.to_string(), t.to_string()))).or_else(|| self.reg.get(inst));
        curve.map_or(0.0, |v| Self::register_offset(v, lv, midi, forte))
    }
    /// the sound of one note struck or plucked at dynamic level `lv`: when it starts relative to
    /// the written onset (s), and its loudness (LUFS) in steps of 0.1 s from there, between the
    /// two measured dynamics nearest `lv`; None if the instrument was not measured. A drum's
    /// stroke rings out; a keyboard's, harp's or guitar's note was held 3 s, then released.
    pub fn hit(&self, inst: &str, lv: f64) -> Option<(f64, Vec<f64>)> {
        let v = self.hits.get(inst)?;
        let (first, last) = (v.first()?, v.last()?);
        if lv <= first.0 {
            return Some((first.1, first.2.clone()));
        }
        if lv >= last.0 {
            return Some((last.1, last.2.clone()));
        }
        let k = v.iter().position(|x| x.0 >= lv)?;
        let (a, b) = (&v[k - 1], &v[k]);
        let w = (lv - a.0) / (b.0 - a.0);
        Some((a.1, a.2.iter().zip(&b.2).map(|(x, y)| x + (y - x) * w).collect()))
    }
    /// whether the register table measured this instrument
    pub fn has_registers(&self, inst: &str) -> bool {
        self.reg.contains_key(inst)
    }
    /// what a technique ("run", "long" or "roll") adds to a single note of `inst` at level `lv`,
    /// in dB, between the measured dynamics; None if it was not measured
    pub fn gain(&self, inst: &str, tech: &str, lv: f64) -> Option<f64> {
        let v = self.tech.get(&(inst.to_string(), tech.to_string()))?;
        let (first, last) = (v.first()?, v.last()?);
        if lv <= first.0 {
            return Some(first.1);
        }
        if lv >= last.0 {
            return Some(last.1);
        }
        let k = v.iter().position(|x| x.0 >= lv)?;
        let (a, b) = (v[k - 1], v[k]);
        Some(a.1 + (b.1 - a.1) * (lv - a.0) / (b.0 - a.0))
    }
    /// how far `midi` sounds from the main table's note along a curve of the register table
    /// (midi, level, loudness, whether it is the main table's note)
    fn register_offset(v: &[(i32, f64, f64, bool)], lv: f64, midi: i32, forte: bool) -> f64 {
        // the measured dynamic nearest lv; halfway between two, the softer, except that a voice
        // sings f in its forte tone, with the curve of its ff
        let Some(near) = v.iter().map(|x| x.1).min_by(|a, b| {
            let (da, db) = ((a - lv).abs(), (b - lv).abs());
            da.partial_cmp(&db).unwrap().then(if forte { b.partial_cmp(a).unwrap() } else { a.partial_cmp(b).unwrap() })
        }) else {
            return 0.0;
        };
        let mut pts: Vec<(i32, f64, bool)> = v.iter().filter(|x| (x.1 - near).abs() < 1e-6).map(|x| (x.0, x.2, x.3)).collect();
        pts.sort_by_key(|x| x.0);
        let Some(reference) = pts.iter().find(|x| x.2).map(|x| x.1) else { return 0.0 };
        let interp = |m: i32| -> f64 {
            if m <= pts[0].0 {
                return pts[0].1;
            }
            if m >= pts[pts.len() - 1].0 {
                return pts[pts.len() - 1].1;
            }
            let k = pts.iter().position(|x| x.0 >= m).unwrap();
            let (a, b) = (pts[k - 1], pts[k]);
            a.1 + (b.1 - a.1) * (m - a.0) as f64 / (b.0 - a.0) as f64
        };
        interp(midi) - reference
    }
    /// how far under the instrument's own mf a dynamic sounds, and the average dB per step
    /// between them; None if the instrument was not measured
    pub fn under_mf(&self, inst: &str, lv: f64) -> Option<(f64, f64)> {
        let r = self.rows.get(inst)?;
        let l = lv.round().clamp(1.0, 8.0);
        let (a, b) = (r[l as usize]?, r[5]?);
        let steps = (5.0 - l).max(1.0);
        Some((b - a, (b - a) / steps))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Kind {
    Mood,
    Text,
    Entry,
    Arrival,
    Hairpin,
    Jump,
    Library,
    Coupled,
    Quiet,
}

pub struct Issue {
    pub kind: Kind,
    pub part: usize,
    pub bars: Vec<usize>,
    pub mood: Option<usize>,
    pub text: String,
    pub excess: f64, // dynamic steps beyond what the passage asks for
}

pub struct MoodRow {
    pub melody: Option<(f64, f64)>,
    pub others_max: Option<f64>,
    pub outside: Vec<String>,
}

fn weak(i: &Inst) -> bool {
    matches!(i.family, Family::Harp | Family::Guitar) || i.label.to_lowercase().contains("celesta")
}

/// the dynamic last marked at or before quarter q (hairpins not interpolated)
fn mark_at(sc: &Score, p: usize, staff: u8, q: f64) -> f64 {
    sc.mark(p, staff, q)
}

#[allow(clippy::too_many_arguments)]
pub fn check(
    sc: &Score,
    inst: &[Inst],
    role: &dyn Fn(usize) -> Role,
    label: &dyn Fn(usize) -> String,
    secs: &[Section],
    moods: &[Mood],
    calib: Option<&Calib>,
    mix: &Mix,
) -> (Vec<Issue>, Vec<MoodRow>) {
    let nb = sc.measures.len();
    let mut issues: Vec<Issue> = Vec::new();
    let lv = |i: usize| -> f64 {
        let n = &sc.notes[i];
        sc.level(n.part, n.staff, n.start)
    };
    let staff_name = |p: usize, st: u8| -> String { if sc.parts[p].staves > 1 { format!("{}.{}", label(p), st) } else { label(p) } };
    let sec_start: Vec<bool> = (0..nb).map(|b| secs.iter().any(|s| s.bar0 == b)).collect();
    let in_cresc = |p: usize, st: u8, q: f64| -> bool { sc.parts[p].wedges.iter().any(|&(a, b, dir, ws)| dir > 0 && (ws == 0 || ws == st) && q >= a - 1e-6 && q < b - 1e-6) };

    // ---- the mood plan: every note's dynamic against the passage it sits in
    let mut rows: Vec<MoodRow> = Vec::new();
    for (mi, m) in moods.iter().enumerate() {
        let mut mel: Option<(f64, f64)> = None;
        let mut others: Option<f64> = None;
        // (part, staff) -> (highest level, bars, role) above the plan; melody parts under it
        let mut over: HashMap<(usize, u8), (f64, Vec<usize>, Role)> = HashMap::new();
        // in (part, staff) order, as the issues are listed
        let mut under: BTreeMap<(usize, u8), (f64, Vec<usize>)> = BTreeMap::new();
        for (i, n) in sc.notes.iter().enumerate() {
            if n.bar < m.bar0 || n.bar >= m.bar1 {
                continue;
            }
            let l = lv(i);
            let r = role(i);
            if r == Role::Melody {
                let e = mel.get_or_insert((l, l));
                e.0 = e.0.min(l);
                e.1 = e.1.max(l);
            } else if !n.unpitched {
                others = Some(others.map_or(l, |o: f64| o.max(l)));
            }
            let bonus = if matches!(r, Role::Melody | Role::Hits | Role::Perc) || weak(&inst[n.part]) { 1.0 } else { 0.0 };
            if l > m.hi + bonus + 0.25 {
                let e = over.entry((n.part, n.staff)).or_insert((l, Vec::new(), r));
                e.0 = e.0.max(l);
                e.1.push(n.bar);
            }
            if r == Role::Melody && l < m.lo - 1.25 {
                let e = under.entry((n.part, n.staff)).or_insert((l, Vec::new()));
                e.0 = e.0.min(l);
                e.1.push(n.bar);
            }
        }
        let mut outside = Vec::new();
        let mut keys: Vec<_> = over.keys().cloned().collect();
        keys.sort();
        for k in keys {
            let (l, bars, r) = over.remove(&k).unwrap();
            let allowed = m.hi + if matches!(r, Role::Melody | Role::Hits | Role::Perc) || weak(&inst[k.0]) { 1.0 } else { 0.0 };
            outside.push(format!("{} ({}) {}", staff_name(k.0, k.1), r.name(), name_of(l)));
            issues.push(Issue {
                kind: Kind::Mood,
                part: k.0,
                bars,
                mood: Some(mi),
                text: format!("{} ({}) reaches {} where the mood asks for {}–{}{}", staff_name(k.0, k.1), r.name(), name_of(l), name_of(m.lo), name_of(m.hi), if allowed > m.hi { format!(" ({} allowed for its role)", name_of(allowed)) } else { String::new() }),
                excess: l - allowed,
            });
        }
        for (k, (l, bars)) in under {
            issues.push(Issue { kind: Kind::Quiet, part: k.0, bars, mood: Some(mi), text: format!("the melody ({}) sinks to {} where the mood asks for at least {}", staff_name(k.0, k.1), name_of(l), name_of(m.lo)), excess: m.lo - l });
        }
        rows.push(MoodRow { melody: mel, others_max: others, outside });
    }

    // ---- expression marks that contradict their dynamic ("f dolce")
    for (p, part) in sc.parts.iter().enumerate() {
        for (q, w) in &part.words {
            let lw = w.to_lowercase();
            let staff = sc.notes.iter().filter(|n| n.part == p && n.start >= q - 1e-6).min_by(|a, b| a.start.partial_cmp(&b.start).unwrap()).map_or(1, |n| n.staff);
            let l = sc.level(p, staff, *q);
            let bar = sc.bar_at(*q);
            if l >= 6.0 - 1e-6 {
                if let Some(word) = SOFT_WORDS.iter().find(|s| lw.contains(*s)) {
                    let _ = word;
                    issues.push(Issue { kind: Kind::Text, part: p, bars: vec![bar], mood: None, text: format!("{} is marked {} *{}*: the word asks for a gentle tone, the dynamic for a strong one", staff_name(p, staff), name_of(l), w), excess: l - 4.0 });
                }
            }
            if l <= 3.0 + 1e-6 && LOUD_WORDS.iter().any(|s| lw.contains(s)) {
                issues.push(Issue { kind: Kind::Text, part: p, bars: vec![bar], mood: None, text: format!("{} is marked {} *{}*: the word asks for weight, the dynamic for very little", staff_name(p, staff), name_of(l), w), excess: 1.0 });
            }
        }
    }

    // ---- entries that burst in above everything sounding around them
    let mut lanes: HashMap<(usize, u8), Vec<usize>> = HashMap::new();
    for (i, n) in sc.notes.iter().enumerate() {
        lanes.entry((n.part, n.staff)).or_default().push(i);
    }
    let mut lane_keys: Vec<_> = lanes.keys().cloned().collect();
    lane_keys.sort();
    for k in &lane_keys {
        let v = &lanes[k];
        let mut prev_end = f64::NEG_INFINITY;
        for &i in v {
            let n = &sc.notes[i];
            let entry = n.t0 - prev_end >= 2.0;
            prev_end = prev_end.max(n.t1);
            if !entry || n.unpitched || matches!(role(i), Role::Hits | Role::Perc) {
                continue;
            }
            let l = lv(i);
            let around = sc
                .notes
                .iter()
                .enumerate()
                .filter(|(_, o)| o.part != n.part && !o.unpitched && o.start <= n.start + 1e-6 && o.end() > n.start + 1e-6)
                .filter(|(j, _)| !matches!(role(*j), Role::Hits | Role::Perc))
                .map(|(_, o)| sc.level(o.part, o.staff, n.start))
                .fold(f64::NEG_INFINITY, f64::max);
            // a soloist a step or two over a soft pad is normal; three steps, or two into mf and up, is not
            let jump = l - around;
            if around.is_finite() && (jump >= 3.0 - 1e-6 || (jump >= 2.0 - 1e-6 && l >= 5.0 - 1e-6)) {
                issues.push(Issue { kind: Kind::Entry, part: n.part, bars: vec![n.bar], mood: None, text: format!("{} enters at {} over a texture at {} or softer ({} steps above it)", staff_name(n.part, n.staff), name_of(l), name_of(around), (l - around).round()), excess: l - around - 1.0 });
            }
        }
    }

    // ---- hairpins that do not arrive where they point
    for (p, part) in sc.parts.iter().enumerate() {
        for &(a, b, dir, ws) in &part.wedges {
            let from = mark_at(sc, p, ws.max(1), a);
            let Some(to) = part.dyns.iter().find(|&&(dq, ds, _)| (dq - b).abs() < 0.26 && (ds == 0 || ds == ws || ws == 0)).map(|x| x.2) else {
                // with no dynamic at its end, MuseScore moves a hairpin by one step only: a fade-out
                // stops short and the note then breaks off
                if dir < 0 && from >= 5.0 {
                    issues.push(Issue { kind: Kind::Hairpin, part: p, bars: vec![sc.bar_at(a)], mood: None, text: format!("{}: a diminuendo from {} with no dynamic at its end: MuseScore fades it by one step only", staff_name(p, ws.max(1)), name_of(from)), excess: 0.5 });
                }
                continue;
            };
            if (dir > 0 && to <= from + 1e-6) || (dir < 0 && to >= from - 1e-6) {
                issues.push(Issue {
                    kind: Kind::Hairpin,
                    part: p,
                    bars: vec![sc.bar_at(a)],
                    mood: None,
                    text: format!("{}: a {} from {} arrives at {}", staff_name(p, ws.max(1)), if dir > 0 { "crescendo" } else { "diminuendo" }, name_of(from), name_of(to)),
                    excess: 0.5,
                });
            }
        }
    }

    // ---- builds that drop back at the arrival
    for s in secs.iter().skip(1) {
        let q = sc.measures[s.bar0].start;
        let q2 = sc.measures[s.bar0.saturating_sub(2)].start;
        for k in &lane_keys {
            let (p, st) = *k;
            let v = &lanes[k];
            let played_before = v.iter().any(|&i| sc.notes[i].bar + 1 == s.bar0 || (sc.notes[i].start < q && sc.notes[i].end() > q - 1.0));
            let Some(&first) = v.iter().find(|&&i| sc.notes[i].bar == s.bar0) else { continue };
            if !played_before || sc.notes[first].unpitched {
                continue;
            }
            let before = sc.level(p, st, q - 0.01);
            let earlier = sc.level(p, st, q2);
            let after = lv(first);
            if before > earlier + 0.5 && after < before - 0.5 {
                issues.push(Issue { kind: Kind::Arrival, part: p, bars: vec![s.bar0], mood: None, text: format!("{} builds from {} to {} and drops back to {} as **{}** arrives", staff_name(p, st), name_of(earlier), name_of(before), name_of(after), s.name), excess: before - after });
            }
        }
    }

    // ---- rises of two steps or more without a crescendo, inside a section
    for (p, part) in sc.parts.iter().enumerate() {
        // a keyboard's staves share one dynamic, so their marks are read as one line
        let shared = part.staves > 1;
        for st in 1..=(if shared { 1 } else { part.staves.max(1) }) {
            let mut marks: Vec<(f64, f64)> = part.dyns.iter().filter(|&&(_, ds, _)| ds == 0 || ds == st || shared).map(|&(q, _, l)| (q, l)).collect();
            marks.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
            marks.dedup_by(|b, a| (a.0 - b.0).abs() < 1e-6 && { a.1 = b.1; true });
            for w in marks.windows(2) {
                let ((q1, l1), (q2, l2)) = (w[0], w[1]);
                let bar = sc.bar_at(q2);
                if l2 - l1 < 2.0 - 1e-6 || sec_start[bar] && (q2 - sc.measures[bar].start).abs() < 1e-6 {
                    continue;
                }
                let wedge = part.wedges.iter().any(|&(a, b, dir, ws)| dir > 0 && (ws == 0 || ws == st || shared) && a < q2 + 1e-6 && b > q1 - 1e-6);
                let playing = sc.notes.iter().any(|n| n.part == p && (n.staff == st || shared) && n.start < q2 && n.end() > q2 - sc.measures[bar].len - 1e-6);
                // a part taking a new role (a pad turning into a solo) takes a new dynamic with it
                let role_at = |q: f64| sc.notes.iter().position(|n| n.part == p && (n.staff == st || shared) && n.start >= q - 1e-6).map(role);
                if !wedge && playing && role_at(q1) == role_at(q2) {
                    issues.push(Issue { kind: Kind::Jump, part: p, bars: vec![bar], mood: None, text: format!("{} jumps from {} to {} without a crescendo", staff_name(p, st), name_of(l1), name_of(l2)), excess: l2 - l1 - 1.0 });
                }
            }
        }
    }

    // ---- one dynamic for both hands: MuseScore applies a mark on one staff of a keyboard or harp
    // to all its staves (the later mark wins), so two hands marked differently at the same moment
    // are not both heard
    for (p, part) in sc.parts.iter().enumerate().filter(|(_, x)| x.staves > 1) {
        let mut seen: Vec<usize> = Vec::new();
        for &(q, s, l) in &part.dyns {
            if s == 0 {
                continue;
            }
            for s2 in (1..=part.staves).filter(|&x| x != s) {
                let other = part.dyns.iter().find(|&&(dq, ds, _)| ds == s2 && (dq - q).abs() < 1e-6).map(|x| (x.0, x.2));
                let Some((oq, ol)) = other else { continue };
                let sounding = sc.notes.iter().any(|n| n.part == p && n.staff == s2 && n.start <= q + 1e-6 && n.end() > q + 1e-6);
                let bar = sc.bar_at(q);
                if sounding && (ol - l).abs() > 0.25 && !seen.contains(&bar) {
                    seen.push(bar);
                    // at the same moment the lower staff, written later in the file, wins
                    let (win, lose, wl, ll) = if (oq - q).abs() < 1e-6 { if s > s2 { (s, s2, l, ol) } else { (s2, s, ol, l) } } else { (s, s2, l, ol) };
                    issues.push(Issue {
                        kind: Kind::Coupled,
                        part: p,
                        bars: vec![bar],
                        mood: None,
                        text: format!("{}.{} is marked {} but {}.{}'s {} sets it too: MuseScore applies one dynamic to both staves, so both play {}", label(p), lose, name_of(ll), label(p), win, name_of(wl), name_of(wl)),
                        excess: (ol - l).abs(),
                    });
                }
            }
        }
    }

    // ---- dynamics the library barely plays: far under the instrument's own mf, by a cliff
    // rather than the usual few dB per step (a fader ride through the section counts)
    if let Some(cal) = calib {
        let mut by: HashMap<(usize, u8, usize), (f64, f64, Vec<usize>)> = HashMap::new();
        for (i, n) in sc.notes.iter().enumerate() {
            let l = lv(i);
            if l >= 4.5 || in_cresc(n.part, n.staff, n.start) {
                continue;
            }
            let Some((under, per_step)) = cal.under_mf(&sc.parts[n.part].inst, l) else { continue };
            let sec = secs.iter().position(|s| n.bar >= s.bar0 && n.bar < s.bar1).unwrap_or(0);
            let ride = mix.per_bar(&label(n.part), secs, nb)[n.bar] - mix.gain(&label(n.part));
            let deficit = under - ride.max(0.0);
            if under >= 15.0 && per_step > 9.5 && deficit >= 12.0 {
                let e = by.entry((n.part, n.staff, sec)).or_insert((l, deficit, Vec::new()));
                e.0 = e.0.min(l);
                e.1 = e.1.max(deficit);
                e.2.push(n.bar);
            }
        }
        let mut keys: Vec<_> = by.keys().cloned().collect();
        keys.sort();
        for k in keys {
            let (l, deficit, bars) = by.remove(&k).unwrap();
            issues.push(Issue {
                kind: Kind::Library,
                part: k.0,
                bars,
                mood: None,
                text: format!("{} at {} sounds about {:.0} dB under its own mf in Muse Sounds{}", staff_name(k.0, k.1), name_of(l), deficit, if deficit >= 20.0 { ": probably inaudible" } else { ", far softer than the step above it" }),
                excess: deficit / 10.0,
            });
        }
    }
    issues.sort_by(|a, b| a.bars.first().cmp(&b.bars.first()).then(a.kind.cmp(&b.kind)));
    (issues, rows)
}
