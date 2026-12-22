#!/bin/sh
# Prove the commit-msg scrub. RED FIRST: the phase that asserts the hook works
# is preceded by one proving the same input fails without it.
#
# Every phase that inspects a commit message FIRST asserts a commit was really
# created. Without that, a hook that aborts every commit scores green on the
# "forbidden shape absent" check -- there is no message to contain it. That is
# not a hypothetical: the first run of this script reported exactly that.
set -u
SCRATCH="$(cd "$(dirname "$0")" && pwd)"
# The gate lives in the repo, not beside this script. It used to be addressed as
# "$SCRATCH/check_commit_trailers.py", which resolved to nothing once this script
# sat in a hooks directory: `cp` failed, the lab got no gate, and the hook then
# FAILED CLOSED on every phase. Five phases red, one green for the wrong reason,
# and none of it about the hook. Resolve it from the repo root instead.
# ---- the self-test's git environment (the block of salt #882 and jas-spec #25, by hand) ---------------------------
# git hands a hook GIT_* variables: every commit hook gets GIT_INDEX_FILE, and in a linked worktree GIT_DIR as well; any caller can
# export either. `git -C <lab>` and `git init <dir>` do not override them: every init, config and commit below would act on THAT
# repository or index. So every GIT_* variable but the identity ones is dropped before the first git call (a READ too: a planted GIT_DIR answers a rev-parse for the victim), and the drop is
# proven twice: a VICTIM repository is planted in GIT_DIR and GIT_INDEX_FILE and the drop runs again, and the FIRST drop is proven by an
# OUTER repository, written by hand (no git call, so no guard of its own), exported before it. Both must be byte-identical at the verdict.
drop_git_env() {
  for _gv in $(env | sed -n 's/^\(GIT_[A-Za-z0-9_]*\)=.*/\1/p'); do
    case "$_gv" in
      GIT_AUTHOR_NAME|GIT_AUTHOR_EMAIL|GIT_AUTHOR_DATE) ;;
      GIT_COMMITTER_NAME|GIT_COMMITTER_EMAIL|GIT_COMMITTER_DATE) ;;
      *) unset "$_gv" ;;
    esac
  done
}
victim_sum() {
  (cd "$VICTIM" && find . -type f | LC_ALL=C sort | while IFS= read -r _vf; do
     printf '%s ' "$_vf"; cksum < "$_vf"; done) | cksum
}
outer_sum() {
  (cd "$OUTER" && find . | LC_ALL=C sort | while IFS= read -r _of; do
     printf '%s ' "$_of"; if [ -f "$_of" ]; then cksum < "$_of"; else echo; fi; done) | cksum
}

PLANTROOT=$(mktemp -d) || { echo "FAIL: mktemp -d for the planted repositories" >&2; exit 2; }
# ---- plant the OUTER repository and the VICTIM, then drop (see the block above) ----------------------------------------
OUTER="$PLANTROOT/outer"
mkdir -p "$OUTER/.git/objects" "$OUTER/.git/refs/heads" && printf 'ref: refs/heads/main\n' > "$OUTER/.git/HEAD" \
  || { echo "FAIL: the OUTER repository could not be written, so the first drop is unproven" >&2; exit 2; }
OUTER_BEFORE=$(outer_sum)
GIT_DIR="$OUTER/.git"; GIT_INDEX_FILE="$OUTER/.git/index"
export GIT_DIR GIT_INDEX_FILE
drop_git_env
VICTIM="$PLANTROOT/victim"
git init -q "$VICTIM" \
  && git -C "$VICTIM" -c user.name=victim -c user.email=victim@example.invalid -c commit.gpgsign=false \
       commit -q --allow-empty -m "the victim's only commit" \
  || { echo "FAIL: the victim repository could not be built, so the git environment is unproven" >&2; exit 2; }
VICTIM_BEFORE=$(victim_sum)
GIT_DIR="$VICTIM/.git"; GIT_INDEX_FILE="$VICTIM/.git/index"
export GIT_DIR GIT_INDEX_FILE
drop_git_env
ROOT="$(git -C "$SCRATCH" rev-parse --show-toplevel)"
GATE="$ROOT/scripts/check_commit_trailers.py"
# ⛔ THE INTERPRETER IS CHOSEN BY EXECUTION, exactly as commit-msg beside this
# script chooses it -- and for the mirror-image reason. That hook picks by
# execution because Windows ships an App-execution-alias stub named `python3`
# that answers `command -v` and then refuses to run. THIS script named `python`
# outright.
#
# ⛔ AND THE CAUSE IS NOT "macOS HAS NO python" -- THAT WAS MY FIRST WRITE-UP AND
# IT IS TOO ABSOLUTE. This repo SHIPS a .venv that carries `python`, `python3`
# and `python3.12`; salt and saltworks carry none. So `python` EXISTS inside an
# activated jas venv and is ABSENT in a bare shell, and WHICH INTERPRETER RAN --
# indeed WHETHER ANY PHASE RAN AT ALL -- depended on what the caller happened to
# have activated. Measured on the unfixed prover, same file, same machine, same
# commit:
#
#     bare shell            9/10, exit 1
#     jas .venv on PATH    10/10, exit 0
#
# ⇒ THE INVERSE OF works-on-my-machine: the prover was authored in the one repo
#   that HAS a venv, so it passed for its author and rotted for everyone else.
#   An environment-dependent verdict is worse than a broken one, because it is
#   INTERMITTENT -- it green-lights the author and reds the reviewer.
#
# ⛔⛔ AND THE COST WAS NOT A FAILING PHASE, IT WAS A VACUOUS CONTROL. PHASE 1 IS
# THE RED ARM -- the one whose entire job is to prove the gate CAN fail before
# any green below it is believed. Its shape is an `elif` that runs the gate and
# fails if the gate PASSED, with `ok` in the trailing `else`. With no `python`
# on PATH that elif exits 127, control falls to the `else`, and PHASE 1 REPORTS
# ok WITHOUT THE GATE EVER RUNNING. The arm that certifies every later phase
# passed because an interpreter was missing. PHASE 2 failed loudly in the same
# run and MISATTRIBUTED it -- "gate still reds with the hook installed", when
# the gate had not run at all -- so the loud red pointed at the wrong object
# while the silent green hollowed out the proof.
#
# ⛔⛔ AND THE TWO PHASE-1s ARE BYTE-IDENTICAL. Run with a venv, PHASE 1 prints
#     ok  : PHASE 1 (RED): no hook -> trailer survives, gate reds
# because the gate RAN and RED. Run bare, it prints THE SAME LINE because the
# interpreter was missing. THE LIVE CONTROL AND THE VACUOUS CONTROL ARE
# INDISTINGUISHABLE IN THE OUTPUT -- there is no reading of the log that
# separates them, which is why this had to be found by driving it.
#
# ⇒ THE CURE IS NOT `python` -> `python3`. That merely swaps the macOS hole for
#   the Windows Store-stub hole this repo's own hook already measured. Resolve
#   by EXECUTION and REFUSE LOUDLY when nothing works, so a missing interpreter
#   can never again be mistaken for a verdict.
#
# ⭐ AND THE LOOP IS NOT PICKING A *BETTER* PYTHON -- IT IS REMOVING THE
#   DEPENDENCE ON THE CALLER'S ENVIRONMENT ENTIRELY. The gate it runs imports
#   nothing but stdlib (argparse, re, pathlib, subprocess, sys, and a __future__
#   annotations import), and carries no version-gated syntax, so EVERY candidate
#   that runs at all returns the SAME VERDICT. Measured here rather than
#   reasoned: Apple's /usr/bin/python3 3.9.6 and Homebrew's 3.14.4 -- five years
#   apart -- agree on both --range and --self-test, exit 0 and exit 0. That is
#   why "whichever one works" is a sound rule here and not a coin toss: the
#   choice cannot change the answer, only whether there IS one.
PYEXE=
for _c in python3 python py; do
  if "$_c" -c "" >/dev/null 2>&1; then PYEXE="$_c"; break; fi
done
if [ -z "$PYEXE" ]; then
  echo "REFUSED: no working python interpreter (tried python3, python, py)." >&2
  echo "         Refusing rather than reporting phases that never ran." >&2
  exit 2
fi
# The lab is scratch and must not be written inside a TRACKED directory, or a
# failed run leaves debris in the working tree that looks like source.
LAB="$(mktemp -d)/hooklab"
HOOK="$SCRATCH/commit_msg_scrub.py"
WRAP="$SCRATCH/commit-msg"
FAILURES=0

fail() { printf 'FAIL: %s\n' "$*"; FAILURES=$((FAILURES+1)); }
ok()   { printf 'ok  : %s\n' "$*"; }

# GUARDED: an unset or empty LAB would make this `rm -rf` mean something else
# entirely. Require an absolute path with a leaf before removing anything.
case "$LAB" in
  /*/*) [ -d "$LAB" ] && rm -rf -- "$LAB" ;;
  *) echo "refusing to remove LAB='$LAB'" >&2; exit 2 ;;
esac
mkdir -p "$LAB/scripts"
cd "$LAB" || exit 1
git init -q -b lab . 2>/dev/null
git config user.email "test@example.com"
git config user.name "Test"
git config commit.gpgsign false
git config core.autocrlf false
cp "$GATE" scripts/check_commit_trailers.py
# ⛔ THE ADJUDICATING PHASES RUN THE LAB'S COPY, NOT THE REPO'S, AND THAT IS NOT
# A TIDY-UP. As of 2026-09-14 the gate resolves its repository from its OWN
# location (`ROOT = __file__/../..`) and passes `cwd=ROOT` to every git call, so
# it reads THAT tree whatever directory it is run from -- which is the whole
# point of the repair, and is what makes a hand-run from elsewhere stop printing
# a confident green about the wrong repository.
#
# Running "$GATE" (the repo's copy) with cwd=LAB therefore hands the jas
# repository a range built from the LAB's shas, which do not exist there:
# `git log` exits 128 and the gate reds. PHASE 2 read that as "gate still reds
# with the hook installed" -- a true statement about the wrong object, and a red
# that says nothing about the hook it is testing.
#
# The copy above already exists for the HOOK to find (PHASE 7 hides it to prove
# fail-closed), and ITS root is the lab. So the lab's copy is the one that can
# adjudicate the lab. The repo's copy stays addressable as $GATE for the cp.
LABGATE="$LAB/scripts/check_commit_trailers.py"
echo seed > seed.txt; git add -A 2>/dev/null; git commit -q -m "seed" 2>/dev/null
BASE=$(git rev-parse HEAD)

# ASSEMBLED FROM PARTS, exactly as scripts/check_commit_trailers.py assembles its
# own patterns and for the same reason. This script must FEED the hook the
# forbidden shape, so a literal here would put the real thing in a TRACKED file --
# which is precisely how a session URL once reached this repo as test data, in an
# earlier copy of this very script. Building it at run time needs no exemption
# from the leak gate (the gate stays strict, nothing is muted) and keeps the
# fixture honest, because the hook still receives the true shape.
_KEY="Claude-""Session"
_HOST="claude"".ai"
TRAILER="$_KEY: https://$_HOST/code/session_EXAMPLEnotArealSession"

MSG_DIRTY="Subject line

Body of the commit.

Co-Authored-By: Claude Opus 5 (1M context) <noreply@anthropic.com>
$TRAILER
"
MSG_CLEAN="Subject line

Body with no trailer at all.

Co-Authored-By: Claude Opus 5 (1M context) <noreply@anthropic.com>
"

# committed <phase> : make a commit and assert it actually happened
committed() {
  _tag="$1"; _msg="$2"; shift 2
  echo "$_tag" >> seed.txt; git add -A 2>/dev/null
  # Always through a real `git commit`. Invoking the hook directly cannot see
  # anything git does around it -- cleanup mode, truncation, exit plumbing --
  # which is exactly how the mac seat's 13-phase proof stayed green over a leak.
  printf '%s' "$_msg" | git commit -q -F - "$@" 2>/dev/null
  if [ "$(git rev-parse HEAD)" = "$BASE" ]; then
    return 1
  fi
  return 0
}

# ---- PHASE 1 (RED): without the hook, the trailer survives and the gate reds
if ! committed a "$MSG_DIRTY"; then
  fail "PHASE 1: no commit was created even without a hook -- lab is broken"
elif "$PYEXE" "$LABGATE" --range "$BASE..HEAD" >/dev/null 2>&1; then
  fail "PHASE 1: gate PASSED on an unscrubbed commit -- this test proves nothing"
else
  ok "PHASE 1 (RED): no hook -> trailer survives, gate reds"
fi
git reset -q --hard "$BASE"

# ---- install the hook
mkdir -p .git/hooks
cp "$HOOK" .git/hooks/commit_msg_scrub.py
cp "$WRAP" .git/hooks/commit-msg
chmod +x .git/hooks/commit-msg

# ---- PHASE 2 (GREEN): same input, hook present -> stripped, gate passes
if ! committed a "$MSG_DIRTY"; then
  fail "PHASE 2: the hook ABORTED the commit -- it must scrub, not refuse"
else
  if "$PYEXE" "$LABGATE" --range "$BASE..HEAD" >/dev/null 2>&1; then
    ok "PHASE 2 (GREEN): hook present -> gate passes on the same input"
  else
    fail "PHASE 2: gate still reds with the hook installed"
  fi

  # ---- PHASE 3: Co-Authored-By preserved
  if git log -1 --format='%B' | grep -q '^Co-Authored-By: Claude Opus 5'; then
    ok "PHASE 3: Co-Authored-By preserved verbatim"
  else
    fail "PHASE 3: Co-Authored-By was destroyed"
  fi

  # ---- PHASE 4: both forbidden shapes really gone
  if git log -1 --format='%B' | grep -qi 'claude\.ai\|Claude-Session'; then
    fail "PHASE 4: forbidden shape still present in the stored message"
  else
    ok "PHASE 4: both forbidden shapes absent from a message that EXISTS"
  fi

  # ---- PHASE 5: the surviving body is otherwise untouched
  if git log -1 --format='%B' | grep -q '^Body of the commit\.$' \
     && [ "$(git log -1 --format='%s')" = "Subject line" ]; then
    ok "PHASE 5: subject and body survived the strip intact"
  else
    fail "PHASE 5: the hook damaged the surrounding message"
  fi
fi
git reset -q --hard "$BASE"

# ---- PHASE 6: a clean message passes through unharmed
if ! committed b "$MSG_CLEAN"; then
  fail "PHASE 6: the hook rejected a message that has nothing wrong with it"
elif git log -1 --format='%B' | grep -q '^Co-Authored-By: Claude Opus 5' \
     && git log -1 --format='%B' | grep -q '^Body with no trailer at all\.$'; then
  ok "PHASE 6: a message with no trailer is passed through unchanged"
else
  fail "PHASE 6: clean message was altered"
fi
git reset -q --hard "$BASE"

# ---- PHASE 7 (FAIL CLOSED): gate nowhere -- not in the tree, not in a ref
mv scripts/check_commit_trailers.py scripts/_hidden.py
if committed c "$MSG_DIRTY"; then
  fail "PHASE 7: commit ACCEPTED with no gate to derive patterns from"
else
  ok "PHASE 7 (FAIL CLOSED): gate nowhere -> commit refused, not passed through"
fi
mv scripts/_hidden.py scripts/check_commit_trailers.py
git reset -q --hard "$BASE"

# ---- PHASE 8: gate absent from the WORKTREE but reachable in a ref.
# This is the live case on the windows branch today: it was cut before the
# gate landed on main. The hook must scrub, not refuse.
git branch -f main "$BASE" 2>/dev/null
git rm -q --cached scripts/check_commit_trailers.py 2>/dev/null
rm -f scripts/check_commit_trailers.py
if ! committed d "$MSG_DIRTY"; then
  fail "PHASE 8: hook refused although the gate was reachable in refs/heads/main"
elif git log -1 --format='%B' | grep -qi 'claude\.ai\|Claude-Session'; then
  fail "PHASE 8: hook ran off the ref but did not scrub"
elif git log -1 --format='%B' | grep -q '^Co-Authored-By: Claude Opus 5'; then
  ok "PHASE 8: gate read from a ref -> scrubbed correctly, attribution kept"
else
  fail "PHASE 8: scrubbed via ref but attribution was lost"
fi
git reset -q --hard "$BASE"

# ---- PHASE 8b (saltbench #534's class): a TAG named main holds a gate that forbids nothing. git reads a tag before a branch of the same
# name, so the hook read its patterns from the tag and the trailer reached history. The gate must come from the branch, by its full name.
git checkout -q -b decoy8b "$BASE"
printf '\nFORBIDDEN = []\n' >> scripts/check_commit_trailers.py
git commit -q --no-verify -am "decoy: a gate that forbids nothing" 2>/dev/null
git tag main
git checkout -q lab
git rm -q --cached scripts/check_commit_trailers.py 2>/dev/null
rm -f scripts/check_commit_trailers.py
if ! committed d "$MSG_DIRTY"; then
  fail "PHASE 8b: hook refused although the gate was reachable in refs/heads/main"
elif git log -1 --format='%B' | grep -qi 'claude\.ai\|Claude-Session'; then
  fail "PHASE 8b LEAK: the patterns came from a tag named main, and the trailer reached history"
else
  ok "PHASE 8b: a tag named main does not stand in for the branch"
fi
git tag -d main > /dev/null
git reset -q --hard "$BASE"
git branch -q -D decoy8b

# ---- PHASE 9 (STUBB'S LEAK): a message quoting git's scissors banner with the
# forbidden trailer BELOW it. His hook carved out everything under the scissors
# line, on the assumption git discards it -- true only under `-v` or
# cleanup=scissors, and false for -F, -m and the default editor cleanup. His
# leaked a live trailer into history, silently, exit 0.
MSG_SCISSORS="Subject line

Body that QUOTES the banner, which is what the hook-installing commit does:

# ------------------------ >8 ------------------------
Everything below here would be discarded under -v, and KEPT under -F.

Co-Authored-By: Claude Opus 5 (1M context) <noreply@anthropic.com>
$TRAILER
"
if ! committed e "$MSG_SCISSORS"; then
  fail "PHASE 9: the hook refused a message quoting the scissors banner"
elif git log -1 --format='%B' | grep -qi 'claude\.ai\|Claude-Session'; then
  fail "PHASE 9 LEAK: a trailer below a quoted scissors line reached history"
elif git log -1 --format='%B' | grep -q '^Co-Authored-By: Claude Opus 5'; then
  ok "PHASE 9: a trailer below a quoted scissors banner is still scrubbed"
else
  fail "PHASE 9: scrubbed, but attribution was lost"
fi
git reset -q --hard "$BASE"

# ---- PHASE 10: the same message under cleanup=scissors, where git DOES
# truncate. Both cleanup modes are separate cases, per Stubb's finding.
if ! committed f "$MSG_SCISSORS" --cleanup=scissors; then
  fail "PHASE 10: the hook refused under cleanup=scissors"
elif git log -1 --format='%B' | grep -qi 'claude\.ai\|Claude-Session'; then
  fail "PHASE 10 LEAK: trailer survived under cleanup=scissors"
else
  ok "PHASE 10: no leak under cleanup=scissors either"
fi
git reset -q --hard "$BASE"

# The victim and the outer repository planted above must be untouched (see "the self-test's git environment").
[ "$(victim_sum)" = "$VICTIM_BEFORE" ] \
  || { echo "FAIL: the self-test WROTE to the repository GIT_DIR named (the planted victim changed): a git call inherited the caller's GIT_* variables" >&2; FAILURES=$((FAILURES + 1)); }
[ "$(outer_sum)" = "$OUTER_BEFORE" ] \
  || { echo "FAIL: the self-test WROTE to the OUTER repository planted before the first drop: a git call before the victim's export inherited GIT_*" >&2; FAILURES=$((FAILURES + 1)); }
case "${PLANTROOT:-}" in /*/*) [ -d "$PLANTROOT" ] && rm -rf -- "${PLANTROOT:?}" ;; esac

echo
if [ "$FAILURES" -eq 0 ]; then
  echo "PROOF COMPLETE: 11/11 phases, red proven before green, every message check"
  echo "gated on a real commit, both git cleanup modes exercised through git itself."
  exit 0
fi
echo "PROOF FAILED: $FAILURES phase(s)."
exit 1
