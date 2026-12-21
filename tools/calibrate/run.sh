#!/usr/bin/env bash
# Render dynamics.cms with Muse Sounds (one stem per part) and measure every dynamic step:
# gated loudness, sample peak and spectral centroid of each 3 s note, and the loudness and
# centroid of its first 0.25 s (the attack: how hard a struck or plucked note sounds).
# Writes muse-dynamics.tsv into the studio's data folder ($SCORE_STUDIO_DATA), then measures registers.cms (five notes per
# instrument) into muse-registers.tsv, and connected.cms (single notes, runs and
# rolls) into muse-runs.tsv and muse-run-registers.tsv, each drum's stroke and
# each keyboard's, harp's and guitar's note into muse-hits.tsv, and hits.cms (patterns of
# strokes) into the accents and drum rolls of muse-runs.tsv. Set RENDER=0 to re-measure existing
# stems. keys.cms is a check only: see tools/calibrate/README.md (Keys).
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
. "$HERE/../env.sh"
ss_need "$APP_EXE" "$SC" "$MUSAN"
CAL=${CALIB_DIR:-$SS_HOME/calibrate}   # the stems; the tables go to $SCORE_STUDIO_DATA, where tools/theory reads them
mkdir -p "$CAL" "$SCORE_STUDIO_DATA"
[ "${RENDER:-1}" = 0 ] || "$SS_SKILL/tools/stems.sh" "$HERE/dynamics.cms" "$CAL/stems" 4 | grep -v " ok$" || true
OUT=$SCORE_STUDIO_DATA/muse-dynamics.tsv
printf "part\tinstrument\tdynamic\tloudness (LUFS)\tpeak (dBFS)\tcentroid (Hz)\tattack loudness (LUFS)\tattack centroid (Hz)\n" > "$OUT"
dyns=(ppp pp p mp mf f ff fff)
for wav in "$CAL"/stems/*.wav; do
  id=$(basename "$wav" .wav)
  inst=$(grep -oP "^part $id\s.*?inst=\"\K[^\"]+" "$HERE/dynamics.cms")
  paste <("$MUSAN" segments "$wav" 4 3 8 | tail -n +2) <("$MUSAN" segments "$wav" 4 0.25 8 | tail -n +2) |
  while IFS=$'\t' read -r k t l p c k2 t2 al ap ac; do
    printf "%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n" "$id" "$inst" "${dyns[$k]}" "$l" "$p" "$c" "$al" "$ac"
  done >> "$OUT"
done
echo "wrote $OUT"

# Registers: every pitched instrument on five notes across its range, at pp, mf and ff
# (registers.cms). The middle note is the one above, flagged "yes" in the reference column.
midi_of() { # c4 -> 60, bb1 -> 34, f#3 -> 54
  local l=${1:0:1} rest=${1:1} acc=0 sem=0
  case $l in c) sem=0;; d) sem=2;; e) sem=4;; f) sem=5;; g) sem=7;; a) sem=9;; b) sem=11;; esac
  while [[ $rest == [#b]* ]]; do
    if [[ ${rest:0:1} == "#" ]]; then acc=$((acc + 1)); else acc=$((acc - 1)); fi
    rest=${rest:1}
  done
  echo $(( (rest + 1) * 12 + sem + acc ))
}
[ "${RENDER:-1}" = 0 ] || "$SS_SKILL/tools/stems.sh" "$HERE/registers.cms" "$CAL/registers" 4 | grep -v " ok$" || true
ROUT=$SCORE_STUDIO_DATA/muse-registers.tsv
printf "part\tinstrument\tnote\tmidi\treference\tdynamic\tloudness (LUFS)\tpeak (dBFS)\tcentroid (Hz)\n" > "$ROUT"
for wav in "$CAL"/registers/*.wav; do
  id=$(basename "$wav" .wav)
  inst=$(grep -oP "^part $id\s.*?inst=\"\K[^\"]+" "$HERE/registers.cms")
  line=$(grep -P "^$id(\.1)?:" "$HERE/registers.cms" | head -n1)
  # each bar's dynamic and note, in order ("pp d3"); the middle note is bars 7-9
  mapfile -t marks < <(grep -oP '!\K(pp|mf|ff) [a-g][#b]*[0-9]' <<< "$line")
  main=${marks[6]#* }
  "$MUSAN" segments "$wav" 4 3 15 | tail -n +2 | while IFS=$'\t' read -r k t l p c; do
    read -r dyn note <<< "${marks[$k]}"
    ref=no
    [ "$note" = "$main" ] && ref=yes
    printf "%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n" "$id" "$inst" "$note" "$(midi_of "$note")" "$ref" "$dyn" "$l" "$p" "$c"
  done >> "$ROUT"
done
echo "wrote $ROUT"

# Runs and rolls (connected.cms, 70 bpm). Bars 1-36: at pp, p, mp, mf, f and ff, two single notes
# (bars 1-2 of each six), then a bar of quarters and a bar of halves that run together (bars 4-5);
# the timpani roll there instead. Bars 37-48 and 49-72: at mp and mf, runs that end in a note of
# 8, then 5, 6 and 7 beats. Bars 73-90: the runs again under a slur, three bars per dynamic. Each
# row is a technique's gain over a single note at that dynamic: a run (notes of up to four beats),
# a slurred run, a long note at the end of a run, or a roll.
[ "${RENDER:-1}" = 0 ] || "$SS_SKILL/tools/stems.sh" "$HERE/connected.cms" "$CAL/connected" 4 | grep -v " ok$" || true
COUT=$SCORE_STUDIO_DATA/muse-runs.tsv
printf "part\tinstrument\tdynamic\ttechnique\tsingle (LUFS)\tloudness (LUFS)\tgain (dB)\n" > "$COUT"
bar() { awk -v n="$1" 'BEGIN { printf "%.6f", n * 240 / 70 }'; } # the start of bar n+1, in seconds
# loudness of windows of a stem: wav, period, length, count, first start
win() { "$MUSAN" segments "$1" "$2" "$3" "$4" "$5" | tail -n +2 | cut -f3; }
# the energy mean of loudness values, one per line (silent windows left out)
emean() { awk '$1 > -100 { s += 10 ^ ($1 / 10); n++ } END { if (n) printf "%.1f", 10 * log(s / n) / log(10); else printf "-120.0" }'; }
for wav in "$CAL"/connected/*.wav; do
  id=$(basename "$wav" .wav)
  inst=$(grep -oP "^part $id\s.*?inst=\"\K[^\"]+" "$HERE/connected.cms")
  tech=run
  grep -qP "^$id:.*@3" "$HERE/connected.cms" && tech=roll
  k=0
  declare -A single=()
  for dyn in pp p mp mf f ff; do
    s=$(win "$wav" "$(bar 1)" 2.571429 2 "$(bar $((6 * k)))" | emean)
    r=$(win "$wav" "$(bar 1)" "$(bar 1)" 2 "$(bar $((6 * k + 3)))" | emean)
    single[$dyn]=$s
    printf "%s\t%s\t%s\t%s\t%s\t%s\t%s\n" "$id" "$inst" "$dyn" "$tech" "$s" "$r" "$(awk -v a="$r" -v b="$s" 'BEGIN { printf "%+.1f", a - b }')" >> "$COUT"
    k=$((k + 1))
  done
  [ "$tech" = run ] || continue
  k=0
  for dyn in pp p mp mf f ff; do
    r=$(win "$wav" "$(bar 1)" "$(bar 1)" 2 "$(bar $((72 + 3 * k)))" | emean)
    printf "%s\t%s\t%s\t%s\t%s\t%s\t%s\n" "$id" "$inst" "$dyn" "slur" "${single[$dyn]}" "$r" "$(awk -v a="$r" -v b="${single[$dyn]}" 'BEGIN { printf "%+.1f", a - b }')" >> "$COUT"
    k=$((k + 1))
  done
  k=0
  for dyn in mp mf; do
    l=$( { win "$wav" 100 "$(bar 2)" 1 "$(bar $((39 + 6 * k)))"
           for b in 0 3 6; do win "$wav" 100 "$(awk -v b="$b" 'BEGIN { printf "%.6f", (5 + b / 3) * 60 / 70 }')" 1 "$(bar $((49 + 12 * k + b)))"; done; } | emean)
    printf "%s\t%s\t%s\t%s\t%s\t%s\t%s\n" "$id" "$inst" "$dyn" "long" "${single[$dyn]}" "$l" "$(awk -v a="$l" -v b="${single[$dyn]}" 'BEGIN { printf "%+.1f", a - b }')" >> "$COUT"
    k=$((k + 1))
  done
done
echo "wrote $COUT"

# Runs (and rolls) across the range: bars 91-135 of connected.cms, at pp, mf and ff, the run of
# bars 4-5 (the timpani: a roll) on each of the five notes registers.cms measures. The middle
# note is the main table's, flagged "yes" in the reference column, as in muse-registers.tsv.
RROUT=$SCORE_STUDIO_DATA/muse-run-registers.tsv
printf "part\tinstrument\tnote\tmidi\treference\tdynamic\tloudness (LUFS)\ttechnique\n" > "$RROUT"
for wav in "$CAL"/connected/*.wav; do
  id=$(basename "$wav" .wav)
  inst=$(grep -oP "^part $id\s.*?inst=\"\K[^\"]+" "$HERE/connected.cms")
  tech=run
  grep -qP "^$id:.*@3" "$HERE/connected.cms" && tech=roll
  mapfile -t notes < <(grep -P "^$id(\.1)?:" "$HERE/registers.cms" | head -n1 | grep -oP '!pp \K[a-g][#b]*[0-9]')
  [ "${#notes[@]}" = 5 ] || continue
  d=0
  for dyn in pp mf ff; do
    for j in 0 1 2 3 4; do
      r=$(win "$wav" "$(bar 1)" "$(bar 1)" 2 "$(bar $((90 + 15 * d + 3 * j)))" | emean)
      ref=no
      [ "$j" = 2 ] && ref=yes
      printf "%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n" "$id" "$inst" "${notes[$j]}" "$(midi_of "${notes[$j]}")" "$ref" "$dyn" "$r" "$tech" >> "$RROUT"
    done
    d=$((d + 1))
  done
done
echo "wrote $RROUT"

# Hits: the sound of one note struck or plucked, from the dynamics stems above: its loudness in
# steps of 0.1 s over the 4 s from the note, at every dynamic. The drums (the bass drum, the
# tambourine, the taiko and the timpani) ring on whatever the note's written length; the piano,
# the celesta, the harp and the guitar are held for 3 s and then released. The piano and the harp
# sound a little before the beat, so their notes are read from 0.1 s before it. tools/theory places
# this sound where the note is struck.
HOUT=$SCORE_STUDIO_DATA/muse-hits.tsv
printf "part\tinstrument\tdynamic\ttime (s)\tloudness (LUFS)\n" > "$HOUT"
for id in $(grep -oP '^part \K\S+(?=\s.*sound=(drum|keyboard|pluck)\.)' "$HERE/dynamics.cms"); do
  wav=$CAL/stems/$id.wav
  [ -f "$wav" ] || continue
  inst=$(grep -oP "^part $id\s.*?inst=\"\K[^\"]+" "$HERE/dynamics.cms")
  pre=0
  grep -qP "^part $id\s.*sound=(keyboard|pluck)\." "$HERE/dynamics.cms" && pre=1
  for k in 0 1 2 3 4 5 6 7; do
    # 40 steps in all: the one after 3.8 s already holds the next note's early start
    if [ "$pre" = 1 ] && [ "$k" -gt 0 ]; then
      win "$wav" 0.1 0.1 40 "$(awk -v k="$k" 'BEGIN { printf "%.1f", 4 * k - 0.1 }')"
    elif [ "$pre" = 1 ]; then
      echo -120.0; win "$wav" 0.1 0.1 39 0
    else
      win "$wav" 0.1 0.1 40 $((4 * k))
    fi | awk -v id="$id" -v inst="$inst" -v dyn="${dyns[$k]}" -v pre="$pre" '{ printf "%s\t%s\t%s\t%.1f\t%s\n", id, inst, dyn, (NR - 1 - pre) / 10, $1 }' >> "$HOUT"
  done
done
echo "wrote $HOUT"

# Patterns of hits (hits.cms): each pattern is a section, measured as `musan balance` measures a
# piece. Accented quarters against plain ones give the accent's gain; a roll against the main
# table's single stroke gives the roll's (the timpani's comes from connected.cms above).
[ "${RENDER:-1}" = 0 ] || "$SS_SKILL/tools/stems.sh" "$HERE/hits.cms" "$CAL/hits" 4 | grep -v " ok$" || true
TMP=$(mktemp -d)
"$SC" "$HERE/hits.cms" -o "$TMP/hits.musicxml" > /dev/null 2>&1
ids=$(grep -oP '^part \K\S+' "$HERE/hits.cms")
"$MUSAN" balance "$TMP/hits.sections.tsv" $(for i in $ids; do echo "$CAL/hits/$i.wav:0"; done) |
  sed -n '/^while each stem plays/,$p' | tail -n +3 | while read -r id cells; do
    inst=$(grep -oP "^part $id\s.*?inst=\"\K[^\"]+" "$HERE/hits.cms")
    read -ra c <<< "$cells"
    # the columns: pp, mf and ff, seven patterns each (halves quarters eighths sixteenths accents short rolls)
    for k in 0 1 2; do
      dyn=$(echo "pp mf ff" | cut -d' ' -f$((k + 1)))
      q=${c[$((7 * k + 1))]%%/*}; a=${c[$((7 * k + 4))]%%/*}; r=${c[$((7 * k + 6))]%%/*}
      printf "%s\t%s\t%s\t%s\t%s\t%s\t%s\n" "$id" "$inst" "$dyn" "accent" "$q" "$a" "$(awk -v a="$a" -v b="$q" 'BEGIN { printf "%+.1f", a - b }')" >> "$COUT"
      [ "$id" = timp ] && continue
      s=$(awk -F'\t' -v id="$id" -v d="$dyn" '$1 == id && $3 == d { print $4 }' "$OUT")
      printf "%s\t%s\t%s\t%s\t%s\t%s\t%s\n" "$id" "$inst" "$dyn" "roll" "$s" "$r" "$(awk -v a="$r" -v b="$s" 'BEGIN { printf "%+.1f", a - b }')" >> "$COUT"
    done
  done
rm -rf "$TMP"
echo "added accents and drum rolls to $COUT"
