//! theory — a score-based theory and orchestration checker.
//!
//!   theory <piece.musicxml> [-o report.md] [--roles r.tsv] [--chords c.tsv] [--sections s.tsv]
//!          [--mood m.tsv] [--cms piece.cms] [--mix piece.mix] [--wav mix.wav] [--stems dir]
//!          [--refs refs.tsv --self name]
//!   theory <piece.musicxml> --orchestration [-o profile.md] [--roles r.tsv] [--sections s.tsv]
//!          how the score spends its players: lines, layers, who carries the melody, what the
//!          accompaniment does (for studying other composers' scores as well as one's own)
//!   theory <piece.musicxml> --motifs [-o motifs.md] [--roles r.tsv] [--sections s.tsv]
//!          how the melody's ideas come back and change: its phrases, the ideas they state, and
//!          each return repeated, transposed, in another rhythm, inverted or reshaped
//!
//! Sibling files are picked up automatically (<base>.sections.tsv, .roles.tsv, .chords.tsv, .mood.tsv,
//! .cms, .mix, .wav, stems/). Writes a markdown report and a tension/loudness SVG.

mod audio;
mod balance;
mod conversation;
mod dynamics;
mod form;
mod harm;
mod idiom;
mod inst;
mod journeys;
mod lines;
mod motifs;
mod orch;
mod purpose;
mod vl;
mod xml;

use inst::{midi_name, Family};
use lines::Role;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

fn arg(args: &[String], k: &str) -> Option<String> {
    args.iter().position(|a| a == k).and_then(|i| args.get(i + 1)).cloned()
}
/// The folder of the data files (instruments.xml and the Muse Sounds calibration): `--data <dir>`, else
/// $SCORE_STUDIO_DATA, else the data folder of the installed studio ($SCORE_STUDIO_HOME, or
/// $XDG_DATA_HOME/score-studio, or ~/.local/share/score-studio) when it holds instruments.xml, else data/
/// beside these sources.
fn data_dir(args: &[String]) -> String {
    if let Some(d) = arg(args, "--data") {
        return d;
    }
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    if let Some(d) = env("SCORE_STUDIO_DATA") {
        return d;
    }
    let home = env("SCORE_STUDIO_HOME")
        .or_else(|| env("XDG_DATA_HOME").map(|x| format!("{x}/score-studio")))
        .or_else(|| env("HOME").map(|h| format!("{h}/.local/share/score-studio")));
    if let Some(h) = home {
        let d = format!("{h}/data");
        if Path::new(&format!("{d}/instruments.xml")).exists() {
            return d;
        }
    }
    format!("{}/data", env!("CARGO_MANIFEST_DIR"))
}
fn exists(p: &str) -> Option<String> {
    if Path::new(p).exists() {
        Some(p.to_string())
    } else {
        None
    }
}
fn fmt_t(s: f64) -> String {
    format!("{}:{:02}", (s / 60.0) as u32, (s % 60.0).floor() as u32)
}
fn dyn_name(l: f64) -> &'static str {
    let names = ["pppp", "ppp", "pp", "p", "mp", "mf", "f", "ff", "fff", "ffff"];
    names[(l.round().clamp(0.0, 9.0)) as usize]
}
fn bars_list(v: &[usize], max: usize) -> String {
    let mut b: Vec<usize> = v.iter().map(|x| x + 1).collect();
    b.sort();
    b.dedup();
    // compress runs
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let mut j = i;
        while j + 1 < b.len() && b[j + 1] == b[j] + 1 {
            j += 1;
        }
        out.push(if j > i { format!("{}-{}", b[i], b[j]) } else { format!("{}", b[i]) });
        i = j + 1;
    }
    let n = out.len();
    if n > max {
        format!("{} … ({} places)", out[..max].join(", "), n)
    } else {
        out.join(", ")
    }
}

struct Finding {
    weight: f64, // higher = more important
    text: String,
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 || args[1].starts_with('-') {
        eprintln!("usage: theory <piece.musicxml> [-o report.md] [--roles r.tsv] [--chords c.tsv] [--sections s.tsv] [--mood m.tsv] [--cms f.cms] [--mix f.mix] [--wav mix.wav] [--stems dir] [--audio dir] [--prior dir] [--refs refs.tsv --self name] [--data dir]\n       theory <piece.musicxml> --orchestration [-o profile.md] [--roles r.tsv] [--sections s.tsv]\n       theory <piece.musicxml> --motifs [-o motifs.md] [--roles r.tsv] [--sections s.tsv]");
        std::process::exit(2);
    }
    let score_path = args[1].clone();
    let base = score_path.trim_end_matches(".musicxml").to_string();
    let dir = Path::new(&score_path).parent().map(|p| p.to_string_lossy().to_string()).filter(|d| !d.is_empty()).unwrap_or(".".into());
    let get = |k: &str, ext: &str| arg(&args, k).or_else(|| exists(&format!("{base}{ext}")));
    let roles_p = get("--roles", ".roles.tsv");
    let chords_p = get("--chords", ".chords.tsv");
    let sections_p = get("--sections", ".sections.tsv");
    let cms_p = get("--cms", ".cms");
    let mix_p = get("--mix", ".mix");
    let mood_p = get("--mood", ".mood.tsv");
    let dialogue_p = get("--dialogue", ".dialogue.tsv");
    let purpose_p = get("--purpose", ".purpose.tsv");
    // the audio of a render lives next to the score, or in the folder given by --audio (build.sh's AUDIO_DIR)
    let audio_dir = arg(&args, "--audio");
    let media = |p: &str| -> Option<String> {
        let d = audio_dir.as_deref()?;
        Some(Path::new(d).join(Path::new(p).file_name()?).to_string_lossy().to_string())
    };
    let wav_p = get("--wav", ".wav").or_else(|| media(&format!("{base}.wav")).and_then(|p| exists(&p)));
    let stems_p = arg(&args, "--stems").or_else(|| exists(&format!("{dir}/stems"))).or_else(|| media(&format!("{dir}/stems")).and_then(|p| exists(&p)));
    let refs_p = arg(&args, "--refs");
    // the previous version's folder: its render corrects the estimated balance
    let prior_p = arg(&args, "--prior");
    let self_name = arg(&args, "--self");
    let out_p = arg(&args, "-o").unwrap_or(format!("{base}-theory.md"));
    let svg_p = out_p.trim_end_matches(".md").to_string() + "-tension.svg";
    let journeys_p = out_p.trim_end_matches(".md").to_string() + "-journeys.svg";
    let data_d = data_dir(&args);
    let data = format!("{data_d}/instruments.xml");
    if !Path::new(&data).exists() {
        eprintln!("theory: {data} is missing. Run the score-studio setup (scripts/setup.sh), or give --data <dir>.");
        std::process::exit(2);
    }

    let sc = xml::parse(&score_path);
    if args.iter().any(|a| a == "--bar-times") {
        // when each bar starts, from the tempo map and the holds (for listening guides)
        println!("bar\tstart_s");
        for (i, m) in sc.measures.iter().enumerate() {
            println!("{}\t{:.2}", i + 1, m.t0);
        }
        return;
    }
    let inst = inst::resolve(&sc.parts, &data);
    let ids = lines::part_ids(&sc, cms_p.as_deref());
    let nb = sc.measures.len();
    let roles = lines::load_roles(roles_p.as_deref(), &ids, nb);
    let inferred = lines::infer_roles(&sc, &inst);
    let role = |i: usize| -> Role { lines::role_of(&sc, &roles, &inst, &inferred, i) };
    let lanes = lines::lanes(&sc);
    let segs_intended = chords_p.as_deref().and_then(|p| harm::load_chords(&sc, p));
    let chords_explicit = segs_intended.is_some();
    let segs = segs_intended.unwrap_or_else(|| harm::infer_chords(&sc));
    let keys = harm::keys(&sc);
    let secs = form::sections(&sc, sections_p.as_deref());
    if args.iter().any(|a| a == "--orchestration") {
        let (md, who) = orch::profile(&sc, &inst, &roles, &lanes, &secs);
        match arg(&args, "-o") {
            Some(p) => std::fs::write(&p, md).unwrap_or_else(|e| panic!("{p}: {e}")),
            None => print!("{md}"),
        }
        // a first roles file from the melody it found: every pitched part a pad, then the melody's
        // parts bar by bar, for correcting by hand against the score
        if let Some(p) = arg(&args, "--guess-roles") {
            let mut t = String::from("# bars\tpart\trole — the melody as tools/theory --orchestration guessed it; correct it against the score\n");
            for (i, part) in sc.parts.iter().enumerate() {
                if !part.unpitched {
                    let _ = writeln!(t, "1-{nb}\t{}\tpad", ids[i]);
                }
            }
            let mut runs: Vec<(usize, usize, usize)> = Vec::new(); // part, first bar, last bar (0-based)
            for (b, ps) in who.iter().enumerate() {
                for &pi in ps {
                    match runs.iter_mut().find(|r| r.0 == pi && r.2 + 1 == b) {
                        Some(r) => r.2 = b,
                        None => runs.push((pi, b, b)),
                    }
                }
            }
            runs.sort_by_key(|r| (r.1, r.0));
            for (pi, a, z) in runs {
                let _ = writeln!(t, "{}\t{}\tmelody", if a == z { format!("{}", a + 1) } else { format!("{}-{}", a + 1, z + 1) }, ids[pi]);
            }
            std::fs::write(&p, t).unwrap_or_else(|e| panic!("{p}: {e}"));
        }
        return;
    }
    if args.iter().any(|a| a == "--motifs") {
        let name = |p: usize| -> String { if sc.parts[p].name.is_empty() { sc.parts[p].abbr.clone() } else { sc.parts[p].name.clone() } };
        let md = motifs::report(&sc, &lanes, &role, &keys, &secs, &name);
        match arg(&args, "-o") {
            Some(p) => std::fs::write(&p, md).unwrap_or_else(|e| panic!("{p}: {e}")),
            None => print!("{md}"),
        }
        return;
    }
    let label = |p: usize| -> String { ids.get(p).cloned().unwrap_or_else(|| sc.parts[p].abbr.clone()) };
    let total = sc.total_secs();
    let moods = dynamics::load_moods(mood_p.as_deref(), nb);
    let mix = dynamics::load_mix(mix_p.as_deref());
    let calib = dynamics::load_calib(&format!("{data_d}/muse-dynamics.tsv"));
    let mut findings: Vec<Finding> = Vec::new();

    // ---------------------------------------------------------------- analyses
    let ncts = harm::classify_ncts(&sc, &segs, &lanes, &role);
    let mut nct_secs = vec![0.0; nb];
    for h in &ncts {
        if h.kind != harm::Nct::Pedal {
            let n = &sc.notes[h.note];
            nct_secs[n.bar] += n.t1 - n.t0;
        }
    }
    let bars = form::bar_infos(&sc, &inst, &segs, &keys, &nct_secs);
    let loud = wav_p.as_deref().and_then(|w| audio::bar_loudness(&sc, w));
    form::chart(&sc, &bars, loud.as_deref(), &secs, &svg_p);
    let devices = harm::devices(&sc, &segs, &keys);
    let pedals = harm::pedals(&sc, &segs, &lanes, &role);
    // dissonances made by resolving non-chord tones are intended; the rest are clashes
    let intended: std::collections::HashSet<usize> = ncts.iter().filter(|h| !matches!(h.kind, harm::Nct::Pedal | harm::Nct::Free)).map(|h| h.note).collect();
    let (clashes, expected_rubs) = harm::clashes(&sc, &intended);
    let mut sec_of_bar = vec![0usize; nb];
    for (i, s) in secs.iter().enumerate() {
        for b in s.bar0..s.bar1 {
            sec_of_bar[b] = i;
        }
    }
    let pars = vl::parallels(&sc, &lanes, &role, &sec_of_bar);
    let spacing = vl::spacing(&sc);
    let tend = vl::tendencies(&sc, &segs, &lanes, &keys, &role);
    let events = form::events(&sc, &inst, &bars);
    let views: Vec<lines::PartView> = (0..sc.parts.len()).filter_map(|p| lines::part_view(&sc, &inst, p)).collect();

    let mut r = String::new();
    let _ = writeln!(r, "# Theory report: {}\n", sc.title);
    let _ = writeln!(
        r,
        "{} bars, {} parts, {} at the written tempi. Roles: {}. Chords: {}.{}{}\n",
        nb,
        sc.parts.len(),
        fmt_t(total),
        if roles.explicit { "from the roles file" } else { "inferred" },
        if chords_explicit { "as intended by the generator" } else { "inferred from the notes" },
        if stems_p.is_some() { " Balance measured from the stems." } else { "" },
        if refs_p.is_some() { " Compared with the reference tracks." } else { "" }
    );
    let summary_at = r.len();

    // ---------------------------------------------------------------- 1. form
    let _ = writeln!(r, "## 1. Form and drama\n");
    let _ = writeln!(r, "![tension and loudness]({})\n", Path::new(&svg_p).file_name().unwrap().to_string_lossy());
    let _ = writeln!(r, "| section | bars | starts | length | metre | tempo | key | mean dyn. | parts | melody | tension avg / max | changed from previous |");
    let _ = writeln!(r, "|---|---|---|---|---|---|---|---|---|---|---|---|");
    let descs: Vec<form::Desc> = secs.iter().map(|s| form::describe(&sc, &inst, &roles, &keys, &bars, s)).collect();
    for (i, (s, d)) in secs.iter().zip(&descs).enumerate() {
        let mut changed: Vec<String> = Vec::new();
        if i > 0 {
            let p = &descs[i - 1];
            if p.key != d.key {
                changed.push("key".into());
            }
            if p.metres != d.metres {
                changed.push("metre".into());
            }
            if (p.tempo.0 - d.tempo.0).abs() / p.tempo.0.max(1.0) > 0.1 {
                changed.push("tempo".into());
            }
            if (p.dyn_mean - d.dyn_mean).abs() >= 0.75 {
                changed.push(if d.dyn_mean > p.dyn_mean { "louder".into() } else { "softer".into() });
            }
            let added = d.parts.difference(&p.parts).count();
            let dropped = p.parts.difference(&d.parts).count();
            if added + dropped >= 3 {
                changed.push(format!("instruments +{added}/-{dropped}"));
            }
            if p.melody != d.melody && !d.melody.is_empty() {
                changed.push("melody instrument".into());
            }
            if (p.onset_rate - d.onset_rate).abs() / p.onset_rate.max(1.0) > 0.3 {
                changed.push("rhythmic density".into());
            }
            if ((p.lo + p.hi) - (d.lo + d.hi)).abs() >= 8 {
                changed.push("register".into());
            }
            if changed.len() < 2 && s.bar1 - s.bar0 >= 4 {
                findings.push(Finding { weight: 2.0, text: format!("**{}** changes only {} from the section before; repetition should vary at least two things.", s.name, if changed.is_empty() { "nothing measurable".to_string() } else { changed.join(", ") }) });
            }
        }
        let mel: Vec<String> = d.melody.iter().map(|&p| label(p)).collect();
        let _ = writeln!(
            r,
            "| {} | {}-{} | {} | {:.0} s | {} | {:.0}{} | {} | {} | {} | {} | {:.1} / {:.1} | {} |",
            s.name,
            s.bar0 + 1,
            s.bar1,
            fmt_t(sc.measures[s.bar0].t0),
            d.secs,
            d.metres,
            d.tempo.0,
            if (d.tempo.1 - d.tempo.0).abs() >= 1.0 { format!("-{:.0}", d.tempo.1) } else { String::new() },
            d.key,
            dyn_name(d.dyn_mean),
            d.parts.len(),
            if mel.is_empty() { "—".into() } else { mel.join(" ") },
            d.tension.0,
            d.tension.1,
            if i == 0 { "—".into() } else if changed.is_empty() { "nothing".into() } else { changed.join(", ") }
        );
    }
    // tension peak (from the score) and loudest stretch (from the mix)
    let (cb, cmax) = bars.iter().enumerate().fold((0, 0.0), |a, (i, b)| if b.tension > a.1 { (i, b.tension) } else { a });
    let cpos = sc.measures[cb].t0 / total.max(1e-6);
    let _ = writeln!(r, "\nMost tense bar (dissonance, drive, density): bar {} ({}), {:.0}% of the way through (tension {:.1}).", cb + 1, fmt_t(sc.measures[cb].t0), cpos * 100.0, cmax);
    let climax = loud.as_ref().map(|ld| {
        // loudest four bars, by energy
        let e: Vec<f64> = ld.iter().map(|l| 10f64.powf(l / 10.0)).collect();
        let mut best = (0usize, f64::MIN);
        for b in 0..nb.saturating_sub(3) {
            let v: f64 = (b..b + 4).map(|k| e[k] * (sc.measures[k].t1 - sc.measures[k].t0)).sum::<f64>() / (sc.measures[b + 3].t1 - sc.measures[b].t0);
            if v > best.1 {
                best = (b, v);
            }
        }
        best.0
    });
    let (peak_bar, peak_pos) = match climax {
        Some(b) => (b, (sc.measures[b].t0 + sc.measures[(b + 3).min(nb - 1)].t1) / 2.0 / total.max(1e-6)), // a piece under four bars has fewer
        None => (cb, cpos),
    };
    let _ = writeln!(r, "Loudest four bars{}: bars {}-{} ({}), {:.0}% of the way through. Climaxes usually sit between about 60% and 80%.\n", if climax.is_some() { " (measured in the mix)" } else { " (estimated from the score)" }, peak_bar + 1, (peak_bar + 4).min(nb), fmt_t(sc.measures[peak_bar].t0), peak_pos * 100.0);
    if !(0.55..=0.85).contains(&peak_pos) {
        findings.push(Finding { weight: 2.5, text: format!("The climax (loudest four bars, bar {}) is at {:.0}% of the piece; a climax usually lands between 60% and 80%.", peak_bar + 1, peak_pos * 100.0) });
    }
    if (cpos - peak_pos).abs() > 0.25 {
        let _ = writeln!(r, "The most tense passage and the loudest one are far apart (bars {} and {}): the tension peak is not where the big release is.\n", cb + 1, peak_bar + 1);
    }
    // transitions
    let _ = writeln!(r, "### Transitions\n");
    let _ = writeln!(r, "| into | at | how (from the score) | dynamics | parts carried across | tempo shaped | common tones | loudness slope (mix) |");
    let _ = writeln!(r, "|---|---|---|---|---|---|---|---|");
    for s in secs.iter().skip(1) {
        let bd = form::boundary(&sc, &inst, &bars, &segs, s.bar0);
        let slope = loud.as_ref().map(|ld| {
            // steepest change between neighbouring bars within two bars of the boundary, per second
            let mut best = 0.0f64;
            for b in s.bar0.saturating_sub(2)..(s.bar0 + 2).min(nb - 1) {
                let dt = ((sc.measures[b + 1].t0 + sc.measures[b + 1].t1) - (sc.measures[b].t0 + sc.measures[b].t1)) / 2.0;
                let v = (ld[b + 1] - ld[b]) / dt.max(0.1);
                if v.abs() > best.abs() {
                    best = v;
                }
            }
            best
        });
        let _ = writeln!(
            r,
            "| {} | bar {} ({}) | {} | {} → {} | {} | {} | {} | {} |",
            s.name,
            s.bar0 + 1,
            fmt_t(sc.measures[s.bar0].t0),
            bd.kind,
            dyn_name(bd.level_before),
            dyn_name(bd.level_after),
            bd.carried,
            if bd.tempo_shaped { "yes" } else { "no" },
            bd.common_tones.map_or("—".into(), |c| c.to_string()),
            slope.map_or("—".into(), |v| format!("{v:+.1} dB/s"))
        );
        if bd.kind.starts_with("cut") || bd.kind.starts_with("jump") {
            findings.push(Finding { weight: 3.0, text: format!("Into **{}** (bar {}): {} with nothing carried across ({} → {}).", s.name, s.bar0 + 1, bd.kind, dyn_name(bd.level_before), dyn_name(bd.level_after)) });
        }
    }
    let _ = writeln!(r, "\n### Timeline of dramatic events\n");
    let mut by_sec: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    for e in &events {
        let si = secs.iter().position(|s| e.bar >= s.bar0 && e.bar < s.bar1).unwrap_or(0);
        by_sec.entry(si).or_default().push(format!("bar {}: {}", e.bar + 1, e.what));
    }
    for (si, v) in by_sec {
        let _ = writeln!(r, "- **{}**: {}", secs[si].name, v.join("; "));
    }

    // ---------------------------------------------------------------- 2. dynamics and mood
    let (dyn_issues, mood_rows) = dynamics::check(&sc, &inst, &role, &label, &secs, &moods, calib.as_ref(), &mix);
    let _ = writeln!(r, "\n## 2. Dynamics and mood\n");
    let _ = writeln!(r, "Each dynamic is read the way a player reads it: does it fit the mood of the passage and the part's role? A melody may sit one step above the passage's range, and so may hits, percussion, the harp, the guitar and the celesta (weaker than the rest). A sample library answers a dynamic with a different tone, a harder attack or a brighter layer, while a fader changes only the level; so the dynamics are settled first and the mix after.\n");
    if moods.is_empty() {
        let _ = writeln!(r, "No mood plan (`<base>.mood.tsv`), so only the checks that need none.\n");
    } else {
        let _ = writeln!(r, "| bars | mood | asks for | melody written | others up to | outside the plan |");
        let _ = writeln!(r, "|---|---|---|---|---|---|");
        for (m, row) in moods.iter().zip(&mood_rows) {
            let _ = writeln!(
                r,
                "| {}-{} | {} | {}–{} | {} | {} | {} |",
                m.bar0 + 1,
                m.bar1,
                m.text,
                dynamics::name_of(m.lo),
                dynamics::name_of(m.hi),
                row.melody.map_or("—".into(), |(a, b)| if (b - a).abs() < 0.5 { dynamics::name_of(a).to_string() } else { format!("{}–{}", dynamics::name_of(a), dynamics::name_of(b)) }),
                row.others_max.map_or("—", dynamics::name_of),
                if row.outside.is_empty() { "—".into() } else { row.outside.join(", ") }
            );
        }
        let _ = writeln!(r);
    }
    let kind_name = |k: dynamics::Kind| match k {
        dynamics::Kind::Mood => "outside the mood",
        dynamics::Kind::Quiet => "melody under the mood",
        dynamics::Kind::Text => "against its expression mark",
        dynamics::Kind::Entry => "bursts in",
        dynamics::Kind::Arrival => "build falls back",
        dynamics::Kind::Hairpin => "hairpin goes nowhere",
        dynamics::Kind::Jump => "jump without a crescendo",
        dynamics::Kind::Library => "barely sounds",
        dynamics::Kind::Coupled => "one dynamic for both hands",
    };
    let _ = writeln!(r, "### What a player would question\n");
    if dyn_issues.is_empty() {
        let _ = writeln!(r, "Nothing: every dynamic fits its passage and its role.");
    }
    for i in &dyn_issues {
        let _ = writeln!(r, "- **{}**, bar {}: {}.", kind_name(i.kind), bars_list(&i.bars, 4), i.text);
    }
    {
        let mut by_mood: BTreeMap<usize, Vec<&dynamics::Issue>> = BTreeMap::new();
        for i in dyn_issues.iter().filter(|i| i.kind == dynamics::Kind::Mood) {
            by_mood.entry(i.mood.unwrap_or(0)).or_default().push(i);
        }
        for (mi, v) in by_mood {
            let m = &moods[mi];
            let worst = v.iter().map(|i| i.excess).fold(0.0, f64::max);
            let what: Vec<String> = v.iter().map(|i| format!("{} (bars {})", i.text, bars_list(&i.bars, 3))).collect();
            findings.push(Finding { weight: (3.0 + 0.4 * worst).min(4.5), text: format!("Bars {}-{} are meant to be *{}* ({}–{}), but {}. Write the dynamic the mood asks for, then set the level in the mix.", m.bar0 + 1, m.bar1, m.text, dynamics::name_of(m.lo), dynamics::name_of(m.hi), what.join("; ")) });
        }
        let group = |k: dynamics::Kind| -> Vec<String> { dyn_issues.iter().filter(|i| i.kind == k).map(|i| format!("bar {}: {}", bars_list(&i.bars, 3), i.text)).collect() };
        for (k, w, lead) in [
            (dynamics::Kind::Text, 2.6, "Dynamics that contradict their own expression mark"),
            (dynamics::Kind::Entry, 2.4, "Entries that burst in above everything around them"),
            (dynamics::Kind::Arrival, 1.6, "Builds that fall back as the next section arrives"),
            (dynamics::Kind::Library, 1.6, "Dynamics Muse Sounds barely plays"),
            (dynamics::Kind::Coupled, 2.2, "Different dynamics for the two hands, which MuseScore cannot play"),
            (dynamics::Kind::Quiet, 1.4, "A melody softer than its passage asks"),
            (dynamics::Kind::Hairpin, 1.2, "Hairpins that go nowhere"),
            (dynamics::Kind::Jump, 1.0, "Rises of two steps or more without a crescendo"),
        ] {
            let v = group(k);
            if !v.is_empty() {
                findings.push(Finding { weight: w + (v.len() as f64 / 20.0).min(0.5), text: format!("{} ({}): {}.", lead, v.len(), v.iter().take(4).cloned().collect::<Vec<_>>().join("; ") + if v.len() > 4 { "; …" } else { "" }) });
            }
        }
    }

    // ---------------------------------------------------------------- 3. every line's reason
    let reasons = purpose::load_reasons(purpose_p.as_deref());
    let gains = |p: usize| mix.per_bar(&label(p), &secs, nb);
    let plines = purpose::lines(&sc, &label, &reasons, stems_p.as_deref(), &gains);
    let _ = writeln!(r, "\n## 3. Every line's reason\n");
    let _ = writeln!(r, "A part earns its place by doing something a listener can hear that no other part already does. Doubled = share of its time playing the same notes (any octave) at the same moments as another part. Heard = its energy against everything else in its own band (from its lowest fundamental to the second harmonic of its highest note), median over the bars it plays; covered = bars more than 15 dB under.\n");
    let _ = writeln!(r, "| part | its reason (the plan) | sounds | doubled | mostly by | heard | covered bars |");
    let _ = writeln!(r, "|---|---|---|---|---|---|---|");
    let mut no_reason = Vec::new();
    let mut redundant = Vec::new();
    let mut unheard = Vec::new();
    for l in plines.iter().filter(|l| l.secs > 0.0) {
        let _ = writeln!(
            r,
            "| {} | {} | {:.0} s | {:.0}% | {} | {} | {} |",
            label(l.part),
            l.reason.clone().unwrap_or_else(|| "—".into()),
            l.secs,
            l.doubled * 100.0,
            l.partners.iter().take(2).filter(|x| x.1 >= 0.1).map(|(q, s)| format!("{} {:.0}%", label(*q), s * 100.0)).collect::<Vec<_>>().join(", "),
            l.heard.map_or("—".into(), |h| format!("{h:+.0} dB")),
            l.covered.map_or("—".into(), |(c, n)| format!("{c} of {n}"))
        );
        if !reasons.is_empty() && l.reason.is_none() {
            no_reason.push(label(l.part));
        }
        let mostly_covered = l.covered.map_or(false, |(c, n)| n > 0 && c as f64 >= 0.8 * n as f64);
        if l.doubled >= 0.9 && l.secs >= 5.0 && (l.reason.is_none() || mostly_covered) {
            redundant.push(format!("{} ({:.0}% doubled{})", label(l.part), l.doubled * 100.0, l.partners.first().map_or(String::new(), |(q, _)| format!(", mostly by {}", label(*q)))));
        }
        if let Some((c, n)) = l.covered {
            if n >= 2 && c as f64 >= 0.9 * n as f64 && l.secs >= 5.0 {
                unheard.push(format!("{} ({c} of {n} bars, median {:+.0} dB)", label(l.part), l.heard.unwrap_or(0.0)));
            }
        }
    }
    if reasons.is_empty() {
        let _ = writeln!(r, "\nNo purpose file (`<base>.purpose.tsv`): the plan should say why each part is there.");
    }
    if !unheard.is_empty() {
        findings.push(Finding { weight: 2.2, text: format!("Parts covered wherever they play, which a listener would not miss: {}. Give them something to do, or cut them.", unheard.join("; ")) });
    }
    if !redundant.is_empty() {
        findings.push(Finding { weight: 1.6, text: format!("Parts that only double others: {}. A doubling should be a choice of weight or colour.", redundant.join("; ")) });
    }
    if !no_reason.is_empty() {
        findings.push(Finding { weight: 1.8, text: format!("No stated reason for: {}.", no_reason.join(", ")) });
    }

    // ---------------------------------------------------------------- 4. dialogue and solos
    let (exs, dlg_errs) = conversation::load_dialogue(dialogue_p.as_deref(), &ids, nb);
    let _ = writeln!(r, "\n## 4. Dialogue and solos\n");
    for e in &dlg_errs {
        let _ = writeln!(r, "- {e}");
    }
    if exs.is_empty() {
        let _ = writeln!(r, "No dialogue file (`<base>.dialogue.tsv`), so no calls and answers to check.\n");
    } else {
        let reps = conversation::dialogue(&sc, &segs, &keys, &exs, &label, &role);
        let _ = writeln!(r, "Each call and its answer, as a conversation: the gap between them, the answer's length against the call's, how alike their intervals and rhythms are, their dynamics, and whether each ends open or closed.\n");
        let _ = writeln!(r, "| call | answer | kind | gap | length | intervals / rhythm alike | dynamics | ends | to check |");
        let _ = writeln!(r, "|---|---|---|---|---|---|---|---|---|");
        let mut dlg_issues = Vec::new();
        for (e, rep) in exs.iter().zip(&reps) {
            let call = format!("{} {}-{}", label(e.call.0), e.call.1 + 1, e.call.2);
            let ans = e.answer.map_or("— (unanswered)".into(), |a| format!("{} {}-{}", label(a.0), a.1 + 1, a.2));
            let _ = writeln!(
                r,
                "| {} | {} | {}{} | {} | {} | {} | {} | {} | {} |",
                call,
                ans,
                e.kind,
                if e.text.is_empty() { String::new() } else { format!(": {}", e.text) },
                if e.answer.is_some() { format!("{:+.1} s", rep.gap) } else { "—".into() },
                if e.answer.is_some() { format!("{:.1}×", rep.ratio) } else { "—".into() },
                if e.answer.is_some() { format!("{:.0}% ({:.0}% inverted) / {:.0}%", rep.pitch * 100.0, rep.inversion * 100.0, rep.rhythm * 100.0) } else { "—".into() },
                if e.answer.is_some() { format!("{} → {}", dynamics::name_of(rep.levels.0), dynamics::name_of(rep.levels.1)) } else { dynamics::name_of(rep.levels.0).to_string() },
                format!("{} → {}", rep.ends.0, rep.ends.1),
                if rep.issues.is_empty() { "—".into() } else { rep.issues.join("; ") }
            );
            for i in &rep.issues {
                dlg_issues.push(format!("{call} → {ans}: {i}"));
            }
        }
        if !dlg_issues.is_empty() {
            findings.push(Finding { weight: 2.4 + (dlg_issues.len() as f64 / 10.0).min(0.6), text: format!("Calls and answers that don't talk naturally ({}): {}.", dlg_issues.len(), dlg_issues.iter().take(4).cloned().collect::<Vec<_>>().join("; ") + if dlg_issues.len() > 4 { "; …" } else { "" }) });
        }
    }
    let solos = conversation::solos(&sc, &inst, &role);
    let _ = writeln!(r, "\n### Solos\n");
    if solos.is_empty() {
        let _ = writeln!(r, "No exposed melody passages (a melody with at most three quieter parts under it, for 4 s or more).");
    } else {
        let _ = writeln!(r, "Exposed melody passages: the melody with nothing else, or at most three parts a step or more under it, for 4 s or more. A listener hears every detail here.\n");
        let _ = writeln!(r, "| part | bars | length | phrases shaped | tempo changes | pedal / slurs | to check |");
        let _ = writeln!(r, "|---|---|---|---|---|---|---|");
        let mut solo_issues = Vec::new();
        for s in &solos {
            let _ = writeln!(
                r,
                "| {} | {}-{} | {:.0} s | {} of {} | {} | {} | {} |",
                label(s.part),
                s.bars.0 + 1,
                s.bars.1 + 1,
                s.secs,
                s.shaped,
                s.phrases,
                s.tempo_changes,
                match (s.pedal, s.slurred) {
                    (Some(true), _) => "pedalled".to_string(),
                    (Some(false), _) => "no pedal".to_string(),
                    (_, Some(f)) => format!("{:.0}% slurred", f * 100.0),
                    _ => "—".to_string(),
                },
                if s.issues.is_empty() { "—".into() } else { s.issues.join("; ") }
            );
            for i in &s.issues {
                solo_issues.push(format!("{} bars {}-{}: {i}", label(s.part), s.bars.0 + 1, s.bars.1 + 1));
            }
        }
        if !solo_issues.is_empty() {
            findings.push(Finding { weight: 2.3 + (solo_issues.len() as f64 / 10.0).min(0.6), text: format!("Solos a listener will hear in detail ({}): {}.", solo_issues.len(), solo_issues.iter().take(4).cloned().collect::<Vec<_>>().join("; ") + if solo_issues.len() > 4 { "; …" } else { "" }) });
        }
    }

    // ---------------------------------------------------------------- 5. harmony
    let _ = writeln!(r, "\n## 5. Harmony\n");
    let _ = writeln!(r, "Chords {} per section, as Roman numerals in the local key:\n", if chords_explicit { "as written" } else { "as heard in the notes" });
    for s in &secs {
        let mut v: Vec<String> = Vec::new();
        for g in segs.iter().filter(|g| g.bar >= s.bar0 && g.bar < s.bar1) {
            let (t, mi) = keys[g.bar];
            let rn = harm::roman(&g.chord, t, mi);
            if v.last().map_or(true, |x| *x != rn) {
                v.push(rn);
            }
        }
        if !v.is_empty() {
            let _ = writeln!(r, "- **{}** ({}): {}", s.name, harm::key_label(&sc, &keys, s.bar0), v.join(" "));
        }
    }
    let _ = writeln!(r, "\nHarmonic devices:\n");
    for d in &devices {
        let _ = writeln!(r, "- bar {}: {}", d.bar + 1, d.what);
    }
    for (b0, b1, m) in &pedals {
        let _ = writeln!(r, "- bars {}-{}: pedal point on {}", b0 + 1, b1 + 1, midi_name(*m));
    }
    // non-chord tones
    let mut tally: BTreeMap<(harm::Nct, &'static str), usize> = BTreeMap::new();
    for h in &ncts {
        *tally.entry((h.kind, h.role.name())).or_default() += 1;
    }
    let _ = writeln!(r, "\nNon-chord tones by kind and role (each note counted once per lane):\n");
    let _ = writeln!(r, "| kind | melody | counter | bass | pad |");
    let _ = writeln!(r, "|---|---|---|---|---|");
    for k in [harm::Nct::Passing, harm::Nct::Neighbor, harm::Nct::Suspension, harm::Nct::Appoggiatura, harm::Nct::Escape, harm::Nct::Anticipation, harm::Nct::Pedal, harm::Nct::Free] {
        let g = |rl: &'static str| tally.get(&(k, rl)).copied().unwrap_or(0);
        if g("melody") + g("counter") + g("bass") + g("pad") > 0 {
            let _ = writeln!(r, "| {} | {} | {} | {} | {} |", k.name(), g("melody"), g("counter"), g("bass"), g("pad"));
        }
    }
    let expressive: Vec<&harm::NctHit> = ncts
        .iter()
        .filter(|h| matches!(h.kind, harm::Nct::Appoggiatura | harm::Nct::Suspension) && h.strong && matches!(h.role, Role::Melody | Role::Counter) && sc.notes[h.note].t1 - sc.notes[h.note].t0 >= 0.25)
        .collect();
    let _ = writeln!(r, "\nExpressive dissonances (accented appoggiaturas and suspensions in the melody or counter-melody, the devices most linked to tears in listener studies):\n");
    let mut exp_by: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    for h in &expressive {
        let n = &sc.notes[h.note];
        let si = secs.iter().position(|s| n.bar >= s.bar0 && n.bar < s.bar1).unwrap_or(0);
        exp_by.entry(si).or_default().push(format!("{} {} bar {} ({})", label(n.part), h.kind.name(), n.bar + 1, midi_name(n.midi)));
    }
    for (si, s) in secs.iter().enumerate() {
        let v = exp_by.get(&si);
        let _ = writeln!(r, "- **{}**: {}", s.name, v.map_or("none".to_string(), |v| { let mut v = v.clone(); v.dedup(); v.join("; ") }));
    }
    let free_pads: Vec<usize> = ncts.iter().filter(|h| h.kind == harm::Nct::Free && matches!(h.role, Role::Pad | Role::Bass)).map(|h| sc.notes[h.note].bar).collect();
    if chords_explicit && !free_pads.is_empty() {
        let _ = writeln!(r, "\nPad or bass notes outside the written chord that are neither prepared nor resolved: bars {}.", bars_list(&free_pads, 12));
        findings.push(Finding { weight: 1.5, text: format!("{} pad/bass notes sit outside the written chord without preparation or resolution (bars {}).", free_pads.len(), bars_list(&free_pads, 6)) });
    }
    // clashes
    let mut cl_by: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    for (b, pp) in &clashes {
        let (a, c) = pp.split_once('/').unwrap();
        let s = format!("{}–{}", label(a.parse().unwrap()), label(c.parse().unwrap()));
        let e = cl_by.entry(*b).or_default();
        if !e.contains(&s) {
            e.push(s);
        }
    }
    let _ = writeln!(r, "\nSustained semitone / minor-ninth clashes between parts (at least 0.4 s, piano included) that are not passing notes, neighbours, appoggiaturas or suspensions: {}", if cl_by.is_empty() { "none".to_string() } else { String::new() });
    for (b, v) in &cl_by {
        let _ = writeln!(r, "- bar {}: {}", b + 1, v.join(", "));
    }
    let _ = writeln!(r, "\n({} more semitone rubs come from non-chord tones that resolve: dissonance on purpose.)", expected_rubs);
    if !cl_by.is_empty() {
        let detail: Vec<String> = cl_by.iter().take(4).map(|(b, v)| format!("bar {} {}", b + 1, v.join(", "))).collect();
        findings.push(Finding { weight: 2.5 + cl_by.len() as f64 * 0.1, text: format!("Unintended clashes: {} bars hold a semitone or minor ninth between parts that no voice-leading explains ({}).", cl_by.len(), detail.join("; ")) });
    }

    // ---------------------------------------------------------------- 4. voice leading
    let _ = writeln!(r, "\n## 6. Voice leading\n");
    let lane_label = |l: usize| -> String {
        let ln = &lanes[l];
        let st = if sc.parts[ln.part].staves > 1 { format!(".{}", ln.staff) } else { String::new() };
        let rk = if ln.rank > 0 { format!("(v{})", ln.rank + 1) } else { String::new() };
        format!("{}{}{}", label(ln.part), st, rk)
    };
    // group by the roles of the two voices at that bar
    let role_at = |l: usize, bar: usize| lanes[l].notes.iter().find(|&&i| sc.notes[i].bar == bar).map(|&i| role(i)).unwrap_or(Role::Pad);
    let rank = |r: Role| match r {
        Role::Melody => 0,
        Role::Counter => 1,
        Role::Bass => 2,
        _ => 3,
    };
    let mut par_by: BTreeMap<(usize, usize, bool), Vec<(usize, String)>> = BTreeMap::new();
    for p in &pars {
        let (ra, rb) = (role_at(p.a, p.bar), role_at(p.b, p.bar));
        let (x, y) = if rank(ra) <= rank(rb) { (ra, rb) } else { (rb, ra) };
        par_by.entry((rank(x), rank(y), p.planing)).or_default().push((p.bar, format!("{} {}–{}", if p.fifths { "5ths" } else { "8ves" }, lane_label(p.a), lane_label(p.b))));
    }
    let rname = ["melody", "counter-melody", "bass", "inner voice"];
    let _ = writeln!(r, "Parallel fifths and octaves between independent voices (doublings excluded): {} in all. By the roles of the two voices:\n", pars.len());
    let mut outer_bars: Vec<usize> = Vec::new();
    let mut planing_bars: Vec<usize> = Vec::new();
    for ((x, y, pl), v) in &par_by {
        let mut ex: Vec<String> = v.iter().map(|(b, t)| format!("bar {} {}", b + 1, t)).collect();
        ex.dedup();
        let _ = writeln!(r, "- {} – {}{}: {} ({})", rname[*x], rname[*y], if *pl { ", at a key shift (planing)" } else { "" }, v.len(), ex.iter().take(6).cloned().collect::<Vec<_>>().join("; "));
        if *x == 0 && *y <= 2 {
            if *pl {
                planing_bars.extend(v.iter().map(|x| x.0));
            } else {
                outer_bars.extend(v.iter().map(|x| x.0));
            }
        }
    }
    if !outer_bars.is_empty() {
        findings.push(Finding { weight: 2.2, text: format!("{} parallel fifths/octaves between the melody and the bass or counter-melody, outside key shifts (bars {}).", outer_bars.len(), bars_list(&outer_bars, 8)) });
    }
    if !planing_bars.is_empty() {
        findings.push(Finding { weight: 1.0, text: format!("{} parallel fifths/octaves under the melody where the key shifts (bars {}): a planing effect, fine if meant, otherwise re-voice the seam.", planing_bars.len(), bars_list(&planing_bars, 8)) });
    }
    let _ = writeln!(r, "\nTendency tones (dominant sevenths should fall or stay; the leading tone in an outer voice should rise): {}", if tend.is_empty() { "all resolved" } else { "" });
    let mut tb: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for t in &tend {
        tb.entry(format!("{} — {}", lane_label(t.lane), t.what)).or_default().push(t.bar);
    }
    for (k, v) in &tb {
        let _ = writeln!(r, "- {}: bars {}", k, bars_list(v, 8));
    }
    let mut muddy_by: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (b, lo, iv) in &spacing.muddy {
        muddy_by.entry(format!("{} above {}", ["", "m2", "M2", "m3", "M3", "P4", "tritone", "P5", "m6", "M6", "m7", "M7", "", "m9", "M9"][*iv as usize], midi_name(*lo))).or_default().push(*b);
    }
    let _ = writeln!(r, "\nLow-interval limits (close intervals too low turn to mud): {}", if muddy_by.is_empty() { "none" } else { "" });
    for (k, v) in &muddy_by {
        let _ = writeln!(r, "- {}: bars {}", k, bars_list(v, 10));
    }
    if !muddy_by.is_empty() {
        let n: usize = muddy_by.values().map(|v| v.len()).sum();
        findings.push(Finding { weight: 1.0 + (n as f64).min(30.0) / 30.0, text: format!("{} low intervals below the usual limits ({}).", n, muddy_by.keys().take(3).cloned().collect::<Vec<_>>().join("; ")) });
    }
    let hollow_total: f64 = spacing.hollow_s.iter().sum();
    let _ = writeln!(r, "\nHollow spacing (a gap wider than an octave and a fifth between neighbouring voices above the bass): {:.0} s in all ({:.0}% of the piece).", hollow_total, 100.0 * hollow_total / total.max(1.0));
    for s in &secs {
        let h: f64 = spacing.hollow_s[s.bar0..s.bar1].iter().sum();
        let len = sc.measures[s.bar1 - 1].t1 - sc.measures[s.bar0].t0;
        if h / len > 0.3 {
            let _ = writeln!(r, "- {}: {:.0}% of the section", s.name, 100.0 * h / len);
        }
    }

    // ---------------------------------------------------------------- 5. lines
    let _ = writeln!(r, "\n## 7. Melodic lines\n");
    let _ = writeln!(r, "| line | role | bars | range | notes | steps | leaps ≥ 4th | leaps ≥ 6th | leaps recovered | top note used | sequences |");
    let _ = writeln!(r, "|---|---|---|---|---|---|---|---|---|---|---|");
    // group lane-0 notes of melody/counter roles per part and contiguous section
    for (li, lane) in lanes.iter().enumerate() {
        if lane.rank != 0 {
            continue;
        }
        for want in [Role::Melody, Role::Counter] {
            for s in &secs {
                let ns: Vec<usize> = lane.notes.iter().copied().filter(|&i| sc.notes[i].bar >= s.bar0 && sc.notes[i].bar < s.bar1 && role(i) == want).collect();
                if ns.len() < 6 {
                    continue;
                }
                let st = lines::line_stats(&sc, &ns);
                let seqs = lines::sequences(&sc, &ns);
                let moves = st.steps + st.leaps + (st.notes.saturating_sub(1)).saturating_sub(st.steps + st.leaps + st.repeated);
                let _ = writeln!(
                    r,
                    "| {} | {} | {} | {}–{} | {} | {:.0}% | {} | {} | {} | {}× | {} |",
                    lane_label(li),
                    want.name(),
                    s.name,
                    midi_name(st.lo),
                    midi_name(st.hi),
                    st.notes,
                    100.0 * st.steps as f64 / moves.max(1) as f64,
                    st.leaps,
                    st.big_leaps,
                    if st.leaps > 0 { format!("{}/{}", st.recovered, st.leaps) } else { "—".into() },
                    st.hi_count,
                    if seqs.is_empty() { "—".into() } else { seqs.iter().map(|(b, k, sh)| format!("bar {} ({} notes, {:+})", b + 1, k, sh)).collect::<Vec<_>>().join("; ") }
                );
            }
        }
    }

    // journeys: each melody phrase from home to its peaks and back, and the melody's ceiling
    let phs = journeys::phrases(&sc, &lanes, &role, &keys);
    if !phs.is_empty() {
        journeys::chart(&sc, &phs, &secs, &keys, &label, &journeys_p);
        let _ = writeln!(r, "\n### Journeys\n");
        let _ = writeln!(r, "A melody leaves home (the tonic), travels to its peaks and comes back. Each melody phrase is measured from home: the local tonic in its part's own register. Its highest and lowest notes are given in semitones from there.\n");
        let _ = writeln!(r, "![melodic journeys]({})\n", Path::new(&journeys_p).file_name().unwrap().to_string_lossy());
        let cl = journeys::climb(&sc, &phs);
        let steps: Vec<String> = cl.iter().map(|&i| format!("{} at {} (bar {})", midi_name(sc.notes[i].midi), fmt_t(sc.notes[i].t0), sc.notes[i].bar + 1)).collect();
        let _ = writeln!(r, "The climb, each new highest note of the melody: {}.", steps.join(", "));
        if let Some(&top) = cl.last() {
            // the longest wait for a new height, before the peak
            let mut stall = (0.0, 0usize);
            for k in 1..cl.len() {
                let d = sc.notes[cl[k]].t0 - sc.notes[cl[k - 1]].t0;
                if d > stall.0 {
                    stall = (d, k);
                }
            }
            let _ = write!(r, "The peak, {}, comes {:.0}% of the way through.", midi_name(sc.notes[top].midi), 100.0 * sc.notes[top].t0 / total.max(1.0));
            if stall.1 > 0 {
                let (a, b) = (&sc.notes[cl[stall.1 - 1]], &sc.notes[cl[stall.1]]);
                let _ = write!(r, " The longest wait for a new height: {} ({:.0}% of the piece), from {} to {}, with the ceiling at {}.", fmt_t(stall.0), 100.0 * stall.0 / total.max(1.0), fmt_t(a.t0), fmt_t(b.t0), midi_name(a.midi));
            }
            let _ = writeln!(r);
        }
        let mut lens: Vec<f64> = phs.iter().map(|p| p.t1(&sc) - p.t0(&sc)).collect();
        lens.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let longest = phs.iter().max_by(|a, b| (a.t1(&sc) - a.t0(&sc)).partial_cmp(&(b.t1(&sc) - b.t0(&sc))).unwrap()).unwrap();
        let ends = |k: &str| phs.iter().filter(|p| journeys::ending(sc.notes[*p.notes.last().unwrap()].midi, p.tonic, p.minor) == k).count();
        let _ = writeln!(
            r,
            "\n{} phrases, {:.1} s long at the median. The longest is {:.1} s ({}, bars {}-{}). They end at home {} times, on the tonic chord's third or fifth {} times, and open {} times.\n",
            phs.len(),
            lens[lens.len() / 2],
            longest.t1(&sc) - longest.t0(&sc),
            label(longest.part),
            sc.notes[longest.notes[0]].bar + 1,
            sc.notes[*longest.notes.last().unwrap()].bar + 1,
            ends("home"),
            ends("stable"),
            ends("open")
        );
        // how long the melody stays away from home: the time between its landings, the phrases
        // that end on the tonic
        let mut lands: Vec<f64> = phs.iter().filter(|p| journeys::ending(sc.notes[*p.notes.last().unwrap()].midi, p.tonic, p.minor) == "home").map(|p| p.t1(&sc)).collect();
        lands.sort_by(|a, b| a.partial_cmp(b).unwrap());
        lands.dedup_by(|a, b| (*a - *b).abs() < 0.5);
        let melody_end = phs.iter().map(|p| p.t1(&sc)).fold(0.0, f64::max);
        if lands.is_empty() {
            let _ = writeln!(r, "No phrase ends on home: the melody never lands.\n");
        } else {
            let away = lands.windows(2).map(|w| (w[1] - w[0], w[0], w[1])).fold((0.0, 0.0, 0.0), |m, x| if x.0 > m.0 { x } else { m });
            let at: Vec<String> = lands.iter().take(12).map(|&t| fmt_t(t)).collect();
            let _ = write!(r, "It lands on home (a phrase ends on the tonic) {} times: at {}{}.", lands.len(), at.join(", "), if lands.len() > 12 { ", …" } else { "" });
            if away.0 > 0.0 {
                let _ = write!(r, " The longest time away from home: {} ({:.0}% of the piece), from {} to {}.", fmt_t(away.0), 100.0 * away.0 / total.max(1.0), fmt_t(away.1), fmt_t(away.2));
            }
            let tail = melody_end - lands.last().unwrap();
            if tail > 2.0 {
                let _ = write!(r, " After its last landing it stays away to the end ({}).", fmt_t(tail));
            }
            let _ = writeln!(r, "\n");
        }
        // where each passage lives, against its mood, all from one home so that the passages
        // compare: the main melody part's (the one that sings longest), for the section's tonic
        let mut sung: BTreeMap<usize, f64> = BTreeMap::new();
        for p in &phs {
            *sung.entry(p.part).or_default() += p.t1(&sc) - p.t0(&sc);
        }
        let main_part = sung.iter().max_by(|a, b| a.1.partial_cmp(b.1).unwrap()).map(|(p, _)| *p).unwrap();
        let mut mw: Vec<(i32, f64)> = phs.iter().filter(|p| p.part == main_part).flat_map(|p| p.notes.iter().map(|&i| (sc.notes[i].midi, sc.notes[i].t1 - sc.notes[i].t0))).collect();
        mw.sort_by_key(|x| x.0);
        let mtot: f64 = mw.iter().map(|x| x.1).sum();
        let (mut acc, mut main_median) = (0.0, mw[0].0);
        for (m, d) in &mw {
            acc += d;
            if acc >= mtot / 2.0 {
                main_median = *m;
                break;
            }
        }
        let home_for = |tonic: i32| -> i32 { phs.iter().find(|p| p.part == main_part && p.tonic == tonic).map_or(main_median - (main_median - tonic).rem_euclid(12), |p| p.home) };
        // the tonic most bars are in, over a stretch of bars
        let tonic_of = |b0: usize, b1: usize| -> i32 {
            let mut c: BTreeMap<i32, usize> = BTreeMap::new();
            for b in b0..b1.min(nb) {
                *c.entry(keys[b].0).or_default() += 1;
            }
            c.into_iter().max_by_key(|(t, k)| (*k, -*t)).map_or(keys[0].0, |(t, _)| t)
        };
        let _ = writeln!(r, "Each passage's range is measured from the home of the main melody, {}: {} in the main key, or the same octave of the passage's own tonic.\n", label(main_part), midi_name(home_for(tonic_of(0, nb))));
        let _ = writeln!(r, "| section | mood | melody | range | median | highest, from home | lowest, from home |");
        let _ = writeln!(r, "|---|---|---|---|---|---|---|");
        let mut ceiling = i32::MIN;
        for s in &secs {
            let inside: Vec<&journeys::Phrase> = phs.iter().filter(|p| {
                let b = sc.notes[p.notes[0]].bar;
                b >= s.bar0 && b < s.bar1
            }).collect();
            if inside.is_empty() {
                continue;
            }
            let mut ns: Vec<usize> = inside.iter().flat_map(|p| p.notes.iter().copied()).collect();
            ns.sort_by_key(|&i| sc.notes[i].midi);
            let (lo, hi) = (sc.notes[ns[0]].midi, sc.notes[*ns.last().unwrap()].midi);
            let tot: f64 = ns.iter().map(|&i| sc.notes[i].t1 - sc.notes[i].t0).sum();
            let (mut acc, mut med) = (0.0, lo);
            for &i in &ns {
                acc += sc.notes[i].t1 - sc.notes[i].t0;
                if acc >= tot / 2.0 {
                    med = sc.notes[i].midi;
                    break;
                }
            }
            let home = home_for(tonic_of(s.bar0, s.bar1));
            let mut who: Vec<String> = inside.iter().map(|p| label(p.part)).collect();
            who.sort();
            who.dedup();
            let mood = moods.iter().find(|m| m.bar0 <= s.bar0 && s.bar0 < m.bar1).map(|m| m.text.clone()).unwrap_or_else(|| "—".into());
            let new = if hi > ceiling { ", a new height" } else { "" };
            ceiling = ceiling.max(hi);
            let _ = writeln!(r, "| {} | {} | {} | {}–{} | {} | {} ({:+}){} | {} ({:+}) |", s.name, mood, who.join(" "), midi_name(lo), midi_name(hi), midi_name(med), midi_name(hi), hi - home, new, midi_name(lo), lo - home);
        }
        // the pace of the climb: the ear follows where the melody usually sings, not only its
        // record highs, so the top line's typical height in each quarter of the way to the peak
        if let Some(&top) = cl.last() {
            let (t_start, t_peak) = (phs[0].t0(&sc), sc.notes[top].t0);
            if t_peak - t_start > 20.0 {
                let home = home_for(tonic_of(0, nb));
                let notes: Vec<usize> = phs.iter().flat_map(|p| p.notes.iter().copied()).collect();
                let mut quarters: Vec<Vec<i32>> = vec![Vec::new(); 4];
                let mut t = t_start;
                while t < t_peak {
                    if let Some(h) = notes.iter().filter(|&&i| sc.notes[i].t0 <= t && t < sc.notes[i].t1).map(|&i| sc.notes[i].midi).max() {
                        quarters[((4.0 * (t - t_start) / (t_peak - t_start)) as usize).min(3)].push(h);
                    }
                    t += 0.1;
                }
                let mean = |v: &[i32]| v.iter().map(|&m| (m - home) as f64).sum::<f64>() / v.len().max(1) as f64;
                let q: Vec<f64> = quarters.iter().map(|v| mean(v)).collect();
                let span = (t_peak - t_start) / 4.0;
                let parts: Vec<String> = (0..4).map(|k| format!("{:+.1} at {}–{}", q[k], fmt_t(t_start + span * k as f64), fmt_t(t_start + span * (k + 1) as f64))).collect();
                // a steady climb: a straight line from the first quarter (at its middle) to the peak
                let peak = (sc.notes[top].midi - home) as f64;
                let steady: Vec<f64> = (1..4).map(|k| q[0] + (peak - q[0]) * (2.0 * k as f64) / 7.0).collect();
                let lag = (1..4).map(|k| steady[k - 1] - q[k]).sum::<f64>() / 3.0;
                let _ = writeln!(
                    r,
                    "\nThe pace of the climb: the top line's average height, in semitones from home ({}), in each quarter of the way from the first phrase to the peak: {}. Then the peak, {} ({:+}). A steady climb from the first quarter to the peak would pass {} in the last three quarters. {}",
                    midi_name(home),
                    parts.join(", "),
                    midi_name(sc.notes[top].midi),
                    sc.notes[top].midi - home,
                    steady.iter().map(|v| format!("{v:+.1}")).collect::<Vec<_>>().join(", "),
                    if lag > 3.0 {
                        format!("The top line lags it by {lag:.1} semitones on average: the climb waits, then comes all at once.")
                    } else if lag < -3.0 {
                        format!("The top line runs {:.1} semitones ahead of it on average: the climb comes early, then waits.", -lag)
                    } else {
                        format!("The top line keeps within {:.1} semitones of it on average: a steady climb.", lag.abs())
                    }
                );
            }
        }
        let _ = writeln!(r, "\n| part | bars | starts | length | from | highest | lowest | ends | near the peak |");
        let _ = writeln!(r, "|---|---|---|---|---|---|---|---|---|");
        for p in &phs {
            let (f, l) = (&sc.notes[p.notes[0]], &sc.notes[*p.notes.last().unwrap()]);
            let top = &sc.notes[p.hi(&sc)];
            let lo = p.lo(&sc);
            let _ = writeln!(
                r,
                "| {} | {}-{} | {} | {:.1} s | {} ({}) | {} ({:+}) | {} ({:+}) | {} ({}), {} | {:.1} s |",
                label(p.part),
                f.bar + 1,
                l.bar + 1,
                fmt_t(f.t0),
                l.t1 - f.t0,
                journeys::degree(f.midi, p.tonic, p.minor),
                midi_name(f.midi),
                midi_name(top.midi),
                top.midi - p.home,
                midi_name(lo),
                lo - p.home,
                journeys::degree(l.midi, p.tonic, p.minor),
                midi_name(l.midi),
                journeys::ending(l.midi, p.tonic, p.minor),
                p.near_peak(&sc)
            );
        }
    }

    // ---------------------------------------------------------------- 6. players
    let _ = writeln!(r, "\n## 8. The players' view\n");
    // the families are listed, never asked for: an instrument belongs in a piece only for a reason
    let fams: std::collections::BTreeSet<Family> = inst.iter().map(|i| i.family).collect();
    let _ = writeln!(r, "Families: {}.\n", fams.iter().map(|f| f.name()).collect::<Vec<_>>().join(", "));
    let mut breath: BTreeMap<(usize, i64), (Vec<String>, f64, f64, f64)> = BTreeMap::new(); // (bar, secs) -> parts, t0, dyn, limit
    let mut bows: Vec<(String, Vec<usize>)> = Vec::new();
    let _ = writeln!(r, "| part | range used | comfortable range | above it | longest stretch without a rest | busiest minute | issues |");
    let _ = writeln!(r, "|---|---|---|---|---|---|---|");
    for v in &views {
        let p = v.part;
        let fam = inst[p].family;
        let mut issues: Vec<String> = Vec::new();
        if v.out_pro > 0 {
            issues.push(format!("{} notes outside the professional range", v.out_pro));
            findings.push(Finding { weight: 3.0, text: format!("{}: {} notes outside the instrument's range.", label(p), v.out_pro) });
        }
        if fam.breathes() {
            let (len, dynm, t0, bar) = v.longest_run;
            let limit = match fam {
                Family::Voice => 12.0,
                Family::Brass => 20.0,
                _ => 16.0,
            };
            if len > limit {
                issues.push(format!("plays {:.0} s without a breath from bar {}", len, bar + 1));
                let e = breath.entry((bar, (len / 5.0).round() as i64)).or_insert((Vec::new(), t0, dynm, limit));
                e.0.push(label(p));
                e.3 = e.3.min(limit);
            }
            if fam == Family::Brass && v.worst_minute > 0.85 {
                issues.push(format!("busy {:.0}% of its busiest minute", v.worst_minute * 100.0));
            }
        }
        if !v.long_bows.is_empty() {
            let b: Vec<usize> = v.long_bows.iter().map(|x| x.0).collect();
            issues.push(format!("{} slurs too long for one bow at their dynamic (bars {})", v.long_bows.len(), bars_list(&b, 5)));
            bows.push((label(p), b));
        }
        if !v.ledger.is_empty() {
            let b: Vec<usize> = v.ledger.iter().map(|x| x.0).collect();
            let mx = v.ledger.iter().map(|x| x.1).max().unwrap();
            issues.push(format!("{} notes on 4+ ledger lines (up to {}; bars {})", v.ledger.len(), mx, bars_list(&b, 4)));
            findings.push(Finding { weight: 0.8, text: format!("{}: {} notes need 4 or more ledger lines (bars {}); a clef change or 8va would read better.", label(p), v.ledger.len(), bars_list(&b, 4)) });
        }
        if !v.entries_no_dyn.is_empty() && !sc.parts[p].unpitched {
            issues.push(format!("entries without a dynamic at bars {}", bars_list(&v.entries_no_dyn, 4)));
        }
        if !v.static_long.is_empty() && !matches!(fam, Family::Percussion | Family::Timpani) {
            issues.push(format!("{} long notes (4 s+) with no hairpin (bars {})", v.static_long.len(), bars_list(&v.static_long, 5)));
        }
        let comfy = inst[p].amateur.map_or("—".into(), |(a, b)| format!("{}–{}", midi_name(a), midi_name(b)));
        let used = if sc.parts[p].unpitched { "—".into() } else { format!("{}–{}", midi_name(v.lo), midi_name(v.hi)) };
        let _ = writeln!(
            r,
            "| {} | {} | {} | {} | {} | {:.0}% | {} |",
            label(p),
            used,
            comfy,
            if v.above_comfort_s > 0.5 { format!("{:.0} s", v.above_comfort_s) } else { "—".into() },
            if fam.breathes() { format!("{:.0} s ({})", v.longest_run.0, dyn_name(v.longest_run.1)) } else { "—".into() },
            v.worst_minute * 100.0,
            if issues.is_empty() { "—".into() } else { issues.join("; ") }
        );
        if v.above_comfort_s > 6.0 && matches!(fam, Family::Voice | Family::Brass | Family::Woodwind) {
            findings.push(Finding { weight: 1.2 + (v.above_comfort_s / 20.0).min(2.0), text: format!("{} spends {:.0} s above its comfortable range (up to {}).", label(p), v.above_comfort_s, midi_name(v.hi)) });
        }
    }
    for ((bar, _), (ps, t0, dynm, limit)) in &breath {
        let len = views.iter().filter(|v| ps.contains(&label(v.part))).map(|v| v.longest_run.0).fold(0.0, f64::max);
        findings.push(Finding {
            weight: 1.5 + (len / limit).min(3.0) + 0.1 * ps.len() as f64,
            text: format!("{} {} {:.0} s without a rest from bar {} ({}), mostly {}; real players need a breath, or staggered breathing marked, by about {:.0} s.", ps.join(", "), if ps.len() > 1 { "each play" } else { "plays" }, len, bar + 1, fmt_t(*t0), dyn_name(*dynm), limit),
        });
    }
    if !bows.is_empty() {
        let n: usize = bows.iter().map(|x| x.1.len()).sum();
        let all: Vec<usize> = bows.iter().flat_map(|x| x.1.clone()).collect();
        findings.push(Finding { weight: 1.0 + (n as f64 / 10.0).min(1.0), text: format!("{} string slurs ({}) last longer than one bow can at their dynamic (bars {}); at f and above, slur one bar at a time or mark bow changes.", n, bows.iter().map(|x| x.0.clone()).collect::<Vec<_>>().join(", "), bars_list(&all, 6)) });
    }
    // instrument specifics
    let _ = writeln!(r, "\n### Instrument by instrument\n");
    for p in 0..sc.parts.len() {
        if !sc.notes.iter().any(|n| n.part == p) {
            continue;
        }
        match inst[p].family {
            Family::Harp => {
                let (iss, ch) = idiom::harp(&sc, p);
                let _ = writeln!(r, "- **{}** (pedals): {} pedal changes{}", label(p), ch, if iss.is_empty() { ", all playable.".to_string() } else { format!("; problems: {}", iss.iter().map(|i| format!("bar {} {}", i.bar + 1, i.text)).collect::<Vec<_>>().join("; ")) });
            }
            Family::Guitar => {
                let f = idiom::guitar(&sc, p);
                let _ = writeln!(
                    r,
                    "- **{}** (strings and frets): {} onsets, {} with two notes or more; hand positions {}–{}, widest stretch {} frets (bar {}); {:.0}% of the notes on open strings{}",
                    label(p),
                    f.onsets,
                    f.chords,
                    f.positions.0,
                    f.positions.1,
                    f.widest.0,
                    f.widest.1 + 1,
                    f.open_share * 100.0,
                    if f.issues.is_empty() { "; every chord lies under one hand.".to_string() } else { format!("; problems: {}", f.issues.iter().map(|i| format!("bar {} {}", i.bar + 1, i.text)).collect::<Vec<_>>().join("; ")) }
                );
                if !f.issues.is_empty() {
                    findings.push(Finding { weight: 2.0 + (f.issues.len() as f64 / 10.0).min(1.0), text: format!("{}: {} places a guitarist could not play as written ({}).", label(p), f.issues.len(), f.issues.iter().take(4).map(|i| format!("bar {} {}", i.bar + 1, i.text)).collect::<Vec<_>>().join("; ")) });
                }
            }
            Family::StringSolo if idiom::open_strings(&sc.parts[p].sound).is_some() => {
                let (iss, n) = idiom::double_stops(&sc, p, idiom::open_strings(&sc.parts[p].sound).unwrap());
                if n > 0 {
                    let _ = writeln!(r, "- **{}** (double stops): {} onsets with two notes or more sounding{}", label(p), n, if iss.is_empty() { ", all on neighbouring strings.".to_string() } else { format!("; problems: {}", iss.iter().map(|i| format!("bar {} {}", i.bar + 1, i.text)).collect::<Vec<_>>().join("; ")) });
                    if !iss.is_empty() {
                        findings.push(Finding { weight: 2.0, text: format!("{}: {} double stops no player can reach ({}).", label(p), iss.len(), iss.iter().take(3).map(|i| format!("bar {} {}", i.bar + 1, i.text)).collect::<Vec<_>>().join("; ")) });
                    }
                }
            }
            Family::Keyboard if sc.parts[p].sound.contains("piano") => {
                let iss = idiom::piano(&sc, p);
                let _ = writeln!(r, "- **{}** (hand spans): {}", label(p), if iss.is_empty() { "every chord fits one hand.".to_string() } else { iss.iter().map(|i| format!("bar {} {}", i.bar + 1, i.text)).collect::<Vec<_>>().join("; ") });
            }
            Family::Timpani => {
                let (iss, re, np, win) = idiom::timpani(&sc, p);
                let _ = writeln!(r, "- **{}** (tuning): {} pitches in all, at most {} within 20 s, {} retunes on four drums{}", label(p), np, win, re, if iss.is_empty() { ", none rushed.".to_string() } else { format!("; {}", iss.iter().map(|i| format!("bar {} {}", i.bar + 1, i.text)).collect::<Vec<_>>().join("; ")) });
                if win > 4 || !iss.is_empty() {
                    findings.push(Finding { weight: 1.3, text: format!("Timpani: up to {} pitches within 20 s and {} retunes{}; real parts usually keep two to four pitches per passage (tonic, dominant) rather than following every bass note.", win, re, if iss.is_empty() { String::new() } else { format!(", {} of them rushed ({})", iss.len(), iss.iter().take(3).map(|i| format!("bar {}", i.bar + 1)).collect::<Vec<_>>().join(", ")) }) });
                }
            }
            Family::Voice => {
                let lyr = sc.notes.iter().filter(|n| n.part == p && n.lyric).count();
                if lyr == 0 {
                    let _ = writeln!(r, "- **{}**: no text (sung on a vowel).", label(p));
                }
            }
            _ => {}
        }
    }
    let (players, pbar) = idiom::percussion_players(&sc, &inst);
    let _ = writeln!(r, "- **Percussion**: up to {} untuned instruments within 2 s (bar {}), so at least {} players besides the timpanist.", players, pbar + 1, players);

    // ---------------------------------------------------------------- 9. balance
    let _ = writeln!(r, "\n## 9. Balance\n");
    if let Some(cal) = calib.as_ref() {
        // corrections from the previous version's render: what it measured, minus the same
        // estimate made for that version's own score and mix
        let mut corr: BTreeMap<(String, String), f64> = BTreeMap::new();
        let mut prior_note = String::new();
        if let Some(pd) = prior_p.as_deref() {
            let stem = Path::new(&base).file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
            let pb = format!("{pd}/{stem}");
            match (balance::read_measured(&format!("{pb}-balance.txt")), exists(&format!("{pb}.musicxml"))) {
                (Some((cols, rows)), Some(px)) => {
                    let psc = xml::parse(&px);
                    let psecs = form::sections(&psc, exists(&format!("{pb}.sections.tsv")).as_deref());
                    let pids = lines::part_ids(&psc, exists(&format!("{pb}.cms")).as_deref());
                    let plabel = |p: usize| -> String { pids.get(p).cloned().unwrap_or_else(|| psc.parts[p].abbr.clone()) };
                    let pmix = dynamics::load_mix(exists(&format!("{pb}.mix")).as_deref());
                    let np = psc.parts.len();
                    let (pl, _) = balance::estimate(&psc, &psecs, cal, &pmix, &plabel, np, &|i| Some(psc.notes[i].part), &|_, _| 0.0);
                    for p in 0..np {
                        let Some(row) = rows.get(&plabel(p)) else { continue };
                        for (si, s) in psecs.iter().enumerate() {
                            if let (Some(c), Some(est)) = (balance::column(&cols, &s.name), pl[p][si]) {
                                if let Some(Some(m)) = row.get(c) {
                                    corr.insert((plabel(p), s.name.clone()), m - est);
                                }
                            }
                        }
                    }
                    let _ = write!(prior_note, "Corrected by the render in `{pd}`: each part's level in each section is moved by what that render measured, minus the same estimate for its own score and mix.");
                    if !corr.is_empty() {
                        let mut by_part: BTreeMap<String, Vec<f64>> = BTreeMap::new();
                        for ((p, _), c) in &corr {
                            by_part.entry(p.clone()).or_default().push(*c);
                        }
                        let span: Vec<String> = by_part.iter().map(|(p, v)| format!("{p} {:+.0} to {:+.0}", v.iter().cloned().fold(f64::MAX, f64::min), v.iter().cloned().fold(f64::MIN, f64::max))).collect();
                        let _ = write!(prior_note, " The corrections, in dB: {}.", span.join("; "));
                    }
                }
                _ => {
                    let _ = write!(prior_note, "No render to correct by in `{pd}` (it needs the score and `{stem}-balance.txt`).");
                }
            }
        }
        let np = sc.parts.len();
        let extra = |p: usize, si: usize| -> f64 { corr.get(&(label(p), secs[si].name.clone())).copied().unwrap_or(0.0) };
        let (lv, sh) = balance::estimate(&sc, &secs, cal, &mix, &label, np, &|i| Some(sc.notes[i].part), &extra);
        let no_reg: Vec<String> = {
            let mut v: Vec<String> = sc.parts.iter().filter(|p| !p.unpitched && !cal.has_registers(&p.inst)).map(|p| p.inst.clone()).collect();
            v.sort();
            v.dedup();
            v
        };
        let _ = writeln!(r, "### Estimated from the score
");
        let _ = writeln!(r, "Each part's level while it plays (LUFS, before normalisation) and the share of the section it plays: each note's written dynamic at its pitch, looked up in the calibration of Muse Sounds, plus the mix's gain and rides at that moment, ramps included. A held sound follows its hairpins while it lasts, runs, long notes ending a run and rolls get what the calibration measured them to add to a single note, and a struck drum sounds as its stroke was measured, from the moment it is struck, with its accents.");
        if !no_reg.is_empty() {
            let _ = writeln!(r, "The register table (`tools/calibrate/registers.cms`) has no data yet for {}: their notes are read at their calibration note's level, which can miss by several dB in extreme registers (in Swift v1 the clarinet's lowest notes measured about 9 dB under its calibration).", no_reg.join(", "));
        }
        if !prior_note.is_empty() {
            let _ = writeln!(r, "{prior_note}");
        }
        let _ = writeln!(r, "
| part | {} |", secs.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(" | "));
        let _ = writeln!(r, "|---|{}", "---|".repeat(secs.len()));
        for p in 0..np {
            let cells: Vec<String> = (0..secs.len()).map(|si| lv[p][si].map_or("—".into(), |l| format!("{:.1} / {:.0}%", l, sh[p][si] * 100.0))).collect();
            let _ = writeln!(r, "| {} | {} |", label(p), cells.join(" | "));
        }
        // the melody, all its parts together, against the loudest other part
        let (ml, ms) = balance::estimate(&sc, &secs, cal, &mix, &label, 1 + np, &|i| Some(if role(i) == Role::Melody { 0 } else { 1 + sc.notes[i].part }), &extra);
        let _ = writeln!(r, "
The melody (its parts together) against the loudest other part, in each section where it plays:
");
        let _ = writeln!(r, "| section | melody | loudest other part | the melody's lead |");
        let _ = writeln!(r, "|---|---|---|---|");
        for (si, s) in secs.iter().enumerate() {
            let Some(m) = ml[0][si] else { continue };
            let other = (0..np).filter_map(|p| ml[1 + p][si].map(|l| (l, p))).fold(None, |a: Option<(f64, usize)>, b| if a.map_or(true, |a| b.0 > a.0) { Some(b) } else { a });
            let Some((o, op)) = other else { continue };
            let lead = m - o;
            let _ = writeln!(r, "| {} | {:.1} | {} {:.1} | {:+.1} dB |", s.name, m, label(op), o, lead);
            if lead < -2.0 && ms[0][si] >= 0.25 {
                let caveat = if corr.is_empty() && !no_reg.is_empty() { " (estimated without a register table, so it can be several dB off)" } else { "" };
                findings.push(Finding { weight: 1.8, text: format!("The melody is estimated {:.0} dB under the {} in **{}**{}.", -lead, label(op), s.name, caveat) });
            }
        }
    }

    if let (Some(stems), true) = (stems_p.as_deref(), roles.explicit) {
        // melody band per bar: from its lowest fundamental to the second harmonic of its highest
        let mut bands: Vec<Option<(f64, f64)>> = vec![None; nb];
        let mut mel_parts: Vec<Vec<usize>> = vec![Vec::new(); nb];
        let mut ctr_parts: Vec<Vec<usize>> = vec![Vec::new(); nb];
        for (i, n) in sc.notes.iter().enumerate() {
            match role(i) {
                Role::Melody => {
                    let f = 440.0 * 2f64.powf((n.midi - 69) as f64 / 12.0);
                    let b = bands[n.bar].get_or_insert((f, f));
                    b.0 = b.0.min(f);
                    b.1 = b.1.max(f);
                    if !mel_parts[n.bar].contains(&n.part) {
                        mel_parts[n.bar].push(n.part);
                    }
                }
                Role::Counter => {
                    if !ctr_parts[n.bar].contains(&n.part) {
                        ctr_parts[n.bar].push(n.part);
                    }
                }
                _ => {}
            }
        }
        // bells sound mostly in their upper partials: their band reaches the fourth harmonic
        for (bar, bd) in bands.iter_mut().enumerate() {
            if let Some(x) = bd {
                let bells = mel_parts[bar].iter().all(|&p| inst[p].family == Family::Mallets);
                *x = (x.0 * 0.94, x.1 * if bells { 4.0 } else { 2.0 } * 1.06);
            }
        }
        let mut band_e: Vec<Vec<f64>> = vec![Vec::new(); sc.parts.len()];
        let mut full_e: Vec<Vec<f64>> = vec![Vec::new(); sc.parts.len()];
        for p in 0..sc.parts.len() {
            let f = format!("{stems}/{}.wav", label(p));
            if let Some((be, fe)) = audio::band_energy(&sc, &f, &bands, &mix.per_bar(&label(p), &secs, nb)) {
                band_e[p] = be;
                full_e[p] = fe;
            }
        }
        let _ = writeln!(r, "\n### Measured from the stems\n");
        let _ = writeln!(r, "Melody-to-accompaniment ratio: the melody parts' energy against everything else, inside the melody's own band (its lowest fundamental to the second harmonic of its highest note), with the mix gains applied. Above 0 dB the melody leads its band; below -6 dB it is probably covered.\n");
        let _ = writeln!(r, "| section | melody | median ratio | worst bar | bars under -6 dB | counter-melody vs melody (whole band) |");
        let _ = writeln!(r, "|---|---|---|---|---|---|");
        let mut masked_all: Vec<usize> = Vec::new();
        for s in &secs {
            let mut ratios: Vec<(f64, usize)> = Vec::new();
            let mut ctr: Vec<f64> = Vec::new();
            for b in s.bar0..s.bar1 {
                if mel_parts[b].is_empty() || band_e.iter().all(|v| v.is_empty()) {
                    continue;
                }
                let m: f64 = mel_parts[b].iter().filter(|&&p| !band_e[p].is_empty()).map(|&p| band_e[p][b]).sum();
                let o: f64 = (0..sc.parts.len()).filter(|p| !mel_parts[b].contains(p) && !band_e[*p].is_empty()).map(|p| band_e[p][b]).sum();
                if m > 0.0 && o > 0.0 {
                    ratios.push((10.0 * (m / o).log10(), b));
                }
                if !ctr_parts[b].is_empty() {
                    let c: f64 = ctr_parts[b].iter().filter(|&&p| !full_e[p].is_empty()).map(|&p| full_e[p][b]).sum();
                    let mm: f64 = mel_parts[b].iter().filter(|&&p| !full_e[p].is_empty()).map(|&p| full_e[p][b]).sum();
                    if c > 0.0 && mm > 0.0 {
                        ctr.push(10.0 * (c / mm).log10());
                    }
                }
            }
            if ratios.is_empty() {
                continue;
            }
            let mut v: Vec<f64> = ratios.iter().map(|x| x.0).collect();
            v.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let med = v[v.len() / 2];
            let worst = ratios.iter().cloned().fold((f64::MAX, 0), |a, b| if b.0 < a.0 { b } else { a });
            let masked: Vec<usize> = ratios.iter().filter(|x| x.0 < -6.0).map(|x| x.1).collect();
            masked_all.extend(&masked);
            let mut mp: Vec<String> = Vec::new();
            for b in s.bar0..s.bar1 {
                for &p in &mel_parts[b] {
                    if !mp.contains(&label(p)) {
                        mp.push(label(p));
                    }
                }
            }
            ctr.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let _ = writeln!(
                r,
                "| {} | {} | {:+.1} dB | bar {} ({:+.1} dB) | {} | {} |",
                s.name,
                mp.join(" "),
                med,
                worst.1 + 1,
                worst.0,
                if masked.is_empty() { "—".into() } else { bars_list(&masked, 6) },
                if ctr.is_empty() { "—".into() } else { format!("{:+.1} dB", ctr[ctr.len() / 2]) }
            );
        }
        if !masked_all.is_empty() {
            findings.push(Finding { weight: 2.5 + (masked_all.len() as f64 / 10.0).min(2.0), text: format!("The melody is probably covered (more than 6 dB under the rest of its band) in {} bars: {}.", masked_all.len(), bars_list(&masked_all, 8)) });
        }
    }

    // ---------------------------------------------------------------- 8. references
    if let Some(rp) = refs_p.as_deref() {
        if let Ok(t) = std::fs::read_to_string(rp) {
            let mut lines_it = t.lines();
            let head: Vec<String> = lines_it.next().unwrap_or("").split('\t').map(String::from).collect();
            let rows: Vec<Vec<String>> = lines_it.map(|l| l.split('\t').map(String::from).collect()).filter(|v: &Vec<String>| v.len() == head.len()).collect();
            let me = self_name.as_deref().and_then(|n| rows.iter().find(|r| r[0] == n));
            // other versions of the same piece ("name-v8" when checking "name-v9") are not references
            let stem = self_name.as_deref().map(|n| n.rsplit_once("-v").map_or(n, |x| x.0).to_string());
            let refs: Vec<&Vec<String>> = rows.iter().filter(|r| stem.as_deref().map_or(true, |st| !r[0].starts_with(st))).collect();
            let _ = writeln!(r, "\n## 10. Against the reference tracks\n");
            let _ = writeln!(r, "{} reference tracks measured the same way as the piece. Middle 50% = the 25th–75th percentile range of the references.\n", refs.len());
            let _ = writeln!(r, "| measure | this piece | references: median | middle 50% | where the piece falls |");
            let _ = writeln!(r, "|---|---|---|---|---|");
            for c in 1..head.len() {
                let mut v: Vec<f64> = refs.iter().filter_map(|r| r[c].parse::<f64>().ok()).collect();
                if v.is_empty() {
                    continue;
                }
                v.sort_by(|a, b| a.partial_cmp(b).unwrap());
                let q = |p: f64| v[((v.len() - 1) as f64 * p).round() as usize];
                let mine = me.and_then(|m| m[c].parse::<f64>().ok());
                let rank = mine.map(|x| 100.0 * v.iter().filter(|&&y| y < x).count() as f64 / v.len() as f64);
                let _ = writeln!(
                    r,
                    "| {} | {} | {:.1} | {:.1} – {:.1} | {} |",
                    head[c],
                    mine.map_or("—".into(), |x| format!("{x:.1}")),
                    q(0.5),
                    q(0.25),
                    q(0.75),
                    rank.map_or("—".into(), |p| format!("{:.0}th percentile{}", p, if !(10.0..=90.0).contains(&p) { " (outside 80% of refs)" } else { "" }))
                );
                if let (Some(p), Some(x)) = (rank, mine) {
                    if !(10.0..=90.0).contains(&p) {
                        let text = if head[c].starts_with("steepest drop") {
                            format!("The steepest drop ({x:.1} dB/s) is gentler than in {p:.0}% of the references (median {:.1} dB/s): abrupt drops are normal in this repertoire when they are prepared and something carries across.", q(0.5))
                        } else {
                            format!("{}: {:.1}, {} than in {:.0}% of the references (median {:.1}).", head[c], x, if p < 10.0 { "lower" } else { "higher" }, if p < 10.0 { 100.0 - p } else { p }, q(0.5))
                        };
                        findings.push(Finding { weight: 1.8, text });
                    }
                }
            }
        }
    }

    // ---------------------------------------------------------------- summary (inserted at the top)
    findings.sort_by(|a, b| b.weight.partial_cmp(&a.weight).unwrap());
    let mut sum = String::new();
    let _ = writeln!(sum, "## Summary: what to fix first\n");
    if findings.is_empty() {
        let _ = writeln!(sum, "No findings above the thresholds.\n");
    }
    for (i, f) in findings.iter().take(15).enumerate() {
        let _ = writeln!(sum, "{}. {}", i + 1, f.text);
    }
    if findings.len() > 15 {
        let _ = writeln!(sum, "\n… and {} smaller findings in the sections below.", findings.len() - 15);
    }
    sum.push('\n');
    r.insert_str(summary_at, &sum);
    let _ = writeln!(r, "\n## How this was checked\n");
    let _ = writeln!(r, "- Chords: {}. Keys: the key signature's major or relative minor, whichever fits the surrounding bars better (Krumhansl-Kessler profiles).", if chords_explicit { "the generator's intended chords" } else { "inferred bar by bar from the weighted pitch classes" });
    let _ = writeln!(r, "- Non-chord tones are judged in their own voice (lanes split from chords top-down): step in and out the same way = passing, back = neighbour, leap in and step out = appoggiatura, held over a chord change and falling by step = suspension.");
    let _ = writeln!(r, "- Parallels: both voices move at the same moment out of contiguous notes into the same perfect interval. Three or more octaves/unisons in a row count as a doubling, not an error. Voices of one part on one staff are a voicing and are not compared.");
    let _ = writeln!(r, "- Ranges: MuseScore's instrument data (amateur range = comfortable, professional range = limit). Breath: a rest of 0.4 s or a breath mark. Bow length per slur: 3 s at ff, 4 s at f, 6 s at mf, 8 s at mp, 11 s softer.");
    let _ = writeln!(r, "- Tension (0-10) per bar: dynamics of the three loudest parts 35%, harmony (chord type and dissonant non-chord tones) 20%, number of parts 15%, percussion, top register and note rate 10% each.");
    std::fs::write(&out_p, &r).expect("write report");
    println!("wrote {out_p}, {svg_p} and {journeys_p}: {} findings", findings.len());
    for f in findings.iter().take(15) {
        println!("  - {}", f.text.replace("**", ""));
    }
}
