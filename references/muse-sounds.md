# Writing for Muse Sounds

How MuseScore 4.7.5 with Muse Sounds plays what is written, as measured by renders and by `tools/calibrate` (its README has the tables and how they were checked; `tools/theory/README.md` summarises them). A library update can change any of this: run `tools/calibrate/run.sh` again when one does.

## Contents
- Rendering one stem per part
- Notation that plays, and notation that does not
- Dynamics: what each one really does
- Register, runs and strokes
- Levels that surprise
- The estimated balance

## Rendering one stem per part

`tools/build.sh` renders each part from a score that holds only that part, so the mix can ride each part's fader. That has consequences:

- Don't use fermatas: each stem would hold them differently. Use global holds (`H@4`, `H2@3` in the `global:` line).
- A section's first `global:` bar must not be empty.
- A keyboard gets one dynamic for both hands, and the left hand's mark wins.
- A hairpin needs an end dynamic, or MuseScore moves the level by one step only.
- Note velocities are ignored; only dynamics play.
- The sustain pedal plays (`!ped`, `!ped^`, `!ped*`).
- Re-render only the stems whose parts changed: `RENDER=0` remixes the stems already there after a change to the `.mix` file alone.
- `tools/stemcheck.sh` renders each part with Muse Sounds and with MuseScore Basic: identical audio means Muse Sounds did not play that instrument, usually because its library is not installed.

## Notation that plays, and notation that does not

- **Pizzicato** plays only from MusicXML's `<sound pizzicato>`, which `scorec` writes for the texts `"pizz."` and `"arco"`; the word alone does nothing.
- **Grace notes** (`:g` a cut or a tap, `:gs` the notes of a roll) play on the beat, for about 30–70 ms, as notes of their own: the flute attacks each one anew even under a slur, and they sound detached. For a legato ornament, write it out as short real notes under the slur.
- **Con sordino does not play at all.** A muted test rendered identically, note for note, from "con sord.", from `<play><mute>on</mute></play>` and from "mute". A muffled sound has to be written (register, dynamic, fewer players).
- **A long hairpin barely moves the section strings.** A six-bar crescendo from p to f stayed nearly level, then the f on the next new note jumped 7–13 dB in a second. Writing the crescendo in steps only moved the jump to where the steps coincided. Not yet tested alone: the cause may be Muse Sounds, `scorec`'s hairpins or the stems. Test it before relying on a long section-string crescendo, and listen for the jump in `musan transitions`.
- **Muse Choir sings only the notes**, not lyrics, and releases within about a second, with little room sound after.

## Dynamics: what each one really does

A dynamic sets the tone as well as the level; a fader only changes the level. So write the dynamic the music asks for, and where the library cannot play it (a p bell), ride the fader in the `.mix` file rather than writing a louder dynamic.

- **Piano:** about 6 dB a step, and the attack gets harder and brighter with each step (p → f: +15 dB), which no fader undoes. Tenderness on a piano is p or mp, not a quiet f.
- **Strings:** one tone from ppp to mp, about 6 dB a step; the tone brightens from mf.
- **Solo cello:** its p sits about 12 dB under its mp, and its attack is slow at p; about 5 dB weaker than the solo violin at the same dynamic. A solo viola or cello marked p can be almost inaudible.
- **Winds and brass:** one tone from ppp to p, in 3 dB steps; the tone changes from mp. The clarinet's mp measures about 6 dB under its p, so writing no clarinet mp is simplest.
- **Choir:** one soft tone from ppp to mf; the brighter forte tone comes only at f. Its sections differ widely at the same dynamic: the tenors are the loudest, the basses gain 14 dB from mf to f.
- **Celesta, tubular bells, harp and timpani:** nearly silent at p and below, 20–27 dB under mf.
- **Classical guitar:** about as loud as the solo violin at the same dynamic, not the quiet instrument a real guitar is; it stops growing at f, and its ppp is nearly silent. A nylon-string chord dies about 17 dB a second, so a ringing chord carries a transition for a second or two at most.
- **Concert bass drum:** four levels only (ppp–p, mp–mf, f, ff–fff); accents still lift it a little. **Tambourine:** about 6 dB a step up to mf, then only a harder attack.

## Register, runs and strokes

- **Register moves the level as much as a dynamic.** The voices, the flute, the clarinet and the brass grow 8–30 dB from the bottom of their range to the top; the strings, the piano and the timpani stay within about 3 dB. A clarinet's lowest notes sat about 9 dB under its A4 and were buried under low strings; the sopranos' f from G4 to B♭5 measured 12 dB over their middle note.
- **Notes that run together play louder than single notes:** up to 14 dB on the solo cello at p, 9 in the choir basses. A rest, a chord or a note longer than 4 s ends the run.
- **A timpani roll** sounds 10–27 dB over one stroke; one at ff measured about 30 dB over the estimate made from single strokes, louder than the whole orchestra.
- **A drum stroke rings on whatever its written length**: about 3 s on the bass drum, under a second on the tambourine. Twice as many strokes add 2–3 dB; an accent adds about 6 dB on the bass drum, the tambourine and the taiko, barely 1 on the timpani.
- **A piano note is loudest in its first quarter second**, and its damper cuts it when the key is let go. The pedal holds what rings after the notes but barely changes a moving pattern.
- **Every phrase needs its own dynamic marking.** A call marked only at the start of its line played 14 dB down; a calf's answers sat 13 dB under its mother's calls until they were marked mf and f.

## Levels that surprise

- The flute's low octave (G4–D5) measured 2–3.5 dB under the estimate, while its high register landed within a dB. Two flutes on C7 at ff sound brilliant but are near the limit: any higher turns shrill.
- The flute keeps one tone from ppp to p, so distance (an echo far away) has to be made with the fader as well as the dynamic. Measure each distance in its own passage.
- The harp's mf measured 8–11 dB under its estimate in its middle register, where the register table has only A3 and A4.
- The basses' pizzicato at p, one short note a beat, measured 15 dB under its estimate, while the cellos' measured 4 dB over: the estimate has no pizzicato calibration.
- A piece where every part stayed at or below mf still measured about 4 dB louder where voices piled up: a dynamic ceiling is not a level ceiling.

## The estimated balance

`tools/theory` estimates each part's level in each section from the score, before any render (report section 9): each note's dynamic at its pitch and in the way it is played (runs, rolls, strokes, held keys), with the mix's gains and rides. Checked against renders, its mean miss per part and section is about 1.8 dB.

- Read it before each render, and set the `.mix` file from it.
- After a render, give the next version `--prior <the rendered version's folder>`: the estimate then starts from what was measured.
- After a render, `musan balance` measures each stem's level while it plays, and the melody's balance against everything else in its band; `theory --audio <folder>` adds the measured loudness per bar and compares the mix with the reference tracks.
