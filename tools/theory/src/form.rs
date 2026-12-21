//! Form: sections, what changes between them, how each boundary is crossed, a tension curve
//! per bar, and a timeline of dramatic events.

use crate::harm::Seg;
use crate::inst::{Family, Inst};
use crate::lines::{Role, Roles};
use crate::xml::{self, Score};
use std::collections::BTreeSet;

pub struct Section {
    pub name: String,
    pub bar0: usize,
    pub bar1: usize, // exclusive
}

pub fn sections(sc: &Score, path: Option<&str>) -> Vec<Section> {
    let mut v: Vec<(String, usize)> = Vec::new();
    if let Some(p) = path {
        if let Ok(t) = std::fs::read_to_string(p) {
            for l in t.lines().skip(1) {
                let f: Vec<&str> = l.split('\t').collect();
                if f.len() >= 2 && f[0] != "END" {
                    if let Ok(b) = f[1].trim().parse::<usize>() {
                        v.push((f[0].to_string(), b - 1));
                    }
                }
            }
        }
    }
    if v.is_empty() {
        v.push(("whole".into(), 0));
    }
    let n = sc.measures.len();
    (0..v.len()).map(|i| Section { name: v[i].0.clone(), bar0: v[i].1, bar1: if i + 1 < v.len() { v[i + 1].1 } else { n } }).collect()
}

pub struct BarInfo {
    pub dyn_top: f64, // mean dynamic of the three loudest sounding parts
    pub parts: usize, // pitched parts sounding
    pub perc_rate: f64,
    pub top: i32,
    pub onset_rate: f64,
    pub harm: f64, // 0..1
    pub tension: f64,
}

fn chord_tension(q: &str, is_tonic: bool) -> f64 {
    match q {
        "" | "m" if is_tonic => 0.1,
        "" | "m" | "5" => 0.3,
        "sus4" | "sus2" | "7" | "7sus4" | "m7" | "maj7" | "6" | "m6" | "add9" | "69" | "6sus2" | "maj9" | "m9" | "m11" => 0.5,
        _ => 0.85,
    }
}

pub fn bar_infos(sc: &Score, inst: &[Inst], segs: &[Seg], keys: &[(i32, bool)], nct_secs: &[f64]) -> Vec<BarInfo> {
    let n = sc.measures.len();
    let mut out: Vec<BarInfo> = Vec::with_capacity(n);
    for b in 0..n {
        let m = &sc.measures[b];
        let (a, e) = (m.start, m.start + m.len);
        let secs = (m.t1 - m.t0).max(1e-6);
        let mut loud: Vec<(usize, f64)> = Vec::new();
        let mut onsets = 0;
        let mut perc = 0;
        let mut top = 0;
        for nn in sc.notes.iter().filter(|x| x.start < e - 1e-6 && x.end() > a + 1e-6) {
            if inst[nn.part].family == Family::Percussion {
                if nn.start >= a - 1e-6 {
                    perc += 1;
                }
                continue;
            }
            // a note held over the barline counts with the dynamic it has reached by then
            let dv = if nn.start < a - 1e-6 { sc.level(nn.part, nn.staff, a) } else { nn.dynamic };
            match loud.iter_mut().find(|x| x.0 == nn.part) {
                Some(x) => x.1 = x.1.max(dv),
                None => loud.push((nn.part, dv)),
            }
            if nn.start >= a - 1e-6 {
                onsets += 1;
            }
            top = top.max(nn.midi);
        }
        loud.sort_by(|x, y| y.1.partial_cmp(&x.1).unwrap());
        let dyn_top = if loud.is_empty() { 0.0 } else { loud.iter().take(3).map(|x| x.1).sum::<f64>() / loud.len().min(3) as f64 };
        let mut harm = 0.0;
        let mut w = 0.0;
        for s in segs.iter().filter(|s| s.start < e && s.end > a) {
            let d = s.end.min(e) - s.start.max(a);
            let (t, _) = keys[b];
            harm += d * chord_tension(&s.chord.quality, s.chord.root == t);
            w += d;
        }
        let harm = if w > 0.0 { harm / w } else { 0.0 } * 0.8 + (nct_secs[b] / secs).min(1.0) * 0.2;
        out.push(BarInfo { dyn_top, parts: loud.len(), perc_rate: perc as f64 / secs, top, onset_rate: onsets as f64 / secs, harm, tension: 0.0 });
    }
    let maxp = out.iter().map(|x| x.parts).max().unwrap_or(1).max(1) as f64;
    for x in out.iter_mut() {
        let dynv = (x.dyn_top / 8.0).clamp(0.0, 1.0);
        let dens = x.parts as f64 / maxp;
        let perc = (x.perc_rate / 6.0).min(1.0);
        let reg = ((x.top as f64 - 60.0) / 36.0).clamp(0.0, 1.0);
        let act = (x.onset_rate / 20.0).min(1.0);
        x.tension = 10.0 * (0.35 * dynv + 0.15 * dens + 0.1 * perc + 0.1 * reg + 0.1 * act + 0.2 * x.harm);
    }
    out
}

pub struct Desc {
    pub secs: f64,
    pub metres: String,
    pub tempo: (f64, f64),
    pub key: String,
    pub dyn_mean: f64,
    pub parts: BTreeSet<usize>,
    pub families: BTreeSet<Family>,
    pub melody: BTreeSet<usize>,
    pub onset_rate: f64,
    pub lo: i32,
    pub hi: i32,
    pub tension: (f64, f64),
}

const PC: [&str; 12] = ["C", "C#", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B"];

pub fn describe(sc: &Score, inst: &[Inst], roles: &Roles, keys: &[(i32, bool)], bars: &[BarInfo], s: &Section) -> Desc {
    let (b0, b1) = (s.bar0, s.bar1);
    let (a, e) = (sc.measures[b0].start, sc.measures[b1 - 1].start + sc.measures[b1 - 1].len);
    let secs = sc.measures[b1 - 1].t1 - sc.measures[b0].t0;
    let mut metres: Vec<String> = Vec::new();
    for m in &sc.measures[b0..b1] {
        let t = format!("{}/{}", m.beats_text, m.beat_type);
        if !metres.contains(&t) {
            metres.push(t);
        }
    }
    let mut tmin = f64::MAX;
    let mut tmax = 0.0f64;
    let at_start = sc.tempo.iter().filter(|t| t.0 <= a + 1e-6).last().map_or(120.0, |t| t.1);
    tmin = tmin.min(at_start);
    tmax = tmax.max(at_start);
    for t in sc.tempo.iter().filter(|t| t.0 > a && t.0 < e) {
        tmin = tmin.min(t.1);
        tmax = tmax.max(t.1);
    }
    let mut ks: Vec<String> = Vec::new();
    for b in b0..b1 {
        let k = match crate::harm::church_mode(&sc.measures[b].mode) {
            Some(_) => format!("{} {}", PC[keys[b].0 as usize], &sc.measures[b].mode[..3]),
            None => format!("{}{}", PC[keys[b].0 as usize], if keys[b].1 { "m" } else { "" }),
        };
        if !ks.contains(&k) {
            ks.push(k);
        }
    }
    let mut parts = BTreeSet::new();
    let mut fams = BTreeSet::new();
    let mut melody = BTreeSet::new();
    let (mut dsum, mut dw, mut onsets) = (0.0, 0.0, 0usize);
    let (mut lo, mut hi) = (999, 0);
    for n in sc.notes.iter().filter(|n| n.start >= a - 1e-6 && n.start < e - 1e-6) {
        parts.insert(n.part);
        fams.insert(inst[n.part].family);
        if roles.get(n.part, n.staff, n.bar) == Some(Role::Melody) {
            melody.insert(n.part);
        }
        if inst[n.part].family != Family::Percussion {
            dsum += n.dynamic * (n.t1 - n.t0);
            dw += n.t1 - n.t0;
            onsets += 1;
            lo = lo.min(n.midi);
            hi = hi.max(n.midi);
        }
    }
    let ts: Vec<f64> = bars[b0..b1].iter().map(|x| x.tension).collect();
    Desc {
        secs,
        metres: metres.join(", "),
        tempo: (tmin, tmax),
        key: ks.join(" → "),
        dyn_mean: if dw > 0.0 { dsum / dw } else { 0.0 },
        parts,
        families: fams,
        melody,
        onset_rate: onsets as f64 / secs.max(1e-6),
        lo,
        hi,
        tension: (ts.iter().sum::<f64>() / ts.len().max(1) as f64, ts.iter().cloned().fold(0.0, f64::max)),
    }
}

pub struct Boundary {
    pub bar: usize,
    pub level_before: f64,
    pub level_after: f64,
    pub carried: usize, // parts holding or continuing straight across
    pub tempo_shaped: bool,
    pub common_tones: Option<usize>,
    pub kind: &'static str,
}

pub fn boundary(sc: &Score, inst: &[Inst], bars: &[BarInfo], segs: &[Seg], bar: usize) -> Boundary {
    let q = sc.measures[bar].start;
    let before = bars[bar - 1].dyn_top;
    let after = bars[bar].dyn_top;
    let mut carried: Vec<usize> = sc
        .notes
        .iter()
        .filter(|n| inst[n.part].family != Family::Percussion && ((n.start < q - 1e-6 && n.end() > q + 1e-6) || ((n.end() - q).abs() < 1e-6)))
        .map(|n| n.part)
        .filter(|&p| sc.notes.iter().any(|m| m.part == p && (m.start - q).abs() < 1e-6) || sc.notes.iter().any(|m| m.part == p && m.start < q - 1e-6 && m.end() > q + 1e-6))
        .collect();
    carried.sort();
    carried.dedup();
    let pm = &sc.measures[bar - 1];
    let tempo_shaped = sc.tempo.iter().any(|t| t.0 > pm.start - 2.0 * pm.len && t.0 < q + 1e-6 && t.0 > 0.0) || sc.tempo.iter().any(|t| t.0 > q && t.0 < q + sc.measures[bar].len);
    let last = segs.iter().filter(|s| s.start < q - 1e-6).last();
    let first = segs.iter().find(|s| s.start >= q - 1e-6);
    let common_tones = match (last, first) {
        (Some(a), Some(b)) => Some(a.chord.pcs.iter().filter(|(p, _)| b.chord.has(*p)).count()),
        _ => None,
    };
    let rise = after - before;
    let trend_in = if bar >= 3 { bars[bar - 1].tension - bars[bar - 3].tension } else { 0.0 };
    let kind = if rise <= -2.5 && carried.is_empty() {
        "cut (loud to quiet)"
    } else if rise >= 2.5 && trend_in <= 0.5 {
        "jump (quiet to loud)"
    } else if rise >= 1.0 && trend_in > 0.5 {
        "build"
    } else if rise >= 1.0 {
        "rise"
    } else if rise <= -1.0 {
        "decay"
    } else if !carried.is_empty() {
        "dovetail"
    } else {
        "joined"
    };
    Boundary { bar, level_before: before, level_after: after, carried: carried.len(), tempo_shaped, common_tones, kind }
}

pub struct Event {
    pub bar: usize,
    pub what: String,
}

pub fn events(sc: &Score, inst: &[Inst], bars: &[BarInfo]) -> Vec<Event> {
    let mut out = Vec::new();
    // family entries: first time, and back after 20 s or more
    let mut last_end: std::collections::HashMap<Family, f64> = std::collections::HashMap::new();
    let mut order: Vec<&xml::Note> = sc.notes.iter().collect();
    order.sort_by(|a, b| a.t0.partial_cmp(&b.t0).unwrap());
    for n in &order {
        let f = inst[n.part].family;
        match last_end.get(&f) {
            None => out.push(Event { bar: n.bar, what: format!("{} enter", f.name()) }),
            Some(&e) if n.t0 - e >= 20.0 => out.push(Event { bar: n.bar, what: format!("{} return after {:.0} s", f.name(), n.t0 - e) }),
            _ => {}
        }
        let e = last_end.entry(f).or_insert(n.t1);
        *e = e.max(n.t1);
    }
    // texture jumps
    for b in 1..bars.len() {
        let d = bars[b].parts as i32 - bars[b - 1].parts as i32;
        if d.abs() >= 8 {
            out.push(Event { bar: b, what: format!("texture {} ({} -> {} parts)", if d > 0 { "thickens" } else { "thins" }, bars[b - 1].parts, bars[b].parts) });
        }
    }
    // metre and tempo
    for b in 1..sc.measures.len() {
        let (p, m) = (&sc.measures[b - 1], &sc.measures[b]);
        if p.beats != m.beats || p.beat_type != m.beat_type {
            out.push(Event { bar: b, what: format!("metre {}/{} -> {}/{}", p.beats_text, p.beat_type, m.beats_text, m.beat_type) });
        }
    }
    let mut prev = sc.tempo.first().map_or(0.0, |t| t.1);
    for t in sc.tempo.iter().skip(1) {
        if (t.1 - prev).abs() >= 1.0 {
            let b = sc.bar_at(t.0 + 1e-6);
            if out.last().map_or(true, |e: &Event| !(e.bar == b && e.what.starts_with("tempo"))) {
                out.push(Event { bar: b, what: format!("tempo {:.0} -> {:.0}", prev, t.1) });
            } else if let Some(e) = out.last_mut() {
                e.what = format!("{} -> {:.0}", e.what, t.1);
            }
        }
        prev = t.1;
    }
    // fermatas, peaks
    let mut ferm: Vec<usize> = sc.notes.iter().filter(|n| n.arts & xml::FERM != 0).map(|n| n.bar).collect();
    ferm.dedup();
    for b in ferm {
        out.push(Event { bar: b, what: "fermata".into() });
    }
    if let Some(n) = sc.notes.iter().filter(|n| !n.unpitched).max_by_key(|n| n.midi) {
        out.push(Event { bar: n.bar, what: format!("highest note of the piece ({})", crate::inst::midi_name(n.midi)) });
    }
    if let Some((b, _)) = bars.iter().enumerate().max_by(|a, b| a.1.tension.partial_cmp(&b.1.tension).unwrap()) {
        out.push(Event { bar: b, what: "tension peak".into() });
    }
    out.sort_by_key(|e| e.bar);
    out
}

/// SVG: tension per bar (score) and measured loudness per bar (mix), with section lines
pub fn chart(sc: &Score, bars: &[BarInfo], loud: Option<&[f64]>, secs: &[Section], path: &str) {
    let (w, h, l, r, t, b) = (1200.0, 400.0, 50.0, 20.0, 70.0, 40.0);
    let total = sc.total_secs().max(1.0);
    let x = |s: f64| l + (w - l - r) * s / total;
    let yt = |v: f64| t + (h - t - b) * (1.0 - v / 10.0);
    let yl = |v: f64| t + (h - t - b) * (1.0 - (v + 50.0) / 45.0); // -50..-5 LUFS
    let mut s = format!("<svg xmlns='http://www.w3.org/2000/svg' width='{w}' height='{h}' font-family='sans-serif' font-size='11'>\n<rect width='100%' height='100%' fill='white'/>\n");
    for sec in secs {
        let xs = x(sc.measures[sec.bar0].t0);
        s += &format!("<line x1='{xs:.1}' y1='{t}' x2='{xs:.1}' y2='{}' stroke='#bbb'/><text x='{:.1}' y='{}' fill='#555' transform='rotate(-30 {:.1} {})'>{}</text>\n", h - b, xs + 2.0, t - 4.0, xs + 2.0, t - 4.0, sec.name);
    }
    for v in [0.0, 5.0, 10.0] {
        s += &format!("<line x1='{l}' y1='{:.1}' x2='{}' y2='{:.1}' stroke='#eee'/><text x='{}' y='{:.1}' fill='#c0392b' text-anchor='end'>{v:.0}</text>\n", yt(v), w - r, yt(v), l - 6.0, yt(v) + 4.0);
    }
    let mut pt = String::new();
    for (i, bi) in bars.iter().enumerate() {
        let m = &sc.measures[i];
        pt += &format!("{:.1},{:.1} {:.1},{:.1} ", x(m.t0), yt(bi.tension), x(m.t1), yt(bi.tension));
    }
    s += &format!("<polyline points='{pt}' fill='none' stroke='#c0392b' stroke-width='2'/>\n");
    if let Some(ld) = loud {
        let mut pl = String::new();
        for (i, v) in ld.iter().enumerate() {
            let m = &sc.measures[i];
            let v = v.max(-50.0);
            pl += &format!("{:.1},{:.1} {:.1},{:.1} ", x(m.t0), yl(v), x(m.t1), yl(v));
        }
        s += &format!("<polyline points='{pl}' fill='none' stroke='#2c6fbb' stroke-width='1.5'/>\n");
    }
    let mut tm = 0.0;
    while tm <= total {
        s += &format!("<text x='{:.1}' y='{}' fill='#333'>{}:{:02}</text>\n", x(tm) - 12.0, h - b + 16.0, (tm / 60.0) as u32, (tm % 60.0) as u32);
        tm += 30.0;
    }
    s += &format!("<text x='{l}' y='{}' fill='#c0392b'>tension from the score (0-10)</text><text x='{}' y='{}' fill='#2c6fbb'>loudness of the mix per bar (-50..-5 LUFS)</text>\n</svg>\n", h - 6.0, l + 260.0, h - 6.0);
    let _ = std::fs::write(path, s);
}
