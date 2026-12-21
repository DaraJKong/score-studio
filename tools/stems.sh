#!/usr/bin/env bash
# Render every part of a .cms score as its own Muse Sounds stem (parallel).
# Usage: tools/stems.sh piece.cms outdir [jobs]
set -uo pipefail
CMS=$(realpath "$1"); OUT=$2; JOBS=${3:-3}
. "$(dirname "$0")/env.sh"
ss_need "$APP_EXE" "$SC"
export APP SC CMS
mkdir -p "$OUT"; export OUT=$(realpath "$OUT")
grep -oP '^part \K\S+' "$CMS" | xargs -P "$JOBS" -I{} bash -c '
  "$SC" "$CMS" -o "$OUT/{}.musicxml" --only {} >/dev/null 2>&1 || { echo "{}: compile failed"; exit 0; }
  "$APP" --sound-profile MuseSounds -o "$OUT/{}.wav" "$OUT/{}.musicxml" >/dev/null 2>&1 && echo "{} ok" || echo "{} FAILED"
  rm -f "$OUT/{}.musicxml" "$OUT/{}.sections.tsv"'
