//! Orchestration: how a score spends its players, bar by bar.
//!
//! Voices that play the same notes at the unison or an octave make one line; voices sharing one
//! rhythm make one layer. The melody is the roles file's, or else a guess: the highest line that
//! moves without repeating its last bar. Then: who plays the melody with it, what the
//! accompaniment does (holds, repeats a figure, moves), the drums, the ornaments and the register,
//! for the whole piece and section by section.

use crate::form::Section;
use crate::inst::{midi_name, Family, Inst};
use crate::lines::{Lane, Role, Roles};
use crate::xml::{self, Score};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;

const GRID: f64 = 48.0; // positions in a bar, in 1/48 of a quarter
const SAME: f64 = 0.8; // share of matching notes (or onsets) for two voices to count as one line (or layer)

fn group(f: Family) -> &'static str {
    match f {
        Family::Woodwind => "woodwinds",
        Family::Brass => "brass",
        Family::Voice => "voices",
        Family::StringSection | Family::StringSolo => "strings",
        Family::Keyboard => "keyboards",
        Family::Harp | Family::Guitar => "plucked",
        Family::Mallets => "pitched percussion",
        Family::Timpani => "timpani",
        Family::Percussion => "percussion",
    }
}
fn is_drum(f: Family) -> bool {
    matches!(f, Family::Timpani | Family::Percussion)
}

/// one voice (lane) in one bar
struct Cell {
    lane: usize,
    part: usize,
    evs: Vec<(i32, i32)>, // (position from the bar's start, or -1 for a note held over; pitch class)
    onsets: usize,
    cover: f64, // share of the bar it sounds
    wsum: f64,
    tsum: f64,
    top: i32,
    low: i32,
}
impl Cell {
    fn mean(&self) -> f64 {
        if self.tsum > 0.0 {
            self.wsum / self.tsum
        } else {
            (self.top + self.low) as f64 / 2.0
        }
    }
    fn rhythm(&self) -> Vec<(i32, i32)> {
        self.evs.iter().map(|&(p, _)| (p, 0)).collect()
    }
}

/// share of events two voices have in common
fn sim(a: &[(i32, i32)], b: &[(i32, i32)]) -> f64 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let mut used = vec![false; b.len()];
    let mut m = 0usize;
    for x in a {
        if let Some(j) = (0..b.len()).find(|&j| !used[j] && b[j] == *x) {
            used[j] = true;
            m += 1;
        }
    }
    2.0 * m as f64 / (a.len() + b.len()) as f64
}

/// connected groups of 0..n under a pairwise relation
fn groups(n: usize, same: impl Fn(usize, usize) -> bool) -> Vec<Vec<usize>> {
    fn find(r: &mut [usize], mut x: usize) -> usize {
        while r[x] != x {
            r[x] = r[r[x]];
            x = r[x];
        }
        x
    }
    let mut root: Vec<usize> = (0..n).collect();
    for i in 0..n {
        for j in i + 1..n {
            if same(i, j) {
                let (a, b) = (find(&mut root, i), find(&mut root, j));
                if a != b {
                    root[b] = a;
                }
            }
        }
    }
    let mut by: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for i in 0..n {
        let r = find(&mut root, i);
        by.entry(r).or_default().push(i);
    }
    by.into_values().collect()
}

struct Mel {
    label: String,
    who: Vec<usize>, // the parts on the melody
    parts: usize,
    fams: BTreeSet<&'static str>,
    span: i32, // octaves between its lowest and highest doubling
    harm: usize, // voices moving with it in the same rhythm on other notes
    mean: f64,
    top: i32,
}

#[derive(Default, Clone, Copy)]
struct Acc {
    held: f64,
    figure: f64,
    moving: f64,
    short: f64,
}

struct Bar {
    secs: f64,
    parts: usize,
    lines: usize,
    layers: usize,
    fams: BTreeSet<&'static str>,
    mel: Option<Mel>,
    guess_agrees: Option<bool>,
    acc: Acc,
    acc_onsets: usize,
    acc_cells: usize,
    drums: usize,
    drum_onsets: usize,
    top: i32,
    low: i32,
}

fn pct(x: f64) -> String {
    format!("{:.0}%", 100.0 * x + 0.0) // + 0.0: an empty sum is -0
}
fn mmss(s: f64) -> String {
    format!("{}:{:02}", (s / 60.0) as u32, (s % 60.0).floor() as u32)
}

/// the profile, and the parts on the melody in each bar (to write a first roles file for a score
/// that has none)
pub fn profile(sc: &Score, inst: &[Inst], roles: &Roles, lanes: &[Lane], secs: &[Section]) -> (String, Vec<Vec<usize>>) {
    let nb = sc.measures.len();
    let name = |p: usize| -> String {
        let n = &sc.parts[p].name;
        if n.is_empty() {
            sc.parts[p].abbr.clone()
        } else {
            n.clone()
        }
    };

    // ------------------------------------------------ every voice, bar by bar
    let mut cells: Vec<Vec<Cell>> = (0..nb).map(|_| Vec::new()).collect();
    for (li, l) in lanes.iter().enumerate() {
        if is_drum(inst[l.part].family) {
            continue;
        }
        let mut open: BTreeMap<usize, Cell> = BTreeMap::new();
        for &ni in &l.notes {
            let n = &sc.notes[ni];
            let b0 = sc.bar_at(n.start + 1e-6);
            let b1 = sc.bar_at((n.end() - 1e-6).max(n.start + 1e-6));
            for b in b0..=b1.min(nb - 1) {
                let m = &sc.measures[b];
                let (q0, q1) = (m.start, m.start + m.len);
                let ov = n.end().min(q1) - n.start.max(q0);
                if ov <= 1e-6 {
                    continue;
                }
                let c = open.entry(b).or_insert_with(|| Cell { lane: li, part: l.part, evs: Vec::new(), onsets: 0, cover: 0.0, wsum: 0.0, tsum: 0.0, top: i32::MIN, low: i32::MAX });
                let pos = if n.start >= q0 - 1e-6 { ((n.start - q0) * GRID).round() as i32 } else { -1 };
                c.evs.push((pos, n.pc()));
                if pos >= 0 {
                    c.onsets += 1;
                }
                c.cover += ov / m.len;
                c.wsum += n.midi as f64 * ov;
                c.tsum += ov;
                c.top = c.top.max(n.midi);
                c.low = c.low.min(n.midi);
            }
        }
        for (b, c) in open {
            cells[b].push(c);
        }
    }
    // drums (and the timpani): parts sounding and strokes, per bar
    let mut drum_parts: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); nb];
    let mut drum_onsets = vec![0usize; nb];
    for n in &sc.notes {
        if !(n.unpitched || is_drum(inst[n.part].family)) {
            continue;
        }
        let b0 = sc.bar_at(n.start + 1e-6);
        let b1 = sc.bar_at((n.end() - 1e-6).max(n.start + 1e-6));
        drum_onsets[b0] += 1;
        for b in b0..=b1.min(nb - 1) {
            drum_parts[b].insert(n.part);
        }
    }

    // two voices playing the same notes, bar by bar. A doubling lasts: a melody's first notes can
    // meet the bass's by chance, so one bar counts alone only with four notes or more in common
    let matched: Vec<BTreeSet<(usize, usize)>> = cells
        .iter()
        .map(|cs| {
            let mut s = BTreeSet::new();
            for i in 0..cs.len() {
                for j in i + 1..cs.len() {
                    if sim(&cs[i].evs, &cs[j].evs) >= SAME {
                        s.insert((cs[i].lane.min(cs[j].lane), cs[i].lane.max(cs[j].lane)));
                    }
                }
            }
            s
        })
        .collect();
    let doubled = |b: usize, a: &Cell, c: &Cell| -> bool {
        let key = (a.lane.min(c.lane), a.lane.max(c.lane));
        matched[b].contains(&key) && (a.evs.len().min(c.evs.len()) >= 4 || (b > 0 && matched[b - 1].contains(&key)) || (b + 1 < nb && matched[b + 1].contains(&key)))
    };

    // ------------------------------------------------ lines, layers, the melody, the rest
    let mut bars: Vec<Bar> = Vec::with_capacity(nb);
    let mut prev: HashMap<usize, Vec<(i32, i32)>> = HashMap::new();
    for b in 0..nb {
        let cs = &cells[b];
        let m = &sc.measures[b];
        let lines = groups(cs.len(), |i, j| doubled(b, &cs[i], &cs[j]));
        let rh: Vec<Vec<(i32, i32)>> = cs.iter().map(|c| c.rhythm()).collect();
        let layers = groups(cs.len(), |i, j| sim(&rh[i], &rh[j]) >= SAME);
        let line_of: Vec<usize> = {
            let mut v = vec![0; cs.len()];
            for (k, g) in lines.iter().enumerate() {
                for &i in g {
                    v[i] = k;
                }
            }
            v
        };
        let layer_of: Vec<usize> = {
            let mut v = vec![0; cs.len()];
            for (k, g) in layers.iter().enumerate() {
                for &i in g {
                    v[i] = k;
                }
            }
            v
        };
        // the voice at the top of a line stands for it
        let head = |g: &Vec<usize>| -> usize { *g.iter().max_by(|&&a, &&b| cs[a].mean().partial_cmp(&cs[b].mean()).unwrap()).unwrap() };
        let bass_line = (0..lines.len()).min_by_key(|&k| lines[k].iter().map(|&i| cs[i].low).min().unwrap_or(i32::MAX));

        // the melody from the roles file: the line holding the most voices marked melody
        let marked: Vec<usize> = (0..cs.len())
            .filter(|&i| {
                let l = &lanes[cs[i].lane];
                l.rank == 0 && roles.get(l.part, l.staff, b) == Some(Role::Melody)
            })
            .collect();
        let from_roles = if marked.is_empty() {
            None
        } else {
            (0..lines.len()).filter(|&k| marked.iter().any(|&i| line_of[i] == k)).max_by(|&x, &y| {
                let cnt = |k: usize| marked.iter().filter(|&&i| line_of[i] == k).count();
                cnt(x).cmp(&cnt(y)).then(lines[x].len().cmp(&lines[y].len())).then(cs[head(&lines[x])].mean().partial_cmp(&cs[head(&lines[y])].mean()).unwrap())
            })
        };
        // the guess: the highest line that moves and doesn't repeat its last bar, never the bass
        let guess = {
            let cand: Vec<usize> = (0..lines.len()).filter(|&k| lines.len() == 1 || Some(k) != bass_line).collect();
            let info = |k: usize| {
                let h = head(&lines[k]);
                let c = &cs[h];
                let pcs: BTreeSet<i32> = c.evs.iter().map(|e| e.1).collect();
                let repeated = c.onsets >= 2 && prev.get(&c.lane) == Some(&c.evs);
                (pcs.len(), c.onsets, repeated, c.mean())
            };
            let best = |f: &dyn Fn(usize) -> bool| cand.iter().copied().filter(|&k| f(k)).max_by(|&x, &y| info(x).3.partial_cmp(&info(y).3).unwrap());
            best(&|k| {
                let i = info(k);
                i.0 >= 2 && !i.2
            })
            .or_else(|| best(&|k| info(k).1 >= 1 && !info(k).2))
            .or_else(|| best(&|_| true))
        };
        let mline = if roles.explicit { from_roles } else { guess };
        let guess_agrees = if roles.explicit && !marked.is_empty() { Some(guess.map_or(false, |g| marked.iter().any(|&i| line_of[i] == g))) } else { None };

        let mel = mline.map(|k| {
            let g = &lines[k];
            let mut ps: Vec<usize> = g.iter().map(|&i| cs[i].part).collect();
            ps.sort();
            ps.dedup();
            let fams: BTreeSet<&'static str> = ps.iter().map(|&p| group(inst[p].family)).collect();
            let means: Vec<f64> = g.iter().map(|&i| cs[i].mean()).collect();
            let span = ((means.iter().cloned().fold(f64::MIN, f64::max) - means.iter().cloned().fold(f64::MAX, f64::min)) / 12.0).round() as i32;
            let h = head(g);
            let harm = if cs[h].onsets >= 2 {
                (0..cs.len()).filter(|&i| line_of[i] != k && layer_of[i] == layer_of[h] && Some(line_of[i]) != bass_line && cs[i].onsets >= 2).count()
            } else {
                0
            };
            Mel { label: ps.iter().map(|&p| name(p)).collect::<Vec<_>>().join(" + "), who: ps.clone(), parts: ps.len(), fams, span, harm, mean: cs[h].mean(), top: g.iter().map(|&i| cs[i].top).max().unwrap_or(0) }
        });

        // the accompaniment: every other voice
        let mut acc = Acc::default();
        let (mut acc_onsets, mut acc_cells) = (0usize, 0usize);
        for (i, c) in cs.iter().enumerate() {
            if Some(line_of[i]) == mline {
                continue;
            }
            acc_cells += 1;
            acc_onsets += c.onsets;
            let same_rhythm = prev.get(&c.lane).map_or(false, |p| {
                let pr: Vec<(i32, i32)> = p.iter().map(|&(x, _)| (x, 0)).collect();
                pr == rh[i]
            });
            if c.onsets <= 1 && c.cover >= 0.75 {
                acc.held += 1.0;
            } else if c.onsets >= 3 && same_rhythm {
                acc.figure += 1.0;
            } else if c.onsets >= 2 {
                acc.moving += 1.0;
            } else {
                acc.short += 1.0;
            }
        }
        let mut ps: BTreeSet<usize> = cs.iter().map(|c| c.part).collect();
        ps.extend(drum_parts[b].iter().copied());
        let fams: BTreeSet<&'static str> = ps.iter().map(|&p| group(inst[p].family)).collect();
        bars.push(Bar {
            secs: m.t1 - m.t0,
            parts: ps.len(),
            lines: lines.len(),
            layers: layers.len(),
            fams,
            mel,
            guess_agrees,
            acc,
            acc_onsets,
            acc_cells,
            drums: drum_parts[b].len(),
            drum_onsets: drum_onsets[b],
            top: cs.iter().map(|c| c.top).max().unwrap_or(0),
            low: cs.iter().map(|c| c.low).min().unwrap_or(0),
        });
        prev = cs.iter().map(|c| (c.lane, c.evs.clone())).collect();
    }

    // ------------------------------------------------ sums
    let total: f64 = bars.iter().map(|b| b.secs).sum::<f64>().max(1e-6);
    let minutes = total / 60.0;
    let np = sc.parts.len();
    let w = |f: &dyn Fn(&Bar) -> f64, sel: &dyn Fn(&Bar) -> bool| -> f64 {
        let t: f64 = bars.iter().filter(|b| sel(b)).map(|b| b.secs).sum();
        if t <= 0.0 {
            return f64::NAN;
        }
        bars.iter().filter(|b| sel(b)).map(|b| f(b) * b.secs).sum::<f64>() / t
    };
    let all = |_: &Bar| true;
    let sounding = |b: &Bar| b.parts > 0;
    let has_mel = |b: &Bar| b.mel.is_some();
    let tutti = |b: &Bar| b.parts * 2 >= np;
    let per_line = |b: &Bar| if b.lines > 0 { (b.parts - b.drums.min(b.parts)) as f64 / b.lines as f64 } else { 0.0 };

    let mut o = String::new();
    let title = if sc.title.is_empty() { "untitled".to_string() } else { sc.title.clone() };
    let _ = writeln!(o, "# Orchestration: {title}\n");
    let _ = writeln!(o, "{} parts, {} bars, {}. The melody comes from {}.", np, nb, mmss(total), if roles.explicit { "the roles file" } else { "a guess: the highest line that moves without repeating its last bar" });
    let agree: Vec<(f64, bool)> = bars.iter().filter_map(|b| b.guess_agrees.map(|a| (b.secs, a))).collect();
    if !agree.is_empty() {
        let t: f64 = agree.iter().map(|x| x.0).sum();
        let a: f64 = agree.iter().filter(|x| x.1).map(|x| x.0).sum();
        let _ = writeln!(o, "The guess finds the roles file's melody in {} of the time it marks one.", pct(a / t));
    }
    let _ = writeln!(o, "\n## The whole piece\n\n| measure | value |\n|---|---|");
    let row = |o: &mut String, k: &str, v: String| {
        let _ = writeln!(o, "| {k} | {v} |");
    };
    row(&mut o, "parts sounding, on average", format!("{:.1} of {np}", w(&|b| b.parts as f64, &all)));
    row(&mut o, "time with 3 parts or fewer", pct(w(&|b| (b.parts <= 3 && b.parts > 0) as u8 as f64, &all)));
    row(&mut o, "time with half the parts or more", pct(w(&|b| tutti(b) as u8 as f64, &all)));
    row(&mut o, "lines, on average", format!("{:.1}", w(&|b| b.lines as f64, &sounding)));
    row(&mut o, "rhythmic layers, on average", format!("{:.1}", w(&|b| b.layers as f64, &sounding)));
    row(&mut o, "pitched parts per line", format!("{:.2}", w(&per_line, &|b| b.lines > 0)));
    row(&mut o, "pitched parts per line, with half the parts or more", format!("{:.2}", w(&per_line, &|b| b.lines > 0 && tutti(b))));
    row(&mut o, "time with a melody", pct(w(&|b| b.mel.is_some() as u8 as f64, &all)));
    let mf = |f: &dyn Fn(&Mel) -> f64| w(&|b| b.mel.as_ref().map_or(0.0, |m| f(m)), &has_mel);
    row(&mut o, "melody played by one part alone", pct(mf(&|m| (m.parts == 1) as u8 as f64)));
    row(&mut o, "melody doubled by another family", pct(mf(&|m| (m.fams.len() >= 2) as u8 as f64)));
    row(&mut o, "parts on the melody, on average", format!("{:.1}", mf(&|m| m.parts as f64)));
    row(&mut o, "melody doubled an octave or more apart", pct(mf(&|m| (m.span >= 1) as u8 as f64)));
    row(&mut o, "melody harmonised (other notes in its rhythm)", pct(mf(&|m| (m.harm >= 1) as u8 as f64)));
    // the melody's carriers, as runs of bars
    let mut runs: Vec<(usize, usize, String)> = Vec::new();
    for (i, b) in bars.iter().enumerate() {
        let l = b.mel.as_ref().map_or(String::new(), |m| m.label.clone());
        match runs.last_mut() {
            Some(r) if r.2 == l && r.1 + 1 == i => r.1 = i,
            _ => runs.push((i, i, l)),
        }
    }
    let mruns: Vec<&(usize, usize, String)> = runs.iter().filter(|r| !r.2.is_empty()).collect();
    let carriers: BTreeSet<&String> = mruns.iter().map(|r| &r.2).collect();
    row(&mut o, "different carriers of the melody", format!("{}", carriers.len()));
    row(&mut o, "changes of carrier per minute", format!("{:.1}", mruns.len().saturating_sub(1) as f64 / minutes));
    let run_s: Vec<f64> = mruns.iter().map(|r| bars[r.0..=r.1].iter().map(|b| b.secs).sum::<f64>()).collect();
    row(&mut o, "a carrier's turn, on average", format!("{:.1} s", run_s.iter().sum::<f64>() / run_s.len().max(1) as f64));
    for f in ["woodwinds", "brass", "strings", "voices", "plucked", "keyboards", "pitched percussion"] {
        let s = mf(&|m| m.fams.contains(f) as u8 as f64);
        if s > 0.0 {
            row(&mut o, &format!("melody in the {f}"), pct(s));
        }
    }
    let acc_t = |f: &dyn Fn(&Acc) -> f64| -> f64 {
        let tot: f64 = bars.iter().map(|b| (b.acc.held + b.acc.figure + b.acc.moving + b.acc.short) * b.secs).sum();
        bars.iter().map(|b| f(&b.acc) * b.secs).sum::<f64>() / tot.max(1e-9)
    };
    row(&mut o, "accompaniment held (one note, most of the bar)", pct(acc_t(&|a| a.held)));
    row(&mut o, "accompaniment repeating its last bar's rhythm (3+ notes)", pct(acc_t(&|a| a.figure)));
    row(&mut o, "accompaniment otherwise moving", pct(acc_t(&|a| a.moving)));
    row(&mut o, "accompaniment short (one note, part of the bar)", pct(acc_t(&|a| a.short)));
    let (ao, ac): (f64, f64) = bars.iter().fold((0.0, 0.0), |s, b| (s.0 + b.acc_onsets as f64, s.1 + b.acc_cells as f64 * b.secs));
    row(&mut o, "accompaniment notes per second, per voice", format!("{:.2}", ao / ac.max(1e-9)));
    row(&mut o, "time with drums or timpani", pct(w(&|b| (b.drums > 0) as u8 as f64, &all)));
    let dsec: f64 = bars.iter().filter(|b| b.drums > 0).map(|b| b.secs).sum();
    row(&mut o, "drum strokes per second, while they play", format!("{:.1}", bars.iter().map(|b| b.drum_onsets as f64).sum::<f64>() / dsec.max(1e-9)));
    let changes = bars.windows(2).filter(|x| x[0].parts > 0 && x[1].parts > 0 && x[0].fams != x[1].fams).count();
    row(&mut o, "changes of the families sounding, per minute", format!("{:.1}", changes as f64 / minutes));
    let jump = 3usize.max((np as f64 * 0.3).round() as usize);
    let jumps = bars.windows(2).filter(|x| x[0].parts.abs_diff(x[1].parts) >= jump).count();
    row(&mut o, &format!("jumps of {jump} parts or more from one bar to the next, per minute"), format!("{:.1}", jumps as f64 / minutes));
    // ornaments and articulation
    let pitched: Vec<&xml::Note> = sc.notes.iter().filter(|n| !n.unpitched && !is_drum(inst[n.part].family)).collect();
    let share = |flag: u32| pct(pitched.iter().filter(|n| n.arts & flag != 0).count() as f64 / pitched.len().max(1) as f64);
    let graces: usize = sc.parts.iter().map(|p| p.graces.len()).sum();
    row(&mut o, "grace notes per minute", format!("{:.1}", graces as f64 / minutes));
    row(&mut o, "trills, mordents and turns per minute", format!("{:.1}", pitched.iter().filter(|n| n.arts & xml::ORN != 0).count() as f64 / minutes));
    row(&mut o, "glissandi per minute", format!("{:.1}", pitched.iter().filter(|n| n.arts & xml::GLISS != 0).count() as f64 / minutes));
    row(&mut o, "notes staccato", share(xml::ST));
    row(&mut o, "notes accented", share(xml::ACC | xml::MARC));
    row(&mut o, "notes tremolo", share(xml::TREM));
    let pizz_at = |p: usize, q: f64| -> bool {
        let mut on = false;
        let mut at = f64::MIN;
        for (wq, wtext) in &sc.parts[p].words {
            let t = wtext.to_lowercase();
            if *wq <= q + 1e-6 && *wq >= at {
                if t.starts_with("pizz") {
                    on = true;
                    at = *wq;
                } else if t.starts_with("arco") {
                    on = false;
                    at = *wq;
                }
            }
        }
        on
    };
    let strings: Vec<&&xml::Note> = pitched.iter().filter(|n| group(inst[n.part].family) == "strings").collect();
    if !strings.is_empty() {
        row(&mut o, "string notes pizzicato", pct(strings.iter().filter(|n| pizz_at(n.part, n.start)).count() as f64 / strings.len() as f64));
    }
    row(&mut o, "the melody's register, on average", midi_name(mf(&|m| m.mean).round() as i32));
    row(&mut o, "the melody's highest note", midi_name(bars.iter().filter_map(|b| b.mel.as_ref().map(|m| m.top)).max().unwrap_or(0)));
    row(&mut o, "the texture's top and bottom, on average", format!("{} and {}", midi_name(w(&|b| b.top as f64, &|b| b.lines > 0).round() as i32), midi_name(w(&|b| b.low as f64, &|b| b.lines > 0).round() as i32)));
    row(&mut o, "the texture's span, on average", format!("{:.1} octaves", w(&|b| (b.top - b.low) as f64 / 12.0, &|b| b.lines > 0)));

    let _ = writeln!(o, "\n## The families: share of the time each one sounds\n\n| family | time | parts |\n|---|---|---|");
    let mut fam_parts: BTreeMap<&'static str, Vec<String>> = BTreeMap::new();
    for p in 0..np {
        fam_parts.entry(group(inst[p].family)).or_default().push(name(p));
    }
    for (f, ps) in &fam_parts {
        let _ = writeln!(o, "| {f} | {} | {} |", pct(w(&|b| b.fams.contains(f) as u8 as f64, &all)), ps.join(", "));
    }

    let _ = writeln!(o, "\n## Section by section\n");
    let _ = writeln!(o, "| section | bars | parts | lines | parts per line | melody | its parts | another family on it | accompaniment held | repeating a figure | drums |");
    let _ = writeln!(o, "|---|---|---|---|---|---|---|---|---|---|---|");
    for s in secs {
        let r = s.bar0..s.bar1.min(nb);
        let bs = &bars[r.clone()];
        let t: f64 = bs.iter().map(|b| b.secs).sum::<f64>().max(1e-9);
        let sw = |f: &dyn Fn(&Bar) -> f64, sel: &dyn Fn(&Bar) -> bool| -> String {
            let tt: f64 = bs.iter().filter(|b| sel(b)).map(|b| b.secs).sum();
            if tt <= 0.0 {
                "–".into()
            } else {
                format!("{:.1}", bs.iter().filter(|b| sel(b)).map(|b| f(b) * b.secs).sum::<f64>() / tt)
            }
        };
        let share_of = |f: &dyn Fn(&Bar) -> bool, sel: &dyn Fn(&Bar) -> bool| -> String {
            let tt: f64 = bs.iter().filter(|b| sel(b)).map(|b| b.secs).sum();
            if tt <= 0.0 {
                "–".into()
            } else {
                pct(bs.iter().filter(|b| sel(b) && f(b)).map(|b| b.secs).sum::<f64>() / tt)
            }
        };
        let acc_s = |f: &dyn Fn(&Acc) -> f64| -> String {
            let tot: f64 = bs.iter().map(|b| (b.acc.held + b.acc.figure + b.acc.moving + b.acc.short) * b.secs).sum();
            if tot <= 0.0 {
                "–".into()
            } else {
                pct(bs.iter().map(|b| f(&b.acc) * b.secs).sum::<f64>() / tot)
            }
        };
        let _ = writeln!(
            o,
            "| {} | {}–{} | {} | {} | {} | {} | {} | {} | {} | {} | {} |",
            s.name,
            s.bar0 + 1,
            s.bar1.min(nb),
            sw(&|b| b.parts as f64, &all),
            sw(&|b| b.lines as f64, &sounding),
            sw(&per_line, &|b| b.lines > 0),
            share_of(&|b| b.mel.is_some(), &all),
            sw(&|b| b.mel.as_ref().map_or(0.0, |m| m.parts as f64), &has_mel),
            share_of(&|b| b.mel.as_ref().map_or(false, |m| m.fams.len() >= 2), &has_mel),
            acc_s(&|a| a.held),
            acc_s(&|a| a.figure),
            pct(bs.iter().filter(|b| b.drums > 0).map(|b| b.secs).sum::<f64>() / t),
        );
    }

    let _ = writeln!(o, "\n## Who carries the melody\n\n| bars | time | melody | with it |\n|---|---|---|---|");
    for r in &runs {
        if r.2.is_empty() {
            continue;
        }
        let ms: Vec<&Mel> = bars[r.0..=r.1].iter().filter_map(|b| b.mel.as_ref()).collect();
        let span = ms.iter().map(|m| m.span).max().unwrap_or(0);
        let harm = ms.iter().map(|m| m.harm).max().unwrap_or(0);
        let fams: BTreeSet<&str> = ms.iter().flat_map(|m| m.fams.iter().copied()).collect();
        let with = format!(
            "{}{}{}",
            fams.iter().copied().collect::<Vec<_>>().join(", "),
            if span > 0 { format!("; {span} octave{} apart", if span > 1 { "s" } else { "" }) } else { String::new() },
            if harm > 0 { format!("; {harm} more voice{} in its rhythm", if harm > 1 { "s" } else { "" }) } else { String::new() }
        );
        let bars_s = if r.0 == r.1 { format!("{}", r.0 + 1) } else { format!("{}–{}", r.0 + 1, r.1 + 1) };
        let _ = writeln!(o, "| {bars_s} | {} | {} | {with} |", mmss(sc.measures[r.0].t0), r.2);
    }

    let _ = writeln!(o, "\n## Bar by bar\n\n| bar | time | parts | lines | layers | melody: parts, octaves | accompaniment: held, figure, moving, short | drums |\n|---|---|---|---|---|---|---|---|");
    for (i, b) in bars.iter().enumerate() {
        let mel = b.mel.as_ref().map_or("–".to_string(), |m| format!("{}, {}{}", m.parts, m.span, if m.harm > 0 { format!(" (+{} in rhythm)", m.harm) } else { String::new() }));
        let _ = writeln!(
            o,
            "| {} | {} | {} | {} | {} | {} | {:.0} {:.0} {:.0} {:.0} | {} |",
            i + 1,
            mmss(sc.measures[i].t0),
            b.parts,
            b.lines,
            b.layers,
            mel,
            b.acc.held,
            b.acc.figure,
            b.acc.moving,
            b.acc.short,
            if b.drums > 0 { format!("{} ({} strokes)", b.drums, b.drum_onsets) } else { "–".into() }
        );
    }
    let who = bars.iter().map(|b| b.mel.as_ref().map_or(Vec::new(), |m| m.who.clone())).collect();
    (o, who)
}
