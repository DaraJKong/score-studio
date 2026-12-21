#!/usr/bin/env bash
# MuseScore for the studio's scripts. MuseScore 4 needs an X display even to convert a file (it ignores
# QT_QPA_PLATFORM=offscreen and fails without X), and a shell started by an app often has no DISPLAY although the
# desktop has one. So: use DISPLAY when it is set; else borrow the desktop session's DISPLAY (and XAUTHORITY) from
# the systemd user manager; else run inside xvfb-run, when it is installed (a machine without a desktop).
# The executable is $MUSESCORE, or the copy that scripts/setup.sh unpacked.
SS_HOME=${SCORE_STUDIO_HOME:-${XDG_DATA_HOME:-$HOME/.local/share}/score-studio}
exe=${MUSESCORE:-$SS_HOME/musescore/AppRun}
if [ -z "${DISPLAY:-}" ] && command -v systemctl >/dev/null; then
  envs=$(systemctl --user show-environment 2>/dev/null)
  d=$(printf '%s\n' "$envs" | sed -n 's/^DISPLAY=//p')
  x=$(printf '%s\n' "$envs" | sed -n 's/^XAUTHORITY=//p')
  [ -n "$d" ] && export DISPLAY="$d"
  [ -n "$d" ] && [ -n "$x" ] && export XAUTHORITY="$x"
fi
if [ -z "${DISPLAY:-}" ]; then
  command -v xvfb-run >/dev/null && exec xvfb-run -a "$exe" "$@"
  echo "mscore.sh: MuseScore needs an X display: none is set, none was found in the desktop session, and xvfb-run is not installed" >&2
  exit 1
fi
exec "$exe" "$@"
