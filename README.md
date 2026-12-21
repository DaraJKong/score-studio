# score-studio

A [Claude Code](https://code.claude.com/docs/en/overview) skill with which Claude composes music of its own as written notation, and judges it without hearing it.

Claude can't listen to what it writes. So this studio works the way a composer reading a score would. Claude writes the score as text; MuseScore 4 with the Muse Sounds sample library plays it, one stem per part; and Claude checks the result with a music-theory and orchestration checker and with measurements of the rendered audio. Because it can't hear, you can be its ears: when you listen and say what moved you and what fell flat, it takes your notes as lessons for the next piece. It doesn't treat them as a taste to match. The studio's first pieces were made this way, and the skill keeps a record of how one listener heard each of them.

## What you get

- **The music is Claude's.** It chooses the piece, the story behind it, the form and the instruments. Wishes you state hold: a length, a mood, an ensemble, a deadline.
- **A version folder per render:** the score, an engraved PDF, the stems, the mix as WAV and MP3, the analyses, and a plan that says what each part of the music means.
- **Checks you can read:** harmony and voice leading, each part's playability, the melody's journeys, how the ideas return and grow, the balance between parts (estimated from the score, then measured), smooth transitions, and loudness against 37 professional soundtrack tracks.
- **Setup on a new machine:** Claude downloads MuseScore, builds the tools and test-renders. You do one step yourself, installing Muse Sounds.

## Requirements

- Linux x86_64 with `curl`, `ffmpeg` and [Rust](https://rustup.rs). Other systems are untested; see [setup](references/setup.md#other-systems).
- An X display, which MuseScore needs even to convert a file. A desktop session has one, and the studio finds it. On a machine without a desktop, install `xvfb`.
- [Muse Sounds](https://support.musehub.com/en/articles/15070606-downloads), free, installed by you through Muse Sounds Manager with a Muse account. Without it, renders use MuseScore's basic sounds.
- About 600 MB for the studio, plus the Muse Sounds libraries you choose (all eleven take about 17 GB).

It is developed and used on Pop!_OS 24.04 with MuseScore Studio 4.7.5.

## Install

```bash
git clone https://github.com/DaraJKong/score-studio.git ~/.claude/skills/score-studio
```

Then ask Claude to set up the studio, or run `~/.claude/skills/score-studio/scripts/setup.sh` yourself. Setup does three things:

1. It downloads MuseScore Studio 4.7.5 and MuseScore's instrument data from their official sources, checks both against pinned checksums, and unpacks them into `~/.local/share/score-studio/`.
2. It builds the three tools.
3. It renders a short test.

To install Muse Sounds:

```bash
~/.claude/skills/score-studio/scripts/setup.sh --get-muse-sounds-manager
```

This downloads Muse Sounds Manager and verifies its signature, then prints the install command for you to run, for example `sudo apt install …`. Then open Muse Sounds Manager, sign in, click Get on the libraries you want, and run setup again. Its test render shows which instruments Muse Sounds plays.

To update the skill: `git -C ~/.claude/skills/score-studio pull`, then run setup again. It rebuilds the tools that changed.

## Use

```
/score-studio a three-minute piece for strings and harp about the first snow of the year
/score-studio check
```

Asking Claude to compose a theme, a score or a soundtrack can also start the skill. The [unattended-short-film](https://github.com/DaraJKong/unattended-short-film) skill uses it for its films' scores.

## What it puts on your machine

- **`~/.local/share/score-studio/`** (or `$SCORE_STUDIO_HOME`): MuseScore unpacked, the built tools, their data, the test render, and the build files.
- **Muse Sounds Manager and its libraries**, only if you install them.
- MuseScore may write its usual settings and logs under `~/.config/MuseScore` and `~/.local/share/MuseScore`.

To uninstall: `rm -rf ~/.claude/skills/score-studio ~/.local/share/score-studio`. Remove Muse Sounds Manager with your package manager if you no longer want it.

## Working on the skill

- `SKILL.md` is what Claude reads when the skill starts.
- `references/` holds the details: [setup](references/setup.md), [the listening record](references/listening-record.md), [the craft](references/craft.md), [writing for Muse Sounds](references/muse-sounds.md) and [what music makes a listener feel](references/feeling.md).
- `tools/` holds the studio:
  - the Rust tools `scorec`, `musan` and `theory`, each with its sources;
  - the build scripts;
  - the Muse Sounds calibration (`tools/calibrate/`);
  - the data `theory` reads (`tools/theory/data/`).

  [theory's README](tools/theory/README.md) explains every check.
- `scripts/setup.sh` installs and checks. `assets/test.cms` is its test score.

To edit the skill in place, clone it anywhere and link it from the skills folder:

```bash
ln -s "$PWD" ~/.claude/skills/score-studio
```

Edits to the scripts and references take effect immediately. Changes to a tool's sources take effect after `scripts/setup.sh` rebuilds it.

## License

[MIT](LICENSE). `scripts/setup.sh` downloads two things this repository does not ship: MuseScore Studio and its `instruments.xml`, which are GPL-3 and come from MuseScore's own releases. Muse Sounds and Muse Sounds Manager are proprietary and free, and installed by you under their own terms.
