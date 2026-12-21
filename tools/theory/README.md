# theory — a score-based theory and orchestration checker

Claude can't hear the music, so this tool judges it the way a teacher or an orchestra player reading the score would. It checks harmony, voice leading, every part's playability, the form and the balance. It also compares the rendered audio with a set of reference tracks.

`scripts/setup.sh` builds it into the studio's `bin/` folder (by default `~/.local/share/score-studio/bin/theory`) and puts its data beside it (`instruments.xml` and the Muse Sounds tables, in `data/`):

```bash
theory piece.musicxml --refs ~/.local/share/score-studio/data/reference-profiles.tsv [--audio <folder of the render>]
```

The pieces named in this README and in `tools/calibrate/README.md` are the studio's own earlier pieces, which are not part of this repository; their figures are kept as the record of how each check was made and tested.

It writes `piece-theory.md` (the report), `piece-theory-tension.svg` (tension from the score against loudness of the mix, bar by bar) and `piece-theory-journeys.svg` (the melody's register over time, with home marked).

`theory piece.musicxml --bar-times` prints when each bar starts, from the tempo map and the holds, for listening guides.

`theory piece.musicxml --orchestration [-o profile.md]` profiles how a score spends its players, for one's own pieces and for other composers' scores alike:
- **Lines and layers.** Every voice (each note of a chord counts as one) is followed bar by bar. Voices that play the same notes at the unison or an octave for at least two bars, or on four notes or more, are one line. Voices that share one rhythm are one layer.
- **The melody.** It comes from the roles file; without one, it is a guess, the highest line that moves without repeating its last bar, and never the bass. When there is a roles file, the report also gives how often the guess finds the melody it marks. Then come who plays the melody with it, from which families and how many octaves apart, how often the melody changes hands, and its register.
- **The accompaniment**, voice by voice: held (one note for most of the bar), repeating its last bar's rhythm, otherwise moving, or short, with its notes per second.
- **The rest:** drums and timpani with their strokes per second, how often the families sounding change, grace notes, trills, glissandi, staccato, accents, tremolo and pizzicato, and the texture's register.

The whole piece first, then section by section, who carries the melody, and bar by bar. For a score without a roles file, `--guess-roles out.tsv` writes the melody it guessed as one: every pitched part a pad, then the melody's parts bar by bar, to correct by hand against the score.

`theory piece.musicxml --motifs [-o motifs.md]` reads how the melody's ideas come back and change:
- **The melody's line.** At each moment it takes the highest note of the parts the roles mark melody, through every hand-over between instruments. A held note hides what starts under it within a bar of its start. Phrases break at rests of 0.4 s, breaths, section boundaries, and after a long note ending a phrase of five notes or more.
- **Cells.** Each phrase is cut into overlapping cells of four notes: three scale steps and three note lengths. A cell comes back repeated, an octave away, at another pitch, augmented or diminished, in another rhythm, inverted, or with its intervals changed by a step at most in the same rhythm and shape. Repeated notes never count. Plain scales, and figures within a third, count only note for note.
- **Ideas.** A phrase whose notes are at least half heard in one earlier phrase returns as that idea. From a quarter, it is a new idea grown out of the older one; under that, it is new. Phrases shorter than a cell are fragments.
- **The report:** the whole piece, the ideas and how they return, phrase by phrase (range, peak and ending against home, and how each relates to its closest earlier phrase), and section by section.

## Inputs

Only the MusicXML is required. The tool picks up these sibling files when they exist, or you can pass them explicitly:

| file | flag | what it adds |
|------|------|--------------|
| `<base>.roles.tsv` | `--roles` | What each part does, bar by bar: `bars  ids  role`. Roles are `melody`, `counter`, `pad`, `bass`, `ostinato`, `hits`, `perc` and `color`. Without this file, roles are guessed. |
| `<base>.mood.tsv` | `--mood` | The mood plan: `bars  mood  lowest-highest` (`40-47  tenderness  pp-mp`). Each passage's mood and the dynamics it asks for, decided before any dynamic is written. |
| `<base>.purpose.tsv` | `--purpose` | Why each part is in the piece, in the story's terms: `part<TAB>reason`. |
| `<base>.dialogue.tsv` | `--dialogue` | The calls and answers: `call_part  call_bars  answer_part  answer_bars  kind  # comment`. Kinds: `imitation`, `echo`, `variation`, `completion`, `consequent`, `argument`, `stretto` (may overlap), `delayed` (may come late). An answer part of `-` marks a call left unanswered on purpose. |
| `<base>.chords.tsv` | `--chords` | The intended harmony: `bar  offset-in-quarters  symbol` (`Dm/F`, `C7b9`, `Bbdim7`…). Without it, chords are inferred from the notes. |
| `<base>.sections.tsv` | `--sections` | Section names and bars (written by `scorec`). |
| `<base>.cms` | `--cms` | Maps the part ids (`hn1`, `vn1`) to MusicXML part names. |
| `<base>.wav`, `stems/`, `<base>.mix` | `--wav`, `--stems`, `--mix`, `--audio` | Found next to the score, where `tools/build.sh` puts renders, or in the folder `--audio` names (`tools/build.sh`'s `AUDIO_DIR`). Loudness per bar, and the melody's balance measured from the rendered stems. The mix file gives each part a gain and, optionally, a fader ride through named sections: `pno -3 morning5=+1`. |
| reference profiles | `--refs`, `--self` | A table from `musan profile`; `--self` names the piece's own row, if it has one. |
| the data folder | `--data` | `instruments.xml` and the Muse Sounds tables: `--data`, else `$SCORE_STUDIO_DATA`, else the installed studio's `data/`. |
| the previous version | `--prior` | Its folder (`--prior ../v1`). When it holds a render's `<base>-balance.txt`, the estimated balance is corrected by what that render measured (see Balance). |

A generator should write the roles, chords, mood, purpose and dialogue files itself, since it knows them exactly; they can also be written by hand.

## What it checks

- **Form:**
  - each section's metre, tempo, key, dynamics, instruments and melody;
  - what changed from the section before (each repeat should change at least two things);
  - how each boundary is crossed: cut, jump, rise, build, decay or dovetail, with the parts carried across and the common tones;
  - where the tension and the loudness peak;
  - a timeline of entries, texture jumps, tempo and metre changes.
- **Dynamics and mood** (report section 2). Each dynamic is read the way a player reads it. A sample library answers a dynamic with a different tone, a harder attack or a brighter layer, while a fader changes only the level. So the dynamics are settled for the mood first, and the mix after. The section checks:
  - every note's dynamic against the mood plan. The melody may sit one step above the passage's range, and so may hits, percussion, the harp, the guitar and the celesta (weaker than the rest). A melody two steps under the passage is flagged too;
  - dynamics that contradict their own expression mark: *dolce*, *tranquillo*, *lontano* or *humming* at f or above, *marcato* or *pesante* at p or below;
  - entries that burst in: three steps above everything sounding, or two steps when entering at mf or louder;
  - hairpins that arrive where they started (`f <` into `f`);
  - diminuendos from mf or louder with no dynamic at their end: MuseScore moves a hairpin one step only, so a fade-out without a target stops short and the note breaks off;
  - builds that drop back as the next section arrives;
  - rises of two steps or more without a crescendo, unless the part changes role;
  - dynamics Muse Sounds barely plays, from the calibration table (see below). A fader ride through the section counts.
- **Every line's reason** (section 3). A part earns its place by doing something a listener can hear that no other part already does. For each part the report gives:
  - its stated reason, from the purpose file;
  - how much of its time it doubles another part (same pitch class, same onset and length);
  - how much of it reaches the ear, as its energy against all the other stems in its own band, per bar.

  It flags parts covered in 90% of their bars, parts that only double others without a reason (or while covered), and parts with no stated reason. It never asks for an instrument that is missing.
- **Dialogue and solos** (section 4).
  - Each call and answer is read as a conversation: the gap between them (a breath, not on top of the call, not so late that the thread breaks), the answer's length against the call's, and how alike their intervals and rhythms are (also inverted). Then their dynamics (an echo softer, an imitation or completion about as loud), and whether the call ends open and the answer closes (for completions and consequents).
  - Solos are exposed melody passages: nothing else, or at most three parts a step or more under the melody, for 4 s or more. Each phrase should have an arch: its dynamics move, and its highest note is not its softest. The passage should have some rubato. Consecutive phrases should not repeat note for note at the same dynamics. A piano needs its pedal, and a wind, voice or string solo its slurs.
- **Harmony:**
  - Roman numerals in the local key. A slash chord's bass counts as one of its notes even when it is not in the chord: F/B♭ over a B♭ pedal holds B♭, F, A and C.
  - A modal key signature (MusicXML `<mode>`: Dorian, Phrygian, Lydian, Mixolydian, Locrian) is read as that mode on its own tonic, so a phrase in D Dorian ends closed on D and its C chord is not borrowed; a chord counts as borrowed from the minor only when it leaves the signature's scale;
  - devices: deceptive cadences, Neapolitan, borrowed chords, chromatic mediants, secondary dominants, diminished sevenths, mode changes, pedal points. A pad or bass note held or repeated through changing chords (a drone) is a pedal, not a wrong note;
  - every non-chord tone classified in its own voice: passing, neighbour, suspension, appoggiatura, escape, anticipation;
  - accented appoggiaturas and suspensions in the melodic lines, the devices most linked to tears in listener studies;
  - sustained semitone and minor-ninth clashes that no voice-leading explains.
- **Voice leading:**
  - parallel fifths and octaves between independent voices, grouped by role. Doublings are excluded; a key-shift seam is reported as planing;
  - unresolved dominant sevenths and leading tones;
  - low intervals below the usual limits (m2 E3, M2 E♭3, m3 C3, M3 B♭2, P4 A2, tritone B2, P5 B♭1, m6 G2, M6–M7 F2, m9 E2, M9 E♭2);
  - hollow spacing.
- **Lines:** range, steps against leaps, leap recovery, how often the top note is used, melodic sequences.
- **Journeys** (in the lines section). A melody leaves home, the tonic, travels to its peaks and comes back. Each melody phrase (broken at rests of 0.4 s or more, at breath marks, or where the part stops being the melody) is measured from its part's home: the tonic its phrases come back to most often, or else the tonic at or below the middle of its register. For each phrase the report gives:
  - the degree it starts on;
  - its highest and lowest notes, in semitones from home;
  - the degree it ends on, read as home, stable (the tonic chord's third or fifth) or open;
  - how long it stays within a minor third of its peak.

  Across the piece it gives the climb: the first phrase's peak, then each new highest note, and the longest wait for a new height. Each section's range is set against its mood, from the main melody's home.

  It also gives how long the melody stays away from home: when it lands (a phrase ends on the tonic), and the longest time between two landings. A piece of many short journeys lands often; Swift's melody leaves home at 0:15 and lands again at 3:24.

  It also gives the pace of the climb. The ear follows where the melody usually sings, not only its record highs. So the report gives the top line's average height (the highest melody note, while one sounds) in each quarter of the way from the first phrase to the peak, and sets it against a steady climb from the first quarter to the peak. A lag of more than 3 semitones reads as a climb that waits, then comes all at once. A lead of more than 3 reads as one that comes early, then waits. It is reported, not flagged: not every climax is a climb.

  The chart draws every melody note over time, with each section's home dashed.
- **Players:**
  - range against MuseScore's amateur (comfortable) and professional ranges;
  - time spent above the comfortable range;
  - the longest stretch without a rest for winds, brass and voices (a rest is ≥ 0.4 s or a breath mark on the note before it, chord-aware; limits are 12 s for voices, 16 s for winds, 20 s for brass). A note tied across a bar keeps its breath mark and fermata;
  - slurs too long for one bow at their dynamic (3 s at ff, 4 at f, 6 at mf, 8 at mp, 11 softer);
  - ledger lines as displayed, honouring 8va and 8vb brackets and octave clefs (the guitar's treble clef sounds an octave down). High notes are flagged from 4 ledger lines in bass, tenor and alto clefs and from 5 in treble; low ones from 5;
  - entries without a dynamic, and long notes with no hairpin, with their bars;
  - harp pedals, piano hand spans, and the number of percussionists;
  - guitar (standard tuning, 19 frets): a fingering search over every onset, as a guitarist would plan it. Each note needs a string of its own, also against the notes still ringing. The fretted notes should lie under one hand: a stretch of 3 frets is easy anywhere, 4 from the 5th position, 5 from the 7th, with at most four fingers. Shifts are weighed against the time they get, and open strings are preferred. It reports notes with no string left, stretches of 6 frets (5 below the 7th position), more than four fingers, jumps of 5 frets or more in under 0.25 s, and five or more strings plucked at once without an arpeggio mark (a strum or a roll). It also gives the positions used, the widest stretch and the share of open strings;
  - solo strings (violin, viola, cello, double bass): every double or triple stop must lie on neighbouring strings, each note within an octave above its own open string, and the stopped notes within a hand's spread (5 semitones);
  - timpani: drums assigned by sweet spot as a timpanist would, flagged above four pitches within 20 s or for retunes within 2.5 s.
- **Balance, estimated from the score** (works before any render). Each part's level while it plays, per section, in LUFS before normalisation, like `musan balance`:
  - every note's written dynamic, hairpins included, looked up in the calibration of Muse Sounds at the note's pitch;
  - plus the mix's gain and rides at that moment, ramps and delays included, as `musan` rides the fader;
  - a staccato note counts as sounding for half its length.

  Then the melody, all its parts together, against the loudest other part in each section. A melody estimated more than 2 dB under another part is a finding.

  The calibration's main table measures one note per instrument. Register matters as much as dynamics: Swift v1's clarinet measured about 9 dB under its calibration note (A4) in its lowest notes, and the basses' low B flat several dB over theirs (A2). So the estimate uses the register table (`data/muse-registers.tsv`, from `tools/calibrate/registers.cms`, five notes per instrument) where it exists, and says which instruments it lacks.

  Noon v1's render showed what one held note per dynamic misses, and the estimate now reads it (`tools/calibrate/README.md`, *Connected notes and rolls*):
  - a held sound of a wind, a voice or a bowed string follows its hairpins while it lasts, in slices of half a beat, so a tied note under a crescendo grows;
  - a note that runs into another of its line, with no rest between, gets the run table's gain (`data/muse-runs.tsv`), up to 14 dB on the solo cello at p, and moves along the run's own curve across the range (`data/muse-run-registers.tsv`). Staccato, pizzicato and chord notes don't run, and a note longer than 4 s gets the table's smaller gain for a long note at the end of a run;
  - a roll gets the roll's gain over a single stroke, 10–27 dB on the timpani;
  - a voice's f reads its register on the ff curve: Muse Choir sings f in its forte tone;
  - a struck drum sounds as its stroke was measured (`data/muse-hits.tsv`, from `tools/calibrate/hits.cms`), from the moment it is struck and whatever its written length, 6 dB louder when accented on the bass drum, the tambourine or the taiko;
  - a piano's, a celesta's or a guitar's note sounds as it was measured (the same table) until its key or string is let go: at the note's end, when the sustain pedal holding it changes or lifts, or when the same key or string is struck again; then for as long as its measured release (`tools/calibrate/keys.cms`). The harp keeps the single note's level held, which measured closer.

  Each part's sound is then gated as `musan balance` gates a stem (blocks of 0.4 s every 0.1 s, above −70 LUFS and within 10 LU of the section's mean), so a loud run sets the level of a section where a soft held note follows it, as in the render's table. Checked against nine renders, the mean miss per part and section fell from 3.9 dB, with the register table alone, to 1.8; on thirteen older renders it was not built from, from 4.0 to 1.8.

  `--prior ../v1` corrects the estimate by the previous version's render. Each part's level in each section moves by what that render measured, minus the same estimate made for that version's own score and mix. For a remix of the same score, the result is that render's measurement plus the change of gain.
- **Balance (from the stems):** the melody's energy against everything else inside the melody's own band, per bar, plus the counter-melody's level against the melody. The band runs up to the second harmonic, or the fourth for bells, which sound mostly in their upper partials.
- **References:** each `musan profile` measure, giving where the piece falls among the references (median, middle 50%, percentile). Other versions of the same piece (`name-v8` when checking `name-v9`) are left out of the references.

## Reference profiles

`data/reference-profiles.tsv` holds 37 professional soundtrack tracks (film, television, game and anime scores, mostly orchestral, some with choir or band), measured with `musan profile`. Their names are replaced by `ref01` to `ref37`: the table keeps only the measurements. To measure references of your own, from any recordings you have:

```bash
OUT=my-references.tsv
musan profile --header > $OUT
for f in /path/to/recordings/*.mp3; do
  ffmpeg -nostdin -loglevel error -y -i "$f" -c:a pcm_f32le /tmp/ref.wav
  musan profile "$(basename "$f" .mp3)" /tmp/ref.wav >> $OUT
done
```

and give that file to `--refs`. Add your own pieces' renders as rows too, and `--self <row>` marks the piece being checked (its other versions, `name-v8` when checking `name-v9`, are then left out of the references).

## Where the rules come from

- Voice-leading rules, non-chord tones, sentences and periods: Open Music Theory and Hutchinson's *Music Theory for the 21st-Century Classroom*.
- Doubling and balance: Rimsky-Korsakov's *Principles of Orchestration*.
- Practical limits of each instrument: Hugill's *The Orchestra: A User's Manual*.
- Ranges: MuseScore's `instruments.xml` (GPL-3, from MuseScore 4.7.5's source; `scripts/setup.sh` downloads it into the data folder rather than this repository shipping it).
- Emotional devices: Sloboda (1991), appoggiaturas and sequences linked to tears; Huron's expectation theory.
- Film-music harmony: Lehman's *Hollywood Harmony* and Murphy's articles.
- Low-interval limits: the standard arranging table.
- Loudness measures: EBU R128 / Tech 3342.

## How Muse Sounds answers each dynamic

`tools/calibrate/run.sh` renders `tools/calibrate/dynamics.cms`, in which every instrument holds one note at each dynamic from ppp to fff. It measures each note's loudness, its brightness (spectral centroid) and its first 0.25 s (the attack), and writes `data/muse-dynamics.tsv`. The checker reads that table. What it showed with MuseScore 4.7.5:

- **Piano:** about 6 dB per step. The attack also gets brighter with each step (p → f: +15 dB, attack centroid 692 → 776 Hz), which no fader can undo.
- **Strings:** one tone from ppp to mp, about 6 dB per step. The tone brightens from mf.
- **Solo cello:** its p sits about 12 dB under its mp (a normal step is about 6 dB), and its attack is slow at p. It is about 5 dB weaker than the solo violin at the same dynamic.
- **Winds and brass:** one tone from ppp to p, in 3 dB steps, and some measure louder at p than at mp (clarinet, bassoon). The tone changes from mp.
- **Choir:** one soft tone from ppp to mf, about 6 dB per step. At f it switches to a brighter forte tone.
- **Celesta, tubular bells, harp and timpani:** nearly silent at p and below, 20–27 dB under mf. The celesta's tone does not change from mp to fff, only its level, which stops rising at f.
- **Classical guitar:** about as loud as the solo violin at the same dynamic from p to f (within 3.5 dB), so not the quiet instrument a real guitar is. It stops growing at f: f, ff and fff all sit within 1.6 dB. Its ppp is nearly silent, 24 dB under its mf.
- **Concert bass drum:** four levels only: ppp to p (−57 LUFS), mp and mf (−44.5), f (−33), and ff and fff (−26). Accents still lift it a little: in Open Strings' dance, its accented beats at mf measured 3 dB above the same beats at mp.
- **Tambourine:** about 6 dB per step up to mf, then it stops growing. Its f and ff only harden the attack, with peaks rising from −17.5 to −11.9 dBFS. Its jingles sit around 7 kHz at every dynamic.

So write the dynamic the music asks for. Where the library cannot play it (a p bell), ride the fader in the `.mix` file rather than writing a louder dynamic.
