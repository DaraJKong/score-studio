# calibrate — how Muse Sounds answers each written dynamic

A dynamic in a sample library sets the tone as well as the level: a harder attack, a brighter layer, sometimes almost nothing at all. A fader only changes the level. These tests measure what each dynamic really does, so a piece's dynamics can be written for the music and its mix set afterwards.

## Dynamics per instrument

```bash
tools/calibrate/run.sh            # render dynamics.cms, registers.cms and connected.cms with Muse Sounds, then measure
RENDER=0 tools/calibrate/run.sh   # measure the stems already rendered (in the studio's calibrate/ folder, or CALIB_DIR)
```

It writes its tables into the studio's data folder (`$SCORE_STUDIO_DATA`, by default `~/.local/share/score-studio/data`), where `tools/theory` reads them; the tables in `tools/theory/data/` are the ones shipped with this repository, measured with MuseScore 4.7.5 and the Muse Sounds libraries of October 2026. Run it again after Muse Sounds updates a library you rely on. The pieces named below are the studio's own earlier pieces, which are not part of this repository; their figures are the record of how the estimate was checked.

`dynamics.cms` gives every instrument of an orchestra (the first studio piece's) one comfortable note at ppp, pp, p, mp, mf, f, ff and fff, each 3 s long and 1 s apart. Open Strings added a classical guitar, a tambourine and a concert bass drum, first measured on 2026-10-20. `run.sh` writes `muse-dynamics.tsv`, which holds each note's loudness, peak and spectral centroid, and the same for its first 0.25 s (the attack). `tools/theory` reads it to flag dynamics that barely sound. The findings are summarised in `tools/theory/README.md`.

## Registers

`registers.cms` plays every pitched instrument on five notes across its range, each at pp, mf and ff (3 s each, 1 s apart). The middle note is the one `dynamics.cms` measures, so the two tables meet there. `run.sh` renders it after the dynamics and writes `muse-registers.tsv`: part, instrument, note, MIDI number, whether it is the main table's note, dynamic, loudness, peak and centroid. `tools/theory` uses it to estimate each part's level at its own pitch (report section 9).

It exists because one note per instrument was not enough. Swift v1's mix was set from the main table, and its render measured:
- the clarinet's lowest notes (F3–E♭4, at pp–p) about 9 dB under its A4;
- the basses' low B♭1 5–12 dB over their A2, and the cellos' F2 3–6 dB over their A3.

The swift ended up 4 dB under the low strings in the nest, where the plan had it 10–12 dB over them.

First rendered on 2026-10-21: 24 stems in 29 s. Where the two tables meet, they agree within 0.5 dB for 20 of the 24 instruments, and within 3 dB for the guitar and the timpani. What the table shows, at one written dynamic:
- **The voices, the flute, the clarinet and the brass grow as they rise.** At mf the sopranos' A5 is 11 dB over their D5, and their D4 20 dB under it. The tenors span 18 dB, the basses 15, the altos 13. The flute's D4 sits 17 dB under its A5 and its G6 10 dB over it; the clarinet's E3 is 10 dB under its A4.
- **The strings, the piano, the timpani and the bells stay within about 3 dB at mf,** with three exceptions. The section basses' A2 is their softest note, and the others are 3–6 dB over it. The section violas' G3 is 7 dB over their D4, and the section cellos' E4 5 dB over their A3.
- **The choir's forte tone has its own curve.** The sopranos' G4 is 15 dB under their D5 at mf, but level with it at ff. f is as near to mf as to ff, so `tools/theory` reads a voice's f with its ff curve, the forte tone's, and any other instrument's with its mf curve.
- **The tubular bells stop at F5.** Muse Sounds plays nothing above it, though MuseScore's range goes up to G5. The first render asked for a G5 and got silence, so the bells' top note is now F5.

Where the table is less sure:
- The bells and the timpani ring through the rest, so a pp after an ff keeps some of that ring. The bells' A4 at pp read 6 dB over the main table.
- The harp's A4 at mf measured 14 dB under the main table (−57.1 against −42.8 LUFS), and the same again on a second render. Here it follows a pp, there an mp, so the harp's mf may depend on the dynamic before it. Not tested yet.

### Against the renders of Noon v1 and Swift v1

This was the estimate's first check, with the register table alone; *The estimate against nine renders*, below, has what came after. `tools/theory` estimated each version's balance without `--prior`, first from the main table alone, then with the register table. Each estimate was compared with what the version's stems measured (`<piece>-balance.txt`, each stem while it plays). Across all parts and sections, the mean miss fell from 5.6 to 4.8 dB in Noon v1 (46 part-sections), and from 3.5 to 2.5 dB in Swift v1 (43). In Swift's nest the clarinet's miss fell from 9 to 4 dB, and the basses' from 12 to 5.

Noon v1's largest misses, in LUFS:

| part, section | written | measured | main table | with registers |
|---|---|---|---|---|
| sopranos, the light | mostly f, G4–B♭5 | −17.1 | −26.8 | −19.4 |
| contrabasses, the light | pp–f, C1–E2 | −27.4 | −36.1 | −31.5 |
| contrabasses, the wait | pp < f, G1 then E♭2 | −24.5 | −37.7 | −34.5 |
| solo cello, the dark | mp–mf, G2–F3 | −24.3 | −39.1 | −38.6 |
| solo cello, the light | mf–f, G3–G4 | −23.5 | −31.5 | −31.9 |
| solo cello, the day | mp–mf, D4–G4 | −24.4 | −36.1 | −36.7 |
| timpani, the wait | a roll, p < ff | −14.6 | −44.3 | −43.8 |

- **The sopranos:** register explains them. Muse Choir's sopranos sing G5 and A5 9–13 dB over their D5 calibration note. The 2 dB left is about what their notes gain when they run together (see *Connected notes and rolls*).
- **The contrabasses' low notes:** register explains half. In the wait 10 dB remain, for another reason. The G1 and the E♭2 are tied notes under a six-bar crescendo, and `tools/theory` gives a tied note the dynamic in force where it starts, so it holds the G1 at pp for four bars.
- **The solo cello:** register explains nothing, since its curve is flat from G2 to G4. Muse Sounds plays its notes much louder when they run together, and every calibration note stands alone.
- **The timpani's roll:** not register either. A roll measures 12–17 dB over a single stroke at the same dynamic. Noon's roll is two tied notes under a crescendo from p to ff, and the estimate holds them at p and mf.
- **One estimate got worse:** the choir basses at the light, now 12 dB under what was measured instead of 10. Their low notes rightly read softer alone. But their stem was loudest in a tied swell to f, which the estimate holds at mp, and in their runs, which gain 9 dB.

## Connected notes and rolls

The two tables above measure single notes, each followed by a rest. Music mostly moves, and Muse Sounds plays notes that run into each other louder. Scratch renders on G2 and D3, the notes of Noon's first phrase, found it first. At mp, the solo cello's runs of quarters and halves measured −26 to −28 LUFS, and its single notes −38 to −47, from a quarter to twelve beats long. Noon's phrase itself, with its hairpins, measured −24.6, as in its render.

`connected.cms` measures it on each instrument's main-table note, at 70 bpm, in five parts:
1. bars 1–36: at pp, p, mp, mf, f and ff in turn, two single notes (a dotted half, then a beat of rest), then a bar of quarters and a bar of halves that run into each other. The timpani roll there instead.
2. bars 37–48: at mp and mf, a run whose notes grow longer, from one beat to eight.
3. bars 49–72: at mp and mf, runs that end in a note of 5, 6 and 7 beats, and quarters cut short by an eighth rest. The timpani play rolls of 1, 2 and 3 beats.
4. bars 73–90: the runs of part 1 again, under a slur.
5. bars 91–135: at pp, mf and ff, the same run (the timpani: a roll) on each of the five notes `registers.cms` measures.

First rendered on 2026-10-21: 19 stems in 67 s. `run.sh` writes `muse-runs.tsv`, what a run, a slurred run, a long note at the end of a run and a roll add to a single note at each dynamic, and `muse-run-registers.tsv`, the runs across the range in the register table's format. How much louder the runs measured than single notes of the same pitch and dynamic, in dB:

| instrument | pp | p | mp | mf | f | ff |
|---|---|---|---|---|---|---|
| timpani: a roll | +25 | +27 | +16 | +12 | +10 | +10 |
| solo cello | +14 | +14 | +10 | +6 | +7 | +7 |
| choir basses | +9 | +9 | +9 | +9 | +3 | +3 |
| solo violin | +6 | +6 | +3 | 0 | 0 | 0 |
| flute | +5 | +5 | +2 | +3 | +5 | +5 |
| violins (section) | +4 | +4 | +4 | +2 | +1 | −1 |
| altos | +4 | +4 | +4 | +4 | +2 | +2 |
| cellos (section) | +3 | +3 | +3 | +1 | +1 | +2 |
| sopranos | +2 | +3 | +2 | +2 | +4 | +4 |
| tenors | +2 | +3 | +2 | +2 | +2 | +2 |
| clarinet | 0 | 0 | +6 | +1 | 0 | 0 |
| trumpet | +2 | +2 | +3 | +1 | 0 | −1 |
| violas (section) | +2 | +2 | +2 | −2 | −2 | +1 |
| tuba | +1 | +1 | +2 | 0 | +2 | +2 |
| contrabasses (section) | +1 | +1 | +1 | +2 | +2 | 0 |
| trombone | 0 | 0 | +1 | −1 | +2 | +3 |
| horn | 0 | 0 | −4 | −1 | +2 | +2 |
| oboe | −3 | −3 | −2 | −1 | −2 | −1 |
| bassoon | −4 | −4 | −2 | −2 | −2 | −2 |

- **A rest ends a run.** Quarters cut short by an eighth rest measured within 2 dB of single notes on most instruments, and within 4 on all.
- **So does a long note.** In a run, notes of up to four beats at 70 bpm (3.4 s) keep the gain. A note of 5 to 8 beats (4.3–6.9 s) at its end sounds like a single note, within 1 dB, except on the solo cello (4–5 dB over) and in the choir basses (2 dB over): the table's "long" rows. At mp the solo cello's 8-beat note measured 6 dB over a single note in its first half, and 3 in its second.
- **A slur changes nothing.** The slurred runs measured within 0.5 dB of the others.
- **A chord does not run.** In a scratch render, double stops on the solo violin and the solo cello, and two-note chords in the violin section, measured within 2 dB of the same chords alone, where single notes gained 2–19 dB.
- **A roll holds its level,** however long. Rolls of one to three beats measured up to 3.5 dB under a long one.
- **A run has its own curve across the range.** On the flute at pp and mf, a run on D6 measured 2–3 dB under one on A5, though a single D6 is 2–6 dB over a single A5. The solo cello's runs gain most low down: at mf its runs on C2 and G2 are 4–6 dB over its runs on A3, where its single notes are level.
- **The clarinet's mp hole is a single note's.** Its single notes at mp measured 6 dB under its p, as in the main table, but its runs at mp did not.

## Hits

The main table gives a drum stroke its 3-s average, and the estimate used to hold that level for the written note, so a pattern read as quiet as one stroke. Open Strings v3's bass drum and tambourine read 8–11 dB low where they play patterns, and the bass drum 21 dB low where it strikes once a bar.

A stroke is better read as its whole sound. From the dynamics stems, `run.sh` writes `muse-hits.tsv`: each drum's stroke at every dynamic, its loudness in steps of 0.1 s over the 4 s after it. The bass drum and the taiko ring for over 3 s, fading about 7 and 15 dB a second at mf. The tambourine is gone in under a second. The timpani's soft strokes die within 0.6 s, and its loud ones ring 3 s.

`hits.cms` plays the bass drum, the tambourine, the taiko and the timpani at pp, mf and ff: halves, quarters, eighths and sixteenths, accented quarters, quarters written as eighths with rests, and a two-bar roll. Each pattern is a section of its own, starting with a bar of rest. First rendered on 2026-10-21, 4 stems in 6 s:
- **The written length does not matter.** Quarters written as eighths with rests measured within 1 dB of quarters.
- **An accent adds about 6 dB** on the bass drum, the tambourine and the taiko (4–6), and under 1.5 dB on the timpani.
- **Twice as many strokes add 2–3 dB** on the drums that ring: the bass drum at mf measured −39.3, −36.6, −33.8 and −31.3 LUFS from halves to sixteenths. The tambourine's short strokes add less, until they overlap.
- **A roll** is 5–11 dB over one stroke on the bass drum, 2–12 on the tambourine and 2–4 on the taiko.
- **`musan balance` reads a section's last blocks into the next one.** Its 0.4 s blocks run past the section's end, so the first measurement of `hits.cms` read the timpani's last pp pattern 18 dB loud, from the mf stroke right after it. The estimate does the same, so the effect stays in both, but the calibration starts each section with its rest.

`run.sh` adds the accents' and the drum rolls' gains to `muse-runs.tsv`. `tools/theory` now places a drum's measured stroke where it is struck, at the stroke's dynamic and with the accent's gain, and adds the strokes up. On `hits.cms` itself, the estimate's mean miss per pattern fell from 6.3 dB to 1.3 on the bass drum, from 4.8 to 0.7 on the tambourine, from 4.8 to 1.0 on the timpani and from 5.5 to 0.5 on the taiko.

## Keys

The piano read 7.7 dB low on average across the older renders (5–12 dB in every version), and the celesta 3.8. The estimate held a single note's 3-s average for the written length, but a piano note's first quarter second is 8.5 dB above that average at mf, and without the pedal its damper cuts it when the key is let go.

`muse-hits.tsv` now also holds the piano's, the celesta's, the harp's and the guitar's notes, from the dynamics stems, where each is held 3 s and then released. Their loudness is read in steps of 0.1 s from 0.1 s before the beat (the piano and the harp sound a little early) to 3.8 s. At mf the piano fades about 13 dB a second while held, and its damper silences it within 0.1 s of the release; the celesta and the guitar ring on 0.2–0.4 s after it.

`keys.cms` plays the four instruments at pp, mf and ff: eighths, quarters, halves and wholes on A4 without pedal, eighths with the pedal down, an arpeggio without pedal and with the pedal changed every bar, chords, and octaves low in the range. Each pattern is a section, starting with a bar of rest. First rendered on 2026-10-21, 4 stems in 7 s:
- **The pedal barely changes a moving pattern.** On the piano at mf, eighths on one key measured −28.8 LUFS, and −28.4 with the pedal down; the arpeggio −26.2, and −26.0. A new attack covers what the pedal holds, which matters for what rings after the notes.
- **The piano's low notes ring longer.** Its octaves on D2 and D3 measured 3–5 dB over what one A4 note, moved by register, predicts.
- **The harp and the guitar re-pluck softly.** Every other note on a repeated string measured several dB under the first. The harp's arpeggio on D5–A5 measured 11 dB under its A4 at mf, where its register table has them level.

`tools/theory` now plays a piano's, a celesta's or a guitar's note as its measured sound, from 0.1 s before the beat until the key or the string is let go: at the note's end, or on a keyboard when the pedal holding it then changes or lifts, and at the latest when the same key or string is struck again. Then it rings on as long as the calibration's own release did. On `keys.cms` the estimate's mean miss per pattern fell from 6.3 to 1.2 dB on the piano, and from 5.3 to 2.3 on the celesta. The guitar got worse there, from 3.0 to 4.1 dB, its repeated short notes reading up to 12 dB loud. But it got better in Open Strings, where it plays chords and arpeggios, so it keeps the new reading. The harp got worse on both, 3.7 to 4.2 dB on `keys.cms` and 3.5 to 6.5 dB (too loud) on the older renders, so it keeps the single note's level held.

To check a pattern score again, here `keys.cms` (`hits.cms` alike):

```bash
K=~/.local/share/score-studio/calibrate; B=~/.local/share/score-studio/bin
mkdir -p $K/keys-check && cp tools/calibrate/keys.cms $K/keys-check/
$B/scorec tools/calibrate/keys.cms -o $K/keys-check/keys.musicxml
tools/stems.sh tools/calibrate/keys.cms $K/keys 4
$B/musan balance $K/keys-check/keys.sections.tsv $K/keys/{pno,cel,hp,gtr}.wav
$B/theory $K/keys-check/keys.musicxml   # section 9 of keys-theory.md
```

## The estimate against the renders

`tools/theory`'s balance estimate (report section 9) now reads:
- a held sound through its hairpins, in slices of half a beat, so a tied note under a crescendo grows;
- the run table's gains: a run's for a note that runs into another note of its line (not a staccato, pizzicato or chord note) and lasts up to 4 s, the long gain for a longer one, the roll gain for a tremolo;
- a note in a run or a roll along the run's own curve across the range;
- a voice's f with its ff register curve, the forte tone's;
- a struck drum as its measured stroke, from the moment it is struck, with its accent;
- a piano's, a celesta's or a guitar's note as its measured sound until the key or the string is let go, or the pedal is, then its measured release;
- each part's sound gated as `musan balance` gates it (blocks of 0.4 s every 0.1 s, kept above −70 LUFS and within 10 LU of the section's mean), so it estimates what the render's table measures.

It was checked without `--prior` against every render with a per-stem balance table: Noon v1–v3, Swift v1–v2, Open Strings v3 and Echo v1–v3. Echo v1's and v2's `echo-balance.txt` predate the fix that made `musan balance` apply the rides. Re-measured from their stems with today's `musan`, which gives v3's file back exactly, their distant flute reads 6–12 dB softer, by its rides. The check used the re-measured tables. The mean miss, over the part-sections where the stem plays at least 5% of the section:

| version | registers only | now |
|---|---|---|
| Noon v1 | 4.8 dB | 2.0 dB |
| Noon v2 | 4.9 | 2.1 |
| Noon v3 | 5.4 | 2.1 |
| Swift v1 | 2.5 | 1.6 |
| Swift v2 | 2.6 | 1.6 |
| Open Strings v3 | 5.1 | 2.0 |
| Echo v1 | 2.9 | 1.5 |
| Echo v2 | 2.5 | 1.5 |
| Echo v3 | 2.7 | 1.6 |
| all 402 part-sections | 3.9 | 1.8 |

Step by step, over all 402: 3.9 dB with the register table; 2.7 with the hairpins, the choir's forte curve and the gate; 2.4 with the run table; 2.1 with the runs' own curves; 2.0 with chords left out of runs; 1.8 with the drums' strokes and the keys' notes. The run gains measured on one note alone read two parts too loud: the flutes by 4–5 dB on average, and the fiddler's double stops in Open Strings by 6–8. The runs' own curves fixed the flutes, and leaving chords out fixed the fiddler.

**A check on renders it was not built from.** Thirteen older renders kept their stems but have no per-stem table: Seven Mornings v5–v10, What Remains v1–v5, Secondo v1 and Open Strings v2. Re-measured with today's `musan balance` into a scratch folder (the versions' own files are kept), they gave 1316 part-sections. Their mean miss fell from 4.0 dB before these changes to 2.6 with everything but the drums' strokes, to 2.1 with them, and to 1.8 with the keys' notes, and every version improved at each step. The drums' strokes alone took the bass drum there from 10.1 dB to 1.5, the taiko from 11.6 to 0.2 and the timpani from 3.0 to 1.5. The keys' notes took the piano from 7.4 dB to 2.2, and Secondo v1, two pianos, from 3.5 to 2.0.

Noon v1's largest misses, measured minus estimated, in dB:

| part, section | main table | with registers | now |
|---|---|---|---|
| sopranos, the light | +9.7 | +2.3 | +0.3 |
| contrabasses, the light | +8.7 | +4.1 | +1.6 |
| contrabasses, the wait | +13.2 | +10.0 | +5.4 |
| solo cello, the dark | +14.8 | +14.3 | +2.6 |
| solo cello, the light | +8.0 | +8.4 | +0.3 |
| solo cello, the day | +11.7 | +12.3 | +8.3 |
| timpani, the wait | +29.7 | +29.2 | −0.5 |

What still misses:
- **The solo cello in Noon's day,** 8 dB low in all three versions: a run of three notes into a G4 held eleven beats. Its stem passes the gate in only 19% of the section, the run and the start of the G4, while the long gain is an average over a whole long note.
- **The contrabasses in Noon's wait,** 5 dB low: a G1 held four bars under a crescendo from pp, then an E♭2.
- **Open Strings' bass drum where it strikes once a bar** (both songs), 7 dB low. The section's level is set by its last strokes, in a crescendo, and by the next section's first stroke, an accented f read across the boundary, which measured a few dB over its calibration.
- **The harp,** 3.5 dB off on the older renders (2.4 dB too loud on average), on the old reading. The piano's low notes, the celesta's soft ones and the tubular bells still read 2–5 dB low.

## One dynamic per keyboard

`piano-test/piano.cms` gives the two hands of a piano different dynamics at the same moment, then each hand alone. Rendered with MuseScore 4.7.5 and Muse Sounds:

| bar | written | heard (attack, LUFS) |
|---|---|---|
| 1 | right hand f, left hand pp | -42.9: both pp |
| 2 | right hand pp, left hand f | -21.3: both f |
| 3 | right hand f alone | -27.4 |
| 4 | right hand pp alone | -48.7 |
| 7 | right hand p < mp within the bar | F♯5 at -32.3 |
| 8 | right hand p, then f mid-bar | F♯5 at -22.4 |

A dynamic on either staff of a keyboard (piano, celesta, and probably harp) sets the whole instrument, and at the same moment the lower staff, written later in the MusicXML, wins. So the two hands cannot be balanced with dynamics. Write one dynamic for both, and balance the hands with register and texture. Hairpins and mid-bar dynamics work as written.

Seven Mornings v9 marked its bridge piano `f dolce` over a left hand at `mp`, so it played at mp. Its music box was marked `mf` over `p`, so it played at the celesta's near-silent p.

## Pedal and note velocity

`piano-test/tech.cms` and `piano-test/pedal.cms` (the pedal and velocity marks were added to the MusicXML by hand for the test):

- **The sustain pedal plays.** After four short notes, the ringing was 8 dB louder with the pedal down. A pedal *change* releases the old harmony at once: the low C that rang on with the pedal held (−45 LUFS) fell silent at the change. `scorec` writes it as `!ped` (down), `!ped^` (change) and `!ped*` (up).
- **Velocity on single notes is ignored.** A chord's note marked `dynamics="40"` or `"150"` sounds exactly like the unmarked one. So a piano can't voice its melody above its accompaniment with velocities. That has to come from register, spacing and how many notes each hand plays, or from giving the two hands to two players (two parts).
