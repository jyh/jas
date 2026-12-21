#!/usr/bin/env python3
# PORTED (row 297, 2026-12-20) from saltbench scripts/push_range_test.py's prose-lean cases (saltbench #534, row 292 there; the
#   main/master scenarios from row 300 there). This repo's delta ranges are driven by pick_scan_range.sh's self-test; this file drives
#   only the prose-lean job's --base, the one member of that class outside the picker.
"""Drive the prose-lean job's `--base` on a pull_request-shaped checkout, with decoys.

The step passes `--base <ref>` to check_prose_lean.py on a pull_request: the commit the baseline and ledgers may only shrink against.
Spelled `origin/<base_ref>`, a TAG or a local HEAD named origin/<base_ref> outranks the remote-tracking ref and chooses that commit
(kent's F4 on saltbench #533). The step's run block is cut from the workflow by its name, its expressions replaced (event
pull_request, base_ref the default branch), and run under `bash -e` (the runner's shell) on a scratch merge of a PR head into the base
tip, with python and python3 stubbed to log their arguments. The --base it passes must resolve to refs/remotes/origin/<base>. Every
case runs for a default branch named main and one named master.

usage: python3 scripts/prose_base_test.py [workflow]   (rc 0 all pass, 1 a case failed, 2 the step could not be found)
"""
import os, re, shutil, subprocess, sys, tempfile

WF = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".github", "workflows", "scrub.yml")
PROSE_STEP = "every prose claim about a machine-checked result is read against its Lean statement"


def block(path, D):
    lines = open(path, encoding="utf-8").read().split("\n")
    out = []
    for i, l in enumerate(lines):
        if l.strip() == f"- name: {PROSE_STEP}":
            ind = len(l) - len(l.lstrip())
            j = i + 1
            while j < len(lines) and not lines[j].strip().startswith("run: |"):
                j += 1
            k = j + 1; body = []
            while k < len(lines) and (not lines[k].strip() or len(lines[k]) - len(lines[k].lstrip()) > ind + 2):
                body.append(lines[k]); k += 1
            bi = min(len(b) - len(b.lstrip()) for b in body if b.strip())
            text = "\n".join(b[bi:] if b.strip() else "" for b in body)
            out.append(text.replace("${{ github.event_name }}", "pull_request").replace("${{ github.base_ref }}", D))
    return out


def git(cwd, *a, inp=None):
    return subprocess.run(["git", *a], cwd=cwd, capture_output=True, text=True, encoding="utf-8", check=True, input=inp).stdout.strip()


def commit(cwd, msg, fname, text):
    with open(os.path.join(cwd, fname), "w", encoding="utf-8", newline="") as f:
        f.write(text + "\n")
    git(cwd, "add", fname); git(cwd, "commit", "-q", "-m", msg)
    return git(cwd, "rev-parse", "HEAD")


def scenario(D):
    pb = block(WF, D)
    if len(pb) != 1:
        print(f"FAIL: found {len(pb)} '{PROSE_STEP}' run block(s) in {WF}; want one")
        return 2
    td = tempfile.mkdtemp(prefix="prose-base-")
    os.environ.update(GIT_AUTHOR_NAME="t", GIT_AUTHOR_EMAIL="t@example.invalid", GIT_COMMITTER_NAME="t",
                      GIT_COMMITTER_EMAIL="t@example.invalid", GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_NOSYSTEM="1",
                      GIT_CEILING_DIRECTORIES=td)
    stub = os.path.join(td, "bin"); os.makedirs(stub)
    for py in ("python", "python3"):
        with open(os.path.join(stub, py), "w", encoding="utf-8", newline="") as f:
            f.write('#!/bin/bash\nprintf "%s\\n" "$*" >> "$PYLOG"\nexit 0\n')
        os.chmod(os.path.join(stub, py), 0o755)
    try:
        bare = os.path.join(td, "origin.git"); w = os.path.join(td, "w")
        git(td, "init", "-q", "--bare", "-b", D, bare)
        git(td, "clone", "-q", bare, w)
        git(w, "checkout", "-q", "-b", D)
        commit(w, "c1", "base.txt", "base"); git(w, "push", "-q", "origin", D)
        git(w, "checkout", "-q", "-b", "feat")
        commit(w, "f1", "feat.txt", "f1"); f2 = commit(w, "f2", "feat.txt", "f2")
        git(w, "checkout", "-q", D); m1 = commit(w, "m1", "main.txt", "mainline"); git(w, "push", "-q", "origin", D)
        git(w, "fetch", "-q", "origin")
        # a pull_request run checks out a merge of the PR head into the base tip, first parent the base; no local default branch
        git(w, "checkout", "-q", "--detach", m1); git(w, "merge", "-q", "--no-ff", "--no-edit", f2); PM = git(w, "rev-parse", "HEAD")
        git(w, "branch", "-q", "-D", D)
        want_mb = git(w, "rev-parse", f"refs/remotes/origin/{D}")
        T, B = "tag", "branch"
        fails = 0
        for label, decoy in (("the prose-lean --base, no decoy (control)", None),
                             (f"F4 the prose-lean --base, a tag named origin/{D} on the PR head", (T, f2)),
                             (f"F4 the prose-lean --base, a local head named origin/{D} at the PR head", (B, f2))):
            git(w, "checkout", "-q", "--detach", PM)
            if decoy: git(w, decoy[0], f"origin/{D}", decoy[1])
            log = os.path.join(td, "py.log")
            if os.path.exists(log): os.remove(log)
            e = dict(os.environ, PYLOG=log, PATH=stub + ":" + os.environ["PATH"])
            # a child bash sources $BASH_ENV (on a workstation it can put a real python ahead of the stub); the runner's shell has neither
            e.pop("BASH_ENV", None); e.pop("ENV", None)
            r = subprocess.run(["bash", "-e", "-c", pb[0]], cwd=w, env=e, capture_output=True, text=True, encoding="utf-8")
            bases = re.findall(r"--base (\S+)", open(log, encoding="utf-8").read()) if os.path.exists(log) else []
            res = subprocess.run(["git", "rev-parse", "--verify", "--quiet", bases[0] + "^{commit}"], cwd=w,
                                 capture_output=True, text=True, encoding="utf-8").stdout.strip() if len(bases) == 1 else ""
            got = f"rc{r.returncode}:{('refs/remotes/origin/' + D) if res == want_mb else (res[:12] or 'unresolved')}"
            if decoy: git(w, decoy[0], "-d" if decoy[0] == T else "-D", f"origin/{D}")
            ok = got == f"rc0:refs/remotes/origin/{D}"
            fails += not ok
            print(f"  {'PASS' if ok else 'FAIL'} [{D}] {label}: want [rc0:refs/remotes/origin/{D}] got [{got}]")
        print(f"prose_base_test [{D}]: {3 - fails} passed, {fails} failed")
        return 1 if fails else 0
    finally:
        shutil.rmtree(td, ignore_errors=True)


def main():
    rcs = [scenario(D) for D in ("main", "master")]
    return 2 if 2 in rcs else (1 if 1 in rcs else 0)


if __name__ == "__main__":
    sys.exit(main())
