#!/usr/bin/env bash
# Install or check the score studio: MuseScore Studio (unpacked, so it needs no FUSE), the data tools/theory
# reads, the three Rust tools (scorec, musan, theory), and Muse Sounds, which only the user can install because
# it needs sudo and a sign-in. Safe to run again: it does only what is missing, and ends with a status table.
#
# Usage:  scripts/setup.sh [--check] [--musescore-from <AppImage>] [--get-muse-sounds-manager]
#   --check                    report only; change nothing and render nothing
#   --musescore-from <file>    unpack a MuseScore AppImage already on this computer instead of downloading one
#                              (the file itself is only read)
#   --get-muse-sounds-manager  download the Muse Sounds Manager package for this Linux and verify its signature;
#                              installing it needs sudo, so the user runs the command this prints
# Environment:
#   SCORE_STUDIO_HOME   install folder (default: $XDG_DATA_HOME/score-studio, or ~/.local/share/score-studio)
#   MUSESCORE           use this MuseScore 4 executable instead of installing one (any platform; untested off Linux)
#   NO_TEST=1           skip the test render
# Exit status: 0 ready; 3 ready except Muse Sounds (renders fall back to MuseScore's basic sounds); 1 not ready.
set -uo pipefail
. "$(dirname "$0")/../tools/env.sh"

MS_VERSION=4.7.5
MS_FILE=MuseScore-Studio-4.7.5.260831071-x86_64.AppImage
MS_URL=https://github.com/musescore/MuseScore/releases/download/v$MS_VERSION/$MS_FILE
MS_SHA256=a31b2da2dbcc2191bcc98beb7be5c15f2f517bedb3444def96fe3088b74d3a1e
INSTR_URL=https://raw.githubusercontent.com/musescore/MuseScore/v$MS_VERSION/share/instruments/instruments.xml
INSTR_SHA256=54ecc2de9e05e2f2a6845eeb8d97729f7a8624e1dda54ad0638932a5e56418ba
MSM_BASE=https://muse-cdn.com/Muse_Sounds_Manager_x64
MSM_KEY_URL=https://muse-cdn.com/muse-sounds-manager-signing-key.asc
MSM_FPR=55E56E87253268905D61554226EF34113E338109
SAMPLER_LIB=$HOME/.local/share/MuseSampler/lib/libMuseSamplerCoreLib.so
SOUNDS_DIR=${MUSE_SOUNDS_DIR:-$HOME/Muse Sounds}

CHECK=0; FROM=""; GET_MSM=0
while [ $# -gt 0 ]; do
  case "$1" in
    --check) CHECK=1 ;;
    --musescore-from) FROM=${2:?--musescore-from needs a file}; shift ;;
    --get-muse-sounds-manager) GET_MSM=1 ;;
    *) awk 'NR > 1 && /^set -uo pipefail/ { exit } NR > 1' "$0" >&2; exit 2 ;;
  esac
  shift
done

status=()        # lines of the final table
fail=0; sounds_missing=0
row() { status+=("$(printf '  %-8s %s' "$1" "$2")"); }
sha() { sha256sum "$1" | cut -d' ' -f1; }
run() { if [ "$CHECK" = 1 ]; then return 1; fi; "$@"; }   # an action, skipped in --check mode
mkdir_home() { [ "$CHECK" = 1 ] || mkdir -p "$SS_HOME/bin" "$SCORE_STUDIO_DATA" "$SS_HOME/downloads"; }
mkdir_home

# ---------------------------------------------------------------- 0. what this computer has
os="$(uname -s) $(uname -m)"
[ "$os" = "Linux x86_64" ] || echo "note: this is $os. The studio is developed on Linux x86_64; elsewhere, set MUSESCORE to your MuseScore 4 executable and install Muse Sounds with MuseHub (untested)."
for t in curl sha256sum ffmpeg; do
  command -v "$t" >/dev/null || { row MISSING "$t: install it with your package manager"; fail=1; }
done
if ! command -v cargo >/dev/null; then
  [ -x "$HOME/.cargo/bin/cargo" ] && export PATH="$HOME/.cargo/bin:$PATH"
fi

# ---------------------------------------------------------------- 1. MuseScore Studio
if [ -n "${MUSESCORE:-}" ]; then
  if [ -x "$MUSESCORE" ]; then row ok "MuseScore: $MUSESCORE (from MUSESCORE)"; else row MISSING "MuseScore: MUSESCORE=$MUSESCORE is not an executable"; fail=1; fi
elif [ -x "$SS_HOME/musescore/AppRun" ] && [ "$(cat "$SS_HOME/musescore/.version" 2>/dev/null)" = "$MS_FILE" ]; then
  row ok "MuseScore Studio $MS_VERSION, unpacked in $SS_HOME/musescore"
elif [ "$CHECK" = 1 ]; then
  row MISSING "MuseScore Studio $MS_VERSION: run scripts/setup.sh to download and unpack it (about 190 MB, 570 MB unpacked)"; fail=1
else
  src=$FROM
  if [ -z "$src" ]; then
    src=$SS_HOME/downloads/$MS_FILE
    if [ ! -f "$src" ] || [ "$(sha "$src")" != "$MS_SHA256" ]; then
      echo "downloading MuseScore Studio $MS_VERSION (about 190 MB)"
      curl -fL --retry 3 -o "$src.part" "$MS_URL" && mv -f "$src.part" "$src" || { rm -f "$src.part"; }
    fi
  fi
  if [ ! -f "$src" ]; then
    row FAILED "MuseScore: could not get $MS_URL"; fail=1
  else
    got=$(sha "$src")
    if [ "$got" != "$MS_SHA256" ]; then
      if [ -n "$FROM" ]; then
        echo "note: $FROM is not the $MS_VERSION build this studio was calibrated with; using it anyway"
      else
        row FAILED "MuseScore: the download's checksum is $got, expected $MS_SHA256"; fail=1; src=""
      fi
    fi
    if [ -n "$src" ]; then
      echo "unpacking MuseScore into $SS_HOME/musescore"
      tmp=$(mktemp -d "$SS_HOME/unpack.XXXXXX")
      cp "$src" "$tmp/musescore.AppImage" && chmod +x "$tmp/musescore.AppImage" &&
        (cd "$tmp" && ./musescore.AppImage --appimage-extract >/dev/null 2>&1) && [ -x "$tmp/squashfs-root/AppRun" ]
      if [ $? -eq 0 ]; then
        rm -rf "$SS_HOME/musescore"; mv "$tmp/squashfs-root" "$SS_HOME/musescore"
        basename "$src" > "$SS_HOME/musescore/.version"
        [ -n "$FROM" ] || rm -f "$src"   # the unpacked copy is what runs; setup can download it again
        row ok "MuseScore Studio $MS_VERSION, unpacked in $SS_HOME/musescore"
      else
        row FAILED "MuseScore: unpacking $src failed"; fail=1
      fi
      rm -rf "$tmp"
    fi
  fi
fi

# ---------------------------------------------------------------- 2. data for tools/theory
f=$SCORE_STUDIO_DATA/instruments.xml
if [ -f "$f" ] && [ "$(sha "$f")" = "$INSTR_SHA256" ]; then
  row ok "instruments.xml (MuseScore $MS_VERSION's instrument ranges)"
elif run curl -fsSL --retry 3 -o "$f.part" "$INSTR_URL" && [ "$(sha "$f.part")" = "$INSTR_SHA256" ]; then
  mv -f "$f.part" "$f"; row ok "instruments.xml (MuseScore $MS_VERSION's instrument ranges), downloaded"
else
  rm -f "$f.part" 2>/dev/null
  row MISSING "instruments.xml: from $INSTR_URL"; fail=1
fi
shipped=0; own=0; absent=0
for src in "$SS_SKILL"/tools/theory/data/*.tsv; do
  dst=$SCORE_STUDIO_DATA/$(basename "$src")
  if [ ! -f "$dst" ]; then
    if run cp "$src" "$dst"; then shipped=$((shipped + 1)); else absent=$((absent + 1)); fi
  elif cmp -s "$src" "$dst"; then shipped=$((shipped + 1))
  else own=$((own + 1)); fi
done
if [ "$absent" -gt 0 ]; then row MISSING "calibration tables: $absent to copy from tools/theory/data"; fail=1
elif [ "$own" -gt 0 ]; then row ok "calibration tables: $shipped as shipped, $own of your own (kept)"
else row ok "calibration tables: $shipped as shipped"; fi

# ---------------------------------------------------------------- 3. the Rust tools
built=(); stale=()
for t in scorec musan theory; do
  bin=$SS_HOME/bin/$t
  newer=$(find "$SS_SKILL/tools/$t/src" "$SS_SKILL/tools/$t/Cargo.toml" -newer "$bin" 2>/dev/null | head -n1)
  if [ -x "$bin" ] && [ -z "$newer" ]; then built+=("$t"); continue; fi
  if [ "$CHECK" = 1 ]; then stale+=("$t"); continue; fi
  if ! command -v cargo >/dev/null; then stale+=("$t"); continue; fi
  echo "building $t"
  if nice -n 19 cargo build --release --locked --manifest-path "$SS_SKILL/tools/$t/Cargo.toml" \
       --target-dir "$SS_HOME/target" > "$SS_HOME/build-$t.log" 2>&1 && install -m 755 "$SS_HOME/target/release/$t" "$bin"; then
    built+=("$t")
  else
    stale+=("$t"); tail -n 20 "$SS_HOME/build-$t.log" >&2
  fi
done
if [ ${#stale[@]} -eq 0 ]; then row ok "tools built: ${built[*]} (in $SS_HOME/bin)"
elif ! command -v cargo >/dev/null; then row MISSING "Rust, to build ${stale[*]}: install it from https://rustup.rs (no sudo needed)"; fail=1
else row MISSING "tools not built or out of date: ${stale[*]}"; fail=1; fi

# ---------------------------------------------------------------- 4. Muse Sounds (the user's part)
libs=()
[ -d "$SOUNDS_DIR" ] && mapfile -t libs < <(find "$SOUNDS_DIR" -mindepth 1 -maxdepth 1 -type d -name 'Muse *' -printf '%f\n' | sort)
if [ -f "$SAMPLER_LIB" ] && [ ${#libs[@]} -gt 0 ]; then
  row ok "Muse Sounds: ${#libs[@]} libraries ($(IFS=,; echo "${libs[*]}" | sed 's/,/, /g'))"
else
  sounds_missing=1
  row MISSING "Muse Sounds: $( [ -f "$SAMPLER_LIB" ] || printf 'no sampler (Muse Sounds Manager not installed or never run); ')$( [ ${#libs[@]} -gt 0 ] || printf 'no libraries in %s' "$SOUNDS_DIR")"
fi

if [ "$GET_MSM" = 1 ] && [ "$CHECK" = 0 ]; then
  if command -v dpkg >/dev/null; then ext=deb; elif command -v rpm >/dev/null; then ext=rpm; else ext=tar.gz; fi
  d=$SS_HOME/downloads; pkg=$d/Muse_Sounds_Manager_x64.$ext
  echo "downloading Muse Sounds Manager ($ext)"
  if curl -fsSL --retry 3 -o "$pkg" "$MSM_BASE.$ext"; then
    verified="not verified (gpg is missing)"
    if command -v gpg >/dev/null && [ "$ext" != rpm ]; then
      g=$(mktemp -d); chmod 700 "$g"
      if curl -fsSL -o "$g/key.asc" "$MSM_KEY_URL" && curl -fsSL -o "$pkg.asc" "$MSM_BASE.$ext.asc" &&
         GNUPGHOME=$g gpg -q --import "$g/key.asc" 2>/dev/null &&
         GNUPGHOME=$g gpg --with-colons --fingerprint 2>/dev/null | grep -q "^fpr:::::::::$MSM_FPR:" &&
         GNUPGHOME=$g gpg -q --verify "$pkg.asc" "$pkg" 2>/dev/null; then
        verified="signature verified (key $MSM_FPR)"
      else
        verified="SIGNATURE CHECK FAILED: do not install it"
      fi
      rm -rf "$g"
    elif [ "$ext" = rpm ]; then
      verified="verify it with: sudo rpm --import $MSM_KEY_URL && rpm -K $pkg"
    fi
    echo "Muse Sounds Manager: $pkg, $verified"
    case "$ext" in
      deb) echo "the user installs it with:  sudo apt install $pkg" ;;
      rpm) echo "the user installs it with:  sudo dnf install $pkg" ;;
      *)   echo "the user unpacks it and runs muse-sounds-manager from it" ;;
    esac
  else
    echo "could not download $MSM_BASE.$ext; the links are on https://support.musehub.com/en/articles/15070606-downloads"
  fi
fi

# ---------------------------------------------------------------- 5. the test render
if [ "$CHECK" = 0 ] && [ "${NO_TEST:-0}" != 1 ] && [ "$fail" = 0 ]; then
  echo "test render: each part of assets/test.cms with Muse Sounds and with MuseScore Basic"
  T=$SS_HOME/test; rm -rf "$T"; mkdir -p "$T"
  if "$SS_SKILL/tools/stemcheck.sh" "$SS_SKILL/assets/test.cms" "$T" > "$T/out.txt" 2>&1; then :; fi
  n=$(awk 'NR > 1' "$T/stemcheck.txt" 2>/dev/null | wc -l)
  played=$(awk 'NR > 1 && $2 == "yes"' "$T/stemcheck.txt" 2>/dev/null | wc -l)
  broken=$(awk 'NR > 1 && ($2 == "FAILED" || $2 == "unknown")' "$T/stemcheck.txt" 2>/dev/null | wc -l)
  silent=$(awk 'NR > 1 && $3 != "-" && $3 + 0 < -60' "$T/stemcheck.txt" 2>/dev/null | wc -l)
  if [ "$n" -eq 0 ]; then
    row FAILED "test render: nothing rendered (see $T/out.txt)"; fail=1
  elif [ "$broken" -gt 0 ]; then
    row FAILED "test render: MuseScore rendered nothing for $broken of $n parts. Run tools/mscore.sh -o x.wav $T/fl.musicxml to see why (a missing X display is the usual cause: see references/setup.md)"; fail=1
  elif [ "$silent" -gt 0 ]; then
    row FAILED "test render: $silent of $n parts silent (see $T/stemcheck.txt)"; fail=1
  elif [ "$played" -eq "$n" ]; then
    row ok "test render: Muse Sounds played all $n parts ($T/stemcheck.txt)"
  else
    sounds_missing=1
    row PARTLY "test render: Muse Sounds played $played of $n parts; the rest fell back to basic sounds ($T/stemcheck.txt)"
  fi
fi

# ---------------------------------------------------------------- the table
echo; echo "score-studio ($SS_HOME)"; printf '%s\n' "${status[@]}"
if [ "$sounds_missing" = 1 ]; then
  cat <<EOF

Muse Sounds needs the user, once (Claude cannot sign in or use sudo):
  1. Install Muse Sounds Manager: scripts/setup.sh --get-muse-sounds-manager downloads and verifies it and prints
     the install command; or get it from https://support.musehub.com/en/articles/15070606-downloads
  2. Open Muse Sounds Manager, sign in with a free Muse account, and click Get on each library wanted. Muse Strings,
     Woodwinds, Brass, Keys, Harp, Percussion and Choir cover an orchestra (all eleven took about 17 GB).
  3. Run scripts/setup.sh again: its test render shows which instruments Muse Sounds plays.
Until then the studio works, with MuseScore's basic sounds.
EOF
fi
[ "$fail" = 0 ] || exit 1
[ "$sounds_missing" = 0 ] || exit 3
exit 0
