# Setting up the studio

`scripts/setup.sh` installs everything it can and checks the rest. Run it with `--check` first: that only reports. Without `--check` it does whatever is missing and nothing else, so it is safe to run again; it ends with a status table and an exit status (0 ready; 3 ready except Muse Sounds; 1 not ready).

## Contents
- What it installs, and where
- What only the user can do: Muse Sounds
- MuseScore needs an X display
- On a machine without a desktop
- Other systems
- When something fails
- Changing the MuseScore version

## What it installs, and where

Everything goes into one folder, `$SCORE_STUDIO_HOME` (default `~/.local/share/score-studio`), never into the skill's own folder:

| What | Where | How |
|---|---|---|
| MuseScore Studio 4.7.5 | `musescore/` (about 570 MB) | The official AppImage from GitHub (about 190 MB), checked against a pinned SHA-256, then unpacked, so no FUSE is needed. `--musescore-from <file>` unpacks an AppImage already on the computer instead. |
| `instruments.xml` | `data/` | MuseScore 4.7.5's instrument ranges, from MuseScore's source at the `v4.7.5` tag, checked against a pinned SHA-256. It is GPL-3 data, so the repository does not ship it. |
| The calibration tables and the reference profiles | `data/` | Copied from `tools/theory/data/`. A table you re-measured with `tools/calibrate/run.sh` is kept. |
| `scorec`, `musan`, `theory` | `bin/` (build files in `target/`) | Built with `cargo build --release --locked`. Needs Rust (https://rustup.rs, no sudo); the first build downloads its few dependencies from crates.io. Rebuilt when the sources change. |
| A test render | `test/` | `assets/test.cms`, six instruments from six libraries, each rendered with Muse Sounds and with MuseScore Basic. |

It also needs `curl`, `sha256sum` and `ffmpeg` (for the MP3s), and reports them when missing. Installing system packages is the user's decision.

To remove the studio: delete `$SCORE_STUDIO_HOME`. Muse Sounds Manager and its libraries are the user's and stay.

## What only the user can do: Muse Sounds

Muse Sounds is the free sample library that makes the renders sound like an orchestra. Installing it needs sudo and a Muse account sign-in in a window, so it is the user's part, once. Ask while they are there; it is the only step that needs them.

1. **Muse Sounds Manager** (proprietary, free; Linux x86_64). `scripts/setup.sh --get-muse-sounds-manager` downloads the package that fits the system (.deb, .rpm, or .tar.gz otherwise) into `$SCORE_STUDIO_HOME/downloads/`, verifies its signature against the signing key's fingerprint, and prints the install command for the user, such as `sudo apt install <file>`. The links and the fingerprint come from https://support.musehub.com/en/articles/15070606-downloads, where newer packages appear.
2. **The libraries.** The user opens Muse Sounds Manager, signs in with a Muse account, and clicks Get on each library. Muse Strings, Woodwinds, Brass, Keys, Harp, Percussion and Choir cover an orchestra; Guitars, Drumline, Handbells and Music Box add colours. All eleven took about 17 GB. They go to `~/Muse Sounds` unless the user chooses another folder (then set `MUSE_SOUNDS_DIR` for the check).
3. **Then run `scripts/setup.sh` again.** Its test render shows which instruments Muse Sounds plays.

Without Muse Sounds, everything still works, but MuseScore plays its basic General MIDI sounds: fine for checking notes and timing, poor for judging a piece. Say so to the user plainly, and say which renders were made that way. The calibration tables describe Muse Sounds, so `theory`'s balance estimate does not fit basic sounds.

## MuseScore needs an X display

MuseScore 4 needs an X display even to convert a file: it ignores `QT_QPA_PLATFORM=offscreen` and fails without X, and Wayland alone is not enough (`could not connect to display`, then an abort). A shell started by an app (Claude Code's included) often has no `DISPLAY` although the desktop has one. `tools/mscore.sh`, which every script uses to run MuseScore, handles it: it uses `DISPLAY` when set, otherwise borrows the desktop session's `DISPLAY` (and `XAUTHORITY`) from the systemd user manager, otherwise runs MuseScore inside `xvfb-run` when that is installed. A systemd user service gets the same desktop environment, which is why renders inside detached jobs worked where the app's own shell failed; that failure was once taken for a FUSE problem.

In converter mode (`-o`) MuseScore opens no window, so a borrowed display shows nothing on the user's screen.

## On a machine without a desktop

Install `xvfb` (it provides `xvfb-run`; the user's decision, since it is a system package), and `tools/mscore.sh` uses it. Muse Sounds Manager needs a display once, for the sign-in; after that, renders work headless.

## Other systems

The studio is developed and tested on Linux x86_64 (Pop!_OS 24.04). Elsewhere, untested: build the tools with cargo, install MuseScore 4 and Muse Sounds through MuseHub, and set `MUSESCORE` to the MuseScore executable (on macOS, the program inside the app bundle's `Contents/MacOS/`). `scripts/setup.sh` then skips the download. The calibration was measured with 4.7.5; another version may play dynamics differently.

## When something fails

- **The test render shows FAILED:** MuseScore rendered nothing. Run `tools/mscore.sh -o /tmp/x.wav $SCORE_STUDIO_HOME/test/fl.musicxml` and read its output. A missing display is the usual cause (above).
- **`NO(basic)` for a part:** Muse Sounds did not play that instrument. Its library is missing, or Muse Sounds Manager was never opened after installing (the sampler library at `~/.local/share/MuseSampler/lib/` is put there by the manager).
- **A part renders silent:** check the part's `sound=` id in the `.cms` file against `tools/calibrate/dynamics.cms`, which lists ids that play.
- **The checksum of the download does not match:** do not use the file. GitHub serves the same release asset; a mismatch means a broken or altered download.
- **`theory` says `instruments.xml is missing`:** run setup, or point `--data` or `SCORE_STUDIO_DATA` at a folder that holds it.

## Changing the MuseScore version

The version, the AppImage's name, its SHA-256 and `instruments.xml`'s SHA-256 are pinned at the top of `scripts/setup.sh`. To move to a newer MuseScore: update the four values from the new release, run setup, then `tools/calibrate/run.sh`, and compare the new tables with the shipped ones before relying on `theory`'s balance estimate.
