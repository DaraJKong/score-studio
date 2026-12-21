#!/usr/bin/env bash
# Build one version of a piece:
#   compile .cms -> MusicXML; render every part as its own Muse Sounds stem;
#   mix the stems with the gains in <piece>.mix ("part gain_db [section=gain_db ...]" per line:
#   the gain, and the fader ridden to another gain through named sections; a "*" line rides
#   the master fader per section: "* 0 section=gain[:ramp seconds] ...");
#   optionally put the mix in a hall (REVERB=rt_s:wet, e.g. 3.2:0.32: its reverberation time, and
#   its level against the dry sound; off unless set, see tools/musan/src/hall.rs),
#   ride the faders slowly (LEVEL=ratio, default 1.6; LEVEL_MAX=most dB it lifts, default 9),
#   optionally limit peaks (LIMIT=1)
#   and normalise
#   (integrated loudness target under a -1 dBFS peak ceiling);
#   encode MP3; engrave a PDF; analyse the mix and the stem balance.
# Usage: tools/build.sh path/to/piece.cms path/to/outdir [lufs_target]
# The outdir (a version's folder, e.g. vN/) gets the score, the PDF and the analyses, and the audio (stems/,
# the WAV and the MP3) unless AUDIO_DIR names another folder for it: useful when the version folders are kept
# in git and the audio is not. Then give tools/theory the same folder with --audio.
# Other settings: RENDER=0 keeps the stems already rendered (to remix after changing only the .mix);
# JOBS=3 MuseScore processes at once.
set -euo pipefail
. "$(dirname "$0")/env.sh"
ss_need "$APP_EXE" "$SC" "$MUSAN"
CMS=$(realpath "$1"); OUT=$2; LUFS=${3:--18}
mkdir -p "$OUT"; OUT=$(realpath "$OUT")
MEDIA=${AUDIO_DIR:-$OUT}
mkdir -p "$MEDIA"; MEDIA=$(realpath "$MEDIA")
NAME=$(basename "$CMS" .cms)
MIX="${CMS%.cms}.mix"
cp "$CMS" "$OUT/$NAME.cms"
[ -f "$MIX" ] && cp "$MIX" "$OUT/$NAME.mix"
# the files tools/theory reads, when the generator writes them
for ext in chords roles mood purpose dialogue; do
  [ -f "${CMS%.cms}.$ext.tsv" ] && cp "${CMS%.cms}.$ext.tsv" "$OUT/$NAME.$ext.tsv"
done
"$SC" "$CMS" -o "$OUT/$NAME.musicxml" 2> "$OUT/compile.log" || { cat "$OUT/compile.log"; exit 1; }
grep -E "^(warning|error)" "$OUT/compile.log" || true
tail -n1 "$OUT/compile.log"

echo "--- rendering stems (Muse Sounds)"
start=$(date +%s)
[ "${RENDER:-1}" = 0 ] || "$SS_SKILL/tools/stems.sh" "$CMS" "$MEDIA/stems" "${JOBS:-3}" | grep -v " ok$" || true
echo "stems rendered in $(( $(date +%s) - start )) s"

echo "--- mixing"
args=()
for wav in "$MEDIA"/stems/*.wav; do
  id=$(basename "$wav" .wav)
  g=0
  r=""
  if [ -f "$MIX" ]; then
    g=$(awk -v id="$id" '$1==id {print $2}' "$MIX" | tail -n1)
    r=$(awk -v id="$id" '$1==id {s=""; for (i=3; i<=NF && $i !~ /^#/; i++) s=s"@"$i; print s}' "$MIX" | tail -n1)
  fi
  args+=("$wav:${g:-0}$r")
done
# the master fader per section: a "*" line in the .mix file ("* 0 name=gain[:ramp] ...")
MASTER=""
[ -f "$MIX" ] && MASTER=$(awk '$1=="*" {s=""; for (i=3; i<=NF && $i !~ /^#/; i++) s=s (s==""?"":",") $i; print s}' "$MIX" | tail -n1)
"$MUSAN" mixdown -o "$MEDIA/$NAME.wav" ${MASTER:+--master "$MASTER"} ${REVERB:+--reverb "$REVERB"} --lufs "$LUFS" --peak -1 --level "${LEVEL:-1.6}" --level-max "${LEVEL_MAX:-9}" ${LIMIT:+--limit} --sections "$OUT/$NAME.sections.tsv" "${args[@]}"
ffmpeg -loglevel error -y -i "$MEDIA/$NAME.wav" -codec:a libmp3lame -q:a 2 "$MEDIA/$NAME.mp3"

echo "--- engraving"
"$APP" -S "$SS_SKILL/tools/score-style.mss" -o "$OUT/$NAME.pdf" "$OUT/$NAME.musicxml" > /dev/null 2>&1 || echo "pdf export failed"

echo "--- analysis"
"$MUSAN" mix "$MEDIA/$NAME.wav" "$OUT/$NAME.sections.tsv" "$OUT/$NAME"
ids=$(grep -oP '^part \K\S+' "$CMS")
echo "(stem levels after the mix's gains and section rides, before normalisation)"
"$MUSAN" balance "$OUT/$NAME.sections.tsv" $(for i in $ids; do g=0; r=""; if [ -f "$MIX" ]; then g=$(awk -v id="$i" '$1==id {print $2}' "$MIX" | tail -n1); r=$(awk -v id="$i" '$1==id {s=""; for (i=3; i<=NF && $i !~ /^#/; i++) s=s"@"$i; print s}' "$MIX" | tail -n1); fi; echo "$MEDIA/stems/$i.wav:${g:-0}$r"; done) | tee "$OUT/$NAME-balance.txt"
echo "audio: $MEDIA"
