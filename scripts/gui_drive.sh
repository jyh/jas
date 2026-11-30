#!/bin/sh
# GUIEYES — drive the live Rust/Dioxus app and assert VISUAL facts.
#
# The conductor entry point. It brings up whatever the checks need (a wasm dev
# server, a fresh headless Chrome per check), runs them, and exits NONZERO on
# the first failing check, so it can gate a wave.
#
# USAGE
#   ./scripts/gui_drive.sh                          # all checks
#   ./scripts/gui_drive.sh --list                   # what can be checked
#   ./scripts/gui_drive.sh --check chain_visible    # one check
#   ./scripts/gui_drive.sh --shot-dir /tmp/eyes     # keep evidence PNGs
#   ./scripts/gui_drive.sh --headed                 # watch it happen
#   ./scripts/gui_drive.sh --regress dead_sweep     # prove the sweep bites
#
# ENVIRONMENT
#   PORT=8097      dev-server port (a private default, so a running
#                  ./dxserve.sh on :8080 is never disturbed)
#   CDP_PORT=9333  DevTools port for the driver
#   PYTHON=...     interpreter override; otherwise the first of this tree's
#                  .venv, the MAIN worktree's .venv, or python3 that actually
#                  imports websocket-client is used (preflighted; exit 3 if none)
#   JAS_CHROME=... Chrome/Chromium binary (default: /Applications/Google
#                  Chrome.app/...); preflighted, exit 2 if not executable
#   KEEP_SERVE=1   leave the dev server running after the run
#   A server already on PORT is reused only if its cwd is THIS tree's
#   jas_dioxus; from any other tree it is REFUSED, exit 2 (row 351).
#
# REQUIREMENTS: Google Chrome, `dx`, and websocket-client. NO macOS
# Screen-Recording or Accessibility grant is needed — everything goes through
# the DevTools protocol — so this runs unattended and on an unprivileged host.
# It is CI-READY (gates on exit code, no display or grant needed) but no CI
# lane is wired yet.
#
# WHAT IT DOES NOT DO: judge FEEL. See GUI_EYES.md §Limits.
set -e

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
PORT="${PORT:-8097}"
CDP_PORT="${CDP_PORT:-9333}"
URL="http://localhost:$PORT"
STARTED_SERVE=0

# Resolve a Python that actually has `websocket-client`, rather than silently
# falling through to a bare `python3` that may lack it (the old chain did, and
# a missing dep then surfaced as an opaque ImportError mid-check). Candidates,
# in order: an explicit $PYTHON; this tree's .venv; the MAIN worktree's .venv
# (so a `git worktree` checkout, whose $ROOT/.venv does not exist, still finds
# the shared venv); then python3. The MAIN root is derived from the common git
# dir so it is correct whether ROOT is the primary checkout or a linked worktree.
GITCOMMON="$(cd "$ROOT" && git rev-parse --git-common-dir 2>/dev/null || true)"
case "$GITCOMMON" in
  "") MAIN_ROOT="$ROOT" ;;
  /*) MAIN_ROOT="$(cd "$(dirname "$GITCOMMON")" && pwd)" ;;
  *)  MAIN_ROOT="$(cd "$ROOT/$(dirname "$GITCOMMON")" && pwd)" ;;
esac
PYTHON_ENV="${PYTHON:-}"   # honour an explicit override first (documented above)
PYTHON=""
for cand in "$PYTHON_ENV" "$ROOT/.venv/bin/python" \
            "$MAIN_ROOT/.venv/bin/python" python3; do
  [ -n "$cand" ] || continue
  if command -v "$cand" >/dev/null 2>&1 \
     && "$cand" -c 'import websocket' >/dev/null 2>&1; then
    PYTHON="$cand"; break
  fi
done
if [ -z "$PYTHON" ]; then
  echo "gui_drive: no Python with 'websocket-client' found. Tried:" >&2
  echo "  \$PYTHON, $ROOT/.venv/bin/python, $MAIN_ROOT/.venv/bin/python, python3" >&2
  echo "  Install it (pip install websocket-client) or point \$PYTHON at a venv"
  echo "  that has it." >&2
  exit 3
fi

# Fail fast and legibly if the browser the probe drives is missing, instead of
# a bare FileNotFoundError deep inside the first check.
# --list and --help answer from static tables and never touch the app, so they
# must not pay for a wasm build. MEASURED 2026-08-04: `--list` on a cold tree
# blocked ~5 minutes behind `dx serve` (24s build plus the poll) to print nine
# lines it already had in hand — and the driver's own help advertises it as the
# cheap way to see what can be checked.
for _a in "$@"; do
  case "$_a" in
    --list|--help|-h)
      exec "$PYTHON" "$ROOT/scripts/gui_checks.py" "$@" ;;
  esac
done

CHROME_BIN="${JAS_CHROME:-/Applications/Google Chrome.app/Contents/MacOS/Google Chrome}"
if [ ! -x "$CHROME_BIN" ]; then
  echo "gui_drive: Chrome not executable at '$CHROME_BIN'." >&2
  echo "  Set \$JAS_CHROME to your Chrome/Chromium binary." >&2
  exit 2
fi

# THE SERVER THIS RUN STARTS, THIS RUN STOPS, BY ITS PID (row 351). The trap is
# installed BEFORE the start, so a server that never comes up is stopped too.
# Until 2026-11-30 the checks ran by `exec`, which replaces this shell, so the
# EXIT trap never ran and EVERY started server outlived its run. The next run
# on the port then found it answering and reused it, whatever tree it had been
# built from: a check run from one checkout read another checkout's code.
SERVE_PIDFILE="${TMPDIR:-/tmp}/guieyes-dx-$PORT.pid"
cleanup() {
  if [ "$STARTED_SERVE" = 1 ] && [ -z "$KEEP_SERVE" ] && [ -s "${SERVE_PIDFILE:?}" ]; then
    kill "$(cat "${SERVE_PIDFILE:?}")" 2>/dev/null || true
    rm -f "${SERVE_PIDFILE:?}"
  fi
}
trap cleanup EXIT INT TERM

# A SERVER THIS RUN DID NOT START IS REUSED ONLY IF IT SERVES THIS TREE: its
# working directory must be this tree's jas_dioxus. One that answers from any
# other directory, or whose directory cannot be read, is REFUSED: its build is
# not this tree's code, so every verdict would be about another tree.
THIS_TREE="$(cd "$ROOT/jas_dioxus" && pwd -P)"
if curl -s -o /dev/null "$URL"; then
  LISTENER="$(lsof -nP -iTCP:"$PORT" -sTCP:LISTEN -t 2>/dev/null | head -1)"
  LCWD=""
  [ -n "$LISTENER" ] && LCWD="$(lsof -a -p "$LISTENER" -d cwd -Fn 2>/dev/null | sed -n 's/^n//p' | head -1)"
  if [ -z "$LCWD" ] || [ "$LCWD" != "$THIS_TREE" ]; then
    echo "gui_drive: REFUSED: something already serves $URL (pid ${LISTENER:-unknown}, cwd '${LCWD:-unreadable}')," >&2
    echo "  and it is not this tree's jas_dioxus ($THIS_TREE). Its build is not this tree's code." >&2
    echo "  Stop it (kill ${LISTENER:-<pid>}) or pick another PORT." >&2
    exit 2
  fi
  echo "gui_drive: reusing the server already on :$PORT (pid $LISTENER; it serves this tree)"
else
  command -v dx >/dev/null 2>&1 || {
    echo "gui_drive: 'dx' not on PATH and nothing serving $URL" >&2; exit 2; }
  echo "gui_drive: starting dx serve (web) on :$PORT ..."
  STARTED_SERVE=1
  # `$!` must be dx's own pid: `cd X && nohup dx … &` backgrounds the whole
  # `&&` list as a subshell, whose pid is gone by the time the trap reads it.
  ( cd "$ROOT/jas_dioxus" || exit 2
    nohup dx serve --platform web --port "$PORT" \
       >"/tmp/guieyes-dx-$PORT.log" 2>&1 &
    echo $! >"${SERVE_PIDFILE:?}" )
  printf "gui_drive: waiting for %s " "$URL"
  i=0
  while [ "$i" -lt 300 ]; do
    curl -s -o /dev/null "$URL" && break
    printf "."; sleep 1; i=$((i + 1))
  done
  echo
  curl -s -o /dev/null "$URL" || {
    echo "gui_drive: dev server never came up; see /tmp/guieyes-dx-$PORT.log" >&2
    exit 2; }
fi


echo "gui_drive: $("$PYTHON" -V 2>&1) driving $URL via CDP :$CDP_PORT"
# NOT `exec`: the EXIT trap above must run when the checks end (row 351).
rc=0
"$PYTHON" "$ROOT/scripts/gui_checks.py" \
  --serve-port "$PORT" --cdp-port "$CDP_PORT" "$@" || rc=$?
exit "$rc"
