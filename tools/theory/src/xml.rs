//! MusicXML (partwise) -> a flat score model: every note with its sounding pitch, its time in
//! quarters and seconds, the dynamic in force, articulations, slurs; plus measures, keys,
//! metres, the tempo map, hairpins and clefs.

use roxmltree::{Document, Node};
use std::collections::HashMap;

pub const ST: u32 = 1; // staccato
pub const ACC: u32 = 2; // accent
pub const TEN: u32 = 4; // tenuto
pub const MARC: u32 = 8; // marcato
pub const FERM: u32 = 16; // fermata
pub const TREM: u32 = 32; // tremolo
pub const ARP: u32 = 64; // arpeggiated chord
pub const BREATH: u32 = 128; // breath mark or caesura after the note
pub const ORN: u32 = 256; // trill, mordent or turn
pub const GLISS: u32 = 512; // glissando or slide from the note

#[derive(Clone, Debug)]
pub struct Note {
    pub part: usize,
    pub staff: u8,
    pub voice: u8,
    pub start: f64, // quarters from the beginning
    pub dur: f64,   // quarters, ties merged
    pub t0: f64,    // seconds
    pub t1: f64,
    pub midi: i32, // sounding
    pub step: i32, // sounding spelling: letter 0=C..6=B, alteration, octave
    pub alter: i32,
    pub oct: i32,
    pub wstep: i32, // written letter and octave (for ledger lines)
    pub woct: i32,
    pub bar: usize, // measure index of the start
    pub pos: f64,   // quarters from the start of the measure
    pub arts: u32,
    pub slur_start: bool,
    pub slur_stop: bool,
    pub unpitched: bool,
    pub lyric: bool,
    pub dynamic: f64, // dynamic level in force at the start (pp=2 .. ff=7), hairpins interpolated
}

impl Note {
    pub fn end(&self) -> f64 {
        self.start + self.dur
    }
    pub fn pc(&self) -> i32 {
        self.midi.rem_euclid(12)
    }
}

#[derive(Clone, Debug)]
pub struct Measure {
    pub start: f64,
    pub len: f64,
    pub beats: u32,
    pub beat_type: u32,
    pub beats_text: String,
    pub fifths: i32,
    pub minor: bool,
    pub mode: String, // as written: major, minor, dorian, mixolydian, ...
    pub t0: f64,
    pub t1: f64,
}

#[derive(Clone, Debug, Default)]
pub struct Part {
    pub id: String,
    pub name: String,
    pub abbr: String,
    pub inst: String,
    pub sound: String,
    pub unpitched: bool,
    pub staves: u8,
    pub clefs: Vec<(f64, u8, String, i32, i32)>, // (quarter, staff, sign, line, octave change)
    pub dyns: Vec<(f64, u8, f64)>,               // (quarter, staff (0 = all), level)
    pub wedges: Vec<(f64, f64, i32, u8)>,        // (from, to, +1 cresc / -1 dim, staff)
    pub ottavas: Vec<(f64, u8, i32)>,            // (quarter, staff, octaves the notes are displayed shifted by)
    pub words: Vec<(f64, String)>,
    pub pedals: Vec<(f64, u8, char)>, // sustain pedal: (quarter, staff, 's' down / 'c' change / 'e' up)
    pub graces: Vec<f64>,             // grace notes, by the quarter they lead into
}

pub struct Score {
    pub title: String,
    pub parts: Vec<Part>,
    pub notes: Vec<Note>,
    pub measures: Vec<Measure>,
    pub tempo: Vec<(f64, f64)>, // (quarter, bpm)
    pub holds: Vec<(f64, f64)>, // fermatas: (quarter, length in quarters), each played twice as long
}

fn dyn_level(name: &str) -> Option<f64> {
    Some(match name {
        "pppp" => 0.0,
        "ppp" => 1.0,
        "pp" => 2.0,
        "p" => 3.0,
        "mp" => 4.0,
        "mf" => 5.0,
        "f" => 6.0,
        "ff" => 7.0,
        "fff" => 8.0,
        "ffff" => 9.0,
        "fp" | "sfp" => 3.0,
        _ => return None,
    })
}

const STEP_SEMI: [i32; 7] = [0, 2, 4, 5, 7, 9, 11];

fn child<'a, 'i>(n: Node<'a, 'i>, t: &str) -> Option<Node<'a, 'i>> {
    n.children().find(|c| c.has_tag_name(t))
}
fn text_of(n: Option<Node>) -> String {
    n.and_then(|x| x.text()).unwrap_or("").trim().to_string()
}
fn num<T: std::str::FromStr>(n: Option<Node>) -> Option<T> {
    text_of(n).parse().ok()
}

impl Score {
    /// seconds at quarter q: the tempo map, plus every fermata held so far (MuseScore plays a
    /// fermata twice as long as its note)
    pub fn secs(&self, q: f64) -> f64 {
        let mut t = self.base_secs(q);
        for &(s, d) in &self.holds {
            if q > s {
                t += self.base_secs(q.min(s + d)) - self.base_secs(s);
            }
        }
        t
    }
    fn base_secs(&self, q: f64) -> f64 {
        // integrate the tempo map up to quarter q
        let mut t = 0.0;
        let mut pos = 0.0;
        let mut bpm = self.tempo.first().map_or(120.0, |x| x.1);
        for &(at, b) in &self.tempo {
            if at > q {
                break;
            }
            t += (at - pos) * 60.0 / bpm;
            pos = at;
            bpm = b;
        }
        t + (q - pos) * 60.0 / bpm
    }
    pub fn bar_at(&self, q: f64) -> usize {
        match self.measures.binary_search_by(|m| m.start.partial_cmp(&q).unwrap()) {
            Ok(i) => i,
            Err(i) => i.saturating_sub(1),
        }
    }
    pub fn total_secs(&self) -> f64 {
        self.measures.last().map_or(0.0, |m| m.t1)
    }
    /// the latest dynamic marked at or before quarter q. A keyboard's or harp's staves share their
    /// dynamics, as the player reads a grand staff and as MuseScore plays it (a mark on either
    /// staff sets both; at the same moment the lower staff, written later, wins).
    pub fn mark(&self, part: usize, staff: u8, q: f64) -> f64 {
        let p = &self.parts[part];
        let mut best: Option<(f64, f64)> = None;
        for &(dq, ds, l) in &p.dyns {
            if dq <= q + 1e-6 && (ds == 0 || ds == staff || p.staves > 1) && best.map_or(true, |(bq, _)| dq >= bq - 1e-6) {
                best = Some((dq, l));
            }
        }
        best.map_or(5.0, |x| x.1) // mf until told otherwise
    }
    /// dynamic level of a part/staff at quarter q, hairpins interpolated
    pub fn level(&self, part: usize, staff: u8, q: f64) -> f64 {
        let p = &self.parts[part];
        let shared = |ws: u8| ws == 0 || ws == staff || p.staves > 1;
        let base = self.mark(part, staff, q);
        for &(a, b, dir, ws) in &p.wedges {
            if shared(ws) && q > a + 1e-6 && q < b - 1e-6 {
                let from = self.mark(part, staff, a);
                // target: a dynamic marked at the end of the hairpin, else one level on
                let target = p.dyns.iter().find(|&&(dq, ds, _)| (dq - b).abs() < 0.26 && shared(ds)).map_or(from + dir as f64 * 1.5, |x| x.2);
                return from + (target - from) * (q - a) / (b - a).max(1e-6);
            }
        }
        base
    }
}

pub fn parse(path: &str) -> Score {
    let txt = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let opt = roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() };
    let doc = Document::parse_with_options(&txt, opt).unwrap_or_else(|e| panic!("{path}: {e}"));
    let root = doc.root_element();
    let title = root
        .descendants()
        .find(|n| n.has_tag_name("work-title") || n.has_tag_name("movement-title"))
        .and_then(|n| n.text())
        .unwrap_or("")
        .to_string();

    // part list
    let mut parts: Vec<Part> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    if let Some(pl) = child(root, "part-list") {
        for sp in pl.children().filter(|c| c.has_tag_name("score-part")) {
            let id = sp.attribute("id").unwrap_or("").to_string();
            let si = child(sp, "score-instrument");
            let p = Part {
                id: id.clone(),
                name: text_of(child(sp, "part-name")),
                abbr: text_of(child(sp, "part-abbreviation")),
                inst: si.map(|s| text_of(child(s, "instrument-name"))).unwrap_or_default(),
                sound: si.map(|s| text_of(child(s, "instrument-sound"))).unwrap_or_default(),
                unpitched: sp.descendants().any(|d| d.has_tag_name("midi-unpitched")),
                staves: 1,
                ..Default::default()
            };
            index.insert(id, parts.len());
            parts.push(p);
        }
    }

    let mut measures: Vec<Measure> = Vec::new();
    let mut tempo: Vec<(f64, f64)> = Vec::new();
    let mut holds: Vec<(f64, f64)> = Vec::new();
    let mut notes: Vec<Note> = Vec::new();

    for (pn, pnode) in root.children().filter(|c| c.has_tag_name("part")).enumerate() {
        let pi = *index.get(pnode.attribute("id").unwrap_or("")).unwrap_or(&pn);
        let mut divisions = 1.0f64;
        let mut fifths = 0;
        let mut minor = false;
        let mut mode = String::from("major");
        let mut beats = 4u32;
        let mut beat_type = 4u32;
        let mut beats_text = String::from("4");
        let (mut tr_chrom, mut tr_diat, mut tr_oct) = (0i32, 0i32, 0i32);
        let mut mstart = 0.0f64;
        // open ties: (staff, voice, midi) -> note index
        let mut open: HashMap<(u8, u8, i32), usize> = HashMap::new();
        let mut open_wedge: HashMap<u8, (f64, i32)> = HashMap::new();
        for (mi, m) in pnode.children().filter(|c| c.has_tag_name("measure")).enumerate() {
            let mut pos = 0.0f64; // divisions from the measure start
            let mut last_start = 0.0f64;
            // attributes may appear anywhere; read the first block before notes for the metre
            for a in m.children().filter(|c| c.has_tag_name("attributes")) {
                if let Some(d) = num::<f64>(child(a, "divisions")) {
                    divisions = d;
                }
                if let Some(k) = child(a, "key") {
                    fifths = num(child(k, "fifths")).unwrap_or(fifths);
                    mode = text_of(child(k, "mode"));
                    if mode.is_empty() {
                        mode = "major".into();
                    }
                    minor = mode == "minor";
                }
                if let Some(t) = child(a, "time") {
                    beats_text = text_of(child(t, "beats"));
                    beats = beats_text.split('+').filter_map(|x| x.trim().parse::<u32>().ok()).sum();
                    beat_type = num(child(t, "beat-type")).unwrap_or(4);
                }
                if let Some(s) = num::<u8>(child(a, "staves")) {
                    parts[pi].staves = s;
                }
                if let Some(t) = child(a, "transpose") {
                    tr_chrom = num(child(t, "chromatic")).unwrap_or(0);
                    tr_diat = num(child(t, "diatonic")).unwrap_or(0);
                    tr_oct = num(child(t, "octave-change")).unwrap_or(0);
                }
            }
            let mlen = beats as f64 * 4.0 / beat_type as f64;
            if pn == 0 {
                // the key as sounding: a transposing first part (horn in F) is written in another key
                let shift = ((tr_chrom * 7).rem_euclid(12) + 5).rem_euclid(12) - 5;
                measures.push(Measure {
                    start: mstart,
                    len: mlen,
                    beats,
                    beat_type,
                    beats_text: beats_text.clone(),
                    fifths: fifths + shift,
                    minor,
                    mode: mode.clone(),
                    t0: 0.0,
                    t1: 0.0,
                });
            }
            for c in m.children().filter(|c| c.is_element()) {
                let qpos = mstart + pos / divisions;
                match c.tag_name().name() {
                    "attributes" => {
                        for cl in c.children().filter(|x| x.has_tag_name("clef")) {
                            let staff: u8 = cl.attribute("number").and_then(|x| x.parse().ok()).unwrap_or(1);
                            let sign = text_of(child(cl, "sign"));
                            let line = num(child(cl, "line")).unwrap_or(2);
                            let oc = num(child(cl, "clef-octave-change")).unwrap_or(0);
                            parts[pi].clefs.push((qpos, staff, sign, line, oc));
                        }
                    }
                    "backup" => pos -= num::<f64>(child(c, "duration")).unwrap_or(0.0),
                    "forward" => pos += num::<f64>(child(c, "duration")).unwrap_or(0.0),
                    "direction" => {
                        let off = child(c, "offset").and_then(|o| o.text()).and_then(|t| t.trim().parse::<f64>().ok()).unwrap_or(0.0);
                        let at = qpos + off / divisions;
                        let staff: u8 = num(child(c, "staff")).unwrap_or(0);
                        for dt in c.children().filter(|x| x.has_tag_name("direction-type")) {
                            for d in dt.children().filter(|x| x.is_element()) {
                                match d.tag_name().name() {
                                    "dynamics" => {
                                        for k in d.children().filter(|x| x.is_element()) {
                                            if let Some(l) = dyn_level(k.tag_name().name()) {
                                                parts[pi].dyns.push((at, staff, l));
                                            }
                                        }
                                    }
                                    "wedge" => match d.attribute("type").unwrap_or("") {
                                        "crescendo" => {
                                            open_wedge.insert(staff, (at, 1));
                                        }
                                        "diminuendo" => {
                                            open_wedge.insert(staff, (at, -1));
                                        }
                                        "stop" => {
                                            if let Some((a, dir)) = open_wedge.remove(&staff) {
                                                parts[pi].wedges.push((a, at, dir, staff));
                                            }
                                        }
                                        _ => {}
                                    },
                                    "octave-shift" => {
                                        let size: i32 = d.attribute("size").and_then(|x| x.parse().ok()).unwrap_or(8);
                                        let oct = if size >= 15 { 2 } else { 1 };
                                        let sh = match d.attribute("type") {
                                            Some("down") => -oct, // 8va: shown an octave below the pitch
                                            Some("up") => oct,    // 8vb
                                            _ => 0,
                                        };
                                        parts[pi].ottavas.push((at, if staff == 0 { 1 } else { staff }, sh));
                                    }
                                    "pedal" => {
                                        let k = match d.attribute("type").unwrap_or("") {
                                            "start" => 's',
                                            "change" => 'c',
                                            _ => 'e',
                                        };
                                        parts[pi].pedals.push((at, staff, k));
                                    }
                                    "words" => {
                                        let w = d.text().unwrap_or("").trim().to_string();
                                        if !w.is_empty() {
                                            parts[pi].words.push((at, w));
                                        }
                                    }
                                    _ => {}
                                }
                            }
                        }
                        if pn == 0 {
                            if let Some(t) = child(c, "sound").and_then(|s| s.attribute("tempo")).and_then(|t| t.parse::<f64>().ok()) {
                                tempo.push((at, t));
                            }
                        }
                    }
                    "note" => {
                        if child(c, "grace").is_some() {
                            if child(c, "rest").is_none() {
                                parts[pi].graces.push(qpos);
                            }
                            continue;
                        }
                        let is_chord = child(c, "chord").is_some();
                        let dur = num::<f64>(child(c, "duration")).unwrap_or(0.0);
                        let start_div = if is_chord { last_start } else { pos };
                        if !is_chord {
                            last_start = pos;
                            pos += dur;
                        }
                        // MuseScore holds a fermata for twice its note's length
                        if child(c, "notations").map_or(false, |nt| nt.children().any(|x| x.has_tag_name("fermata"))) {
                            holds.push((mstart + start_div / divisions, dur / divisions));
                        }
                        if child(c, "rest").is_some() {
                            continue;
                        }
                        let staff: u8 = num(child(c, "staff")).unwrap_or(1);
                        let voice: u8 = num(child(c, "voice")).unwrap_or(1);
                        let (wstep, walter, woct, unp) = if let Some(p) = child(c, "pitch") {
                            let st = text_of(child(p, "step"));
                            let s = "CDEFGAB".find(st.as_str()).unwrap_or(0) as i32;
                            (s, num::<f64>(child(p, "alter")).unwrap_or(0.0) as i32, num(child(p, "octave")).unwrap_or(4), false)
                        } else if let Some(u) = child(c, "unpitched") {
                            let st = text_of(child(u, "display-step"));
                            let s = "CDEFGAB".find(st.as_str()).unwrap_or(0) as i32;
                            (s, 0, num(child(u, "display-octave")).unwrap_or(4), true)
                        } else {
                            continue;
                        };
                        let wmidi = (woct + 1) * 12 + STEP_SEMI[wstep as usize] + walter;
                        let midi = wmidi + tr_chrom + 12 * tr_oct;
                        // sounding spelling: move the letter by the diatonic interval
                        let d = woct * 7 + wstep + tr_diat + 7 * tr_oct;
                        let (step, oct) = (d.rem_euclid(7), d.div_euclid(7));
                        let alter = midi - ((oct + 1) * 12 + STEP_SEMI[step as usize]);
                        let start = mstart + start_div / divisions;
                        let mut arts = 0;
                        let (mut ss, mut sp_) = (false, false);
                        let (mut tie_stop, mut tie_start) = (false, false);
                        for t in c.children().filter(|x| x.has_tag_name("tie")) {
                            match t.attribute("type") {
                                Some("stop") => tie_stop = true,
                                Some("start") => tie_start = true,
                                _ => {}
                            }
                        }
                        if let Some(nn) = child(c, "notations") {
                            for x in nn.descendants().filter(|x| x.is_element()) {
                                match x.tag_name().name() {
                                    "staccato" | "staccatissimo" | "spiccato" => arts |= ST,
                                    "accent" => arts |= ACC,
                                    "tenuto" => arts |= TEN,
                                    "strong-accent" => arts |= MARC,
                                    "fermata" => arts |= FERM,
                                    "tremolo" => arts |= TREM,
                                    "arpeggiate" => arts |= ARP,
                                    "breath-mark" | "caesura" => arts |= BREATH,
                                    "trill-mark" | "mordent" | "inverted-mordent" | "turn" | "inverted-turn" | "delayed-turn" | "shake" => arts |= ORN,
                                    "glissando" | "slide" if x.attribute("type") == Some("start") => arts |= GLISS,
                                    "slur" => match x.attribute("type") {
                                        Some("start") => ss = true,
                                        Some("stop") => sp_ = true,
                                        _ => {}
                                    },
                                    _ => {}
                                }
                            }
                        }
                        let lyric = child(c, "lyric").is_some();
                        let q = dur / divisions;
                        let key = (staff, voice, midi);
                        if tie_stop {
                            if let Some(&ix) = open.get(&key) {
                                let n = &mut notes[ix];
                                if (n.end() - start).abs() < 1e-3 {
                                    n.dur += q;
                                    n.slur_stop |= sp_;
                                    // a breath or a fermata on the last tied piece belongs to the whole note's end
                                    n.arts |= arts & (BREATH | FERM);
                                    if !tie_start {
                                        open.remove(&key);
                                    }
                                    continue;
                                }
                            }
                        }
                        let bar = mi;
                        notes.push(Note {
                            part: pi,
                            staff,
                            voice,
                            start,
                            dur: q,
                            t0: 0.0,
                            t1: 0.0,
                            midi,
                            step,
                            alter,
                            oct,
                            wstep,
                            woct,
                            bar,
                            pos: start - mstart,
                            arts,
                            slur_start: ss,
                            slur_stop: sp_,
                            unpitched: unp || parts[pi].unpitched,
                            lyric,
                            dynamic: 5.0,
                        });
                        if tie_start {
                            open.insert(key, notes.len() - 1);
                        }
                    }
                    _ => {}
                }
            }
            mstart += mlen;
        }
    }
    tempo.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    if tempo.is_empty() {
        tempo.push((0.0, 120.0));
    }
    holds.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap().then(b.1.partial_cmp(&a.1).unwrap()));
    holds.dedup_by(|b, a| (a.0 - b.0).abs() < 1e-6);
    let mut sc = Score { title, parts, notes, measures, tempo, holds };
    // seconds and bars
    let n = sc.measures.len();
    for i in 0..n {
        let (s, l) = (sc.measures[i].start, sc.measures[i].len);
        sc.measures[i].t0 = sc.secs(s);
        sc.measures[i].t1 = sc.secs(s + l);
    }
    for i in 0..sc.notes.len() {
        let (s, e) = (sc.notes[i].start, sc.notes[i].end());
        let bar = sc.bar_at(s + 1e-6);
        let t0 = sc.secs(s);
        let t1 = sc.secs(e);
        let lv = sc.level(sc.notes[i].part, sc.notes[i].staff, s);
        let nn = &mut sc.notes[i];
        nn.t0 = t0;
        nn.t1 = t1;
        nn.bar = bar;
        nn.pos = s - sc.measures[bar].start;
        nn.dynamic = lv;
    }
    sc.notes.sort_by(|a, b| a.start.partial_cmp(&b.start).unwrap().then(a.part.cmp(&b.part)).then(b.midi.cmp(&a.midi)));
    sc
}

/// ledger lines a written note needs in a clef: positive above the staff, negative below, 0 on it
pub fn ledger_lines(sign: &str, line: i32, wstep: i32, woct: i32) -> i32 {
    // diatonic index of the bottom staff line for the clef
    let bottom = match (sign, line) {
        ("G", 2) => 4 * 7 + 2, // E4
        ("F", 4) => 2 * 7 + 4, // G2
        ("C", 3) => 3 * 7 + 3, // F3
        ("C", 4) => 3 * 7 + 1, // D3
        ("C", 1) => 4 * 7,     // C4
        _ => return 0,
    };
    let d = woct * 7 + wstep;
    let top = bottom + 8;
    if d > top + 1 {
        (d - top) / 2
    } else if d < bottom - 1 {
        -((bottom - d) / 2)
    } else {
        0
    }
}
