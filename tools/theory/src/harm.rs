//! Harmony: the chords (as the composer intended them, or inferred), the local key, Roman
//! numerals, non-chord tones and how they are approached and left, harmonic devices, and
//! sustained clashes between parts.

use crate::lines::{Lane, Role};
use crate::xml::Score;

#[derive(Clone, Debug)]
pub struct Chord {
    pub name: String,
    pub root: i32,
    pub pcs: Vec<(i32, &'static str)>, // pitch class, degree label
    pub bass: i32,
    pub quality: String,
}

impl Chord {
    pub fn has(&self, pc: i32) -> bool {
        self.pcs.iter().any(|&(p, _)| p == pc.rem_euclid(12))
    }
    pub fn degree(&self, pc: i32) -> Option<&'static str> {
        self.pcs.iter().find(|&&(p, _)| p == pc.rem_euclid(12)).map(|x| x.1)
    }
}

fn pc_of(name: &str) -> Option<(i32, usize)> {
    let b = name.as_bytes();
    let base: i32 = match b.first()? {
        b'C' => 0,
        b'D' => 2,
        b'E' => 4,
        b'F' => 5,
        b'G' => 7,
        b'A' => 9,
        b'B' => 11,
        _ => return None,
    };
    let mut i = 1;
    let mut a = 0;
    while i < b.len() && (b[i] == b'#' || b[i] == b'b') {
        a += if b[i] == b'#' { 1 } else { -1 };
        i += 1;
    }
    Some(((base + a).rem_euclid(12), i))
}

pub fn parse_chord(name: &str) -> Option<Chord> {
    let (main, slash) = match name.split_once('/') {
        Some((m, b)) => (m, Some(b)),
        None => (name, None),
    };
    let (root, i) = pc_of(main)?;
    let q = &main[i..];
    let iv: &[(i32, &'static str)] = match q {
        "" => &[(0, "1"), (4, "3"), (7, "5")],
        "m" => &[(0, "1"), (3, "3"), (7, "5")],
        "dim" => &[(0, "1"), (3, "3"), (6, "5")],
        "aug" => &[(0, "1"), (4, "3"), (8, "5")],
        "sus4" => &[(0, "1"), (5, "4"), (7, "5")],
        "sus2" => &[(0, "1"), (2, "2"), (7, "5")],
        // a dominant whose third is held back by the fourth: C7sus4 = C F G B flat
        "7sus4" => &[(0, "1"), (5, "4"), (7, "5"), (10, "7")],
        "7" => &[(0, "1"), (4, "3"), (7, "5"), (10, "7")],
        "maj7" => &[(0, "1"), (4, "3"), (7, "5"), (11, "7")],
        "m7" => &[(0, "1"), (3, "3"), (7, "5"), (10, "7")],
        "m7b5" => &[(0, "1"), (3, "3"), (6, "5"), (10, "7")],
        "dim7" => &[(0, "1"), (3, "3"), (6, "5"), (9, "7")],
        "7b9" => &[(0, "1"), (4, "3"), (7, "5"), (10, "7"), (1, "b9")],
        "6" => &[(0, "1"), (4, "3"), (7, "5"), (9, "6")],
        "m6" => &[(0, "1"), (3, "3"), (7, "5"), (9, "6")],
        "add9" => &[(0, "1"), (4, "3"), (7, "5"), (2, "9")],
        // the pentatonic over its root: F69 = F A C D G
        "69" => &[(0, "1"), (4, "3"), (7, "5"), (9, "6"), (2, "9")],
        // a bare fifth, neither major nor minor: D5 = D A
        "5" => &[(0, "1"), (7, "5")],
        // stacked fifths over the root, with no third: D6sus2 = D A E B
        "6sus2" => &[(0, "1"), (2, "2"), (7, "5"), (9, "6")],
        "maj9" => &[(0, "1"), (4, "3"), (7, "5"), (11, "7"), (2, "9")],
        "m9" => &[(0, "1"), (3, "3"), (7, "5"), (10, "7"), (2, "9")],
        "m11" => &[(0, "1"), (3, "3"), (7, "5"), (10, "7"), (2, "9"), (5, "11")],
        _ => return None,
    };
    let bass = match slash {
        Some(b) => pc_of(b)?.0,
        None => root,
    };
    let mut pcs: Vec<(i32, &'static str)> = iv.iter().map(|&(x, d)| ((root + x).rem_euclid(12), d)).collect();
    // a slash bass outside the chord (F/B flat, a chord over a pedal) is part of what is written
    if !pcs.iter().any(|&(p, _)| p == bass) {
        pcs.push((bass, "bass"));
    }
    Some(Chord { name: name.to_string(), root, pcs, bass, quality: q.to_string() })
}

pub struct Seg {
    pub start: f64, // quarters
    pub end: f64,
    pub chord: Chord,
    pub bar: usize,
}

/// intended chords: "bar<TAB>offset_in_quarters<TAB>symbol" (bars 1-based)
pub fn load_chords(sc: &Score, path: &str) -> Option<Vec<Seg>> {
    let txt = std::fs::read_to_string(path).ok()?;
    let mut v: Vec<(f64, Chord, usize)> = Vec::new();
    for l in txt.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()) {
        let f: Vec<&str> = l.split('\t').collect();
        if f.len() < 3 {
            continue;
        }
        let bar: usize = f[0].trim().parse().ok()?;
        let off: f64 = f[1].trim().parse().ok()?;
        let Some(ch) = parse_chord(f[2].trim()) else {
            eprintln!("chords: cannot read '{}'", f[2]);
            continue;
        };
        let m = sc.measures.get(bar - 1)?;
        v.push((m.start + off, ch, bar - 1));
    }
    v.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    let end = sc.measures.last().map_or(0.0, |m| m.start + m.len);
    let mut out = Vec::new();
    for i in 0..v.len() {
        let e = if i + 1 < v.len() { v[i + 1].0 } else { end };
        out.push(Seg { start: v[i].0, end: e, chord: v[i].1.clone(), bar: v[i].2 });
    }
    Some(out)
}

const QUALITIES: [(&str, &[i32]); 11] = [
    ("", &[0, 4, 7]),
    ("m", &[0, 3, 7]),
    ("dim", &[0, 3, 6]),
    ("sus4", &[0, 5, 7]),
    ("7", &[0, 4, 7, 10]),
    ("maj7", &[0, 4, 7, 11]),
    ("m7", &[0, 3, 7, 10]),
    ("m7b5", &[0, 3, 6, 10]),
    ("dim7", &[0, 3, 6, 9]),
    ("7b9", &[0, 4, 7, 10, 1]),
    ("aug", &[0, 4, 8]),
];
const NAMES: [&str; 12] = ["C", "C#", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B"];

/// pitch-class weights (duration x loudness) of everything pitched sounding in [a, b)
fn weights(sc: &Score, a: f64, b: f64) -> ([f64; 12], i32) {
    let mut w = [0.0; 12];
    let mut low = (999, 0.0);
    for n in sc.notes.iter().filter(|n| !n.unpitched && n.start < b && n.end() > a) {
        let d = n.end().min(b) - n.start.max(a);
        let lw = 1.0 + 0.25 * n.dynamic;
        w[n.pc() as usize] += d * lw;
        if n.midi < low.0 {
            low = (n.midi, d);
        }
    }
    (w, low.0.rem_euclid(12))
}

fn best_chord(w: &[f64; 12], bass: i32) -> (Chord, f64) {
    let total: f64 = w.iter().sum::<f64>().max(1e-9);
    let mut best = (parse_chord("C").unwrap(), f64::MIN);
    for r in 0..12 {
        for (q, iv) in QUALITIES {
            let pcs: Vec<i32> = iv.iter().map(|x| (r + x) % 12).collect();
            let inside: f64 = pcs.iter().map(|&p| w[p as usize]).sum();
            let outside = total - inside;
            let missing = pcs.iter().filter(|&&p| w[p as usize] < 0.05 * total).count() as f64;
            let mut score = inside - 1.2 * outside - 0.25 * total * missing - 0.06 * total * (iv.len() as f64 - 3.0);
            if bass == r {
                score += 0.15 * total;
            }
            if score > best.1 {
                let name = if bass != r && pcs.contains(&bass) { format!("{}{}/{}", NAMES[r as usize], q, NAMES[bass as usize]) } else { format!("{}{}", NAMES[r as usize], q) };
                best = (parse_chord(&name).unwrap_or_else(|| parse_chord(&format!("{}{}", NAMES[r as usize], q)).unwrap()), score);
            }
        }
    }
    best
}

/// chords inferred bar by bar (split in two when that fits clearly better)
pub fn infer_chords(sc: &Score) -> Vec<Seg> {
    let mut out = Vec::new();
    for (b, m) in sc.measures.iter().enumerate() {
        let (w, bass) = weights(sc, m.start, m.start + m.len);
        if w.iter().sum::<f64>() < 1e-6 {
            continue;
        }
        let (whole, s_whole) = best_chord(&w, bass);
        let half = m.len / 2.0;
        let (w1, b1) = weights(sc, m.start, m.start + half);
        let (w2, b2) = weights(sc, m.start + half, m.start + m.len);
        let (c1, s1) = best_chord(&w1, b1);
        let (c2, s2) = best_chord(&w2, b2);
        if c1.name != c2.name && s1 + s2 > s_whole * 1.15 && w1.iter().sum::<f64>() > 0.0 && w2.iter().sum::<f64>() > 0.0 {
            out.push(Seg { start: m.start, end: m.start + half, chord: c1, bar: b });
            out.push(Seg { start: m.start + half, end: m.start + m.len, chord: c2, bar: b });
        } else {
            out.push(Seg { start: m.start, end: m.start + m.len, chord: whole, bar: b });
        }
    }
    out
}

pub fn seg_at(segs: &[Seg], q: f64) -> Option<usize> {
    segs.iter().position(|s| s.start <= q + 1e-6 && q < s.end - 1e-6)
}

// ------------------------------------------------------------------ keys

const KK_MAJ: [f64; 12] = [6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88];
const KK_MIN: [f64; 12] = [6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17];

fn corr(a: &[f64; 12], b: &[f64; 12]) -> f64 {
    let ma = a.iter().sum::<f64>() / 12.0;
    let mb = b.iter().sum::<f64>() / 12.0;
    let (mut num, mut da, mut db) = (0.0, 0.0, 0.0);
    for i in 0..12 {
        num += (a[i] - ma) * (b[i] - mb);
        da += (a[i] - ma).powi(2);
        db += (b[i] - mb).powi(2);
    }
    num / (da * db).sqrt().max(1e-9)
}

/// A church mode written in the key (MusicXML <mode>): its tonic, in semitones above the
/// major tonic of the key signature, and whether its third is minor. Major and minor are not
/// church modes here: they are read from the notes (see `keys`).
pub fn church_mode(mode: &str) -> Option<(i32, bool)> {
    Some(match mode {
        "dorian" => (2, true),
        "phrygian" => (4, true),
        "lydian" => (5, false),
        "mixolydian" => (7, false),
        "locrian" => (11, true),
        _ => return None,
    })
}

/// the pitch classes of a key signature's scale (its major scale)
pub fn signature_scale(fifths: i32) -> [bool; 12] {
    let t = (fifths * 7).rem_euclid(12);
    let mut s = [false; 12];
    for d in [0, 2, 4, 5, 7, 9, 11] {
        s[((t + d) % 12) as usize] = true;
    }
    s
}

/// the key of a bar as a name: "D major", "B minor", "D Dorian"
pub fn key_label(sc: &Score, keys: &[(i32, bool)], bar: usize) -> String {
    let m = &sc.measures[bar];
    match church_mode(&m.mode) {
        Some(_) => {
            let mut name = m.mode.clone();
            name[..1].make_ascii_uppercase();
            format!("{} {}", NAMES[keys[bar].0 as usize], name)
        }
        None => key_name(keys[bar]),
    }
}

/// (tonic pc, minor) per bar. Each stretch with one key signature is read as its major or its
/// relative minor, whichever the notes fit better overall (Krumhansl-Kessler profiles); inside
/// it, the other reading only wins where it fits clearly better for three bars or more. A
/// church mode written in the key (dorian, mixolydian, ...) is taken as written.
pub fn keys(sc: &Score) -> Vec<(i32, bool)> {
    let n = sc.measures.len();
    let rot = |prof: &[f64; 12], t: i32| -> [f64; 12] {
        let mut r = [0.0; 12];
        for i in 0..12 {
            r[(i + t as usize) % 12] = prof[i];
        }
        r
    };
    // evidence for minor over major in a five-bar window
    let diff: Vec<f64> = (0..n)
        .map(|b| {
            let f = sc.measures[b].fifths;
            let maj = (f * 7).rem_euclid(12);
            let min = (maj + 9) % 12;
            let a = sc.measures[b.saturating_sub(2)].start;
            let last = (b + 2).min(n - 1);
            let (w, _) = weights(sc, a, sc.measures[last].start + sc.measures[last].len);
            corr(&w, &rot(&KK_MIN, min)) - corr(&w, &rot(&KK_MAJ, maj))
        })
        .collect();
    let mut out = vec![(0, false); n];
    let mut b = 0;
    while b < n {
        let f = sc.measures[b].fifths;
        let mut e = b;
        while e < n && sc.measures[e].fifths == f {
            e += 1;
        }
        let maj = (f * 7).rem_euclid(12);
        let min = (maj + 9) % 12;
        let region_minor = diff[b..e].iter().sum::<f64>() > 0.0;
        let clear: Vec<Option<bool>> = (b..e).map(|i| if diff[i] > 0.25 { Some(true) } else if diff[i] < -0.25 { Some(false) } else { None }).collect();
        let mut i = 0;
        while i < clear.len() {
            let mut j = i;
            while j < clear.len() && clear[j] == Some(!region_minor) {
                j += 1;
            }
            let minor = if j - i >= 3 { !region_minor } else { region_minor };
            for k in i..j.max(i + 1) {
                out[b + k] = if minor { (min, true) } else { (maj, false) };
            }
            i = j.max(i + 1);
        }
        b = e;
    }
    for (b, m) in sc.measures.iter().enumerate() {
        if let Some((off, minor)) = church_mode(&m.mode) {
            out[b] = (((m.fifths * 7).rem_euclid(12) + off) % 12, minor);
        }
    }
    out
}

pub fn key_name(k: (i32, bool)) -> String {
    format!("{} {}", NAMES[k.0 as usize], if k.1 { "minor" } else { "major" })
}

pub fn roman(ch: &Chord, tonic: i32, minor: bool) -> String {
    let d = (ch.root - tonic).rem_euclid(12);
    let (num, acc) = if minor {
        match d {
            0 => ("I", ""),
            1 => ("II", "b"),
            2 => ("II", ""),
            3 => ("III", ""),
            4 => ("III", "#"),
            5 => ("IV", ""),
            6 => ("V", "b"),
            7 => ("V", ""),
            8 => ("VI", ""),
            9 => ("VI", "#"),
            10 => ("VII", ""),
            _ => ("VII", "#"),
        }
    } else {
        match d {
            0 => ("I", ""),
            1 => ("II", "b"),
            2 => ("II", ""),
            3 => ("III", "b"),
            4 => ("III", ""),
            5 => ("IV", ""),
            6 => ("V", "b"),
            7 => ("V", ""),
            8 => ("VI", "b"),
            9 => ("VI", ""),
            10 => ("VII", "b"),
            _ => ("VII", ""),
        }
    };
    let low = matches!(ch.quality.as_str(), "m" | "m7" | "m6" | "m9" | "m11" | "dim" | "dim7" | "m7b5");
    let mut s = format!("{acc}{}", if low { num.to_lowercase() } else { num.to_string() });
    s.push_str(match ch.quality.as_str() {
        "dim" => "°",
        "dim7" => "°7",
        "m7b5" => "ø7",
        "7" | "m7" => "7",
        "maj7" => "maj7",
        "maj9" => "maj9",
        "m9" => "9",
        "m11" => "11",
        "5" => "5",
        "6sus2" => "6sus2",
        "7b9" => "7(b9)",
        "sus4" => "sus4",
        "7sus4" => "7sus4",
        "aug" => "+",
        _ => "",
    });
    if ch.bass != ch.root {
        if let Some(dg) = ch.degree(ch.bass) {
            s.push_str(match dg {
                "3" => "/3rd",
                "5" => "/5th",
                "7" => "/7th",
                _ => "/x",
            });
        }
    }
    s
}

// ------------------------------------------------------------------ non-chord tones

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Nct {
    Passing,
    Neighbor,
    Suspension,
    Appoggiatura,
    Escape,
    Anticipation,
    Pedal,
    Free,
}

impl Nct {
    pub fn name(self) -> &'static str {
        match self {
            Nct::Passing => "passing",
            Nct::Neighbor => "neighbour",
            Nct::Suspension => "suspension",
            Nct::Appoggiatura => "appoggiatura",
            Nct::Escape => "escape tone",
            Nct::Anticipation => "anticipation",
            Nct::Pedal => "pedal / held",
            Nct::Free => "free (leap in, leap out)",
        }
    }
}

pub struct NctHit {
    pub kind: Nct,
    pub note: usize,
    pub strong: bool, // on a beat group start
    pub role: Role,
}

/// is a position in the bar a beat-group start (3/4: every beat; 7/8 2+2+3: eighths 0, 2, 4)
pub fn strong_pos(sc: &Score, bar: usize, pos: f64) -> bool {
    let m = &sc.measures[bar];
    let unit = 4.0 / m.beat_type as f64;
    let groups: Vec<u32> = if m.beats_text.contains('+') {
        m.beats_text.split('+').filter_map(|x| x.trim().parse().ok()).collect()
    } else if m.beat_type == 8 && m.beats == 7 {
        vec![2, 2, 3]
    } else if m.beat_type == 8 && m.beats % 3 == 0 {
        vec![3; (m.beats / 3) as usize]
    } else {
        vec![1; m.beats as usize]
    };
    let mut at = 0.0;
    for g in groups {
        if (pos - at).abs() < 1e-6 {
            return true;
        }
        at += g as f64 * unit;
    }
    false
}

pub fn classify_ncts(sc: &Score, segs: &[Seg], lanes: &[Lane], role: &dyn Fn(usize) -> Role) -> Vec<NctHit> {
    let mut out = Vec::new();
    for lane in lanes {
        let ns = &lane.notes;
        for (k, &i) in ns.iter().enumerate() {
            let n = &sc.notes[i];
            let r = role(i);
            if !matches!(r, Role::Melody | Role::Counter | Role::Bass | Role::Pad) {
                continue;
            }
            let Some(si) = seg_at(segs, n.start) else { continue };
            let prev = if k > 0 && n.t0 - sc.notes[ns[k - 1]].t1 < 0.6 { Some(&sc.notes[ns[k - 1]]) } else { None };
            let next = if k + 1 < ns.len() && sc.notes[ns[k + 1]].t0 - n.t1 < 0.6 { Some(&sc.notes[ns[k + 1]]) } else { None };
            let strong = strong_pos(sc, n.bar, n.pos);
            // held across a chord change into a chord it does not belong to
            for s2 in segs.iter().skip(si + 1).take_while(|s| s.start < n.end() - 1e-6) {
                if !s2.chord.has(n.pc()) {
                    let kind = if r == Role::Bass || n.end() - s2.start > 2.0 * (s2.end - s2.start).min(4.0) {
                        Nct::Pedal
                    } else if next.map_or(false, |x| (-2..=-1).contains(&(x.midi - n.midi))) {
                        Nct::Suspension
                    } else {
                        Nct::Pedal
                    };
                    out.push(NctHit { kind, note: i, strong: true, role: r });
                    break;
                }
            }
            if segs[si].chord.has(n.pc()) {
                continue;
            }
            let a = prev.map(|p| n.midi - p.midi);
            let b = next.map(|x| x.midi - n.midi);
            let kind = match (a, b) {
                _ if r == Role::Bass && n.t1 - n.t0 > 2.5 => Nct::Pedal,
                // a drone: the same pitch again and again under changing chords
                (Some(0), Some(0)) if matches!(r, Role::Pad | Role::Bass) => Nct::Pedal,
                (Some(a), Some(b)) if a.abs() <= 2 && b.abs() <= 2 && a != 0 && b != 0 => {
                    if a.signum() == b.signum() {
                        Nct::Passing
                    } else {
                        Nct::Neighbor
                    }
                }
                (Some(0), Some(b)) if b.abs() <= 2 && b != 0 => Nct::Suspension, // repeated then resolved
                (Some(a), Some(b)) if a.abs() > 2 && b.abs() <= 2 && b != 0 => Nct::Appoggiatura,
                (None, Some(b)) if b.abs() <= 2 && b != 0 => Nct::Appoggiatura,
                (Some(a), Some(b)) if a.abs() <= 2 && a != 0 && b.abs() > 2 => Nct::Escape,
                (_, Some(0)) => Nct::Anticipation,
                _ => Nct::Free,
            };
            out.push(NctHit { kind, note: i, strong, role: r });
        }
    }
    out
}

// ------------------------------------------------------------------ devices and clashes

pub struct Device {
    pub bar: usize,
    pub what: String,
}

pub fn devices(sc: &Score, segs: &[Seg], keys: &[(i32, bool)]) -> Vec<Device> {
    let mut out = Vec::new();
    for w in segs.windows(2) {
        let (a, b) = (&w[0].chord, &w[1].chord);
        if a.name == b.name {
            continue;
        }
        let (t, minor) = keys[w[1].bar];
        let da = (a.root - t).rem_euclid(12);
        let db = (b.root - t).rem_euclid(12);
        let a_major = matches!(a.quality.as_str(), "" | "7" | "7b9" | "7sus4");
        let b_major = matches!(b.quality.as_str(), "" | "7" | "maj7" | "maj9" | "6" | "69");
        let b_minor = matches!(b.quality.as_str(), "m" | "m7" | "m6" | "m9" | "m11");
        // deceptive cadence: V -> vi (major) / V -> VI (minor)
        if da == 7 && a_major && ((!minor && db == 9 && b_minor) || (minor && db == 8 && b_major)) {
            out.push(Device { bar: w[1].bar, what: format!("deceptive cadence {} -> {}", a.name, b.name) });
        }
        // Neapolitan
        if db == 1 && b_major {
            out.push(Device { bar: w[1].bar, what: format!("Neapolitan (bII) {}", b.name) });
        }
        // modal mixture in major: iv, bVI, bVII, v, when the chord leaves the key signature's
        // scale (in D Mixolydian, written with one sharp, the C chord is at home)
        let scale = signature_scale(sc.measures[w[1].bar].fifths);
        let outside = b.pcs.iter().any(|&(p, _)| !scale[p as usize]);
        if !minor && outside && ((db == 5 && b_minor) || (db == 8 && b_major) || (db == 10 && b_major)) {
            out.push(Device { bar: w[1].bar, what: format!("borrowed from minor: {}", b.name) });
        }
        // chromatic mediant: roots a third apart, same quality, a tone shared at most
        let rd = (b.root - a.root).rem_euclid(12);
        if matches!(rd, 3 | 4 | 8 | 9) && a_major == b_major && b_major {
            let shared = a.pcs.iter().filter(|(p, _)| b.has(*p)).count();
            if shared <= 1 {
                out.push(Device { bar: w[1].bar, what: format!("chromatic mediant {} -> {}", a.name, b.name) });
            }
        }
        // secondary dominant: a dominant seventh a fifth above the next root, not V of the key
        if matches!(a.quality.as_str(), "7" | "7b9") && (a.root - b.root).rem_euclid(12) == 7 && da != 7 {
            out.push(Device { bar: w[0].bar, what: format!("secondary dominant {} -> {}", a.name, b.name) });
        }
        if b.quality == "dim7" {
            out.push(Device { bar: w[1].bar, what: format!("diminished seventh {}", b.name) });
        }
        if b.quality == "7b9" {
            out.push(Device { bar: w[1].bar, what: format!("dominant with a flat ninth {}", b.name) });
        }
        // key and mode changes (D major -> D Mixolydian keeps the tonic and its major third,
        // but not its signature)
        let (ka, kb) = (keys[w[0].bar], keys[w[1].bar]);
        let (ma, mb) = (&sc.measures[w[0].bar], &sc.measures[w[1].bar]);
        if (ka != kb || ma.fifths != mb.fifths) && w[1].bar != w[0].bar {
            let (la, lb) = (key_label(sc, keys, w[0].bar), key_label(sc, keys, w[1].bar));
            let what = if ka.0 == kb.0 { format!("mode change {la} -> {lb} (same tonic)") } else { format!("key change {la} -> {lb}") };
            out.push(Device { bar: w[1].bar, what });
        }
    }
    out.sort_by_key(|d| d.bar);
    out.dedup_by(|a, b| a.bar == b.bar && a.what == b.what);
    out
}

/// sustained semitone / minor-ninth clashes between different parts (piano included). Notes
/// in `intended` (resolving non-chord tones) make dissonances on purpose: those are counted apart.
pub fn clashes(sc: &Score, intended: &std::collections::HashSet<usize>) -> (Vec<(usize, String)>, usize) {
    let mut out: Vec<(usize, String)> = Vec::new();
    let mut expected = 0;
    let pitched: Vec<usize> = (0..sc.notes.len()).filter(|&i| !sc.notes[i].unpitched && sc.notes[i].t1 - sc.notes[i].t0 >= 0.3).collect();
    for (x, &i) in pitched.iter().enumerate() {
        let a = &sc.notes[i];
        for &j in pitched[x + 1..].iter() {
            let b = &sc.notes[j];
            if b.start >= a.end() {
                break;
            }
            if a.part == b.part {
                continue;
            }
            let ov = a.t1.min(b.t1) - a.t0.max(b.t0);
            let d = (a.midi - b.midi).abs();
            if ov >= 0.4 && (d == 1 || d == 13) {
                if intended.contains(&i) || intended.contains(&j) {
                    expected += 1;
                } else {
                    out.push((a.bar.max(b.bar), format!("{}/{}", a.part, b.part)));
                }
            }
        }
    }
    (out, expected)
}

/// pedal points: a bass line holding or repeating one pitch under two or more chords, at
/// least one of which does not contain it
pub fn pedals(sc: &Score, segs: &[Seg], lanes: &[Lane], role: &dyn Fn(usize) -> Role) -> Vec<(usize, usize, i32)> {
    let mut out: Vec<(usize, usize, i32)> = Vec::new();
    for lane in lanes {
        let ns = &lane.notes;
        let mut i = 0;
        while i < ns.len() {
            let n = &sc.notes[ns[i]];
            let mut j = i;
            while j + 1 < ns.len() && sc.notes[ns[j + 1]].midi == n.midi && sc.notes[ns[j + 1]].t0 - sc.notes[ns[j]].t1 < 0.3 {
                j += 1;
            }
            if role(ns[i]) == Role::Bass && j > i || role(ns[i]) == Role::Bass && n.t1 - n.t0 > 3.0 {
                let (a, e) = (n.start, sc.notes[ns[j]].end());
                let under: Vec<&Seg> = segs.iter().filter(|s| s.start < e - 1e-6 && s.end > a + 1e-6).collect();
                let names: std::collections::HashSet<&str> = under.iter().map(|s| s.chord.name.as_str()).collect();
                if names.len() >= 2 && under.iter().any(|s| !s.chord.has(n.pc())) {
                    let (b0, b1) = (n.bar, sc.bar_at(sc.notes[ns[j]].end() - 1e-3));
                    if !out.iter().any(|&(x, y, m)| m == n.midi && x <= b1 && b0 <= y) {
                        out.push((b0, b1, n.midi));
                    }
                }
            }
            i = j + 1;
        }
    }
    out.sort();
    out
}
