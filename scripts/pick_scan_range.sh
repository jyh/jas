#!/bin/sh
# PICK THE DELTA RANGE for the firewall and trailer gates. Prints the range on
# stdout; every diagnostic goes to stderr so `RANGE=$(pick_scan_range.sh)` is safe.
#
# ⛔ WHY THIS IS A FILE AND NOT TWO YAML BLOCKS. It was two, and they had
# DIVERGED: the 2026-08-25 hardening (a reachable before-sha, the merge-base
# degeneracy) landed in scrub.yml and NOT in test.yml's Windows lane, which
# still asked only "is BEFORE non-empty" and would die with git exit 128 on the
# rewritten-history case its sibling had already been taught. A fix that lands
# in one of two copies looks landed in review and is absent where it is needed.
#
# ⛔⛔ AND BOTH COPIES ASKED THE WRONG QUESTION. `git cat-file -e BEFORE` tests
# whether the object EXISTS. The question is whether BEFORE IS AN ANCESTOR OF
# HEAD -- "what is new since BEFORE" has no answer otherwise. They are different
# questions, and the gap between them is not exotic: split a stacked PR, force-
# push the lower branch, and the removed commits STILL EXIST because the upper
# branch holds them. cat-file says yes, the range resolves, and it is EMPTY --
# so the gate fail-closes and reds on clean content. Measured on jas 08/26 by
# doing exactly that; the previous arm's own comment ("commits that no longer
# exist") describes only the orphaning force-push, and the code implemented only
# that one. It fails CLOSED, which is the safe direction and still wrong: a
# guaranteed red on a routine branch split teaches its reader to wave past it,
# and that is how the real one gets waved past too.
#
# usage:  BEFORE=<sha-or-empty> pick_scan_range.sh
#         pick_scan_range.sh --self-test
set -u

pick() {
  # $1 = BEFORE (may be empty). Prints RANGE, or exits 1 having said why.
  _b="${1:-}"
  # ⛔ THE GUARD IS `--is-ancestor` ALONE, AND THAT IS A MUTATION-DRIVEN
  # CORRECTION TO MY OWN FIRST CUT. I wrote `cat-file -e && --is-ancestor`, and
  # the mutant that DELETES the cat-file half SURVIVED: --is-ancestor already
  # fails on a sha this checkout does not have, so cat-file gated nothing. A
  # condition that reads as a guard and changes no verdict is the shape this
  # whole lane exists to kill, and writing one into the fix took twenty minutes.
  # cat-file survives BELOW, where it does real work: telling the two force-push
  # shapes apart in the message. That use is driven by the message arms.
  if [ -n "$_b" ] \
     && [ "$_b" != "0000000000000000000000000000000000000000" ] \
     && git merge-base --is-ancestor "$_b" HEAD 2>/dev/null \
     && [ "$_b" != "$(git rev-parse HEAD)" ]; then
    # ⛔ A PUSH THAT MERGES THE DEFAULT BRANCH IN (row 280's siblings; found on saltbench #270, 2026-12-20): BEFORE..HEAD
    #   then holds the mainline's own commits, scanned when they landed, and saltbench's delta gate re-flagged lines its
    #   ratchets accept (1,132 commits, three accepted lines). When the merge-base with origin/main is NOT under BEFORE, this
    #   push brought the mainline in, and what is new is what the branch adds over it. The self-test's r4 arms drive it.
    _mb=$(git merge-base refs/remotes/origin/main HEAD 2>/dev/null || true)
    if [ -n "$_mb" ] && [ "$_mb" != "$(git rev-parse HEAD)" ] \
       && ! git merge-base --is-ancestor "$_mb" "$_b" 2>/dev/null; then
      echo "this push brought origin/main in ($_mb is not under BEFORE): scanning what the branch adds over it" >&2
      printf '%s..HEAD\n' "$_mb"
      return 0
    fi
    printf '%s..HEAD\n' "$_b"
    return 0
  fi
  if [ -n "$_b" ] && [ "$_b" != "0000000000000000000000000000000000000000" ]; then
    if git cat-file -e "$_b^{commit}" 2>/dev/null; then
      echo "BEFORE is not an ancestor of HEAD (history was rewritten under this" >&2
      echo "  branch; the removed commits survive elsewhere). Its range would be" >&2
      echo "  EMPTY, which this gate treats as fatal. Falling back." >&2
    else
      echo "BEFORE names commits not in this checkout (history rewritten)." >&2
    fi
  fi
  # The remote-tracking ref by its FULL name (saltbench #532, #533): a tag or local head named origin/main outranks it.
  if git rev-parse --verify refs/remotes/origin/main >/dev/null 2>&1; then
    _mb=$(git merge-base refs/remotes/origin/main HEAD 2>/dev/null || true)
    if [ -n "$_mb" ] && [ "$_mb" != "$(git rev-parse HEAD)" ]; then
      echo "scanning this branch's own delta against origin/main" >&2
      printf '%s..HEAD\n' "$_mb"
      return 0
    fi
    echo "merge-base(origin/main, HEAD) IS HEAD -- the default branch was" >&2
    echo "  rewritten, so the branch-delta arm degenerates to empty." >&2
  fi
  if git rev-parse --verify HEAD~1 >/dev/null 2>&1; then
    echo "DECLARED PARTIAL COVERAGE: tip commit ONLY -- a stated limit, not a" >&2
    echo "  clean scan." >&2
    printf 'HEAD~1..HEAD\n'
    return 0
  fi
  echo "FAIL: cannot determine a delta range. Refusing to guess." >&2
  return 1
}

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

self_test() {
  fails=0
  tmp=$(mktemp -d) || return 1
  trap 'rm -rf -- "${tmp:?}"' EXIT   # every way out, the early ones too
  here=$(pwd)
# ---- plant the OUTER repository and the VICTIM, then drop (see the block above) ----------------------------------------
OUTER="$tmp/outer"
mkdir -p "$OUTER/.git/objects" "$OUTER/.git/refs/heads" && printf 'ref: refs/heads/main\n' > "$OUTER/.git/HEAD" \
  || { echo "FAIL: the OUTER repository could not be written, so the first drop is unproven" >&2; return 1; }
OUTER_BEFORE=$(outer_sum)
GIT_DIR="$OUTER/.git"; GIT_INDEX_FILE="$OUTER/.git/index"
export GIT_DIR GIT_INDEX_FILE
drop_git_env
VICTIM="$tmp/victim"
git init -q "$VICTIM" \
  && git -C "$VICTIM" -c user.name=victim -c user.email=victim@example.invalid -c commit.gpgsign=false \
       commit -q --allow-empty -m "the victim's only commit" \
  || { echo "FAIL: the victim repository could not be built, so the git environment is unproven" >&2; return 1; }
VICTIM_BEFORE=$(victim_sum)
GIT_DIR="$VICTIM/.git"; GIT_INDEX_FILE="$VICTIM/.git/index"
export GIT_DIR GIT_INDEX_FILE
drop_git_env
  # ⚠️ EVERY ARM ALSO ASSERTS ITS RANGE NAMES >= N COMMITS -- AND THIS CHECK IS
  # NOT INDEPENDENTLY DRIVEN, WHICH IS SAID HERE RATHER THAN LEFT TO LOOK LIKE
  # COVERAGE. Given that each arm already pins the exact range STRING, the count
  # is redundant: a mutant deleting it SURVIVES. It is kept for the one class the
  # string check cannot see -- an EXPECTATION that is itself wrong and empty --
  # and a two-point mutant (pick emits HEAD..HEAD, the expectation edited to
  # agree) is caught by it. But that mutant is also caught by a neighbouring arm,
  # so the isolated kill was NOT demonstrated. Belt-and-braces, declared as such.
  arm() { # $1 label  $2 BEFORE  $3 expected-range-expr  $4 min-commits
    got=$(pick "$2" 2>/dev/null) || got="<FAIL>"
    want="$3"
    if [ "$got" != "$want" ]; then
      echo "SELF-TEST FAIL: $1 -- want '$want', got '$got'" >&2
      fails=$((fails + 1))
      return
    fi
    if [ "$4" -gt 0 ]; then
      n=$(git rev-list --count "$got" 2>/dev/null || echo 0)
      if [ "$n" -lt "$4" ]; then
        echo "SELF-TEST FAIL: $1 -- range '$got' names $n commits, want >= $4" >&2
        fails=$((fails + 1))
      fi
    fi
  }

  # A repo with origin/main, a feature branch, and a rewritten lower branch.
  r="$tmp/r"
  git init -q -b main "$r"
  cd "$r" || return 1
  git config user.email s@t; git config user.name selftest; git config commit.gpgsign false
  echo a > f; git add -A; git commit -qm c1
  BASE=$(git rev-parse HEAD)
  git update-ref refs/remotes/origin/main "$BASE"
  echo b > f; git add -A; git commit -qm c2
  ONE=$(git rev-parse HEAD)
  echo c > f; git add -A; git commit -qm c3
  TWO=$(git rev-parse HEAD)

  arm "a normal push: BEFORE is an ancestor"        "$ONE"  "$ONE..HEAD"  1
  arm "empty BEFORE falls to the branch delta"      ""      "$BASE..HEAD" 2
  arm "all-zero BEFORE (new branch)"                "0000000000000000000000000000000000000000" "$BASE..HEAD" 2
  arm "unreachable BEFORE (orphaning rewrite)"      "deadbeefdeadbeefdeadbeefdeadbeefdeadbeef" "$BASE..HEAD" 2
  # A NO-OP PUSH (BEFORE IS HEAD: a re-run, or a push of nothing new) must not scan HEAD..HEAD, an empty range the gates
  # read as a false red; it takes the branch delta, as salt's inline copy does with its `!= HEAD` clause.
  arm "a no-op push (BEFORE IS HEAD) takes the branch delta, not an empty range" "$TWO" "$BASE..HEAD" 2

  # ⛔ THE ARM THIS FILE WAS WRITTEN FOR. Keep the removed commit alive on
  # another ref -- a split stacked PR -- then rewind this branch. cat-file still
  # says the object exists; it is no longer an ancestor.
  git branch keepalive "$TWO"
  git reset -q --hard "$ONE"
  arm "force-push, removed commit ALIVE on another ref" "$TWO" "$BASE..HEAD" 1
  # and the naive test really would have chosen an empty range here
  if git cat-file -e "$TWO^{commit}" 2>/dev/null; then
    n=$(git rev-list --count "$TWO..HEAD" 2>/dev/null || echo 0)
    if [ "$n" -ne 0 ]; then
      echo "SELF-TEST FAIL: the fixture does not reproduce the empty range" >&2
      fails=$((fails + 1))
    fi
  else
    echo "SELF-TEST FAIL: fixture's removed commit should still exist" >&2
    fails=$((fails + 1))
  fi

  # ⛔ AND THE TWO FORCE-PUSH SHAPES MUST BE TOLD APART IN THE MESSAGE -- the
  # only remaining job of cat-file. Undriven, it would be a decoy in its turn.
  msg_alive=$(pick "$TWO" 2>&1 >/dev/null)
  case "$msg_alive" in
    *"not an ancestor"*) : ;;
    *) echo "SELF-TEST FAIL: a surviving-but-rewound BEFORE must say 'not an ancestor'" >&2
       fails=$((fails + 1)) ;;
  esac
  msg_dead=$(pick "deadbeefdeadbeefdeadbeefdeadbeefdeadbeef" 2>&1 >/dev/null)
  case "$msg_dead" in
    *"not in this checkout"*) : ;;
    *) echo "SELF-TEST FAIL: an unreachable BEFORE must say 'not in this checkout'" >&2
       fails=$((fails + 1)) ;;
  esac
  if [ "$msg_alive" = "$msg_dead" ]; then
    echo "SELF-TEST FAIL: the two force-push shapes produce the same message" >&2
    fails=$((fails + 1))
  fi

  # merge-base degeneracy: origin/main ahead of nothing, HEAD == merge-base
  r2="$tmp/r2"; git init -q -b main "$r2"; cd "$r2" || return 1
  git config user.email s@t; git config user.name selftest; git config commit.gpgsign false
  echo a > f; git add -A; git commit -qm c1
  echo b > f; git add -A; git commit -qm c2
  git update-ref refs/remotes/origin/main "$(git rev-parse HEAD)"
  arm "merge-base IS HEAD -> tip-only, not empty"   ""      "HEAD~1..HEAD" 1
  # An ordinary push to main itself: origin/main IS HEAD, so the merge-in test must not fire (its range would be EMPTY).
  arm "an ordinary push to main keeps BEFORE (origin/main IS HEAD)" "$(git rev-parse HEAD~1)" "$(git rev-parse HEAD~1)..HEAD" 1
  arm "a no-op push to main (BEFORE IS HEAD) scans the tip, not nothing" "$(git rev-parse HEAD)" "HEAD~1..HEAD" 1

  # nothing usable at all: one commit, no origin/main
  r3="$tmp/r3"; git init -q -b main "$r3"; cd "$r3" || return 1
  git config user.email s@t; git config user.name selftest; git config commit.gpgsign false
  echo a > f; git add -A; git commit -qm only
  arm "no BEFORE, no origin/main, no HEAD~1 -> FAIL" "" "<FAIL>" 0

  # ⛔ A PUSH THAT MERGES THE DEFAULT BRANCH IN (row 280's siblings, 2026-12-20; found on saltbench #270). A branch cut at
  # c1 (f1, f2), origin/main moved on (m1), the branch merged it (M), then one more commit (f3). BEFORE=f2 is an ancestor of
  # M, and BEFORE..HEAD holds m1: a commit the mainline scanned when it landed, whose lines its ratchets may accept. What
  # the push adds is what the branch adds over origin/main: m1..HEAD.
  r4="$tmp/r4"; git init -q -b main "$r4"; cd "$r4" || return 1
  git config user.email s@t; git config user.name selftest; git config commit.gpgsign false
  echo a > f; git add -A; git commit -qm c1; C1=$(git rev-parse HEAD)
  git checkout -q -b feat
  echo b > g; git add -A; git commit -qm f1; F1=$(git rev-parse HEAD)
  echo c > g; git add -A; git commit -qm f2; F2=$(git rev-parse HEAD)
  git checkout -q main
  echo m > h; git add -A; git commit -qm m1; M1=$(git rev-parse HEAD)
  git update-ref refs/remotes/origin/main "$M1"
  git checkout -q feat; git merge -q --no-edit main; MRG=$(git rev-parse HEAD)
  echo d > g; git add -A; git commit -qm f3
  git checkout -q --detach "$MRG"
  arm "a push that merges origin/main in scans what the branch adds"  "$F2"  "$M1..HEAD"  3
  git checkout -q feat
  arm "the push after that merge keeps BEFORE (control)"              "$MRG" "$MRG..HEAD" 1
  # A tag or local head NAMED origin/main outranks refs/remotes/origin/main in rev-parse and merge-base (saltbench #532,
  # #533): it must choose neither the first arm's merge-in test nor the branch delta.
  git checkout -q --detach "$F2"
  git tag origin/main "$F1"
  arm "a tag named origin/main on the push's first new commit (BEFORE c1)" "$C1" "$C1..HEAD" 2
  arm "a tag named origin/main on the first commit (empty BEFORE)"         ""    "$C1..HEAD" 2
  git tag -d origin/main >/dev/null
  git tag origin/main "$F2"
  arm "a tag named origin/main on the head (empty BEFORE): the branch delta, not the tip" "" "$C1..HEAD" 2
  git tag -d origin/main >/dev/null
  git branch origin/main "$F2"
  arm "a local head named origin/main at the head (empty BEFORE)"          ""    "$C1..HEAD" 2
  git branch -q -D origin/main

  # The victim and the outer repository planted above must be untouched (see "the self-test's git environment").
  [ "$(victim_sum)" = "$VICTIM_BEFORE" ] \
    || { echo "FAIL: the self-test WROTE to the repository GIT_DIR named (the planted victim changed): a git call inherited the caller's GIT_* variables" >&2; fails=$((fails + 1)); }
  [ "$(outer_sum)" = "$OUTER_BEFORE" ] \
    || { echo "FAIL: the self-test WROTE to the OUTER repository planted before the first drop: a git call before the victim's export inherited GIT_*" >&2; fails=$((fails + 1)); }
  cd "$here" || return 1
  if [ "$fails" -ne 0 ]; then
    echo "pick_scan_range SELF-TEST: $fails failure(s)" >&2
    return 1
  fi
  echo "pick_scan_range SELF-TEST: OK (19 arms; the ancestry arm keeps the removed"
  echo "  commit alive on another ref, which is the case cat-file cannot see;"
  echo "  every arm asserts its range names at least one commit)"
  return 0
}

if [ "${1:-}" = "--self-test" ]; then
  self_test
  exit $?
fi
pick "${BEFORE:-}"
