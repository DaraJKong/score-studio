//! What the checker knows about instruments: ranges from MuseScore's instruments.xml
//! (amateur range ~ comfortable, professional range = the limit), the family, whether the
//! player breathes, and a rough power table for predicting balance.

use crate::xml::Part;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Family {
    Woodwind,
    Brass,
    Voice,
    StringSection,
    StringSolo,
    Keyboard,
    Harp,
    Guitar,
    Timpani,
    Mallets,
    Percussion,
}

impl Family {
    pub fn name(self) -> &'static str {
        match self {
            Family::Woodwind => "woodwinds",
            Family::Brass => "brass",
            Family::Voice => "voices",
            Family::StringSection => "strings",
            Family::StringSolo => "solo strings",
            Family::Keyboard => "keyboards",
            Family::Harp => "harp",
            Family::Guitar => "guitars",
            Family::Timpani => "timpani",
            Family::Mallets => "pitched percussion",
            Family::Percussion => "percussion",
        }
    }
    pub fn breathes(self) -> bool {
        matches!(self, Family::Woodwind | Family::Brass | Family::Voice)
    }
}

#[derive(Clone, Debug)]
pub struct Inst {
    pub family: Family,
    pub amateur: Option<(i32, i32)>,
    pub pro: Option<(i32, i32)>,
    pub db: f64, // rough loudness at a given dynamic, relative to a violin section
    pub label: String,
}

struct Entry {
    track: String,
    xml: String,
    a: Option<(i32, i32)>,
    p: Option<(i32, i32)>,
}

fn range(s: &str) -> Option<(i32, i32)> {
    let (a, b) = s.split_once('-')?;
    Some((a.trim().parse().ok()?, b.trim().parse().ok()?))
}

fn load(path: &str) -> Vec<Entry> {
    let txt = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(_) => return Vec::new(),
    };
    let doc = match roxmltree::Document::parse(&txt) {
        Ok(d) => d,
        Err(_) => return Vec::new(),
    };
    doc.descendants()
        .filter(|n| n.has_tag_name("Instrument"))
        .map(|n| {
            let get = |t: &str| n.children().find(|c| c.has_tag_name(t)).and_then(|c| c.text()).unwrap_or("").trim().to_string();
            Entry { track: get("trackName"), xml: get("musicXMLid"), a: range(&get("aPitchRange")), p: range(&get("pPitchRange")) }
        })
        .collect()
}

pub fn family_of(p: &Part) -> Family {
    let s = p.sound.as_str();
    if p.unpitched {
        return Family::Percussion;
    }
    if s.starts_with("wind.") {
        Family::Woodwind
    } else if s.starts_with("brass.") {
        Family::Brass
    } else if s.starts_with("voice.") {
        Family::Voice
    } else if s == "strings.group" {
        Family::StringSection
    } else if s.starts_with("strings.") {
        Family::StringSolo
    } else if s.starts_with("keyboard.") {
        Family::Keyboard
    } else if s.starts_with("pluck.harp") {
        Family::Harp
    } else if s.starts_with("pluck.") {
        Family::Guitar
    } else if s == "drum.timpani" {
        Family::Timpani
    } else if s.starts_with("pitched-percussion.") {
        Family::Mallets
    } else {
        Family::Percussion
    }
}

/// rough power at equal dynamic markings, relative to a violin section (dB). Brass after
/// Rimsky-Korsakov: in forte a trumpet or trombone equals about two horns; woodwinds are
/// weaker than horns; solo strings well under a section.
fn power(p: &Part, fam: Family) -> f64 {
    let s = p.sound.as_str();
    match fam {
        Family::Brass if s.contains("horn") => 3.0,
        Family::Brass if s.contains("tuba") => 5.0,
        Family::Brass => 6.0,
        Family::Woodwind if s.contains("flute") || s.contains("piccolo") => -3.0,
        Family::Woodwind => -1.0,
        Family::Voice => 1.0,
        Family::StringSection => 0.0,
        Family::StringSolo => -8.0,
        Family::Keyboard if s.contains("celesta") => -8.0,
        Family::Keyboard => 0.0,
        Family::Harp => -4.0,
        Family::Guitar => -10.0, // the quietest instrument in the band: the orchestra thins out for it
        Family::Timpani => 4.0,
        Family::Mallets => 0.0,
        Family::Percussion => 4.0,
    }
}

pub fn resolve(parts: &[Part], data_path: &str) -> Vec<Inst> {
    let db = load(data_path);
    parts
        .iter()
        .map(|p| {
            let fam = family_of(p);
            // exact track name with the same sound id first, then the sound id alone
            let e = db
                .iter()
                .find(|e| e.xml == p.sound && (e.track == p.inst || e.track == p.name))
                .or_else(|| db.iter().find(|e| e.xml == p.sound && !e.xml.is_empty() && p.inst.starts_with(&e.track)))
                .or_else(|| db.iter().find(|e| e.xml == p.sound && !e.xml.is_empty()));
            Inst {
                family: fam,
                amateur: e.and_then(|e| e.a),
                pro: e.and_then(|e| e.p),
                db: power(p, fam),
                label: if p.abbr.is_empty() { p.name.clone() } else { p.abbr.clone() },
            }
        })
        .collect()
}

pub fn midi_name(m: i32) -> String {
    const N: [&str; 12] = ["C", "C#", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B"];
    format!("{}{}", N[m.rem_euclid(12) as usize], m.div_euclid(12) - 1)
}
