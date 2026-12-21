#!/usr/bin/env bash
# Render each part of a .cms score on its own, once with Muse Sounds and once with
# MuseScore Basic. Identical audio means Muse Sounds did NOT play that instrument.
# Usage: tools/stemcheck.sh score.cms outdir [part ids...]   (default: all parts)
set -uo pipefail
CMS=$1; OUT=$2; shift 2
. "$(dirname "$0")/env.sh"
ss_need "$APP_EXE" "$SC" "$MUSAN"
mkdir -p "$OUT"
ids=("$@"); [ ${#ids[@]} -gt 0 ] || mapfile -t ids < <(grep -oP '^part \K\S+' "$CMS")
printf "%-8s %-11s %8s %8s\n" part muse_sounds "rms dB" "peak dB" | tee "$OUT/stemcheck.txt"
for id in "${ids[@]}"; do
  "$SC" "$CMS" -o "$OUT/$id.musicxml" --only "$id" >/dev/null 2>&1 || { echo "$id: compile failed"; continue; }
  "$APP" --sound-profile MuseSounds -o "$OUT/$id-ms.wav" "$OUT/$id.musicxml" >/dev/null 2>&1
  "$APP" --sound-profile "MuseScore Basic" -o "$OUT/$id-basic.wav" "$OUT/$id.musicxml" >/dev/null 2>&1
  rms=-; peak=-
  if [ ! -s "$OUT/$id-ms.wav" ]; then muse=FAILED            # nothing rendered: MuseScore failed (see its output)
  elif [ ! -s "$OUT/$id-basic.wav" ]; then muse=unknown      # no basic render to compare with
  elif cmp -s "$OUT/$id-ms.wav" "$OUT/$id-basic.wav"; then muse="NO(basic)"
  else muse=yes; fi
  [ -s "$OUT/$id-ms.wav" ] && read -r rms peak < <("$MUSAN" stats "$OUT/$id-ms.wav" | awk 'NR==2{print $4, $3}')
  printf "%-8s %-11s %8s %8s\n" "$id" "$muse" "$rms" "$peak" | tee -a "$OUT/stemcheck.txt"
done
