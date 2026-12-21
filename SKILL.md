---
name: score-studio
description: Composes original music as written notation and judges it without hearing it. A text score is compiled to MusicXML and rendered by MuseScore 4 with the Muse Sounds sample library, one stem per part. The stems are mixed, then checked by a theory and orchestration checker and by measurements of the audio, because Claude cannot listen. It also sets the studio up on a new Linux machine: it downloads MuseScore, builds the tools, and guides the user through installing Muse Sounds, the one step only they can do. Use it whenever the user asks Claude to compose, write or orchestrate music, a score, a theme or a soundtrack (for a film, a game, a scene or on its own), when another skill needs a written score, and when asked to set up, check or repair the studio.
argument-hint: "[what to compose, or: setup | check]"
compatibility: Linux x86_64 with curl, ffmpeg, Rust (cargo) and an X display (the desktop's, or xvfb-run). Muse Sounds needs Muse Sounds Manager, which the user installs once. Other systems are untested.
---

# Score studio

The music is yours. You choose the piece, its story, its form and its instruments. A wish the user states holds: a length, a mood, an ensemble, a deadline, "no generated music". Beyond that, nothing constrains the art.

You can't hear, and this studio is how you compose anyway. You write the score as text, MuseScore with Muse Sounds plays it, and you judge what you wrote by music theory, by the habits of real players and by measurements of the rendered audio. When the user is willing to listen, they become your ears. Their notes are what one listener heard: lessons in the craft, not orders and not a taste to match. A change they ask for is a wish, and holds. The studio's first pieces were made that way, and `references/listening-record.md` keeps how one listener heard each of them.

`${CLAUDE_SKILL_DIR}` is this skill's folder. The installed studio is in `$SCORE_STUDIO_HOME`, by default `~/.local/share/score-studio`. It holds the built tools (`bin/scorec`, `bin/musan`, `bin/theory`), their data (`data/`) and MuseScore (`musescore/`).

## First: is the studio set up?

Run `${CLAUDE_SKILL_DIR}/scripts/setup.sh --check`. It changes nothing and ends with a status table.

- **Everything ok (exit 0):** go on.
- **Something missing (exit 1):** run `scripts/setup.sh` without `--check`, as a background command, since it can take minutes. It downloads MuseScore Studio 4.7.5 (about 190 MB, 570 MB unpacked) and MuseScore's instrument data, checks both against pinned checksums, builds the three tools with cargo, and test-renders six instruments. Before it runs, tell the user in one line what it will download and where it goes. Installing a missing system package, or Rust itself, is the user's decision: ask.
- **Muse Sounds missing (exit 3):** this is the one step that needs the user, because it takes `sudo` and a sign-in. Ask while they are at the computer:
  1. Run `scripts/setup.sh --get-muse-sounds-manager`. It downloads the package, verifies its signature and prints the install command.
  2. Give the user that command. They can run it in this session by typing `!` before it.
  3. The user opens Muse Sounds Manager, signs in with a free Muse account, and clicks Get on the libraries they want.
  4. Run setup again: the test render shows which instruments now play.

  Until then the studio works with MuseScore's basic sounds. Say so plainly whenever you deliver music rendered that way, and don't judge an orchestration by it.

`references/setup.md` has the details: what goes where, the display MuseScore needs, machines without a desktop, other systems, and what to do when something fails.

## The tools

| Tool | What it does |
|---|---|
| `bin/scorec piece.cms -o piece.musicxml` | Compiles the text score to MusicXML, and writes `piece.sections.tsv`. `scorec --help` gives the whole format: parts, sections, a `global:` line for tempo, holds and marks, notes, chords, ties, slurs, articulations, dynamics, hairpins, the pedal, macros. Pitches are sounding pitches. |
| `${CLAUDE_SKILL_DIR}/tools/build.sh piece.cms vN/ [lufs]` | Builds one version: compiles; renders a Muse Sounds stem per part; mixes the stems with `piece.mix` (a gain per part, fader rides per section, a master line, optional hall `REVERB=3.2:0.32`); normalises; writes the MP3 and the engraved PDF; analyses the mix and each stem's level. `AUDIO_DIR=` keeps the audio out of the version folder, `RENDER=0` remixes without rendering, and `JOBS=` sets how many MuseScore processes run at once (default 3). Its header explains the `.mix` format. |
| `bin/theory vN/piece.musicxml` | The theory and orchestration checker. Its report covers form and drama, dynamics and mood, every line's reason, dialogue and solos, harmony, voice leading, the melodic journeys, playability, the estimated and measured balance, and the reference tracks. Useful options: `--audio <folder>`, `--prior <previous version>`, `--refs $SCORE_STUDIO_HOME/data/reference-profiles.tsv`. Other modes: `--orchestration` (how a score spends its players), `--motifs` (how its ideas return and grow), `--bar-times` (when each bar starts). |
| `bin/musan <command>` | Audio measurements: `stats`, `balance`, `transitions` (how fast a boundary changes level), `mix`, `mixdown`, `profile` (a reference profile), `survey` (a recording without its score), `align` (a recording onto its score), `spectrum`, `bands`, `tone`, `onsets`, `segments`. Run it without arguments for the usage. |
| `tools/stems.sh`, `tools/stemcheck.sh` | Render each part alone; `stemcheck` also renders with MuseScore Basic, to show which instruments Muse Sounds really plays. |
| `tools/calibrate/run.sh` | Re-measures how Muse Sounds plays each dynamic, register, run and stroke, into `$SCORE_STUDIO_HOME/data/` where `theory` reads it. Run it after a library update. |

`tools/theory/README.md` lists the side files `theory` reads (`.roles.tsv`, `.chords.tsv`, `.mood.tsv`, `.purpose.tsv`, `.dialogue.tsv`), with their formats and what each check does.

## A piece, from plan to render

What worked, in order. `references/craft.md` has the reasons.

1. **Plan before the first note.** Write the vision in one sentence. Then write a plan beside the piece:
   - the story and an emotion map;
   - the form and its transitions;
   - the motifs and the harmony;
   - why each instrument is there;
   - the restrictions you choose, and what stays free;
   - what you reuse and what is new.

   Name the claims from `references/feeling.md` that the piece relies on.
2. **Melodies first.** Write about twice as many candidate melodies as the plan needs, deliberately different, each labelled with the feeling you predict. Render them as one file. Choose, after a listener's notes if someone can listen, then grow the chosen ones by repetition and variation.
3. **Generate the score.** A script of your own (Python is fine) writes `<piece>.cms` and the side files `theory` reads. Generating the score, rather than typing it, turns a change of plan (new cue points, tempi, a re-cut) into a rebuild.
4. **Check the score before rendering.** Run `scorec`, then `theory`. Fix composition and idiom findings first. Read the estimated balance (report section 9) and set the `.mix` file from it.
5. **Render** with `tools/build.sh piece.cms vN/`, into a new folder for each version. Never overwrite an old version.
6. **Measure.** Run `theory --audio … --prior …`, and `musan transitions` on the boundaries, and read the stem levels in the build's output. Compare each with what you planned, and fix the score before the mix.
7. **Deliver the music with its story.** Say in plain words what each detail means. Say what was checked on the score only and what on a render, and what nobody has heard yet. Don't invent audio results.

## Writing for Muse Sounds

These cost earlier pieces the most renders. `references/muse-sounds.md` has the rest, with figures.

- Each part renders alone, so don't use fermatas: use global holds (`H@4`). A section's first `global:` bar must not be empty. A hairpin needs an end dynamic.
- A dynamic sets the tone as well as the level. The piano hardens from p to f, and no fader undoes it. So write the dynamic the music asks for, and set the level in the `.mix` file.
- Celesta, tubular bells, harp and timpani are nearly silent at p. A solo cello's p sits about 12 dB under its mp. Give every phrase its own dynamic marking: a call marked only at the start of its line played 14 dB down.
- Register moves the level as much as a dynamic does. Runs play louder than single notes, and a timpani roll far louder than one stroke. `theory`'s estimate accounts for all of this; read it.
- "pizz." and "arco" switch playback, but "con sord." does nothing. Grace notes play detached: write a legato ornament as short real notes under a slur.

## Heavy work and long sessions

- A render is heavy work. A film's whole score build ran in a 5 GB memory cap, with two or three MuseScore processes at once. In a session that runs unattended (the `unattended` and `unattended-short-film` skills), run `tools/build.sh` as one of that skill's detached, memory-capped jobs, never as a bare command.
- MuseScore needs an X display even to convert a file. `tools/mscore.sh`, which every script uses, finds the desktop's display, or uses `xvfb-run` when there is no desktop (`references/setup.md`).
- For music to picture, a generator can place cues at film times and solve each cue's tempo so its bar lines fall on picture events. `global:` takes hidden tempo changes (`t58@2`), and `theory --bar-times` prints when each bar starts.

## Where the details are

- `references/setup.md`: the install, Muse Sounds, the display, other systems, failures
- `references/listening-record.md`: each earlier piece and study, what it tried, and what moved one listener or fell flat for them
- `references/craft.md`: composing, with the reasons: restrictions, the melody stage, journeys, developing ideas, every line's reason, dialogue, solos, dynamics, transitions, a listener's notes, studying other composers
- `references/muse-sounds.md`: how Muse Sounds plays what is written, and the balance estimate
- `references/feeling.md`: what scale degrees, melodies, chords and sounds tend to make a listener feel, from music psychology and theory, with sources
- `tools/theory/README.md`: what each check does, and the files it reads; `tools/calibrate/README.md`: the measurements behind the estimate
