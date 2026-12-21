# Sourced by the studio's scripts: where the installed studio is. scripts/setup.sh puts it there.
#   SCORE_STUDIO_HOME   the install folder (default: $XDG_DATA_HOME/score-studio, or ~/.local/share/score-studio)
#   SCORE_STUDIO_DATA   the data folder tools/theory reads (default: $SCORE_STUDIO_HOME/data)
#   MUSESCORE           another MuseScore 4 executable to use instead of the one setup unpacked
SS_SKILL=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
SS_HOME=${SCORE_STUDIO_HOME:-${XDG_DATA_HOME:-$HOME/.local/share}/score-studio}
export SCORE_STUDIO_DATA=${SCORE_STUDIO_DATA:-$SS_HOME/data}
APP=$SS_SKILL/tools/mscore.sh      # runs $MUSESCORE or the unpacked copy, with an X display found for it
APP_EXE=${MUSESCORE:-$SS_HOME/musescore/AppRun}
SC=$SS_HOME/bin/scorec
MUSAN=$SS_HOME/bin/musan
THEORY=$SS_HOME/bin/theory
ss_need() {   # <file>...: stop with a clear message when a part of the studio is not installed
  local f
  for f in "$@"; do
    [ -x "$f" ] || { echo "score-studio: $f is missing. Run $SS_SKILL/scripts/setup.sh first." >&2; exit 1; }
  done
}
