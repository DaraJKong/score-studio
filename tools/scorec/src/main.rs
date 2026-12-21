//! scorec — compile a compact text score (.cms) into MusicXML 4.0 for MuseScore.
//!
//!   scorec <in.cms> -o <out.musicxml> [--only id,id,...]
//!
//! Also writes <out>.sections.tsv (section start bars and times from the tempo map).
//! Run `scorec --help` for the notation summary.

use std::collections::HashMap;
use std::fmt::Write as _;

const HELP: &str = r#"scorec — text score -> MusicXML

FILE
  // comment                       (only // comments; '#' means sharp)
  title: ...  subtitle: ...  composer: ...
  key: -3 minor                    concert key as fifths (+ optional mode: major, minor, dorian, mixolydian...)
  time: 3/4      tempo: 60
  part <id> name="Violins 1" abbr="Vln. 1" sound=strings.group inst="Violins (section)"
            clef=G|F|C3|C4|G8|G,F|perc  staves=2  trans=-7,-4  range=g3-e7  program=49
            unpitched=37 (one drum)   drums=e4:42,a4:46 (drums by display pitch)
  def <name> = <tokens>            macro, used as $name, $name^1 (octave up), $name^-1, $name*2
  section <name> [mark=A]
  global: T60 | | t58@2 | M4/4 K-2 "rit." | dbl     (per-bar tempo/time/key/text/marks)
  <id>: <bars>      <id>.2: staff 2     <id>/2: voice 2     (repeated labels concatenate)

NOTES  (pitches are SOUNDING pitch; transposing parts are converted)
  c4 eb5 f#3 bn4      pitch (b/bb flat, #/## sharp, n = natural shown)
  :q :h. :e3 :s       duration w h q e s t, dots, 3 = triplet; sticky until changed
  :g  :gs             grace note before the next note: a slashed eighth (a cut or a tap), or an
                      unslashed sixteenth (several make a roll); takes no time, and isn't sticky
  r  R                rest / whole-measure rest
  <c4 eb4 g4>:h       chord
  ~                   tie to next      (  )  slur start / end
  @s @t @a @m @f @3 @g @b   staccato tenuto accent marcato fermata tremolo arpeggio breath
  'La- 'cri- 'mo- 'sa lyric (trailing '-' joins to next syllable)
  *4                  repeat the note 4 times
DIRECTIONS
  !pp !p !mp !mf !f !ff !fff !sfz !fp   dynamics      !< !> !/   cresc / dim / end hairpin
  !8va / !8vb ... !loco   ottava bracket (pitches stay at their real octave)
  !ped ... !ped^ ... !ped*   sustain pedal down, change (release and press again), up
  "espressivo"        text above the staff ("pizz." and "arco" also switch a string part's playback)
GLOBAL
  T60 visible tempo, t58 hidden tempo (quarters; T54. = 54 dotted quarters), @2.5 = at beat 2.5;  H@4 hold beat 4 twice as long
  (H2@3: two beats), for every part alike (a fermata stretches only the part it is written in);  M4/4  K-2  [A]  "rit."  dbl
  K0dorian K1mixolydian K2major K-3minor: a key with its mode (written as MusicXML <mode>)
"#;

const DIV: i64 = 48; // divisions per quarter note
const STEP_NAMES: [&str; 7] = ["C", "D", "E", "F", "G", "A", "B"];
const STEP_SEMI: [i32; 7] = [0, 2, 4, 5, 7, 9, 11];
const DYNAMICS: [&str; 16] = [
    "pppp", "ppp", "pp", "p", "mp", "mf", "f", "ff", "fff", "ffff", "sfz", "sf", "fp", "sfp", "rfz", "sffz",
];

// ------------------------------------------------------------------ model

#[derive(Clone, Copy, Debug, PartialEq)]
struct Pitch {
    step: i32,
    alter: i32,
    octave: i32,
    force_acc: bool,
}

impl Pitch {
    fn parse(s: &str) -> Result<Pitch, String> {
        let step = match s.as_bytes().first() {
            Some(b'c') => 0, Some(b'd') => 1, Some(b'e') => 2, Some(b'f') => 3,
            Some(b'g') => 4, Some(b'a') => 5, Some(b'b') => 6,
            _ => return Err(format!("bad pitch '{s}'")),
        };
        let mut rest = &s[1..];
        let (mut alter, mut force) = (0, false);
        for (pre, a) in [("##", 2), ("bb", -2), ("#", 1), ("b", -1), ("n", 0)] {
            if let Some(r) = rest.strip_prefix(pre) {
                alter = a;
                force = pre == "n";
                rest = r;
                break;
            }
        }
        let octave: i32 = rest.parse().map_err(|_| format!("bad octave in pitch '{s}'"))?;
        Ok(Pitch { step, alter, octave, force_acc: force })
    }
    fn midi(&self) -> i32 {
        (self.octave + 1) * 12 + STEP_SEMI[self.step as usize] + self.alter
    }
    fn transposed(&self, chrom: i32, diat: i32) -> Pitch {
        let d = self.octave * 7 + self.step + diat;
        let (step, octave) = (d.rem_euclid(7), d.div_euclid(7));
        let natural = (octave + 1) * 12 + STEP_SEMI[step as usize];
        Pitch { step, alter: self.midi() + chrom - natural, octave, force_acc: self.force_acc }
    }
    fn name(&self) -> String {
        let acc = match self.alter { -2 => "bb", -1 => "b", 1 => "#", 2 => "##", _ => "" };
        format!("{}{}{}", STEP_NAMES[self.step as usize].to_lowercase(), acc, self.octave)
    }
}

#[derive(Clone, Copy, Debug)]
struct Dur {
    ticks: i64,
    ty: char,
    dots: u8,
    triplet: bool,
}

fn parse_dur(s: &str) -> Result<Dur, String> {
    // grace notes take no time: 'g' a slashed eighth, 'G' an unslashed sixteenth
    match s {
        "g" => return Ok(Dur { ticks: 0, ty: 'g', dots: 0, triplet: false }),
        "gs" => return Ok(Dur { ticks: 0, ty: 'G', dots: 0, triplet: false }),
        _ => {}
    }
    let mut ch = s.chars();
    let ty = ch.next().ok_or("empty duration")?;
    let base = match ty {
        'w' => 192, 'h' => 96, 'q' => 48, 'e' => 24, 's' => 12, 't' => 6,
        _ => return Err(format!("bad duration ':{s}'")),
    };
    let (mut dots, mut triplet) = (0u8, false);
    for c in ch {
        match c {
            '.' => dots += 1,
            '3' => triplet = true,
            _ => return Err(format!("bad duration ':{s}'")),
        }
    }
    let (mut ticks, mut add) = (base, base);
    for _ in 0..dots {
        add /= 2;
        ticks += add;
    }
    if triplet {
        ticks = ticks * 2 / 3;
    }
    Ok(Dur { ticks, ty, dots, triplet })
}

#[derive(Clone, Debug)]
struct Note {
    pitches: Vec<Pitch>, // empty = rest
    measure_rest: bool,
    dur: Dur,
    tie: bool,
    slur_start: bool,
    slur_stop: bool,
    arts: String,
    lyric: Option<String>,
}

#[derive(Clone, Debug)]
enum Item {
    Note(Note),
    Dyn(String),
    Wedge(char),
    Words(String),
    Ottava(i8), // 1 = 8va bracket starts, -1 = 8vb starts, 0 = it ends (notes keep their real pitch)
    Pedal(char), // sustain pedal: 's' down, 'c' change (release and press again), 'e' up
}

#[derive(Clone, Debug)]
enum GKind {
    Tempo(f64, bool, bool), // quarters per minute, shown, counted in dotted quarters (6/8)
    Time(u32, u32, String), // total beats, beat type, beats as displayed ("2+2+3")
    Key(i32, Option<String>), // fifths, and the mode when given (major, minor, dorian, ...)
    Mark(String),
    Words(String),
    DoubleBar,
    Hold(i64), // a span (ticks) played twice as long: written as a hidden tempo change, so stems
               // rendered one part at a time all hold it (a fermata only stretches its own part)
}

#[derive(Clone, Debug)]
struct GItem {
    at: i64,
    kind: GKind,
}

#[derive(Clone, Debug, Default)]
struct Part {
    id: String,
    name: String,
    abbr: String,
    sound: String,
    inst: String,
    clefs: Vec<String>,
    staves: usize,
    trans: (i32, i32),
    range: Option<(i32, i32)>,
    program: u32,
    unpitched: Option<u32>, // MusicXML midi-unpitched (1-based) for percussion parts
    drums: Vec<(i32, i32, u32)>, // several drums on one staff: (display step, octave, midi-unpitched)
}

impl Part {
    fn perc(&self) -> bool {
        self.unpitched.is_some() || !self.drums.is_empty()
    }
    /// score-instrument number (1-based) for a percussion note displayed at `p`
    fn drum_index(&self, p: &Pitch) -> usize {
        self.drums.iter().position(|d| d.0 == p.step && d.1 == p.octave).map_or(1, |k| k + 1)
    }
}

#[derive(Default)]
struct Section {
    name: String,
    mark: Option<String>,
    lines: Vec<(String, Vec<String>, usize)>, // label, tokens, source line
}

#[derive(Default)]
struct Doc {
    title: String,
    subtitle: String,
    composer: String,
    key: i32,
    mode: String,
    time: (u32, u32),
    tempo: f64,
    parts: Vec<Part>,
    sections: Vec<Section>,
    macros: HashMap<String, Vec<String>>,
}

// ------------------------------------------------------------------ parsing

fn tokenize(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let (mut in_q, mut in_chord) = (false, false);
    let mut prev = ' ';
    for c in s.chars() {
        if in_q {
            cur.push(c);
            if c == '"' {
                in_q = false;
            }
        } else if in_chord {
            cur.push(c);
            if c == '>' {
                in_chord = false;
            }
        } else {
            match c {
                '"' => {
                    in_q = true;
                    cur.push(c);
                }
                '<' if prev != '!' => {
                    in_chord = true;
                    cur.push(c);
                }
                '|' => {
                    if !cur.is_empty() {
                        out.push(std::mem::take(&mut cur));
                    }
                    out.push("|".into());
                }
                c if c.is_whitespace() => {
                    if !cur.is_empty() {
                        out.push(std::mem::take(&mut cur));
                    }
                }
                _ => cur.push(c),
            }
        }
        prev = c;
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn strip_comment(line: &str) -> &str {
    let mut in_q = false;
    let b = line.as_bytes();
    for i in 0..b.len() {
        if b[i] == b'"' {
            in_q = !in_q;
        }
        if !in_q && b[i] == b'/' && b.get(i + 1) == Some(&b'/') {
            return &line[..i];
        }
    }
    line
}

fn unquote(s: &str) -> String {
    s.trim_matches('"').to_string()
}

fn parse_doc(src: &str) -> Result<Doc, String> {
    let mut d = Doc { time: (4, 4), tempo: 60.0, ..Default::default() };
    let mut cur: Option<Section> = None;
    for (ln, raw) in src.lines().enumerate() {
        let ln = ln + 1;
        let line = strip_comment(raw).trim();
        if line.is_empty() {
            continue;
        }
        let err = |m: String| format!("line {ln}: {m}");
        if let Some(rest) = line.strip_prefix("part ") {
            let toks = tokenize(rest);
            let mut p = Part {
                id: toks.first().ok_or_else(|| err("part needs an id".into()))?.clone(),
                staves: 1,
                program: 49,
                clefs: vec!["G".into()],
                ..Default::default()
            };
            for t in &toks[1..] {
                let (k, v) = t.split_once('=').ok_or_else(|| err(format!("bad part attribute '{t}'")))?;
                let v = unquote(v);
                match k {
                    "name" => p.name = v,
                    "abbr" => p.abbr = v,
                    "sound" => p.sound = v,
                    "inst" => p.inst = v,
                    "clef" => p.clefs = v.split(',').map(String::from).collect(),
                    "staves" => p.staves = v.parse().map_err(|_| err("bad staves".into()))?,
                    "program" => p.program = v.parse().map_err(|_| err("bad program".into()))?,
                    "unpitched" => p.unpitched = Some(v.parse().map_err(|_| err("bad unpitched".into()))?),
                    "drums" => {
                        for item in v.split(',') {
                            let (pt, num) = item.split_once(':').ok_or_else(|| err("drums=e4:42,g4:44".into()))?;
                            let pt = Pitch::parse(pt).map_err(&err)?;
                            p.drums.push((pt.step, pt.octave, num.parse().map_err(|_| err("bad drum number".into()))?));
                        }
                    }
                    "trans" => {
                        let (c, dd) = v.split_once(',').ok_or_else(|| err("trans=chromatic,diatonic".into()))?;
                        p.trans = (c.parse().map_err(|_| err("bad trans".into()))?, dd.parse().map_err(|_| err("bad trans".into()))?);
                    }
                    "range" => {
                        let (a, b) = v.split_once('-').ok_or_else(|| err("range=lo-hi".into()))?;
                        p.range = Some((Pitch::parse(a).map_err(&err)?.midi(), Pitch::parse(b).map_err(&err)?.midi()));
                    }
                    _ => return Err(err(format!("unknown part attribute '{k}'"))),
                }
            }
            if p.name.is_empty() {
                p.name = p.id.clone();
            }
            if p.inst.is_empty() {
                p.inst = p.name.clone();
            }
            if p.clefs.len() < p.staves {
                return Err(err(format!("part {} has {} staves but {} clefs", p.id, p.staves, p.clefs.len())));
            }
            d.parts.push(p);
        } else if let Some(rest) = line.strip_prefix("def ") {
            let (name, body) = rest.split_once('=').ok_or_else(|| err("def name = tokens".into()))?;
            d.macros.insert(name.trim().to_string(), tokenize(body));
        } else if let Some(rest) = line.strip_prefix("section ") {
            if let Some(s) = cur.take() {
                d.sections.push(s);
            }
            let toks = tokenize(rest);
            let mut s = Section { name: toks.first().cloned().unwrap_or_default(), ..Default::default() };
            for t in toks.iter().skip(1) {
                if let Some(m) = t.strip_prefix("mark=") {
                    s.mark = Some(unquote(m));
                }
            }
            cur = Some(s);
        } else if let Some((label, body)) = line.split_once(':') {
            let label = label.trim();
            if let Some(s) = cur.as_mut() {
                s.lines.push((label.to_string(), tokenize(body), ln));
            } else {
                let v = body.trim();
                match label {
                    "title" => d.title = v.into(),
                    "subtitle" => d.subtitle = v.into(),
                    "composer" => d.composer = v.into(),
                    "tempo" => d.tempo = v.parse().map_err(|_| err("bad tempo".into()))?,
                    "time" => {
                        let (a, b) = v.split_once('/').ok_or_else(|| err("time: 3/4".into()))?;
                        d.time = (a.trim().parse().map_err(|_| err("bad time".into()))?, b.trim().parse().map_err(|_| err("bad time".into()))?);
                    }
                    "key" => {
                        let mut it = v.split_whitespace();
                        d.key = it.next().unwrap_or("0").parse().map_err(|_| err("bad key".into()))?;
                        d.mode = match it.next() {
                            Some(m) => mode_name(m).ok_or_else(|| err(format!("bad mode '{m}'")))?,
                            None => "major".into(),
                        };
                    }
                    _ => return Err(err(format!("unknown header '{label}' (music lines must follow a 'section')"))),
                }
            }
        } else {
            return Err(err(format!("cannot parse: {line}")));
        }
    }
    if let Some(s) = cur.take() {
        d.sections.push(s);
    }
    Ok(d)
}

/// Expand $macros (recursively) into plain tokens, with %push/%pop octave-shift markers.
fn expand(tokens: &[String], macros: &HashMap<String, Vec<String>>, depth: usize) -> Result<Vec<String>, String> {
    if depth > 20 {
        return Err("macro recursion too deep".into());
    }
    let mut out = Vec::new();
    for t in tokens {
        if let Some(rest) = t.strip_prefix('$') {
            let name_end = rest.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(rest.len());
            let name = &rest[..name_end];
            let mut tail = &rest[name_end..];
            let mut shift = 0i32;
            let mut times = 1usize;
            if let Some(r) = tail.strip_prefix('^') {
                let e = r.find('*').unwrap_or(r.len());
                shift = r[..e].parse().map_err(|_| format!("bad octave shift in '{t}'"))?;
                tail = &r[e..];
            }
            if let Some(r) = tail.strip_prefix('*') {
                times = r.parse().map_err(|_| format!("bad repeat in '{t}'"))?;
                tail = "";
            }
            if !tail.is_empty() {
                return Err(format!("bad macro use '{t}'"));
            }
            let body = macros.get(name).ok_or_else(|| format!("unknown macro ${name}"))?;
            let body = expand(body, macros, depth + 1)?;
            for _ in 0..times {
                out.push(format!("%push{shift}"));
                out.extend(body.iter().cloned());
                out.push("%pop".into());
            }
        } else {
            out.push(t.clone());
        }
    }
    Ok(out)
}

fn split_bars(tokens: &[String]) -> Vec<Vec<String>> {
    let mut bars = vec![Vec::new()];
    for t in tokens {
        if t == "|" {
            bars.push(Vec::new());
        } else {
            bars.last_mut().unwrap().push(t.clone());
        }
    }
    // leading/trailing '|' produce empty bars at the ends: drop them
    if bars.first().map_or(false, |b| b.is_empty()) && bars.len() > 1 {
        bars.remove(0);
    }
    if bars.last().map_or(false, |b| b.is_empty()) && bars.len() > 1 {
        bars.pop();
    }
    bars
}

fn parse_note(tok: &str, last: &mut Dur, shift: i32) -> Result<Vec<Note>, String> {
    let mut t = tok;
    let mut slur_start = false;
    if let Some(r) = t.strip_prefix('(') {
        slur_start = true;
        t = r;
    }
    let (pitches, measure_rest, mut s) = if t.starts_with('<') {
        let end = t.find('>').ok_or_else(|| format!("unclosed chord '{tok}'"))?;
        let ps = t[1..end]
            .split_whitespace()
            .map(|p| Pitch::parse(p).map(|mut p| { p.octave += shift; p }))
            .collect::<Result<Vec<_>, _>>()?;
        (ps, false, &t[end + 1..])
    } else if let Some(r) = t.strip_prefix('R') {
        (vec![], true, r)
    } else if let Some(r) = t.strip_prefix('r') {
        (vec![], false, r)
    } else {
        let end = t.find(|c| ":~@)'*".contains(c)).unwrap_or(t.len());
        let mut p = Pitch::parse(&t[..end])?;
        p.octave += shift;
        (vec![p], false, &t[end..])
    };
    let mut n = Note { pitches, measure_rest, dur: *last, tie: false, slur_start, slur_stop: false, arts: String::new(), lyric: None };
    let mut repeat = 1usize;
    while let Some(c) = s.chars().next() {
        match c {
            ':' => {
                let end = s[1..].find(|c| "~@)'*".contains(c)).map_or(s.len(), |i| i + 1);
                n.dur = parse_dur(&s[1..end])?;
                if !measure_rest && n.dur.ticks > 0 {
                    *last = n.dur;
                }
                s = &s[end..];
            }
            '~' => {
                n.tie = true;
                s = &s[1..];
            }
            '@' => {
                let end = s[1..].find(|c| "~)'*:".contains(c)).map_or(s.len(), |i| i + 1);
                n.arts.push_str(&s[1..end]);
                s = &s[end..];
            }
            ')' => {
                n.slur_stop = true;
                s = &s[1..];
            }
            '*' => {
                let end = s[1..].find(|c: char| !c.is_ascii_digit()).map_or(s.len(), |i| i + 1);
                repeat = s[1..end].parse().map_err(|_| format!("bad *N in '{tok}'"))?;
                s = &s[end..];
            }
            '\'' => {
                n.lyric = Some(s[1..].to_string());
                s = "";
            }
            _ => return Err(format!("unexpected '{c}' in '{tok}'")),
        }
    }
    for a in n.arts.chars() {
        if !"stamf3gb2c".contains(a) {
            return Err(format!("unknown articulation '@{a}' in '{tok}'"));
        }
    }
    let mut v = Vec::new();
    for i in 0..repeat {
        let mut m = n.clone();
        m.slur_start = n.slur_start && i == 0;
        m.slur_stop = n.slur_stop && i == repeat - 1;
        if i > 0 {
            m.lyric = None;
        }
        v.push(m);
    }
    Ok(v)
}

fn parse_stream_bar(tokens: &[String], last: &mut Dur, shift: &mut Vec<i32>) -> Result<Vec<Item>, String> {
    let mut items = Vec::new();
    for t in tokens {
        let sh: i32 = shift.iter().sum();
        if let Some(n) = t.strip_prefix("%push") {
            shift.push(n.parse().unwrap());
        } else if t == "%pop" {
            shift.pop();
        } else if t.starts_with('"') {
            items.push(Item::Words(unquote(t)));
        } else if let Some(d) = t.strip_prefix('!') {
            match d {
                "<" | ">" | "/" => items.push(Item::Wedge(d.chars().next().unwrap())),
                "8va" => items.push(Item::Ottava(1)),
                "8vb" => items.push(Item::Ottava(-1)),
                "loco" => items.push(Item::Ottava(0)),
                "ped" => items.push(Item::Pedal('s')),
                "ped^" => items.push(Item::Pedal('c')),
                "ped*" => items.push(Item::Pedal('e')),
                _ if DYNAMICS.contains(&d) => items.push(Item::Dyn(d.to_string())),
                _ => return Err(format!("unknown direction '{t}'")),
            }
        } else {
            for n in parse_note(t, last, sh)? {
                items.push(Item::Note(n));
            }
        }
    }
    Ok(items)
}

fn parse_global_bar(tokens: &[String]) -> Result<Vec<GItem>, String> {
    let mut v = Vec::new();
    for t in tokens {
        let (body, at) = match t.rsplit_once('@') {
            Some((b, a)) if !t.starts_with('"') => {
                let beat: f64 = a.parse().map_err(|_| format!("bad @beat in '{t}'"))?;
                (b, ((beat - 1.0) * DIV as f64).round() as i64)
            }
            _ => (t.as_str(), 0),
        };
        let kind = if body.starts_with('"') {
            GKind::Words(unquote(body))
        } else if body == "dbl" {
            GKind::DoubleBar
        } else if let Some(m) = body.strip_prefix('[').and_then(|r| r.strip_suffix(']')) {
            GKind::Mark(m.to_string())
        } else if let Some(n) = body.strip_prefix('T') {
            let (v, dotted) = tempo_value(n).ok_or_else(|| format!("bad tempo '{t}'"))?;
            GKind::Tempo(v, true, dotted)
        } else if let Some(n) = body.strip_prefix('H') {
            let beats: f64 = if n.is_empty() { 1.0 } else { n.parse().map_err(|_| format!("bad hold '{t}'"))? };
            GKind::Hold((beats * DIV as f64).round() as i64)
        } else if let Some(n) = body.strip_prefix('t') {
            let (v, dotted) = tempo_value(n).ok_or_else(|| format!("bad tempo '{t}'"))?;
            GKind::Tempo(v, false, dotted)
        } else if let Some(ts) = body.strip_prefix('M') {
            let (a, b) = ts.split_once('/').ok_or_else(|| format!("bad time '{t}'"))?;
            // additive meters like 2+2+3/8 keep their grouping for display and beaming
            let total = a.split('+').map(|x| x.parse::<u32>()).sum::<Result<u32, _>>().map_err(|_| format!("bad time '{t}'"))?;
            GKind::Time(total, b.parse().map_err(|_| format!("bad time '{t}'"))?, a.to_string())
        } else if let Some(k) = body.strip_prefix('K') {
            // K-2, or K0dorian: the fifths, then optionally the mode
            let cut = k.find(|c: char| c.is_ascii_alphabetic()).unwrap_or(k.len());
            let mode = if cut < k.len() { Some(mode_name(&k[cut..]).ok_or_else(|| format!("bad mode in '{t}'"))?) } else { None };
            GKind::Key(k[..cut].parse().map_err(|_| format!("bad key '{t}'"))?, mode)
        } else {
            return Err(format!("unknown global token '{t}'"));
        };
        v.push(GItem { at, kind });
    }
    Ok(v)
}

// ------------------------------------------------------------------ assembly

struct Stream {
    part: usize,
    staff: usize,
    voice: usize,
    bars: Vec<Option<Vec<Item>>>,
}

struct Score {
    nbars: usize,
    global: Vec<Vec<GItem>>,
    times: Vec<(u32, u32)>, // time signature per bar
    time_text: Vec<String>, // beats as displayed
    keys: Vec<i32>,         // concert key per bar
    modes: Vec<String>,     // its mode
    streams: Vec<Stream>,
    section_starts: Vec<(String, usize)>,
}

/// a tempo in quarters per minute: "60", or "54." for 54 dotted quarters (81 quarters)
fn tempo_value(s: &str) -> Option<(f64, bool)> {
    match s.strip_suffix('.') {
        Some(d) => d.parse::<f64>().ok().map(|v| (v * 1.5, true)),
        None => s.parse().ok().map(|v| (v, false)),
    }
}

/// a MusicXML key mode, from its name or a short form (dor, mix, ...)
fn mode_name(s: &str) -> Option<String> {
    const MODES: [&str; 9] = ["major", "minor", "ionian", "dorian", "phrygian", "lydian", "mixolydian", "aeolian", "locrian"];
    let s = s.to_ascii_lowercase();
    MODES.iter().find(|m| s.len() >= 3 && m.starts_with(&s)).map(|m| m.to_string())
}

fn measure_len(t: (u32, u32)) -> i64 {
    t.0 as i64 * DIV * 4 / t.1 as i64
}

fn assemble(d: &Doc) -> Result<Score, Vec<String>> {
    let mut errs = Vec::new();
    let part_idx: HashMap<&str, usize> = d.parts.iter().enumerate().map(|(i, p)| (p.id.as_str(), i)).collect();
    let mut global: Vec<Vec<GItem>> = Vec::new();
    let mut streams: Vec<Stream> = Vec::new();
    let mut lasts: HashMap<(usize, usize, usize), Dur> = HashMap::new();
    let mut section_starts = Vec::new();
    let mut total = 0usize;

    for sec in &d.sections {
        // merge repeated labels, expand macros, split into bars
        let mut merged: Vec<(String, Vec<String>, usize)> = Vec::new();
        for (label, toks, ln) in &sec.lines {
            match merged.iter_mut().find(|(l, _, _)| l == label) {
                Some(m) => {
                    m.1.push("|".into());
                    m.1.extend(toks.iter().cloned());
                }
                None => merged.push((label.clone(), toks.clone(), *ln)),
            }
        }
        let mut lines: Vec<(String, Vec<Vec<String>>, usize)> = Vec::new();
        for (label, toks, ln) in merged {
            match expand(&toks, &d.macros, 0) {
                Ok(e) => lines.push((label, split_bars(&e), ln)),
                Err(e) => errs.push(format!("section {} line {ln} ({label}): {e}", sec.name)),
            }
        }
        let nb = lines.iter().map(|(_, b, _)| b.len()).max().unwrap_or(0);
        section_starts.push((sec.name.clone(), total));
        let mut gbars: Vec<Vec<GItem>> = vec![Vec::new(); nb];
        if let Some(m) = &sec.mark {
            gbars[0].push(GItem { at: 0, kind: GKind::Mark(m.clone()) });
        }
        for (label, bars, ln) in &lines {
            if label == "global" || label == "g" {
                for (i, b) in bars.iter().enumerate() {
                    match parse_global_bar(b) {
                        Ok(v) => gbars[i].extend(v),
                        Err(e) => errs.push(format!("section {} line {ln} global bar {}: {e}", sec.name, i + 1)),
                    }
                }
                continue;
            }
            if bars.len() != nb {
                errs.push(format!("section {} line {ln} ({label}): {} bars, section has {nb}", sec.name, bars.len()));
            }
            let (pid, rest) = match label.find(|c| c == '.' || c == '/') {
                Some(i) => (&label[..i], &label[i..]),
                None => (label.as_str(), ""),
            };
            let Some(&pi) = part_idx.get(pid) else {
                errs.push(format!("section {} line {ln}: unknown part '{pid}'", sec.name));
                continue;
            };
            let (mut staff, mut voice) = (1usize, 1usize);
            let mut r = rest;
            if let Some(x) = r.strip_prefix('.') {
                let e = x.find('/').unwrap_or(x.len());
                staff = x[..e].parse().unwrap_or(0);
                r = &x[e..];
            }
            if let Some(x) = r.strip_prefix('/') {
                voice = x.parse().unwrap_or(0);
            }
            if staff == 0 || staff > d.parts[pi].staves || voice == 0 || voice > 4 {
                errs.push(format!("section {} line {ln}: bad staff/voice in '{label}'", sec.name));
                continue;
            }
            let si = match streams.iter().position(|s| s.part == pi && s.staff == staff && s.voice == voice) {
                Some(i) => i,
                None => {
                    streams.push(Stream { part: pi, staff, voice, bars: Vec::new() });
                    streams.len() - 1
                }
            };
            let st = &mut streams[si];
            st.bars.resize(total, None);
            let last = lasts.entry((pi, staff, voice)).or_insert(Dur { ticks: 48, ty: 'q', dots: 0, triplet: false });
            let mut shift = Vec::new();
            for (i, b) in bars.iter().enumerate() {
                match parse_stream_bar(b, last, &mut shift) {
                    Ok(items) => st.bars.push(Some(items)),
                    Err(e) => {
                        errs.push(format!("section {} line {ln} ({label}) bar {}: {e}", sec.name, i + 1));
                        st.bars.push(None);
                    }
                }
            }
        }
        global.extend(gbars);
        total += nb;
        for s in streams.iter_mut() {
            s.bars.resize(total, None);
        }
    }
    // ensure every part has a staff stream for each staff (voice 1)
    for (pi, p) in d.parts.iter().enumerate() {
        for staff in 1..=p.staves {
            if !streams.iter().any(|s| s.part == pi && s.staff == staff && s.voice == 1) {
                streams.push(Stream { part: pi, staff, voice: 1, bars: vec![None; total] });
            }
        }
    }
    streams.sort_by_key(|s| (s.part, s.staff, s.voice));

    // time signatures and keys per bar
    let (mut ts, mut key, mut mode) = (d.time, d.key, d.mode.clone());
    let mut tt = d.time.0.to_string();
    let mut times = Vec::new();
    let mut time_text = Vec::new();
    let mut keys = Vec::new();
    let mut modes = Vec::new();
    for g in &global {
        for it in g {
            match &it.kind {
                GKind::Time(a, b, txt) => {
                    ts = (*a, *b);
                    tt = txt.clone();
                }
                GKind::Key(k, m) => {
                    key = *k;
                    if let Some(m) = m {
                        mode = m.clone();
                    }
                }
                _ => {}
            }
        }
        times.push(ts);
        time_text.push(tt.clone());
        keys.push(key);
        modes.push(mode.clone());
    }

    // holds -> hidden tempo changes: half the tempo in force for the span, then back
    let mut cur = d.tempo;
    for b in 0..global.len() {
        let ml = measure_len(times[b]);
        let tempos: Vec<(i64, f64)> = {
            let mut v: Vec<(i64, f64)> = global[b].iter().filter_map(|g| if let GKind::Tempo(x, _, _) = g.kind { Some((g.at, x)) } else { None }).collect();
            v.sort_by_key(|x| x.0);
            v
        };
        let holds: Vec<(i64, i64)> = global[b].iter().filter_map(|g| if let GKind::Hold(l) = g.kind { Some((g.at, l)) } else { None }).collect();
        for (at, len) in holds {
            let bpm = tempos.iter().filter(|x| x.0 <= at).last().map_or(cur, |x| x.1);
            // a hidden tempo already at that moment becomes the hold; otherwise one is added
            match global[b].iter_mut().find(|g| g.at == at && matches!(g.kind, GKind::Tempo(_, false, _))) {
                Some(g) => g.kind = GKind::Tempo(bpm / 2.0, false, false),
                None => global[b].push(GItem { at, kind: GKind::Tempo(bpm / 2.0, false, false) }),
            }
            let end = at + len;
            if end < ml {
                if !tempos.iter().any(|x| x.0 == end) {
                    global[b].push(GItem { at: end, kind: GKind::Tempo(bpm, false, false) });
                }
            } else if b + 1 < global.len() && !global[b + 1].iter().any(|g| g.at == 0 && matches!(g.kind, GKind::Tempo(..))) {
                global[b + 1].push(GItem { at: 0, kind: GKind::Tempo(bpm, false, false) });
            }
        }
        global[b].sort_by_key(|g| g.at);
        if let Some(x) = global[b].iter().filter_map(|g| if let GKind::Tempo(x, _, _) = g.kind { Some(x) } else { None }).last() {
            cur = x;
        }
    }

    // fill rests and validate bar lengths
    let mut bar_section = Vec::new();
    for (si, (name, start)) in section_starts.iter().enumerate() {
        let end = section_starts.get(si + 1).map_or(total, |s| s.1);
        for b in *start..end {
            bar_section.push((name.clone(), b - start + 1));
        }
    }
    for s in streams.iter_mut() {
        let pid = &d.parts[s.part].id;
        for (b, bar) in s.bars.iter_mut().enumerate() {
            let ml = measure_len(times[b]);
            match bar {
                None if s.voice == 1 => {
                    *bar = Some(vec![Item::Note(Note {
                        pitches: vec![], measure_rest: true,
                        dur: Dur { ticks: ml, ty: 'w', dots: 0, triplet: false },
                        tie: false, slur_start: false, slur_stop: false, arts: String::new(), lyric: None,
                    })]);
                }
                None => {}
                Some(items) => {
                    let mut sum = 0;
                    for it in items.iter_mut() {
                        if let Item::Note(n) = it {
                            if n.measure_rest {
                                n.dur.ticks = ml;
                            }
                            sum += n.dur.ticks;
                        }
                    }
                    if sum != ml {
                        let (sec, sb) = &bar_section[b];
                        errs.push(format!(
                            "bar {} (section {sec} bar {sb}) {pid}.{}/{}: notes total {} beats, bar needs {}",
                            b + 1, s.staff, s.voice, sum as f64 / DIV as f64, ml as f64 / DIV as f64
                        ));
                    }
                }
            }
        }
    }
    if errs.is_empty() {
        Ok(Score { nbars: total, global, times, time_text, keys, modes, streams, section_starts })
    } else {
        Err(errs)
    }
}

// ------------------------------------------------------------------ MusicXML

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn key_alter(fifths: i32, step: i32) -> i32 {
    const SHARPS: [i32; 7] = [3, 0, 4, 1, 5, 2, 6];
    const FLATS: [i32; 7] = [6, 2, 5, 1, 4, 0, 3];
    if fifths > 0 && SHARPS[..fifths.min(7) as usize].contains(&step) {
        1
    } else if fifths < 0 && FLATS[..(-fifths).min(7) as usize].contains(&step) {
        -1
    } else {
        0
    }
}

fn written_key(concert: i32, chrom: i32) -> i32 {
    // fifths offset f with 7f = -chrom (mod 12)
    let f = (-6..=6).find(|f: &i32| (7 * f + chrom).rem_euclid(12) == 0).unwrap_or(0);
    let mut k = concert + f;
    if k > 7 {
        k -= 12;
    }
    if k < -7 {
        k += 12;
    }
    k
}

fn clef_xml(c: &str, number: Option<usize>) -> String {
    let num = number.map_or(String::new(), |n| format!(" number=\"{n}\""));
    let (sign, line, oct) = match c {
        "G" => ("G", 2, 0),
        "G8" => ("G", 2, -1),
        "F" => ("F", 4, 0),
        "F8" => ("F", 4, -1),
        "C3" => ("C", 3, 0),
        "C4" => ("C", 4, 0),
        "perc" => ("percussion", 2, 0),
        _ => ("G", 2, 0),
    };
    let oc = if oct != 0 { format!("<clef-octave-change>{oct}</clef-octave-change>") } else { String::new() };
    format!("<clef{num}><sign>{sign}</sign><line>{line}</line>{oc}</clef>")
}

fn type_name(c: char) -> &'static str {
    match c {
        'w' => "whole", 'h' => "half", 'q' => "quarter", 'e' | 'g' => "eighth", 's' | 'G' => "16th", _ => "32nd",
    }
}

fn direction(placement: &str, inner: &str, staff: usize, multi: bool, offset: i64, sound: &str) -> String {
    let st = if multi { format!("<staff>{staff}</staff>") } else { String::new() };
    let off = if offset > 0 { format!("<offset sound=\"yes\">{offset}</offset>") } else { String::new() };
    let pl = if placement.is_empty() { String::new() } else { format!(" placement=\"{placement}\"") };
    format!("<direction{pl}><direction-type>{inner}</direction-type>{off}{st}{sound}</direction>\n")
}

fn global_xml(g: &GKind, offset: i64) -> String {
    match g {
        GKind::Tempo(bpm, true, dotted) => direction(
            "above",
            &if *dotted {
                format!("<metronome parentheses=\"no\"><beat-unit>quarter</beat-unit><beat-unit-dot/><per-minute>{}</per-minute></metronome>", bpm / 1.5)
            } else {
                format!("<metronome parentheses=\"no\"><beat-unit>quarter</beat-unit><per-minute>{}</per-minute></metronome>", bpm)
            },
            1, false, offset, &format!("<sound tempo=\"{bpm}\"/>"),
        ),
        GKind::Tempo(bpm, false, _) => direction("", "<words></words>", 1, false, offset, &format!("<sound tempo=\"{bpm}\"/>")),
        GKind::Mark(m) => direction("above", &format!("<rehearsal>{}</rehearsal>", esc(m)), 1, false, offset, ""),
        GKind::Words(w) => direction("above", &format!("<words font-weight=\"bold\">{}</words>", esc(w)), 1, false, offset, ""),
        _ => String::new(),
    }
}

struct StreamState {
    pending_tie: Vec<i32>,
    lyric_open: bool,
    tup_acc: i64,
    tup_target: i64,
}

fn to_musicxml(d: &Doc, sc: &Score, only: &Option<Vec<String>>) -> String {
    let parts: Vec<usize> = (0..d.parts.len())
        .filter(|&i| only.as_ref().map_or(true, |o| o.contains(&d.parts[i].id)))
        .collect();
    let mut x = String::new();
    x.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n");
    x.push_str("<!DOCTYPE score-partwise PUBLIC \"-//Recordare//DTD MusicXML 4.0 Partwise//EN\" \"http://www.musicxml.org/dtds/partwise.dtd\">\n");
    x.push_str("<score-partwise version=\"4.0\">\n");
    let _ = writeln!(x, "<work><work-title>{}</work-title></work>", esc(&d.title));
    if !d.subtitle.is_empty() {
        let _ = writeln!(x, "<movement-title>{}</movement-title>", esc(&d.subtitle));
    }
    let _ = writeln!(
        x,
        "<identification><creator type=\"composer\">{}</creator><encoding><software>scorec</software></encoding></identification>",
        esc(&d.composer)
    );
    // page geometry + positioned credits, so MuseScore builds a title frame on page 1
    x.push_str("<defaults><scaling><millimeters>7</millimeters><tenths>40</tenths></scaling>\
<page-layout><page-height>1697</page-height><page-width>1200</page-width></page-layout></defaults>\n");
    let _ = writeln!(x, "<credit page=\"1\"><credit-type>title</credit-type><credit-words default-x=\"600\" default-y=\"1640\" justify=\"center\" valign=\"top\" font-size=\"22\">{}</credit-words></credit>", esc(&d.title));
    if !d.subtitle.is_empty() {
        let _ = writeln!(x, "<credit page=\"1\"><credit-type>subtitle</credit-type><credit-words default-x=\"600\" default-y=\"1590\" justify=\"center\" valign=\"top\" font-size=\"13\">{}</credit-words></credit>", esc(&d.subtitle));
    }
    let _ = writeln!(x, "<credit page=\"1\"><credit-type>composer</credit-type><credit-words default-x=\"1140\" default-y=\"1550\" justify=\"right\" valign=\"bottom\" font-size=\"10\">{}</credit-words></credit>", esc(&d.composer));
    x.push_str("<part-list>\n");
    let mut chan = 0;
    for (n, &pi) in parts.iter().enumerate() {
        let p = &d.parts[pi];
        chan = if chan == 9 { 11 } else { chan % 16 + 1 };
        let pid = format!("P{}", n + 1);
        if !p.drums.is_empty() {
            let _ = write!(x, "<score-part id=\"{pid}\"><part-name>{}</part-name><part-abbreviation>{}</part-abbreviation>", esc(&p.name), esc(&p.abbr));
            for k in 0..p.drums.len() {
                let _ = write!(x, "<score-instrument id=\"{pid}-I{}\"><instrument-name>{} {}</instrument-name><instrument-sound>{}</instrument-sound></score-instrument>", k + 1, esc(&p.inst), k + 1, esc(&p.sound));
            }
            for (k, d) in p.drums.iter().enumerate() {
                let _ = write!(x, "<midi-instrument id=\"{pid}-I{}\"><midi-channel>10</midi-channel><midi-program>{}</midi-program><midi-unpitched>{}</midi-unpitched><volume>80</volume><pan>0</pan></midi-instrument>", k + 1, p.program, d.2);
            }
            x.push_str("</score-part>\n");
            continue;
        }
        let _ = writeln!(
            x,
            "<score-part id=\"{pid}\"><part-name>{}</part-name><part-abbreviation>{}</part-abbreviation>\
<score-instrument id=\"{pid}-I1\"><instrument-name>{}</instrument-name><instrument-sound>{}</instrument-sound></score-instrument>\
<midi-instrument id=\"{pid}-I1\"><midi-channel>{}</midi-channel><midi-program>{}</midi-program>{}<volume>80</volume><pan>0</pan></midi-instrument></score-part>",
            esc(&p.name), esc(&p.abbr), esc(&p.inst), esc(&p.sound),
            if p.unpitched.is_some() { 10 } else { chan }, p.program,
            p.unpitched.map_or(String::new(), |u| format!("<midi-unpitched>{u}</midi-unpitched>"))
        );
    }
    x.push_str("</part-list>\n");

    for (n, &pi) in parts.iter().enumerate() {
        let p = &d.parts[pi];
        let multi = p.staves > 1;
        let first_part = n == 0;
        let _ = writeln!(x, "<part id=\"P{}\">", n + 1);
        let my_streams: Vec<&Stream> = sc.streams.iter().filter(|s| s.part == pi).collect();
        let mut states: Vec<StreamState> = my_streams
            .iter()
            .map(|_| StreamState { pending_tie: vec![], lyric_open: false, tup_acc: 0, tup_target: 0 })
            .collect();
        for b in 0..sc.nbars {
            let ml = measure_len(sc.times[b]);
            let wkey = if p.perc() { 0 } else { written_key(sc.keys[b], p.trans.0) };
            let _ = writeln!(x, "<measure number=\"{}\">", b + 1);
            let changed_time = b == 0 || sc.times[b] != sc.times[b - 1] || sc.time_text[b] != sc.time_text[b - 1];
            let changed_key = b == 0 || sc.keys[b] != sc.keys[b - 1] || sc.modes[b] != sc.modes[b - 1];
            if changed_time || changed_key {
                x.push_str("<attributes>");
                if b == 0 {
                    let _ = write!(x, "<divisions>{DIV}</divisions>");
                }
                if changed_key {
                    let _ = write!(x, "<key><fifths>{wkey}</fifths><mode>{}</mode></key>", sc.modes[b]);
                }
                if changed_time {
                    let _ = write!(x, "<time><beats>{}</beats><beat-type>{}</beat-type></time>", sc.time_text[b], sc.times[b].1);
                }
                if b == 0 {
                    if multi {
                        let _ = write!(x, "<staves>{}</staves>", p.staves);
                        for s in 0..p.staves {
                            x.push_str(&clef_xml(&p.clefs[s], Some(s + 1)));
                        }
                    } else {
                        x.push_str(&clef_xml(&p.clefs[0], None));
                    }
                    if p.trans != (0, 0) {
                        let (c, dd) = p.trans;
                        let oct = c / 12;
                        let _ = write!(
                            x,
                            "<transpose><diatonic>{}</diatonic><chromatic>{}</chromatic>{}</transpose>",
                            dd - oct * 7, c - oct * 12,
                            if oct != 0 { format!("<octave-change>{oct}</octave-change>") } else { String::new() }
                        );
                    }
                }
                x.push_str("</attributes>\n");
            }
            let mut first_stream = true;
            for (k, s) in my_streams.iter().enumerate() {
                let Some(items) = &s.bars[b] else { continue };
                if !first_stream {
                    let _ = writeln!(x, "<backup><duration>{ml}</duration></backup>");
                }
                let mut acc: HashMap<(i32, i32), i32> = HashMap::new();
                let st = &mut states[k];
                let voice_xml = (s.staff - 1) * 4 + s.voice;
                let beams = beam_states(items, &sc.time_text[b], sc.times[b].1);
                for (item_no, it) in items.iter().enumerate() {
                    match it {
                        Item::Dyn(dy) => x.push_str(&direction("below", &format!("<dynamics><{dy}/></dynamics>"), s.staff, multi, 0, "")),
                        Item::Ottava(on) => {
                            // MusicXML names the direction the notes are displayed in: 8va shows them down
                            let (ty, place) = match on {
                                1 => ("down", "above"),
                                -1 => ("up", "below"),
                                _ => ("stop", "above"),
                            };
                            x.push_str(&direction(place, &format!("<octave-shift type=\"{ty}\" size=\"8\" number=\"1\"/>"), s.staff, multi, 0, ""));
                        }
                        Item::Pedal(p) => {
                            let ty = match p { 's' => "start", 'c' => "change", _ => "stop" };
                            x.push_str(&direction("below", &format!("<pedal type=\"{ty}\" line=\"yes\" sign=\"no\"/>"), s.staff, multi, 0, ""));
                        }
                        Item::Wedge(w) => {
                            let ty = match w { '<' => "crescendo", '>' => "diminuendo", _ => "stop" };
                            x.push_str(&direction("below", &format!("<wedge type=\"{ty}\" number=\"1\"/>"), s.staff, multi, 0, ""));
                        }
                        // "pizz." and "arco" also switch the playback, which MuseScore reads only from <sound>
                        Item::Words(w) => x.push_str(&direction(
                            "above",
                            &format!("<words font-style=\"italic\">{}</words>", esc(w)),
                            s.staff,
                            multi,
                            0,
                            match w.as_str() {
                                "pizz." => "<sound pizzicato=\"yes\"/>",
                                "arco" => "<sound pizzicato=\"no\"/>",
                                _ => "",
                            },
                        )),
                        Item::Note(nt) => {
                            emit_note(&mut x, p, n + 1, nt, st, &mut acc, wkey, voice_xml, s.staff, multi, beams[item_no]);
                        }
                    }
                }
                first_stream = false;
            }
            // tempo, rehearsal marks and texts, each at its exact place in the bar: back to the bar's
            // start, then forward to each. (Attached to a note or rest with an offset, MuseScore
            // drops a mid-bar tempo when the part rests there, so stems rendered one part at a time
            // lost the rubato and drifted apart.)
            if first_part && sc.global[b].iter().any(|g| !global_xml(&g.kind, 0).is_empty()) {
                let mut items: Vec<&GItem> = sc.global[b].iter().filter(|g| !global_xml(&g.kind, 0).is_empty()).collect();
                items.sort_by_key(|g| g.at);
                let _ = writeln!(x, "<backup><duration>{ml}</duration></backup>");
                let mut at = 0i64;
                for g in items {
                    if g.at > at {
                        let _ = writeln!(x, "<forward><duration>{}</duration></forward>", g.at - at);
                        at = g.at;
                    }
                    x.push_str(&global_xml(&g.kind, 0));
                }
                if at < ml {
                    let _ = writeln!(x, "<forward><duration>{}</duration></forward>", ml - at);
                }
            }
            let last = b + 1 == sc.nbars;
            let dbl = sc.global[b].iter().any(|g| matches!(g.kind, GKind::DoubleBar));
            if last {
                x.push_str("<barline location=\"right\"><bar-style>light-heavy</bar-style></barline>\n");
            } else if dbl {
                x.push_str("<barline location=\"right\"><bar-style>light-light</bar-style></barline>\n");
            }
            x.push_str("</measure>\n");
        }
        x.push_str("</part>\n");
    }
    x.push_str("</score-partwise>\n");
    x
}

#[allow(clippy::too_many_arguments)]
/// Explicit beams for additive meters (e.g. 2+2+3/8): eighths and shorter are beamed
/// within each group. Other meters are left to MuseScore's own beaming.
fn beam_states(items: &[Item], time_text: &str, beat_type: u32) -> Vec<Option<&'static str>> {
    let mut out = vec![None; items.len()];
    if !time_text.contains('+') {
        return out;
    }
    let unit = DIV * 4 / beat_type as i64;
    let mut bounds = Vec::new();
    let mut acc = 0;
    for g in time_text.split('+') {
        acc += g.parse::<i64>().unwrap_or(1) * unit;
        bounds.push(acc);
    }
    let group = |pos: i64| bounds.iter().take_while(|&&b| b <= pos).count();
    let mut notes: Vec<(usize, i64, bool)> = Vec::new();
    let mut pos = 0;
    for (k, it) in items.iter().enumerate() {
        if let Item::Note(nt) = it {
            let short = !nt.pitches.is_empty() && matches!(nt.dur.ty, 'e' | 's' | 't') && !nt.dur.triplet;
            notes.push((k, pos, short));
            pos += nt.dur.ticks;
        }
    }
    let mut i = 0;
    while i < notes.len() {
        if !notes[i].2 {
            i += 1;
            continue;
        }
        let g = group(notes[i].1);
        let mut j = i;
        while j + 1 < notes.len() && notes[j + 1].2 && group(notes[j + 1].1) == g {
            j += 1;
        }
        if j > i {
            out[notes[i].0] = Some("begin");
            for m in i + 1..j {
                out[notes[m].0] = Some("continue");
            }
            out[notes[j].0] = Some("end");
        }
        i = j + 1;
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn emit_note(
    x: &mut String, p: &Part, pnum: usize, nt: &Note, st: &mut StreamState, acc: &mut HashMap<(i32, i32), i32>,
    wkey: i32, voice: usize, staff: usize, multi: bool, beam: Option<&str>,
) {
    let staff_xml = if multi { format!("<staff>{staff}</staff>") } else { String::new() };
    if nt.pitches.is_empty() {
        if nt.measure_rest {
            let _ = writeln!(x, "<note><rest measure=\"yes\"/><duration>{}</duration><voice>{voice}</voice>{staff_xml}</note>", nt.dur.ticks);
        } else {
            let dots = "<dot/>".repeat(nt.dur.dots as usize);
            let tm = if nt.dur.triplet { "<time-modification><actual-notes>3</actual-notes><normal-notes>2</normal-notes></time-modification>" } else { "" };
            let fermata = if nt.arts.contains('f') { "<notations><fermata type=\"upright\"/></notations>" } else { "" };
            let _ = writeln!(
                x,
                "<note><rest/><duration>{}</duration><voice>{voice}</voice><type>{}</type>{dots}{tm}{staff_xml}{fermata}</note>",
                nt.dur.ticks, type_name(nt.dur.ty)
            );
        }
        st.pending_tie.clear();
        return;
    }
    // tuplet bookkeeping
    let (mut tup_start, mut tup_stop) = (false, false);
    if nt.dur.triplet {
        if st.tup_acc == 0 {
            tup_start = true;
            st.tup_target = match nt.dur.ty { 'q' => 96, 'e' => 48, 's' => 24, 'h' => 192, _ => nt.dur.ticks * 3 };
        }
        st.tup_acc += nt.dur.ticks;
        if st.tup_acc >= st.tup_target {
            tup_stop = true;
            st.tup_acc = 0;
        }
    }
    // a grace note takes no time, and leaves a tie from the note before it to the note after it
    let grace = match nt.dur.ty {
        'g' => Some("<grace slash=\"yes\"/>"),
        'G' => Some("<grace/>"),
        _ => None,
    };
    let prev_tie = if grace.is_some() { Default::default() } else { std::mem::take(&mut st.pending_tie) };
    let lyric_xml = nt.lyric.as_ref().map(|l| {
        let (text, cont) = match l.strip_suffix('-') {
            Some(t) => (t, true),
            None => (l.as_str(), false),
        };
        let syl = match (st.lyric_open, cont) {
            (false, false) => "single",
            (false, true) => "begin",
            (true, true) => "middle",
            (true, false) => "end",
        };
        st.lyric_open = cont;
        format!("<lyric number=\"1\"><syllabic>{syl}</syllabic><text>{}</text></lyric>", esc(text))
    });
    for (i, sp) in nt.pitches.iter().enumerate() {
        let wp = sp.transposed(-p.trans.0, -p.trans.1);
        let tie_stop = prev_tie.contains(&sp.midi());
        let mut s = String::from("<note>");
        if let Some(g) = grace {
            s.push_str(g);
        }
        if i > 0 {
            s.push_str("<chord/>");
        }
        if p.perc() {
            let _ = write!(s, "<unpitched><display-step>{}</display-step><display-octave>{}</display-octave></unpitched>", STEP_NAMES[sp.step as usize], sp.octave);
        } else {
            let alter = if wp.alter != 0 { format!("<alter>{}</alter>", wp.alter) } else { String::new() };
            let _ = write!(s, "<pitch><step>{}</step>{alter}<octave>{}</octave></pitch>", STEP_NAMES[wp.step as usize], wp.octave);
        }
        if grace.is_none() {
            let _ = write!(s, "<duration>{}</duration>", nt.dur.ticks);
        }
        if tie_stop {
            s.push_str("<tie type=\"stop\"/>");
        }
        if nt.tie {
            s.push_str("<tie type=\"start\"/>");
        }
        if p.perc() {
            let _ = write!(s, "<instrument id=\"P{pnum}-I{}\"/>", p.drum_index(sp));
        }
        let _ = write!(s, "<voice>{voice}</voice><type>{}</type>", type_name(nt.dur.ty));
        s.push_str(&"<dot/>".repeat(nt.dur.dots as usize));
        // accidental display
        let cur = *acc.get(&(wp.step, wp.octave)).unwrap_or(&key_alter(wkey, wp.step));
        if (cur != wp.alter || wp.force_acc) && !tie_stop && !p.perc() {
            let name = match wp.alter { -2 => "flat-flat", -1 => "flat", 1 => "sharp", 2 => "double-sharp", _ => "natural" };
            let _ = write!(s, "<accidental>{name}</accidental>");
        }
        acc.insert((wp.step, wp.octave), wp.alter);
        if nt.dur.triplet {
            s.push_str("<time-modification><actual-notes>3</actual-notes><normal-notes>2</normal-notes></time-modification>");
        }
        s.push_str(&staff_xml);
        if let (Some(bm), 0) = (beam, i) {
            let _ = write!(s, "<beam number=\"1\">{bm}</beam>");
        }
        // notations
        let mut no = String::new();
        if tie_stop {
            no.push_str("<tied type=\"stop\"/>");
        }
        if nt.tie {
            no.push_str("<tied type=\"start\"/>");
        }
        if i == 0 {
            if nt.slur_stop {
                no.push_str("<slur type=\"stop\" number=\"1\"/>");
            }
            if nt.slur_start {
                no.push_str("<slur type=\"start\" number=\"1\"/>");
            }
            if tup_start {
                no.push_str("<tuplet type=\"start\" bracket=\"yes\"/>");
            }
            if tup_stop {
                no.push_str("<tuplet type=\"stop\"/>");
            }
            let mut arts = String::new();
            for (c, tag) in [('a', "<accent/>"), ('m', "<strong-accent type=\"up\"/>"), ('s', "<staccato/>"), ('t', "<tenuto/>"), ('b', "<breath-mark/>"), ('c', "<caesura/>")] {
                if nt.arts.contains(c) {
                    arts.push_str(tag);
                }
            }
            if !arts.is_empty() {
                let _ = write!(no, "<articulations>{arts}</articulations>");
            }
            if nt.arts.contains('3') {
                no.push_str("<ornaments><tremolo type=\"single\">3</tremolo></ornaments>");
            } else if nt.arts.contains('2') {
                no.push_str("<ornaments><tremolo type=\"single\">2</tremolo></ornaments>");
            }
            if nt.arts.contains('f') {
                no.push_str("<fermata type=\"upright\"/>");
            }
        }
        if nt.arts.contains('g') && nt.pitches.len() > 1 {
            no.push_str("<arpeggiate/>");
        }
        if !no.is_empty() {
            let _ = write!(s, "<notations>{no}</notations>");
        }
        if i == 0 {
            if let Some(l) = &lyric_xml {
                s.push_str(l);
            }
        }
        s.push_str("</note>\n");
        x.push_str(&s);
    }
    if nt.tie {
        st.pending_tie = nt.pitches.iter().map(|p| p.midi()).collect();
    }
}

// ------------------------------------------------------------------ reports

fn tempo_map_seconds(sc: &Score, tempo0: f64) -> Vec<f64> {
    // start time (s) of every bar, plus end time at index nbars. MuseScore plays a fermata twice
    // as long as its note or rest, so each fermata adds its own length once more.
    let mut holds: Vec<Vec<(i64, i64)>> = vec![Vec::new(); sc.nbars];
    for s in &sc.streams {
        for (b, bar) in s.bars.iter().enumerate() {
            let mut pos = 0i64;
            for it in bar.iter().flatten() {
                if let Item::Note(n) = it {
                    if n.arts.contains('f') && !holds[b].iter().any(|h| h.0 == pos && h.1 >= n.dur.ticks) {
                        holds[b].retain(|h| h.0 != pos);
                        holds[b].push((pos, n.dur.ticks));
                    }
                    pos += n.dur.ticks;
                }
            }
        }
    }
    let mut out = Vec::with_capacity(sc.nbars + 1);
    let mut t = 0.0;
    let mut bpm = tempo0;
    for b in 0..sc.nbars {
        out.push(t);
        let ml = measure_len(sc.times[b]);
        let mut evs: Vec<(i64, f64)> = sc.global[b]
            .iter()
            .filter_map(|g| if let GKind::Tempo(v, _, _) = g.kind { Some((g.at, v)) } else { None })
            .collect();
        evs.sort_by_key(|e| e.0);
        let bpm0 = bpm;
        let bpm_at = |x: i64| evs.iter().filter(|e| e.0 <= x).last().map_or(bpm0, |e| e.1);
        for &(p, d) in &holds[b] {
            t += d as f64 / DIV as f64 * 60.0 / bpm_at(p);
        }
        let mut pos = 0;
        for &(at, v) in &evs {
            t += (at - pos) as f64 / DIV as f64 * 60.0 / bpm;
            pos = at;
            bpm = v;
        }
        t += (ml - pos) as f64 / DIV as f64 * 60.0 / bpm;
    }
    out.push(t);
    out
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 || args.iter().any(|a| a == "--help" || a == "-h") {
        print!("{HELP}");
        std::process::exit(if args.len() < 2 { 2 } else { 0 });
    }
    let input = &args[1];
    let mut out = input.trim_end_matches(".cms").to_string() + ".musicxml";
    let mut only: Option<Vec<String>> = None;
    let mut i = 2;
    while i < args.len() {
        match args[i].as_str() {
            "-o" => {
                out = args[i + 1].clone();
                i += 1;
            }
            "--only" => {
                only = Some(args[i + 1].split(',').map(String::from).collect());
                i += 1;
            }
            a => {
                eprintln!("unknown argument {a}");
                std::process::exit(2);
            }
        }
        i += 1;
    }
    let src = std::fs::read_to_string(input).unwrap_or_else(|e| {
        eprintln!("{input}: {e}");
        std::process::exit(1)
    });
    let mut doc = match parse_doc(&src) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(1)
        }
    };
    // make sure bar 1 carries the initial tempo
    if let Some(s) = doc.sections.first_mut() {
        let has_tempo = s.lines.iter().any(|(l, t, _)| (l == "global" || l == "g") && t.iter().take_while(|x| *x != "|").any(|x| x.starts_with('T') || x.starts_with('t')));
        if !has_tempo {
            // put the tempo into bar 1 of the existing global line (a separate line would
            // be merged as an extra bar)
            match s.lines.iter_mut().find(|(l, _, _)| l == "global" || l == "g") {
                Some(line) => line.1.insert(0, format!("T{}", doc.tempo)),
                None => s.lines.insert(0, ("global".into(), vec![format!("T{}", doc.tempo)], 0)),
            }
        }
    }
    let sc = match assemble(&doc) {
        Ok(s) => s,
        Err(errs) => {
            for e in &errs {
                eprintln!("error: {e}");
            }
            eprintln!("{} error(s)", errs.len());
            std::process::exit(1)
        }
    };
    // range check + stats
    let mut warnings = 0;
    for (pi, p) in doc.parts.iter().enumerate() {
        if only.as_ref().map_or(false, |o| !o.contains(&p.id)) {
            continue;
        }
        let (mut lo, mut hi, mut count) = (i32::MAX, i32::MIN, 0);
        for s in sc.streams.iter().filter(|s| s.part == pi) {
            for (b, bar) in s.bars.iter().enumerate() {
                for it in bar.iter().flatten() {
                    if let Item::Note(n) = it {
                        for pt in &n.pitches {
                            let m = pt.midi();
                            lo = lo.min(m);
                            hi = hi.max(m);
                            count += 1;
                            if let Some((a, z)) = p.range {
                                if m < a || m > z {
                                    eprintln!("warning: {} bar {}: {} outside range", p.id, b + 1, pt.name());
                                    warnings += 1;
                                }
                            }
                        }
                    }
                }
            }
        }
        if count > 0 {
            eprintln!("  {:<6} {:>4} notes  midi {}..{}", p.id, count, lo, hi);
        } else {
            eprintln!("  {:<6} (tacet)", p.id);
        }
    }
    let xml = to_musicxml(&doc, &sc, &only);
    std::fs::write(&out, xml).expect("write output");
    let times = tempo_map_seconds(&sc, doc.tempo);
    let mut tsv = String::from("section\tbar\tstart_s\n");
    for (name, bar) in &sc.section_starts {
        let _ = writeln!(tsv, "{name}\t{}\t{:.2}", bar + 1, times[*bar]);
    }
    let _ = writeln!(tsv, "END\t{}\t{:.2}", sc.nbars + 1, times[sc.nbars]);
    let tsv_path = out.trim_end_matches(".musicxml").to_string() + ".sections.tsv";
    std::fs::write(&tsv_path, &tsv).expect("write sections");
    eprintln!(
        "wrote {out}: {} bars, {:.1} s ({}:{:04.1}), {} warning(s)",
        sc.nbars, times[sc.nbars], (times[sc.nbars] / 60.0) as u32, times[sc.nbars] % 60.0, warnings
    );
}
