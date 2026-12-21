//! Lines: roles, lanes (voices split out of chords), melodic statistics, and the per-part
//! "player's view" (endurance, breathing, bowing, ledger lines, dynamics coverage).

use crate::inst::{Family, Inst};
use crate::xml::{self, Score};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Role {
    Melody,
    Counter,
    Pad,
    Bass,
    Ostinato,
    Hits,
    Perc,
    Color,
}

impl Role {
    pub fn parse(s: &str) -> Option<Role> {
        Some(match s {
            "melody" => Role::Melody,
            "counter" | "answer" => Role::Counter,
            "pad" => Role::Pad,
            "bass" => Role::Bass,
            "ostinato" | "accomp" => Role::Ostinato,
            "hits" => Role::Hits,
            "perc" => Role::Perc,
            "color" => Role::Color,
            _ => return None,
        })
    }
    pub fn name(self) -> &'static str {
        match self {
            Role::Melody => "melody",
            Role::Counter => "counter",
            Role::Pad => "pad",
            Role::Bass => "bass",
            Role::Ostinato => "ostinato",
            Role::Hits => "hits",
            Role::Perc => "perc",
            Role::Color => "color",
        }
    }
    /// lines whose notes should obey melodic and contrapuntal rules
    pub fn is_line(self) -> bool {
        matches!(self, Role::Melody | Role::Counter | Role::Bass)
    }
}

pub struct Roles {
    pub map: HashMap<(usize, u8, usize), Role>, // (part, staff (0 = all), bar) -> role
    pub explicit: bool,
}

impl Roles {
    pub fn get(&self, part: usize, staff: u8, bar: usize) -> Option<Role> {
        self.map.get(&(part, staff, bar)).or_else(|| self.map.get(&(part, 0, bar))).copied()
    }
}

/// short ids for the parts: from the .cms header ("part hn1 name=..."), else the abbreviation
pub fn part_ids(sc: &Score, cms: Option<&str>) -> Vec<String> {
    let mut by_name: HashMap<String, String> = HashMap::new();
    if let Some(path) = cms {
        if let Ok(t) = std::fs::read_to_string(path) {
            for l in t.lines() {
                let l = l.trim();
                if let Some(rest) = l.strip_prefix("part ") {
                    let id = rest.split_whitespace().next().unwrap_or("").to_string();
                    if let Some(i) = rest.find("name=\"") {
                        let nm = &rest[i + 6..];
                        let nm = &nm[..nm.find('"').unwrap_or(nm.len())];
                        by_name.insert(nm.to_string(), id);
                    }
                }
            }
        }
    }
    sc.parts
        .iter()
        .map(|p| by_name.get(&p.name).cloned().unwrap_or_else(|| p.abbr.to_lowercase().replace(['.', ' '], "")))
        .collect()
}

/// roles file: "from-to  id[.staff]  role" per line (bars 1-based, inclusive); '#' comments
pub fn load_roles(path: Option<&str>, ids: &[String], nbars: usize) -> Roles {
    let mut map = HashMap::new();
    let mut explicit = false;
    if let Some(p) = path {
        if let Ok(t) = std::fs::read_to_string(p) {
            explicit = true;
            for (ln, l) in t.lines().enumerate() {
                let l = l.split('#').next().unwrap_or("").trim();
                if l.is_empty() {
                    continue;
                }
                let f: Vec<&str> = l.split_whitespace().collect();
                if f.len() < 3 {
                    eprintln!("roles line {}: expected 'bars id role'", ln + 1);
                    continue;
                }
                let (a, b) = match f[0].split_once('-') {
                    Some((a, b)) => (a.parse::<usize>().unwrap_or(1), b.parse::<usize>().unwrap_or(nbars)),
                    None => {
                        let x = f[0].parse::<usize>().unwrap_or(1);
                        (x, x)
                    }
                };
                let Some(role) = Role::parse(f[2]) else {
                    eprintln!("roles line {}: unknown role {}", ln + 1, f[2]);
                    continue;
                };
                for id in f[1].split(',') {
                    let (pid, staff) = match id.split_once('.') {
                        Some((x, s)) => (x, s.parse::<u8>().unwrap_or(0)),
                        None => (id, 0),
                    };
                    let Some(pi) = ids.iter().position(|x| x == pid) else {
                        eprintln!("roles line {}: no part {pid}", ln + 1);
                        continue;
                    };
                    for bar in a..=b.min(nbars) {
                        map.insert((pi, staff, bar - 1), role);
                    }
                }
            }
        }
    }
    Roles { map, explicit }
}

/// a voice inside a part: the k-th highest note of each chord of one (part, staff, voice)
pub struct Lane {
    pub part: usize,
    pub staff: u8,
    pub rank: usize,
    pub notes: Vec<usize>, // note indices in time order
}

pub fn lanes(sc: &Score) -> Vec<Lane> {
    let mut streams: HashMap<(usize, u8, u8), Vec<usize>> = HashMap::new();
    for (i, n) in sc.notes.iter().enumerate() {
        if !n.unpitched {
            streams.entry((n.part, n.staff, n.voice)).or_default().push(i);
        }
    }
    let mut keys: Vec<_> = streams.keys().copied().collect();
    keys.sort();
    let mut out = Vec::new();
    for k in keys {
        let idx = &streams[&k];
        // group by start
        let mut groups: Vec<Vec<usize>> = Vec::new();
        for &i in idx {
            match groups.last_mut() {
                Some(g) if (sc.notes[g[0]].start - sc.notes[i].start).abs() < 1e-6 => g.push(i),
                _ => groups.push(vec![i]),
            }
        }
        let maxw = groups.iter().map(|g| g.len()).max().unwrap_or(0);
        for rank in 0..maxw {
            let mut v = Vec::new();
            for g in &groups {
                let mut g2 = g.clone();
                g2.sort_by(|a, b| sc.notes[*b].midi.cmp(&sc.notes[*a].midi));
                if rank < g2.len() {
                    v.push(g2[rank]);
                }
            }
            out.push(Lane { part: k.0, staff: k.1, rank, notes: v });
        }
    }
    out
}

/// role of a note: explicit, else inferred from what the part does in that bar
pub fn role_of(sc: &Score, roles: &Roles, inst: &[Inst], bar_roles: &HashMap<(usize, u8, usize), Role>, note: usize) -> Role {
    let n = &sc.notes[note];
    if n.unpitched {
        return Role::Perc;
    }
    if let Some(r) = roles.get(n.part, n.staff, n.bar) {
        return r;
    }
    if let Some(r) = bar_roles.get(&(n.part, n.staff, n.bar)) {
        return *r;
    }
    if inst[n.part].family == Family::Timpani {
        Role::Perc
    } else {
        Role::Pad
    }
}

/// fallback roles per (part, staff, bar) from the bar's content
pub fn infer_roles(sc: &Score, inst: &[Inst]) -> HashMap<(usize, u8, usize), Role> {
    let mut by: HashMap<(usize, u8, usize), Vec<usize>> = HashMap::new();
    for (i, n) in sc.notes.iter().enumerate() {
        by.entry((n.part, n.staff, n.bar)).or_default().push(i);
    }
    let mut out = HashMap::new();
    // lowest sounding pitched part per bar
    let mut lowest: HashMap<usize, (i32, usize, u8)> = HashMap::new();
    for (&(p, s, b), v) in &by {
        if sc.notes[v[0]].unpitched || matches!(inst[p].family, Family::Timpani | Family::Percussion) {
            continue;
        }
        let mean = v.iter().map(|&i| sc.notes[i].midi).sum::<i32>() / v.len() as i32;
        // a tie goes to the staff lower in the score (the basses under the tuba, the left hand),
        // not to whichever the map happens to visit first
        let e = lowest.entry(b).or_insert((mean, p, s));
        if mean < e.0 || (mean == e.0 && (p, s) > (e.1, e.2)) {
            *e = (mean, p, s);
        }
    }
    for (&(p, s, b), v) in &by {
        let n0 = &sc.notes[v[0]];
        let role = if n0.unpitched || inst[p].family == Family::Percussion {
            Role::Perc
        } else if inst[p].family == Family::Timpani {
            Role::Perc
        } else {
            let onsets = {
                let mut st: Vec<f64> = v.iter().map(|&i| sc.notes[i].start).collect();
                st.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
                st.len()
            };
            let distinct = {
                let mut m: Vec<i32> = v.iter().map(|&i| sc.notes[i].midi).collect();
                m.sort();
                m.dedup();
                m.len()
            };
            let mlen = sc.measures[b].len;
            if lowest.get(&b).map_or(false, |&(_, lp, ls)| lp == p && ls == s) {
                Role::Bass
            } else if onsets <= 2 {
                Role::Pad
            } else if onsets as f64 >= mlen * 1.5 && distinct <= 4 {
                Role::Ostinato
            } else {
                Role::Melody
            }
        };
        out.insert((p, s, b), role);
    }
    out
}

// ------------------------------------------------------------------ melodic statistics

pub struct LineStats {
    pub notes: usize,
    pub steps: usize,
    pub leaps: usize,      // >= perfect 4th
    pub big_leaps: usize,  // >= major 6th
    pub recovered: usize,  // leaps followed by a step the other way
    pub repeated: usize,
    pub lo: i32,
    pub hi: i32,
    pub hi_count: usize,
}

pub fn line_stats(sc: &Score, notes: &[usize]) -> LineStats {
    let mut s = LineStats { notes: notes.len(), steps: 0, leaps: 0, big_leaps: 0, recovered: 0, repeated: 0, lo: 999, hi: -1, hi_count: 0 };
    for &i in notes {
        s.lo = s.lo.min(sc.notes[i].midi);
        s.hi = s.hi.max(sc.notes[i].midi);
    }
    s.hi_count = notes.iter().filter(|&&i| sc.notes[i].midi == s.hi).count();
    for w in notes.windows(3) {
        let a = sc.notes[w[1]].midi - sc.notes[w[0]].midi;
        let b = sc.notes[w[2]].midi - sc.notes[w[1]].midi;
        if a.abs() >= 5 && b != 0 && b.abs() <= 2 && b.signum() != a.signum() {
            s.recovered += 1;
        }
    }
    for w in notes.windows(2) {
        // only count motion inside a phrase (no long rest between)
        if sc.notes[w[1]].t0 - sc.notes[w[0]].t1 > 1.0 {
            continue;
        }
        let d = (sc.notes[w[1]].midi - sc.notes[w[0]].midi).abs();
        match d {
            0 => s.repeated += 1,
            1 | 2 => s.steps += 1,
            _ if d >= 9 => {
                s.leaps += 1;
                s.big_leaps += 1
            }
            _ if d >= 5 => s.leaps += 1,
            _ => {}
        }
    }
    s
}

/// melodic sequences: a figure of 3-5 notes repeated straight away at another pitch level
/// (same rhythm, intervals within a semitone, so diatonic sequences count)
pub fn sequences(sc: &Score, notes: &[usize]) -> Vec<(usize, usize, i32)> {
    let mut out: Vec<(usize, usize, i32)> = Vec::new(); // (bar, figure length, transposition)
    let n = notes.len();
    let mut i = 0;
    while i < n {
        let mut found = false;
        for k in (3..=5).rev() {
            if i + 2 * k > n {
                continue;
            }
            let a = &notes[i..i + k];
            let b = &notes[i + k..i + 2 * k];
            let rhythm_ok = (0..k).all(|j| (sc.notes[a[j]].dur - sc.notes[b[j]].dur).abs() < 1e-6);
            let gap_ok = sc.notes[b[0]].t0 - sc.notes[a[k - 1]].t1 < 0.6;
            let ints_ok = (1..k).all(|j| {
                let x = sc.notes[a[j]].midi - sc.notes[a[j - 1]].midi;
                let y = sc.notes[b[j]].midi - sc.notes[b[j - 1]].midi;
                (x - y).abs() <= 1 && x.signum() == y.signum()
            });
            let shift = sc.notes[b[0]].midi - sc.notes[a[0]].midi;
            let moving = (1..k).any(|j| sc.notes[a[j]].midi != sc.notes[a[j - 1]].midi);
            if rhythm_ok && gap_ok && ints_ok && shift != 0 && shift.abs() <= 7 && moving {
                out.push((sc.notes[a[0]].bar, k, shift));
                i += k;
                found = true;
                break;
            }
        }
        if !found {
            i += 1;
        }
    }
    out
}

// ------------------------------------------------------------------ the player's view

pub struct PartView {
    pub part: usize,
    pub notes: usize,
    pub lo: i32,
    pub hi: i32,
    pub mean: f64,
    pub out_pro: usize,
    pub above_comfort_s: f64, // seconds above the amateur range
    pub below_comfort_s: f64,
    pub sounding_s: f64,
    pub longest_run: (f64, f64, f64, usize), // (seconds, mean dynamic, start time, start bar)
    pub worst_minute: f64,                   // highest share of a 60 s window spent playing
    pub long_bows: Vec<(usize, f64, f64)>,   // (bar, seconds, dynamic) slurs too long for one bow
    pub ledger: Vec<(usize, i32)>,           // (bar, ledger lines) for notes with >= 4
    pub entries_no_dyn: Vec<usize>,          // bars of entries after a long rest without a dynamic
    pub static_long: Vec<usize>,             // bars of notes >= 4 s with no hairpin over them
    pub phrased: f64,                        // share of notes under a slur or with an articulation
}

pub fn part_view(sc: &Score, inst: &[Inst], p: usize) -> Option<PartView> {
    let idx: Vec<usize> = (0..sc.notes.len()).filter(|&i| sc.notes[i].part == p).collect();
    if idx.is_empty() {
        return None;
    }
    let fam = inst[p].family;
    let pitched = !sc.parts[p].unpitched;
    let (mut lo, mut hi, mut wsum, mut tsum) = (999, -1, 0.0, 0.0);
    let (mut out_pro, mut above, mut below) = (0, 0.0, 0.0);
    for &i in &idx {
        let n = &sc.notes[i];
        let d = n.t1 - n.t0;
        if pitched {
            lo = lo.min(n.midi);
            hi = hi.max(n.midi);
            wsum += n.midi as f64 * d;
            tsum += d;
            if let Some((a, b)) = inst[p].pro {
                if n.midi < a || n.midi > b {
                    out_pro += 1;
                }
            }
            if let Some((a, b)) = inst[p].amateur {
                if n.midi > b {
                    above += d;
                }
                if n.midi < a {
                    below += d;
                }
            }
        }
    }
    // playing spans: merge notes into continuous runs, broken by rests of >= 0.4 s or by a breath
    // mark, which sits on the note before the breath
    // (t0, t1, dynamic*dur, bar, onset of the note marked with a breath, if any)
    let mut spans: Vec<(f64, f64, f64, usize, Option<f64>)> = Vec::new();
    let mut order = idx.clone();
    order.sort_by(|a, b| sc.notes[*a].t0.partial_cmp(&sc.notes[*b].t0).unwrap());
    for &i in &order {
        let n = &sc.notes[i];
        let breath = (n.arts & xml::BREATH != 0).then_some(n.t0);
        match spans.last_mut() {
            // the rest of a chord marked with a breath still belongs before it
            Some(s) if n.t0 - s.1 < 0.4 && s.4.map_or(true, |bt| n.t0 <= bt + 1e-6) => {
                s.1 = s.1.max(n.t1);
                s.2 += n.dynamic * (n.t1 - n.t0);
                s.4 = s.4.or(breath);
            }
            _ => spans.push((n.t0, n.t1, n.dynamic * (n.t1 - n.t0), n.bar, breath)),
        }
    }
    let longest = spans
        .iter()
        .map(|s| (s.1 - s.0, s.2 / (s.1 - s.0).max(1e-6), s.0, s.3))
        .fold((0.0, 0.0, 0.0, 0), |a, b| if b.0 > a.0 { b } else { a });
    let sounding: f64 = spans.iter().map(|s| s.1 - s.0).sum();
    let total = sc.total_secs();
    let mut worst = 0.0f64;
    let mut t = 0.0;
    while t + 60.0 <= total.max(60.0) {
        let busy: f64 = spans.iter().map(|s| (s.1.min(t + 60.0) - s.0.max(t)).max(0.0)).sum();
        worst = worst.max(busy / 60.0);
        t += 5.0;
    }
    // bowing: a slur on strings is one bow; how long can a bow last at this dynamic?
    let mut long_bows = Vec::new();
    if matches!(fam, Family::StringSection | Family::StringSolo) {
        let mut open: HashMap<(u8, u8), (f64, f64, f64, usize)> = HashMap::new();
        for &i in &order {
            let n = &sc.notes[i];
            let k = (n.staff, n.voice);
            if n.slur_start {
                open.insert(k, (n.t0, 0.0, 0.0, n.bar));
            }
            if let Some(o) = open.get_mut(&k) {
                o.1 += n.dynamic * (n.t1 - n.t0);
                o.2 += n.t1 - n.t0;
            }
            if n.slur_stop {
                if let Some((t0, dsum, dur, bar)) = open.remove(&k) {
                    let len = n.t1 - t0;
                    let dynm = dsum / dur.max(1e-6);
                    let cap = if dynm >= 6.5 { 3.0 } else if dynm >= 5.5 { 4.0 } else if dynm >= 4.5 { 6.0 } else if dynm >= 3.5 { 8.0 } else { 11.0 };
                    if len > cap {
                        long_bows.push((bar, len, dynm));
                    }
                }
            }
        }
    }
    // ledger lines against the clef in force
    let mut ledger = Vec::new();
    if pitched {
        for &i in &order {
            let n = &sc.notes[i];
            let clef = sc.parts[p]
                .clefs
                .iter()
                .filter(|c| c.1 == n.staff && c.0 <= n.start + 1e-6)
                .last()
                .map(|c| (c.2.clone(), c.3, c.4))
                .unwrap_or(("G".into(), 2, 0));
            // as displayed (under an 8va the notes are shown an octave lower). High notes want a
            // clef change or 8va from four ledger lines in bass, tenor and alto clefs and from five
            // in treble clef; low ones are routine for basses and left hands down to five.
            let shift = sc.parts[p].ottavas.iter().filter(|o| o.1 == n.staff && o.0 <= n.start + 1e-6).last().map_or(0, |o| o.2);
            // an octave clef (the tenor's and the guitar's treble-8vb) shows each note an octave
            // above its pitch
            let l = xml::ledger_lines(&clef.0, clef.1, n.wstep, n.woct + shift - clef.2);
            let high = if clef.0 == "G" { 5 } else { 4 };
            if l >= high || l <= -5 {
                ledger.push((n.bar, l.abs()));
            }
        }
    }
    // entries after >= 4 s of rest that have no dynamic of their own
    let mut entries_no_dyn = Vec::new();
    let mut prev_end = f64::NEG_INFINITY;
    let mut first = true;
    for &i in &order {
        let n = &sc.notes[i];
        if first || n.t0 - prev_end >= 4.0 {
            let has = sc.parts[p].dyns.iter().any(|&(q, s, _)| (s == 0 || s == n.staff) && q <= n.start + 1e-6 && q >= n.start - sc.measures[n.bar].len - 1e-6);
            if !has && !n.unpitched {
                entries_no_dyn.push(n.bar);
            }
        }
        first = false;
        prev_end = prev_end.max(n.t1);
    }
    // only a sustaining instrument can shape a held note; a struck or plucked one just decays
    let sustains = !matches!(inst[p].family, Family::Keyboard | Family::Harp | Family::Guitar | Family::Timpani | Family::Mallets | Family::Percussion);
    let static_long: Vec<usize> = order
        .iter()
        .filter(|&&i| {
            let n = &sc.notes[i];
            sustains && n.t1 - n.t0 >= 4.0 && !n.unpitched && !sc.parts[p].wedges.iter().any(|w| w.0 < n.end() && w.1 > n.start)
        })
        .map(|&i| sc.notes[i].bar)
        .collect();
    let phrased = idx.iter().filter(|&&i| sc.notes[i].arts != 0 || sc.notes[i].slur_start || sc.notes[i].slur_stop).count() as f64;
    // notes inside slurs also count: approximate by counting slur spans
    let mut in_slur = 0usize;
    let mut open_s: HashMap<(u8, u8), bool> = HashMap::new();
    for &i in &order {
        let n = &sc.notes[i];
        let k = (n.staff, n.voice);
        if n.slur_start {
            open_s.insert(k, true);
        }
        if *open_s.get(&k).unwrap_or(&false) || n.arts != 0 {
            in_slur += 1;
        }
        if n.slur_stop {
            open_s.insert(k, false);
        }
    }
    let _ = phrased;
    Some(PartView {
        part: p,
        notes: idx.len(),
        lo,
        hi,
        mean: if tsum > 0.0 { wsum / tsum } else { 0.0 },
        out_pro,
        above_comfort_s: above,
        below_comfort_s: below,
        sounding_s: sounding,
        longest_run: longest,
        worst_minute: worst,
        long_bows,
        ledger,
        entries_no_dyn,
        static_long,
        phrased: in_slur as f64 / idx.len() as f64,
    })
}
