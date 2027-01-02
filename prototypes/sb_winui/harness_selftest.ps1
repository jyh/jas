# harness_selftest.ps1 -- exercise the harness's ROW READERS against real row
# text, with no app, no desktop and no Windows session.
#
# WHY THIS EXISTS.
#
# Every gate this harness had before today proved that its scripts PARSE. A
# parser is a statement about syntax; it has never read a row. Measured on kenai
# 2026-09-04 (the second harness run, on main f2da1654): the sitting died at run
# 2 of 8 because `Get-SbField <row> 'scale'` matched INSIDE the shell wave's new
# `composition-scale=1.5x1.5` field and returned `1.5x1.5`, which threw on the
# `[double]` cast. Seven scripts parsed. The gate was green. The sitting was
# dead from its second launch onward, and every run after it was lost.
#
# ⛔ THE READERS ARE PURE FUNCTIONS OVER STRINGS. That is the whole argument for
# this file: they need no window, no scheduled task and no session 1, so the one
# thing about this harness that CAN be tested without a desktop is exactly the
# thing that broke. It runs anywhere PowerShell runs, CI included.
#
# It asserts nothing about behaviour, about the app, or about any measurement.
# It is a test of PURE READERS over strings and over parsed documents, and it
# must never be read as more.
#
# ⭐ IT GREW A SECOND HALF ON THE SECOND SITTING'S RULINGS, and the reason is
# the same one twice. The chooser that picks the gesture's target was measured
# WRONG on the box -- it aimed at the largest filled shape while the app selects
# the topmost one over that point -- and it could not have had an arm, because it
# lived in `verify_window.ps1`, which cannot run without a Windows desktop. It
# lives in `harness_common.ps1` now, with the document readers around it, and
# the arms below drive it with no app, no window and no session.
#
#   powershell -File harness_selftest.ps1        # exit 0 = every case held

[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'harness_common.ps1')

$pass = 0
$fail = 0
$cases = @()

function Test-Case([string]$Name, [scriptblock]$Actual, $Expected) {
    # ⛔ A THROW IS A RESULT, NOT A CRASH. The defect this file was written for
    # was a THROW, so a case that dies must be recorded as a failing case and
    # the rest must still run -- otherwise the first regression hides every one
    # after it, which is precisely what happened to the sitting.
    $got = $null
    $threw = $null
    try { $got = & $Actual } catch { $threw = $_.Exception.Message }

    $ok = $false
    if ($null -ne $threw) { $ok = $false }
    elseif ($null -eq $Expected) { $ok = ($null -eq $got) }
    else { $ok = ("$got" -eq "$Expected") }

    if ($ok) {
        $script:pass++
        $script:cases += ("  ok  : {0} -- {1}" -f $Name, $(if ($null -eq $got) { '$null' } else { $got }))
    } else {
        $script:fail++
        $shown = if ($null -ne $threw) { "THREW: $threw" }
                 elseif ($null -eq $got) { '$null' }
                 else { $got }
        $script:cases += ("  FAIL: {0} -- expected '{1}', got {2}" -f
                          $Name, $(if ($null -eq $Expected) { '$null' } else { $Expected }), $shown)
    }
}

# ⛔ AND A FIXTURE LINE MUST NOT ABORT THE FILE EITHER. `Test-Case` catches a
# throw because "a throw is a result, not a crash" -- but the SCRIPT-LEVEL lines
# that BUILD the fixtures did not, and this file's own red-first run proved it:
# at the sha carrying these cases without their readers, the run died on
# `$aPrimePattern = Get-SbRowPattern ...` with `The term 'Get-SbRowPattern' is
# not recognized`, printed NOT ONE case, and produced a receipt with one bit in
# it. The law was written for the assertions and not for their setup, which is
# exactly where the next reader will be missing.
#
# A fixture that cannot be built becomes `$null`, every case that reads it fails
# BY NAME, and the file still enumerates.
function Get-SbFixture([scriptblock]$Block) {
    try { return (& $Block) } catch { return $null }
}

# ---------------------------------------------------------------------------
# The rows. VERBATIM, off kenai's sb-runs.log at main f2da1654 -- not invented.
# ---------------------------------------------------------------------------
$startupRow = "02:02:14`tSB_MODE=(default:offscreen)`tSB_SIZE=(window)`tSB_FRAMES=(default:60)`t" +
    "STARTUP dpi-awareness=DPI_AWARENESS_PER_MONITOR_AWARE dpi-for-window=144 " +
    "composition-scale=1.5x1.5 client-dips=1905x953 surface-request=2858x1429 " +
    "ui-tid=0 render-tid=0 paint-tid=0 present-tid=0 render-has-dispatcher=true"

$pointerRow = "02:03:01`tRUSTOK POINTER press=1 move=7 release=1 dup-frames=5 raised=12 selected=1 doc=HELD loads(shell)=1 " +
    "point=(37.00,23.00) surface=2856x1464 scale=1.5 " +
    "ui-tid=2 render-tid=4 paint-tid=4 present-tid=4 render-has-dispatcher=false"

$squeezeRow = "02:04:11`tSQUEEZE delivered 2856x8 (requested height 0; min-height policy=8) " +
    "policy=Refuse ui-tid=2 render-tid=4 paint-tid=4 present-tid=4"

# ---------------------------------------------------------------------------
# ⛔ THE CASE THIS FILE WAS WRITTEN FOR
# ---------------------------------------------------------------------------
#
# `scale` is a SUFFIX of `composition-scale`, and the rows are whitespace-
# separated, so a field name is only a field name at the start of a token. The
# first two cases are the regression; the third is the POSITIVE CONTROL that
# proves the reader still reads the field it is supposed to read -- without it,
# a reader that returned $null for everything would pass the first two.
Test-Case 'scale= is not read out of the middle of composition-scale=' { Get-SbField $startupRow 'scale' } $null
Test-Case 'composition-scale= is read whole' { Get-SbField $startupRow 'composition-scale' } '1.5x1.5'
Test-Case 'CONTROL: a bare scale= is still read' { Get-SbField $pointerRow 'scale' } '1.5'

# ⚠️ THE LIMITATION, PINNED AS A CASE RATHER THAN CLAIMED AWAY. The anchor fixes
# a name matched INSIDE a longer field; it does NOT disambiguate two fields of
# the same name, and the `SQUEEZE delivered` row has exactly that -- `min-height
# policy=<m>` and `policy=<decision>`, both token-initial. `Get-SbField` returns
# the FIRST, which is the clamp and not the decision. That is why PR #115 reads
# it with its own `) policy=` pattern. This case exists so the next reader meets
# the limitation here instead of in a run.
Test-Case 'LIMITATION: policy= on the squeeze row reads the CLAMP, not the decision' { Get-SbField $squeezeRow 'policy' } '8)'

# ---------------------------------------------------------------------------
# The readers that were always correct -- kept so the anchor cannot silently
# break them. Every one of these passed BEFORE the repair.
# ---------------------------------------------------------------------------
Test-Case 'a first field on the row' { Get-SbField $startupRow 'dpi-awareness' } 'DPI_AWARENESS_PER_MONITOR_AWARE'
Test-Case 'a numeric field' { Get-SbField $startupRow 'dpi-for-window' } '144'
Test-Case 'a field after a tab' { Get-SbField $startupRow 'SB_MODE' } '(default:offscreen)'
Test-Case 'the last field on the row' { Get-SbField $startupRow 'render-has-dispatcher' } 'true'
Test-Case 'paint-tid is not confused with paint' { Get-SbField $startupRow 'paint-tid' } '0'
Test-Case 'an absent field reads $null' { Get-SbField $startupRow 'mutation' } $null
Test-Case 'an empty row reads $null' { Get-SbField '' 'scale' } $null
Test-Case 'move= on the pointer row' { Get-SbField $pointerRow 'move' } '7'
Test-Case 'doc= on the pointer row' { Get-SbField $pointerRow 'doc' } 'HELD'
Test-Case 'surface= is not read out of surface-request=' { Get-SbField $startupRow 'surface' } $null
Test-Case 'surface-request= is read whole' { Get-SbField $startupRow 'surface-request' } '2858x1429'

# Get-SbPoint carries the same unanchored name and the same exposure.
Test-Case 'Get-SbPoint reads a point' { (Get-SbPoint $pointerRow 'point').X } '37'
Test-Case 'Get-SbPoint on an absent name' { Get-SbPoint $pointerRow 'nosuch' } $null

# Get-SbSteadyMean: the space before `first=` is load-bearing (`paint first=`
# must not match inside `paint+copy first=`). This one was already anchored by
# construction; the case is here because it is the same class.
$benchRow = "RUSTOK BENCHMARK frames=60 paint first=2.10ms steady-mean=1.05ms min=1.0ms max=1.2ms n=59+1 | " +
    "paint+copy first=3.58ms steady-mean=1.32ms min=1.02ms max=1.66ms n=59+1 | " +
    "present first=0.82ms steady-mean=4.67ms min=0.09ms max=5.26ms n=59+1"
Test-Case 'paint steady-mean is not paint+copy''s' { Get-SbSteadyMean $benchRow 'paint' } '1.05'
Test-Case 'paint+copy steady-mean' { Get-SbSteadyMean $benchRow 'paint+copy' } '1.32'
Test-Case 'present steady-mean' { Get-SbSteadyMean $benchRow 'present' } '4.67'

# ---------------------------------------------------------------------------
# Resolve-SbScale's ROW SELECTOR is the other half of the same defect: an
# unanchored selector picks the STARTUP row, and the reader then has nothing to
# read on it. Both halves are asserted, because fixing either alone leaves a
# wrong answer -- a silent fallback to 1.0 instead of a throw.
#
# THE PATTERN IS BUILT BY THE FUNCTION THE HARNESS ITSELF CALLS, not typed out
# here: a test that asserts against its own copy of a string proves only that
# the author can type it twice.
# ---------------------------------------------------------------------------
$scaleSelector = Get-SbFieldPattern 'scale' '[0-9.]+'
Test-Case 'the scale row selector skips the STARTUP row' { if ($startupRow -match $scaleSelector) { 'MATCHED' } else { 'skipped' } } 'skipped'
Test-Case 'CONTROL: the scale row selector still picks a POINTER row' { if ($pointerRow -match $scaleSelector) { 'MATCHED' } else { 'skipped' } } 'MATCHED'

# ---------------------------------------------------------------------------
# ⛔ THE SECOND DEFECT OF THE SAME RUN, AND IT IS A CULTURE BUG.
#
# `verify_window.ps1` dispatches the liveness sampler through a scheduled task as
#     powershell.exe -File sample_liveness.ps1 -ProcessId <n> -At 2,5,10 -Out <p>
# and `-File` passes every argument as a LITERAL STRING -- it does not parse
# PowerShell array syntax. So `[int[]]` binding coerces the single string
# "2,5,10", and in an en-US console the comma is the DIGIT GROUP SEPARATOR:
# the result is the single integer 2510. Measured on kenai 2026-09-04: the
# sampler's own receipt printed `at=2510s`, it slept toward t=2510 s (41.8 min),
# wrote ZERO of 3 samples, and left a 42-minute orphan process behind on every
# stall run. O3.3 and O3.C1 both read NOT RUN -- the instrument went from
# VACUOUS (session 0) to SILENT, which is a different failure and not a smaller
# one.
#
# ⚠️ AND IT IS CULTURE-DEPENDENT, which is why it is pinned here rather than
# fixed and forgotten: under a culture whose group separator is not a comma the
# same string THROWS instead of quietly becoming 2510. Neither reading is a
# sample. The parser below takes a string and never a typed array, so the
# binding cannot make this decision at all.
Test-Case 'the sample list parses from a -File literal' { (ConvertTo-SbIntList '2,5,10') -join '|' } '2|5|10'
Test-Case 'CONTROL: this is what [int[]] binding did instead' { ([int[]]'2,5,10') -join '|' } '2510'
Test-Case 'a single time still parses as a list of one' { (ConvertTo-SbIntList '7') -join '|' } '7'
Test-Case 'spaces and empty entries are tolerated' { (ConvertTo-SbIntList ' 2 , ,5 ') -join '|' } '2|5'
Test-Case 'an unparseable entry is refused, not silently dropped' { try { ConvertTo-SbIntList '2,x,5'; 'NO THROW' } catch { 'refused' } } 'refused'

# ===========================================================================
# THE SECOND SITTING'S RULINGS -- one arm per repaired reader
# ===========================================================================
#
# ⛔ EVERY CASE BELOW WAS SEEN RED FIRST, AND THE RED ARM IS THE OLD BEHAVIOUR
# ITSELF rather than a planted mutant: this block was pushed ALONE, on top of the
# harness as it stood, before any repair landed. The functions it drives either
# did not exist (a throw, which `Test-Case` records as a failing case, which is
# why it catches throws at all) or returned the answer the box measured wrong.
# The PR body carries both shas.

# ---------------------------------------------------------------------------
# F-A -- THE SUBJECT OF O3.1/O3.2 IS THE ROWS THE RENDER THREAD WROTE
# ---------------------------------------------------------------------------
#
# 8 of the second sitting's 11 FAILs were ONE ROW, once per run. `STARTUP` is
# written at first layout on the UI thread, before the render thread exists, so
# its tid tail was zeros and `render-has-dispatcher=true` described the XAML
# thread. The shell prints `n/a` there now; the harness reads only rows whose
# `render-tid` is a NON-ZERO INTEGER, which excludes both shapes.
$startupNaRow = "02:02:14`tSB_MODE=(default:offscreen)`tSB_SIZE=(window)`tSB_FRAMES=(default:60)`t" +
    "STARTUP dpi-awareness=DPI_AWARENESS_PER_MONITOR_AWARE dpi-for-window=144 " +
    "composition-scale=1.5x1.5 client-dips=1905x953 surface-request=2858x1429 " +
    "ui-tid=1 render-tid=n/a paint-tid=n/a present-tid=n/a render-has-dispatcher=n/a"

# A row the render thread DID write, reporting a dispatcher on itself: the shape
# O3.2 exists to convict. It must still red once STARTUP stops being counted.
$repaintDispRow = "02:03:00`tRUSTOK REPAINT events_total=3 distinct_sizes=1 arrivals=none frames=1 " +
    "cause=resize resizes-in-drain=1 surface=2858x1429 paint=1.90ms present=0.51ms occluded=0 " +
    "loads(shell)=1 ui-tid=2 render-tid=4 paint-tid=4 present-tid=4 render-has-dispatcher=true"

Test-Case 'F-A: a STARTUP row with an n/a tail is not a row the render thread wrote' { Test-SbRenderThreadRow $startupNaRow } 'False'
Test-Case 'F-A: the PRE-REPAIR STARTUP row (render-tid=0) is excluded by the same predicate' { Test-SbRenderThreadRow $startupRow } 'False'
Test-Case 'CONTROL: a POINTER row IS a row the render thread wrote' { Test-SbRenderThreadRow $pointerRow } 'True'

# ⛔ THE TWO HALVES TOGETHER, WHICH IS THE RULING. Over one three-row set:
# STARTUP is excluded, and a REPAINT row reporting a dispatcher STILL REDS. A
# case that only proved the exclusion could be satisfied by a predicate that
# excluded everything.
$o3Rows = @($startupNaRow, $repaintDispRow, $pointerRow)
Test-Case 'F-A: O3.2 examines 2 of the 3 rows (STARTUP is not one of them)' {
    @($o3Rows | Where-Object { Test-SbRenderThreadRow $_ }).Count } '2'
Test-Case 'F-A: and O3.2 still reds on the REPAINT row that reports a dispatcher' {
    @($o3Rows | Where-Object { Test-SbRenderThreadRow $_ } |
      Where-Object { (Get-SbField $_ 'render-has-dispatcher') -ne 'false' }).Count } '1'

# ---------------------------------------------------------------------------
# THE BENCHMARK ROW'S SURFACE -- O2.2's BAND SOURCE
# ---------------------------------------------------------------------------
#
# The pre-repair label applied the composition scale a SECOND time since the
# surface became physical, and the band source scraped exactly that half.
$benchRowPhysical = "02:05:20`tSB_MODE=direct`tSB_SIZE=(window)`tSB_FRAMES=(default:60)`t" +
    "RUSTOK BENCHMARK frames=60 DIRECT surface=2858x1429 physical @scale 1.5x1.5 (client 1905x953 DIP) " +
    "on NVIDIA :: paint first=2.10ms steady-mean=1.05ms min=1.0ms max=1.2ms n=59+1"
$benchRowOldLabel = "02:05:20`tSB_MODE=direct`tSB_SIZE=(window)`tSB_FRAMES=(default:60)`t" +
    "RUSTOK BENCHMARK frames=60 DIRECT 2858x1429DIP buffer @scale 1.5x1.5 -> 4287x2144px on screen " +
    "(COMPOSITOR UPSCALES; jyh/jas#16) on NVIDIA :: paint first=2.10ms steady-mean=1.05ms min=1.0ms max=1.2ms n=59+1"

Test-Case 'the repaired BENCHMARK row yields the PHYSICAL surface' { (Get-SbBenchmarkSurface $benchRowPhysical).Surface } '2858x1429'
Test-Case 'the repaired BENCHMARK row is accepted' { (Get-SbBenchmarkSurface $benchRowPhysical).Ok } 'True'
Test-Case 'the PRE-REPAIR BENCHMARK label is REFUSED, not read' { (Get-SbBenchmarkSurface $benchRowOldLabel).Ok } 'False'
# ⛔ THE CONTROL THAT MAKES THE REFUSAL MEAN SOMETHING: the old reader on the
# old row returns a size this machine cannot display (the panel is 3840 wide).
Test-Case 'CONTROL: the OLD reader on the old row returns the impossible 4287x2144' {
    if ($benchRowOldLabel -match '([0-9]+x[0-9]+)px') { $Matches[1] } else { 'no match' } } '4287x2144'
Test-Case 'CONTROL: the old reader finds nothing on the repaired row' {
    if ($benchRowPhysical -match '([0-9]+x[0-9]+)px') { $Matches[1] } else { 'no match' } } 'no match'
Test-Case 'the repaired row reads through the ordinary anchored field reader too' { Get-SbField $benchRowPhysical 'surface' } '2858x1429'

# ---------------------------------------------------------------------------
# F-C RE-CUT -- `move == k`, UNCONDITIONALLY (jas, 2026-09-06)
# ---------------------------------------------------------------------------
#
# ⛔ THE OLD RULING WAS `move >= k` WITH THE EXTRAS PRICED against the drag's
# duration (one arrival per 160 ms, rounded up), and the budget existed for
# exactly ONE reason, stated in the ruling itself: the extras had no identified
# source, so they could not be charged to the app's counting. flask's third
# harness run IDENTIFIED them -- XAML RE-DELIVERING a pointer frame the shell
# had already applied, same FrameId AND Timestamp AND position -- and excluded
# everything below the app by measurement (`probe_hold.ps1`: a bare Win32 window
# driven by this harness's own injector reads arrivals == k exactly, in BOTH
# input stacks, with and without a 5 ms repaint). The shell now suppresses the
# repeat and reports it as `dup-frames=`.
#
# ⇒ THE PREMISE IS REFUTED, SO THE RULING IS RE-CUT RATHER THAN LEFT SLACK.
# A budget whose stated reason has been withdrawn is not a merely loose
# assertion -- it is an assertion about nothing, and it would absorb a NEW
# duplicate shape (one the FrameId/Timestamp/position triple does not catch) in
# perfect silence. That is the exact failure the suppression was written to make
# visible. O4.4 is now `move == k` at EVERY duration and any extra is a finding.
#
# ⭐ AND THE EVIDENCE MOVED, WHICH IS WHY O4.4x IS RE-CUT AND NOT DELETED.
# Before the repair, the proof that duplicates existed WAS the extras count.
# After it, the only remaining evidence is `dup-frames=` -- and no assertion read
# that field's value, only a lexical case proving `frames=` cannot match inside
# it. So O4.4x hands "convict the app of miscounting" to O4.4 (which now does it
# at every duration, not just under a boundary) and takes the job no arm held.
#
# ⚠️ `-PostPressMs` SURVIVES AS A REPORTED FIELD AND NO LONGER GATES ANYTHING.
# It is kept because the duration is the first thing a reader of a failing row
# wants, and it is named here so the next reader does not assume a parameter
# that appears in the signature is deciding the verdict.
Test-Case 'F-C RE-CUT: k=7 reading move=8 is a FINDING however long the drag was' {
    (Test-SbMoveCount -Move 8 -K 7 -PostPressMs 280).Ok } 'False'
Test-Case 'F-C RE-CUT: and the row it prints carries no budget' {
    (Test-SbMoveCount -Move 8 -K 7 -PostPressMs 280).Text } 'move=8 k=7 extras=1 post-press=280ms'
# The configuration that produced the largest extras count on record (k=2 over
# 800 ms read move=4, two extras) is now a finding at its OWN measured reading,
# not only at some larger one -- under the old budget of 5 it passed.
Test-Case 'F-C RE-CUT: k=2 over 800ms reading move=4 is now a finding' {
    $r = Test-SbMoveCount -Move 4 -K 2 -PostPressMs 800; "$($r.Ok)/$($r.Text)" } 'False/move=4 k=2 extras=2 post-press=800ms'
# ⚠️ THE OLD RULING'S OWN THIRD CASE, KEPT AS THE HINGE OF THE RE-CUT. The old
# ruling gave both a formula and an example (k=2, 800 ms, move=6) that its own
# formula PASSED -- the disagreement was pinned here rather than dropped. Under
# the re-cut the disagreement is moot: both readings are findings.
Test-Case 'F-C RE-CUT: the old ruling''s (k=2, 800ms, move=6) is a finding too' {
    $r = Test-SbMoveCount -Move 6 -K 2 -PostPressMs 800; "$($r.Ok)/$($r.Text)" } 'False/move=6 k=2 extras=4 post-press=800ms'
Test-Case 'F-C RE-CUT: CONTROL -- the post-repair reading passes at every duration' {
    $a = (Test-SbMoveCount -Move 7 -K 7 -PostPressMs 70).Ok
    $b = (Test-SbMoveCount -Move 2 -K 2 -PostPressMs 800).Ok
    $c = (Test-SbMoveCount -Move 7 -K 7 -PostPressMs 280).Ok
    "$a/$b/$c" } 'True/True/True'
Test-Case 'F-C RE-CUT: move < k is still refused, and by its own sign' {
    $r = Test-SbMoveCount -Move 1 -K 2 -PostPressMs 800; "$($r.Ok)/$($r.Extras)" } 'False/-1'

# ⭐ O4.4x -- `dup-frames=` IS REPORTED. The duplicates did not stop; they are
# suppressed, and this is the only surface that still says so. The shell's own
# comment says a shell that quietly swallowed them "would be indistinguishable
# from one where they had stopped happening, and the next wave would have to
# rediscover the whole finding" -- this is the arm that holds it to that.
Test-Case 'O4.4x: a POINTER row carrying dup-frames reports it' {
    $r = Test-SbDupFramesReported $pointerRow; "$($r.Ok)/$($r.Dups)/$($r.Text)" } 'True/5/dup-frames=5'
Test-Case 'O4.4x: zero is REPORTED, not read as absent' {
    $r = Test-SbDupFramesReported ($pointerRow -replace 'dup-frames=5', 'dup-frames=0'); "$($r.Ok)/$($r.Dups)" } 'True/0'
Test-Case 'O4.4x: ⭐ THE MUTANT -- a row with the field REMOVED is refused' {
    $r = Test-SbDupFramesReported ($pointerRow -replace 'dup-frames=5 ', ''); "$($r.Ok)/$($r.Dups)" } 'False/-1'
Test-Case 'O4.4x: a non-numeric value is refused rather than coerced' {
    $r = Test-SbDupFramesReported ($pointerRow -replace 'dup-frames=5', 'dup-frames=none'); $r.Ok } 'False'
Test-Case 'O4.4x: CONTROL -- an empty row is refused, not crashed on' {
    $r = Test-SbDupFramesReported ''; $r.Ok } 'False'
# ⛔ THE RESULT KEY IS `Dups` BECAUSE `Count` IS A HASHTABLE MEMBER. A key named
# `Count` is shadowed by the table's OWN `Count` (its number of entries), so
# `$r.Count` would read 4 here and look exactly like a measurement. The
# invariant is that the table has no such key at all -- asserted that way rather
# than by pinning the entry count, which would red on any future key.
Test-Case 'O4.4x: the result carries no key that its own Count would shadow' {
    $r = Test-SbDupFramesReported $pointerRow
    "$($r.Dups)/$($r.ContainsKey('Count'))" } '5/False'

# ---------------------------------------------------------------------------
# THE TITLE ORACLE -- the rule is right and it stays
# ---------------------------------------------------------------------------
$required = 'JAS S-B MATERIALIZER CHECKPOINT 3 | RUSTOK'
$titlesOk = @('JAS S-B MATERIALIZER CHECKPOINT 3 | RUSTOK A'' surface=2858x1429 hash=5808b7a6 engines-created=1')
$titlesFail = @('JAS S-B MATERIALIZER CHECKPOINT 3 | RUSTFAIL render thread died: InvalidOperationException')
$titlesPreRepair = @('JAS S-B MATERIALIZER CHECKPOINT 3 | A'' surface=2858x1429 hash=5808b7a6 engines-created=1')
# ⛔ AND THE PATTERN THAT FINDS A COMPLETION ROW MUST ACCEPT THE PREFIX
# WITHOUT REQUIRING IT -- otherwise the repair that fixes the title breaks every
# wait and every hash-row reader against a bisected build. THE PATTERN IS BUILT
# BY THE FUNCTION THE HARNESS ITSELF CALLS, not typed out here.
$aPrimeRow = "02:06:31`tSB_MODE=(default:offscreen)`tSB_SIZE=(window)`tSB_FRAMES=(default:60)`t" +
    "RUSTOK A' surface=2858x1429 hash=5808b7a6 engines-created=1 engines-freed=0 loads(shell)=1 " +
    "ui-tid=2 render-tid=4 paint-tid=4 present-tid=4 render-has-dispatcher=false"
$aPrimeRowOld = $aPrimeRow.Replace("`tRUSTOK A' surface=", "`tA' surface=")
$proseRow = "02:06:31`tSB_MODE=(default:offscreen)`tSB_SIZE=(window)`tSB_FRAMES=(default:60)`t" +
    "RUSTOK NOTE the walk hashes A, A-MUT, H1 and A' surface=2858x1429 is the round trip's"
$aPrimePattern = Get-SbFixture { Get-SbRowPattern "A'" " surface=" }
# ⛔ `-match $null` MATCHES EVERYTHING, so an unbuilt pattern is named rather
# than silently turning the two MATCHED controls green for the wrong reason.
function Test-SbPatternOn([string]$Row) {
    if ($null -eq $aPrimePattern) { return 'no pattern' }
    if ($Row -match $aPrimePattern) { return 'MATCHED' }
    return 'missed'
}
Test-Case 'the completion-row pattern matches the PREFIXED row' { Test-SbPatternOn $aPrimeRow } 'MATCHED'
Test-Case 'CONTROL: it still matches a BISECTED build''s unprefixed row' { Test-SbPatternOn $aPrimeRowOld } 'MATCHED'
Test-Case 'CONTROL: and the tab anchor still keeps A'' out of another row''s prose' { Test-SbPatternOn $proseRow } 'missed'

Test-Case 'CONTROL: a RUSTOK title satisfies the oracle' { (Select-SbTitleMatch $titlesOk $required).Count } '1'
Test-Case 'the oracle still REFUSES a RUSTFAIL title' { (Select-SbTitleMatch $titlesFail $required).Count } '0'
Test-Case 'the PRE-REPAIR completion row''s title did not satisfy it either (the defect)' { (Select-SbTitleMatch $titlesPreRepair $required).Count } '0'

# ---------------------------------------------------------------------------
# THE FOLDED TITLE -- the shell now writes the RUN's verdict, not the row's
# ---------------------------------------------------------------------------
#
# ⛔ `TitleVerdict.Compose` (C#) changed the title's SHAPE: `<name> | <verdict>
# [fails=N] | <last row>`. `Select-SbTitleMatch` is unchanged and must stay so,
# but a rule that is never driven against the shape the app actually writes is a
# rule about a title nobody produces. These cases pin the two halves together
# from THIS side; `../sb_winui_tests/` drives the C# side. The fixtures are the
# literal output of that project's `Compose`, not a paraphrase of it.
$titlesFolded = @("JAS S-B MATERIALIZER CHECKPOINT 3 | RUSTOK | A' scene=retained surface=2858x1429")
$titlesFoldedTally = @('JAS S-B MATERIALIZER CHECKPOINT 3 | RUSTOK fails=1 | RUSTOK STAY pid=4812')
$titlesFoldedFail = @('JAS S-B MATERIALIZER CHECKPOINT 3 | RUSTFAIL | RUSTFAIL render thread died')
$titlesPending = @('JAS S-B MATERIALIZER CHECKPOINT 3 | RUSTPENDING')
# ⛔ THE NEAR MISS. The last-row half can itself contain `RUSTOK` (`Report`
# composes `RECEIPT-LOST <ex> | <status>`), so a FAILED run's title can carry the
# word. The oracle must key on the APP NAME plus the verdict, never on `RUSTOK`
# loose in the string -- a shorter name hiding inside a longer one is how this
# seat lost a sitting.
$titlesFailCarryingTheWord = @(
    'JAS S-B MATERIALIZER CHECKPOINT 3 | RUSTFAIL | RECEIPT-LOST IOException | RUSTOK GOLDENS 21/21')

Test-Case 'the FOLDED title satisfies the oracle when the last row has no verdict' { (Select-SbTitleMatch $titlesFolded $required).Count } '1'
Test-Case 'a folded title with a fail TALLY still satisfies it (O5 must not go red)' { (Select-SbTitleMatch $titlesFoldedTally $required).Count } '1'
Test-Case 'CONTROL: a folded RUSTFAIL title is still refused' { (Select-SbTitleMatch $titlesFoldedFail $required).Count } '0'
Test-Case 'CONTROL: a run that reported nothing (RUSTPENDING) is refused' { (Select-SbTitleMatch $titlesPending $required).Count } '0'
Test-Case 'CONTROL: RUSTOK loose in the LAST-ROW half does not pass a failed run' { (Select-SbTitleMatch $titlesFailCarryingTheWord $required).Count } '0'

# ---------------------------------------------------------------------------
# F-B -- THE CHOOSER AIMS AT THE LARGEST, THE APP TAKES THE TOPMOST
# ---------------------------------------------------------------------------
#
# The fixture is the kenai document's shape: a 72x72 filled rect at the origin
# (the LARGEST filled shape, so the aim lands at its centre) and, LATER IN
# DOCUMENT ORDER, a group whose line spans the same region. Under the retired
# BOX law the app returned the group `[0,2]` (its box covers the aim); the
# after-dump below still says so, and the delta cases read it. Since #355 the
# law is PAINTED GEOMETRY: the line (0,150)-(200,0) passes 69.6 units from
# (36,36), so the press hits the rect `[0,0]`, and the chooser targets it.
$beforeJson = @'
{"layers":[{"type":"layer","id":"L","children":[
  {"type":"rect","id":"big","x":0,"y":0,"width":72,"height":72,"fill":"#ff0000"},
  {"type":"rect","id":"small","x":300,"y":300,"width":10,"height":10,"fill":"#00ff00"},
  {"type":"group","id":"g","children":[
    {"type":"line","id":"ln","x1":0,"y1":150,"x2":200.000025,"y2":0}]}]}]}
'@
$afterJson = @'
{"layers":[{"type":"layer","id":"L","children":[
  {"type":"rect","id":"big","x":0,"y":0,"width":72,"height":72,"fill":"#ff0000"},
  {"type":"rect","id":"small","x":300,"y":300,"width":10,"height":10,"fill":"#00ff00"},
  {"type":"group","id":"g","children":[
    {"type":"line","id":"ln","x1":36.666664,"y1":172.666668,"x2":236.666689,"y2":22.666668}]}]}],
 "selection":[{"kind":"all","path":[0,2]}]}
'@
# The same after-dump with the app naming a DIFFERENT element: O1.2c's FAIL arm.
$afterJsonOther = $afterJson.Replace('"path":[0,2]', '"path":[0,1]')
# The painted law's answer for the same press: the rect.
$afterJsonPainted = $afterJson.Replace('"path":[0,2]', '"path":[0,0]')

$beforeDoc = $beforeJson | ConvertFrom-Json
$afterDoc = $afterJson | ConvertFrom-Json
$afterDocOther = $afterJsonOther | ConvertFrom-Json
$afterDocPainted = $afterJsonPainted | ConvertFrom-Json
$target = Get-SbFixture { Get-SbHitTargetFromDoc $beforeDoc }

Test-Case 'F-B: the chooser AIMS at the largest filled shape' { $target.AimPath } '$.layers[0].children[0]'
Test-Case 'F-B: the aim point is that shape''s centre' { "$($target.X),$($target.Y)" } '36,36'
Test-Case 'F-B: and TARGETS the rect itself: nothing later can paint at the aim (#355)' { $target.Path } '$.layers[0].children[0]'
Test-Case 'F-B: the app''s own answer is read from selection[0].path' { Get-SbSelectionPathFromDoc $afterDoc } '$.layers[0].children[2]'
Test-Case 'F-B: O1.2c -- the chooser and the painted-law app agree' { ((Get-SbSelectionPathFromDoc $afterDocPainted) -eq $target.Path) } 'True'
Test-Case 'F-B: O1.2c REPORTS a mismatch instead of charging it to the app' { ((Get-SbSelectionPathFromDoc $afterDocOther) -eq $target.Path) } 'False'
Test-Case 'F-B: ...and the RETIRED box-law answer is a mismatch too' { ((Get-SbSelectionPathFromDoc $afterDoc) -eq $target.Path) } 'False'

# ⛔ THE TWO READINGS SIDE BY SIDE, WHICH IS THE WHOLE DEFECT. Read at the app's
# selected path the delta is the asked one; read at the harness's OLD choice the
# element is byte-identical -- which is what produced two reds on a run in which
# everything worked.
$selEl = Get-SbFixture { Get-SbElementByPathFromDoc $afterDoc '$.layers[0].children[2]' }
$selElBefore = Get-SbFixture { Get-SbElementByPathFromDoc $beforeDoc '$.layers[0].children[2]' }
$aimElBefore = Get-SbFixture { Get-SbElementByPathFromDoc $beforeDoc '$.layers[0].children[0]' }
$aimElAfter = Get-SbFixture { Get-SbElementByPathFromDoc $afterDoc '$.layers[0].children[0]' }
Test-Case 'F-B: the selected element is the group' { $selEl.type } 'group'
# ⛔ AND A MISSING ELEMENT READS AS A (0,0) DELTA. Named, or the "nothing
# moved" CONTROL below goes green for the wrong reason -- which is the exact
# shape of the defect this whole clause exists to repair.
function Get-SbDeltaText($Before, $After) {
    $b = Get-SbElementOrigin $Before
    $a = Get-SbElementOrigin $After
    if ($null -eq $b -or $null -eq $a) { return 'no position' }
    return ("{0:N2},{1:N2}" -f ($a.X - $b.X), ($a.Y - $b.Y))
}
Test-Case 'F-B: O1.2b reads the SELECTED element''s delta -- the asked one' { Get-SbDeltaText $selElBefore $selEl } '36.67,22.67'
Test-Case 'F-B: CONTROL -- at the OLD chosen path nothing moved (the two false reds)' { Get-SbDeltaText $aimElBefore $aimElAfter } '0.00,0.00'
Test-Case 'F-B: both dumps'' positions are read by the SAME rule' {
    ((Get-SbElementOrigin $selElBefore).How -eq (Get-SbElementOrigin $selEl).How) } 'True'
Test-Case 'F-B: and the rule is NAMED, not implied' { (Get-SbElementOrigin $selElBefore).How } 'the origin of its bounding box (min over this element and its descendants)'
Test-Case 'a rect still answers with its x/y pair' { (Get-SbElementOrigin $aimElBefore).How } 'the x/y pair'
Test-Case 'the index list renders in this harness''s path spelling' { ConvertTo-SbElementPath @(0, 2, 0) } '$.layers[0].children[2].children[0]'
Test-Case 'a dump with no selection reads $null (the older dump shape)' { Get-SbSelectionPathFromDoc $beforeDoc } $null

# ---------------------------------------------------------------------------
# O1.2c -- THE CHOOSER AGAINST THE PORT'S *LIVE* HIT TEST
# ---------------------------------------------------------------------------
#
# ⛔ EVERYTHING ABOVE IN F-B IS DRIVEN ON A HAND-WRITTEN `selection[0].path`.
# The chooser mirrors the app's topmost-at-point rule, but that mirror was READ
# OUT OF THE REFERENCE INTERPRETER'S SOURCE (`workspace_interpreter/
# doc_primitives.py`) and the fixture's "app answer" was written from the same
# reading. A hand-written oracle CANNOT disagree with the mirror it came from,
# so those cases pin the chooser to itself. jas's #118 ruling says so in its own
# words: "the chooser's mirror was read from the reference, never against the
# shell's live hit test -- O1.2c is where that shows."
#
# ⭐ THIS BLOCK IS THAT GAP CLOSED. The document below is not a fixture in this
# file: it is `test_fixtures/gestures/select_click_topmost_over_largest_filled_
# expected.json`, the canonical output of a gesture the PORT'S OWN SELECTION
# TOOL executed -- a press at doc (36,36) replayed through `YamlTool` and
# `doc_primitives::hit_test`, which is the same path `jas_pointer_event` drives
# from the shell. Its `selection[0].path` is a MEASUREMENT, not a transcription.
# So the comparison below is chooser-vs-app, across two languages, on one file.
#
# 📌 THE VECTOR IS NOT VACUOUS, and that was measured too: with the children
# `.rev()` removed from `doc_primitives::hit_test`, the full Rust suite is
# 3066 passed / 0 failed WITHOUT this vector and fails on it alone WITH it.
#
# ⛔ AND A MISSING FILE IS `NOT RUN`, NEVER A PASS. This is the one case in this
# file that reads something off disk; if the corpus moves, it must say so rather
# than compare two nulls and go green.
$corpusPath = Join-Path $PSScriptRoot '..\..\test_fixtures\gestures\select_click_topmost_over_largest_filled_expected.json'
$corpusDoc = $null
$corpusState = 'NOT RUN: the corpus file is not there'
if (Test-Path $corpusPath) {
    $corpusDoc = Get-Content -Raw -LiteralPath $corpusPath | ConvertFrom-Json
    $corpusState = 'read'
}
$corpusTarget = Get-SbFixture { if ($null -eq $corpusDoc) { $null } else { Get-SbHitTargetFromDoc $corpusDoc } }

Test-Case 'O1.2c: the live-hit-test corpus vector is on disk' { $corpusState } 'read'
Test-Case 'O1.2c: the PORT selected the group, measured (not transcribed)' { Get-SbSelectionPathFromDoc $corpusDoc } '$.layers[0].children[2]'
# ⭐ SINCE #355 THE CHOOSER AIMS ONLY WHERE THE PAINTED ANSWER IS DECIDED. The
# vector's press (36,36) lies ON the group's line (x + y = 72), so the line may
# paint there and the chooser will not aim at the big rect: it takes the next
# filled shape, the 24x24 rect, whose centre nothing later can paint. What the
# port measured at (36,36) is still read, as the mirror's soundness check: the
# element the port selected is one the mirror says MAY paint there.
Test-Case 'O1.2c: ⭐ the mirror says the PORT''S answer may paint at its press' {
    Test-SbMayPaint (Get-SbElementByPathFromDoc $corpusDoc '$.layers[0].children[2]') 36 36 } 'True'
Test-Case 'O1.2c: so the chooser will NOT aim at the rect the line crosses' { $corpusTarget.AimPath } '$.layers[0].children[1]'
Test-Case 'O1.2c: ...it aims at the next filled shape''s centre' { "$($corpusTarget.X),$($corpusTarget.Y)" } '132,132'
Test-Case 'O1.2c: ...and targets that shape, nothing later painting there' { $corpusTarget.Path } '$.layers[0].children[1]'

# ---------------------------------------------------------------------------
# THE CHOOSER UNDER THE PAINTED-GEOMETRY HIT TEST (#355, 2026-10-12)
# ---------------------------------------------------------------------------
#
# The law is `transcripts/SELECTION_TOOL.md` § Hit test: painted geometry. This
# harness does NOT port it. It aims only at the centre of a FILLED shape that
# nothing LATER in the scan may paint over, where "may paint" over-approximates
# the law (`Test-SbMayPaint`): a line within its stroke width + 3 units, a text
# within a box of two em per character and two em each side of its y, anything
# with a transform or unreadable geometry ANYWHERE, everything else within its
# box grown by stroke width + 3. At such a point the box rule and the painted
# rule give the same answer by construction, and the corpus arm below is what
# keeps the over-approximation honest.
function New-SbChooserDoc([string]$Later) {
    ('{"layers":[{"type":"layer","id":"L","children":[' +
     '{"type":"rect","id":"big","x":0,"y":0,"width":72,"height":72,"fill":"#ff0000"},' +
     '{"type":"rect","id":"small","x":300,"y":300,"width":10,"height":10,"fill":"#00ff00"}' +
     $(if ($Later) { ',' + $Later } else { '' }) + ']}]}') | ConvertFrom-Json
}
function Get-SbAimOf($Doc) { $t = Get-SbHitTargetFromDoc $Doc; if ($null -eq $t) { 'REFUSED' } else { "$($t.AimPath) -> $($t.Path)" } }
$big = '$.layers[0].children[0] -> $.layers[0].children[0]'
$small = '$.layers[0].children[1] -> $.layers[0].children[1]'
Test-Case 'painted: CONTROL -- nothing later, the largest filled shape' { Get-SbAimOf (New-SbChooserDoc '') } $big
Test-Case 'painted: a later line THROUGH the aim blocks it; the next shape is taken' {
    Get-SbAimOf (New-SbChooserDoc '{"type":"line","x1":0,"y1":72,"x2":72,"y2":0}') } $small
Test-Case 'painted: an unstroked line 5 units off is clear (reach 3)' {
    Get-SbAimOf (New-SbChooserDoc '{"type":"line","x1":-100,"y1":41,"x2":100,"y2":41}') } $big
Test-Case 'painted: ...stroked 4 wide, the same line blocks (reach 4 + 3)' {
    Get-SbAimOf (New-SbChooserDoc '{"type":"line","x1":-100,"y1":41,"x2":100,"y2":41,"stroke":{"width":4}}') } $small
Test-Case 'painted: a later group is read through its children' {
    Get-SbAimOf (New-SbChooserDoc '{"type":"group","children":[{"type":"line","x1":0,"y1":72,"x2":72,"y2":0}]}') } $small
Test-Case 'painted: a later text near the aim blocks (its box is the font''s, not the dump''s 0x0)' {
    Get-SbAimOf (New-SbChooserDoc '{"type":"text","x":30,"y":40,"width":0,"height":0,"font_size":10,"tspans":[{"content":"A"}]}') } $small
Test-Case 'painted: ...and the same text far away is clear' {
    Get-SbAimOf (New-SbChooserDoc '{"type":"text","x":200,"y":200,"width":0,"height":0,"font_size":10,"tspans":[{"content":"A"}]}') } $big
Test-Case 'painted: a later TRANSFORMED element blocks wherever it is (unbounded)' {
    Get-SbAimOf (New-SbChooserDoc '{"type":"rect","x":500,"y":500,"width":1,"height":1,"fill":"#000","transform":{"a":1,"b":0,"c":0,"d":1,"e":0,"f":0}}') } 'REFUSED'
Test-Case 'painted: a later LOCKED line over the aim does not block (the law skips it)' {
    Get-SbAimOf (New-SbChooserDoc '{"type":"line","locked":true,"x1":0,"y1":72,"x2":72,"y2":0}') } $big
Test-Case 'painted: an UNFILLED shape is never aimed at (its interior is not painted)' {
    Get-SbAimOf ('{"layers":[{"type":"layer","children":[{"type":"ellipse","cx":50,"cy":50,"rx":20,"ry":20,"fill":null}]}]}' | ConvertFrom-Json) } 'REFUSED'
# jas's two latent gaps (#359 review, 2026-10-12). Neither fires on a shipped
# fixture (every layer reads transform null and visibility preview).
# (1) The law maps the press through the LAYER's transform before it scans the
#     children, and this mirror reads no matrices: an aim in a transformed layer
#     is disqualified, and a later child in a transformed layer may paint anywhere.
# (2) `outline` visibility on the aim's chain (the layer, a container, the shape)
#     caps the law to the outline, so the fill at the centre MISSES: disqualified.
function New-SbLayersDoc([string]$Layer0, [string]$Kids0, [string]$Layer1 = '', [string]$Kids1 = '') {
    $l0 = '{"type":"layer"' + $(if ($Layer0) { ',' + $Layer0 } else { '' }) + ',"children":[' + $Kids0 + ']}'
    $l1 = if ($Kids1) { ',{"type":"layer"' + $(if ($Layer1) { ',' + $Layer1 } else { '' }) + ',"children":[' + $Kids1 + ']}' } else { '' }
    ('{"layers":[' + $l0 + $l1 + ']}') | ConvertFrom-Json
}
$bigRect = '{"type":"rect","id":"big","x":0,"y":0,"width":72,"height":72,"fill":"#ff0000"}'
$smallRect = '{"type":"rect","id":"small","x":300,"y":300,"width":10,"height":10,"fill":"#00ff00"}'
$transform = '"transform":{"a":1,"b":0,"c":0,"d":1,"e":5,"f":5}'
Test-Case 'painted: CONTROL -- the two-layer builder, nothing special, aims at the big rect' {
    Get-SbAimOf (New-SbLayersDoc '' ($bigRect + ',' + $smallRect)) } $big
Test-Case 'painted: an OUTLINE layer is never aimed into (the law tests only the outline there)' {
    Get-SbAimOf (New-SbLayersDoc '"visibility":"outline"' ($bigRect + ',' + $smallRect)) } 'REFUSED'
Test-Case 'painted: an OUTLINE shape is not aimed at; the next filled one is' {
    Get-SbAimOf (New-SbLayersDoc '' (($bigRect -replace '"fill"', '"visibility":"outline","fill"') + ',' + $smallRect)) } $small
Test-Case 'painted: a shape under an OUTLINE container is not aimed at' {
    Get-SbAimOf (New-SbLayersDoc '' ('{"type":"group","visibility":"outline","children":[' + $bigRect + ']},' + $smallRect)) } $small
Test-Case 'painted: a TRANSFORMED layer is never aimed into (the press is mapped through it)' {
    Get-SbAimOf (New-SbLayersDoc $transform ($bigRect + ',' + $smallRect)) } 'REFUSED'
Test-Case 'painted: a later child in a TRANSFORMED layer may paint anywhere, so it blocks' {
    Get-SbAimOf (New-SbLayersDoc '' $bigRect $transform '{"type":"rect","x":900,"y":900,"width":1,"height":1,"fill":"#000"}') } 'REFUSED'
Test-Case 'painted: CONTROL -- the same later child in a plain layer is far away and clear' {
    Get-SbAimOf (New-SbLayersDoc '' $bigRect '' '{"type":"rect","x":900,"y":900,"width":1,"height":1,"fill":"#000"}') } $big
$cdPath = Join-Path $PSScriptRoot '..\..\test_fixtures\expected\complex_document.json'
$cdTarget = Get-SbFixture { if (Test-Path $cdPath) { Get-SbHitTargetFromDoc (Get-Content -Raw -LiteralPath $cdPath | ConvertFrom-Json) } else { $null } }
Test-Case 'painted: the REAL document -- aim at the rect''s centre, as the E2E drag presses' { "$($cdTarget.AimPath) at $($cdTarget.X),$($cdTarget.Y)" } '$.layers[0].children[0] at 36,36'
Test-Case 'painted: ...and target the rect, as the reference''s hit_test answers there' { $cdTarget.Path } '$.layers[0].children[0]'

# ⭐ THE CORPUS ARM: the over-approximation is SOUND on the law's own shared
# corpus. Every non-deep case whose expected hit is [li,ci] must have the mirror
# say that child MAY paint at the point; one miss means the chooser could aim
# where the painted answer differs. The control proves the mirror is not just
# "always true": it says NO for some child on some case.
$phPath = Join-Path $PSScriptRoot '..\..\test_fixtures\algorithms\painted_hit.json'
$phChecked = 0; $phMiss = @(); $phNo = 0
if (Test-Path $phPath) {
    foreach ($c in @((Get-Content -Raw -LiteralPath $phPath | ConvertFrom-Json).cases)) {
        if ($c.deep) { continue }
        $zoom = if (@($c.PSObject.Properties | ForEach-Object { $_.Name }) -contains 'zoom') { [double]$c.zoom } else { 1.0 }
        for ($li = 0; $li -lt @($c.document.layers).Count; $li++) {
            $ch = @($c.document.layers[$li].children)
            for ($ci = 0; $ci -lt $ch.Count; $ci++) {
                $may = Test-SbTopMayPaint $c.document.layers[$li] $ch[$ci] ([double]$c.x) ([double]$c.y) $zoom
                if (-not $may) { $phNo++ }
                if ($null -ne $c.expect -and [int]$c.expect[0] -eq $li -and [int]$c.expect[1] -eq $ci) {
                    $phChecked++
                    if (-not $may) { $phMiss += $c.name }
                }
            }
        }
    }
}
Test-Case 'painted: CORPUS -- the shared painted-hit corpus was read and has hits to check' { $phChecked -ge 20 } 'True'
Test-Case 'painted: CORPUS -- every expected hit is one the mirror says MAY paint' { $phMiss -join ',' } ''
# Measured 2026-10-12: 45 non-deep cases, 25 expected hits all cleared, and 5
# children the mirror says cannot paint (the corpus is boundary-heavy by design).
Test-Case 'painted: CORPUS CONTROL -- the mirror says NO somewhere (it is not always true)' { $phNo -ge 1 } 'True'

# ---------------------------------------------------------------------------
# `dup-frames=` MUST NOT BE READ AS `frames=`
# ---------------------------------------------------------------------------
#
# The shell's POINTER row gained `dup-frames=<n>` when the `move != k` extras
# were identified as RE-DELIVERED pointer frames. `verify_assertions.ps1` reads a
# field called `frames` off REPAINT rows, and `frames` is a suffix of
# `dup-frames` -- the exact shape that killed a whole sitting when `scale`
# matched inside `composition-scale=`. The anchor already forbids it; these
# cases are what keep it forbidden, with the positive control beside them.
Test-Case 'frames= is not read out of the middle of dup-frames=' { Get-SbField $pointerRow 'frames' } $null
Test-Case 'dup-frames= is read whole' { Get-SbField $pointerRow 'dup-frames' } '5'
Test-Case 'CONTROL: the reader still reads frames= where it IS a field' { Get-SbField $repaintDispRow 'frames' } '1'
Test-Case 'CONTROL: move= is unaffected by the new neighbour' { Get-SbField $pointerRow 'move' } '7'

# ---------------------------------------------------------------------------
# O4.4y -- THE IDENTITY, AND WHY THE ROUTE §18 P4 PROPOSED IS NOT IT
# ---------------------------------------------------------------------------
#
# `raised == move + dup-frames`, over three counters incremented at three
# different sites. The fixture row reads move=7 dup-frames=5 raised=12.
#
# ⛔ THE `Applies=$false` CASE IS THE ONE THAT MATTERS MOST. A row from a build
# older than the field must be NOT RUN -- not a pass, and not a fail. An arm
# that failed a bisected build's row would be making a claim about a field that
# build never carried, which is the mirror of the defect it exists to catch.
$identRow    = $pointerRow
$identOldRow = "02:03:01`tRUSTOK POINTER press=1 move=7 release=1 dup-frames=5 selected=1 surface=2856x1464"
$identBadRow = "02:03:01`tRUSTOK POINTER press=1 move=7 release=1 dup-frames=4 raised=12 selected=1"
$identSynthRow = "02:03:01`tRUSTOK POINTER SYNTHETIC press=1 move=7 release=1 dup-frames=0 raised=n/a pointer=SYNTHETIC"
$identZeroRow  = "02:03:01`tRUSTOK POINTER SYNTHETIC press=1 move=7 release=1 dup-frames=0 raised=0 pointer=SYNTHETIC"

Test-Case 'O4.4y: the identity holds on a consistent row' { (Test-SbMoveIdentity $identRow).Ok } 'True'
Test-Case 'O4.4y: ...and it APPLIES to that row' { (Test-SbMoveIdentity $identRow).Applies } 'True'
Test-Case 'O4.4y: CONTROL -- a row whose counts disagree FAILS' { (Test-SbMoveIdentity $identBadRow).Ok } 'False'
Test-Case 'O4.4y: ...and the failing row still APPLIES (a fail, not a skip)' { (Test-SbMoveIdentity $identBadRow).Applies } 'True'
Test-Case 'O4.4y: a row with no raised= does NOT apply (bisected build)' { (Test-SbMoveIdentity $identOldRow).Applies } 'False'
# ⛔ AND THE SYNTHETIC ARM'S `n/a` IS A THIRD ANSWER, not a zero and not an
# absence. A shell that printed `raised=0` there made this arm FAIL on a row it
# cannot judge -- measured on the box before the repair.
Test-Case 'O4.4y: raised=n/a does NOT apply (the synthetic control)' { (Test-SbMoveIdentity $identSynthRow).Applies } 'False'
Test-Case 'O4.4y: ...and its reason names the synthetic arm' { if ((Test-SbMoveIdentity $identSynthRow).Text -match 'synthetic control') { 'named' } else { 'not named' } } 'named'
Test-Case 'O4.4y: CONTROL -- raised=0 with move=7 WOULD fail (the pre-repair shape)' { (Test-SbMoveIdentity $identZeroRow).Ok } 'False'
Test-Case 'O4.4y: ...and that zero row DOES apply, which is why n/a was needed' { (Test-SbMoveIdentity $identZeroRow).Applies } 'True'
Test-Case 'O4.4y: ...and it does not report itself as a pass either' { (Test-SbMoveIdentity $identOldRow).Ok } 'False'
Test-Case 'O4.4y: the identity names all three counters in its text' { if ((Test-SbMoveIdentity $identRow).Text -match 'raised=12 move=7 dup-frames=5') { 'named' } else { 'not named' } } 'named'

# ⛔ `raised=` MUST NOT BE READ OUT OF ANOTHER FIELD, and `dup-frames=` must
# still read whole beside it -- the same anchor law that killed a sitting when
# `scale` matched inside `composition-scale=`.
Test-Case 'raised= is read whole beside its neighbours' { Get-SbField $pointerRow 'raised' } '12'
Test-Case 'CONTROL: dup-frames= still reads beside raised=' { Get-SbField $pointerRow 'dup-frames' } '5'

# ---------------------------------------------------------------------------
# O4.4z -- THE FIELD O4.4y READS MUST ITSELF BE REPORTED
# ---------------------------------------------------------------------------
#
# ⛔ THE HOLE IS ONE LEVEL UP FROM THE ONE O4.4y CLOSED, AND IT IS THE SAME HOLE.
# O4.4y tolerates a row with no `raised=` by design -- `Applies = $false`, NOT
# RUN -- so that a build older than the identity is not failed for a field it
# never carried. That tolerance is right for the IDENTITY question and it is
# also, unmodified, a way to switch the arm off: delete `raised=` from
# `Canvas.cs` and O4.4y stops running instead of going red, while `NOT RUN` is
# tallied separately from FAIL and no run fails.
#
# That is exactly the asymmetry O4.4x already refuses for its own field:
# `dup-frames=` ABSENT is a FAIL, measured by the §18 P3 mutant. `raised=`
# ABSENT was a silence. The split is the same one O4.4/O4.4x drew -- the REPORT
# and the VALUE are two questions -- so `raised=` gets the report arm its
# sibling has, and O4.4y keeps its tolerance for the value.
#
# ⚠️ `n/a` IS REPORTED, NOT MISSING. The synthetic arm declines the COUNT (it
# never enters `MainWindow.OnPointerMoved`, where the three counters live); it
# does not drop the FIELD. A row that carries no `raised=` at all is a different
# event from one that carries `raised=n/a`, and only the first is a defect.
$raisedDecoyRow = "02:03:01`tRUSTOK POINTER press=1 move=7 moves-raised=99 raised=12 dup-frames=5"
$raisedBadRow   = "02:03:01`tRUSTOK POINTER press=1 move=7 release=1 dup-frames=5 raised=xyz"

Test-Case 'O4.4z: raised= is reported on a REAL row' { (Test-SbRaisedReported $pointerRow).Ok } 'True'
Test-Case 'O4.4z: raised=n/a IS reported (the synthetic arm declines the count, not the field)' { (Test-SbRaisedReported $identSynthRow).Ok } 'True'
# ⛔ THE FIELD-REMOVAL MUTANT. This is the case whose absence let the hole exist:
# before this arm, a row with no `raised=` reached O4.4y alone and came back NOT
# RUN. Here it must be a refusal.
Test-Case 'O4.4z: CONTROL -- the field-removal mutant, an ABSENT raised= is refused' { (Test-SbRaisedReported $identOldRow).Ok } 'False'
Test-Case 'O4.4z: ...and its text names the absence rather than a value' { if ((Test-SbRaisedReported $identOldRow).Text -match 'ABSENT') { 'named' } else { 'not named' } } 'named'
Test-Case 'O4.4z: CONTROL -- a malformed raised= is refused too' { (Test-SbRaisedReported $raisedBadRow).Ok } 'False'
# ⛔ AND THE ANCHOR, AGAINST THE SUFFIX DECOY -- the `frames=` inside
# `dup-frames=` class, one field on. `moves-raised=` is the name a reader would
# most plausibly reach for next, so it is the decoy worth pinning.
Test-Case 'O4.4z: CONTROL -- raised= is not read out of moves-raised=' { Get-SbField $raisedDecoyRow 'raised' } '12'

# ===========================================================================
# WAVE 1's ROWS (P1-P4) -- VERBATIM OFF KENAI, 2026-09-09, jas main 2d24d782
# ===========================================================================
#
# ⭐ THESE ARE READINGS, NOT SHAPES, AND THAT DISTINCTION IS WHY W5 WAITED.
# The design block held P1-P4 back on the ground that an oracle written against
# a row that has never been emitted is a fixture defect waiting for the seat
# least able to tell whose defect it is. The rows below are what the box
# printed. Two of the four assertions were re-cut because of what is in them.
$abiRow = "09:02:31`tSB_MODE=(default:offscreen)`tSB_SIZE=(window)`tSB_FRAMES=(default:60)`t" +
    "RUSTOK ABI menu-items=55 menu-enabled=43/44 can-undo=false/true/false edit=Ok undo=Ok " +
    "detail=none svg-bytes=505/616 struct-nodes=73 struct-labelled=62 " +
    "struct-kinds=item|menu|separator|submenu"

# ⛔ NO `RUSTOK ` ON THIS ONE, AND THAT IS THE POINT. `OnMenuChanged` calls
# `Report(...)`; only the SCENE row carries a verdict prefix. My first draft of
# this fixture had one -- copied from the ABI row beside it -- and it would have
# made a P4 pattern of `'RUSTOK MENU rebuilds='` look correct while matching
# nothing in a real log. A fixture written from an assumption agrees with it.
$menuRow = "09:02:31`tMENU rebuilds=1 items=55 enabled=43 disabled=12 seq=1 state-age=0 missed=0"

$appRow = "09:02:31`tRUSTOK APP pid=5920 surface=2858x1369 menu-rebuilds=1 menu-items=55 " +
    "menu-enabled=43 doc=(empty) — run-and-stay: this scene does NOT complete and does NOT exit"

# ---------------------------------------------------------------------------
# ⛔ THE SUFFIX COLLISION ON THE NEW ROWS -- the `composition-scale` class again
# ---------------------------------------------------------------------------
#
# `enabled` is a suffix of `disabled`, and BOTH are fields on the same MENU row.
# `items` is a suffix of `menu-items` and BOTH are on the ABI and APP rows.
# `undo` is a suffix of `can-undo`; `rebuilds` of `menu-rebuilds`. Four live
# collisions on rows nothing had ever read. The anchor is what makes them safe,
# and reasoning that it does is not the same as driving it.
Test-Case 'P4: enabled= is not read out of disabled=' { Get-SbField $menuRow 'enabled' } '43'
Test-Case 'P4: disabled= is read whole' { Get-SbField $menuRow 'disabled' } '12'
Test-Case 'P4: items= is not read out of menu-items=' { Get-SbField $menuRow 'items' } '55'
Test-Case 'P4: menu-items= on a row that has ONLY the prefixed form' { Get-SbField $abiRow 'menu-items' } '55'
Test-Case 'P4: CONTROL -- bare items= is ABSENT from the ABI row, not 55' { Get-SbField $abiRow 'items' } $null
Test-Case 'P2: undo= is not read out of can-undo=' { Get-SbField $abiRow 'undo' } 'Ok'
Test-Case 'P2: can-undo= is read whole' { Get-SbField $abiRow 'can-undo' } 'false/true/false'
Test-Case 'P4: rebuilds= is not read out of menu-rebuilds=' { Get-SbField $appRow 'menu-rebuilds' } '1'
Test-Case 'P4: CONTROL -- bare rebuilds= is ABSENT from the APP row' { Get-SbField $appRow 'rebuilds' } $null

# ---------------------------------------------------------------------------
# Get-SbSlashField -- the paired readings, and its REFUSALS
# ---------------------------------------------------------------------------
Test-Case 'P4: menu-enabled=43/44 reads as two parts' { (Get-SbSlashField $abiRow 'menu-enabled' 2).Parts -join ',' } '43,44'
Test-Case 'P2: can-undo reads as three parts' { (Get-SbSlashField $abiRow 'can-undo' 3).Parts -join ',' } 'false,true,false'
Test-Case 'P3: svg-bytes reads as two parts' { (Get-SbSlashField $abiRow 'svg-bytes' 2).Parts -join ',' } '505,616'
# ⛔ THE ARITY REFUSAL. Asking for the wrong number of parts must REFUSE, not
# truncate -- a three-reading field read as two compares readings that are not
# the ones named, and the verdict would be about the wrong pair.
Test-Case 'CONTROL: can-undo asked for 2 parts REFUSES' { (Get-SbSlashField $abiRow 'can-undo' 2).Ok } 'False'
Test-Case '...and the refusal names the arity it actually found' { if ((Get-SbSlashField $abiRow 'can-undo' 2).Reason -match '3 slash-separated') { 'named' } else { 'not named' } } 'named'
# ⛔ AND AN ABSENT FIELD IS A DIFFERENT REFUSAL FROM A MALFORMED ONE. A reader
# that answered $null for both would hand an assertion a value reading as FALSE.
Test-Case 'CONTROL: an ABSENT field refuses and says so' { (Get-SbSlashField $menuRow 'svg-bytes' 2).Ok } 'False'
Test-Case '...naming the absence, not an arity' { if ((Get-SbSlashField $menuRow 'svg-bytes' 2).Reason -match 'no .svg-bytes=. field') { 'named' } else { 'not named' } } 'named'

# ---------------------------------------------------------------------------
# Get-SbStableCount -- the anti-collapse form must PARSE, not look malformed
# ---------------------------------------------------------------------------
Test-Case 'P4: menu-items=55 is a stable count' { (Get-SbStableCount $abiRow 'menu-items').Stable } 'True'
Test-Case 'P4: ...with the value on it' { (Get-SbStableCount $abiRow 'menu-items').Value } '55'
# ⛔ THE DISAGREEMENT FORM IS A READING, NOT A PARSE FAILURE. The shell writes
# `55!=57` when the menubar it counted twice differed; a reader accepting only
# digits would call the anti-collapse signal a malformed row and the assertion
# would go NOT RUN -- silencing the one field written to catch that defect.
$abiSplitRow = $abiRow -replace 'menu-items=55', 'menu-items=55!=57'
Test-Case 'P4: the disagreement form PARSES' { (Get-SbStableCount $abiSplitRow 'menu-items').Ok } 'True'
Test-Case 'P4: ...and reports itself NOT stable' { (Get-SbStableCount $abiSplitRow 'menu-items').Stable } 'False'
Test-Case 'P4: ...carrying both readings' { $r = Get-SbStableCount $abiSplitRow 'menu-items'; "$($r.Value)/$($r.Other)" } '55/57'
Test-Case 'CONTROL: a non-numeric count refuses' { (Get-SbStableCount ($abiRow -replace 'menu-items=55', 'menu-items=xyz') 'menu-items').Ok } 'False'

# ---------------------------------------------------------------------------
# Get-SbMenuRowReading -- P4's arithmetic
# ---------------------------------------------------------------------------
# ⛔ THE PREFIX ARM. The completion-row pattern must match a MENU row that has
# NO verdict prefix (the real shape) and one that does (a bisected build), or a
# P4 clause silently reads NOT RUN over a run that measured the menubar.
Test-Case 'P4: the completion-row pattern matches a PREFIXLESS MENU row (the real shape)' { if ($menuRow -match (Get-SbRowPattern 'MENU' ' rebuilds=')) { 'matched' } else { 'MISSED' } } 'matched'
Test-Case 'P4: ...and still matches one carrying RUSTOK (a bisected build)' { if (($menuRow -replace "`tMENU", "`tRUSTOK MENU") -match (Get-SbRowPattern 'MENU' ' rebuilds=')) { 'matched' } else { 'MISSED' } } 'matched'
Test-Case 'P4: CONTROL -- it does not match the MENU REFUSED row' { if ("09:02:31`tRUSTFAIL MENU REFUSED structure-bytes=0 state-bytes=0 cause=open" -match (Get-SbRowPattern 'MENU' ' rebuilds=')) { 'matched' } else { 'MISSED' } } 'MISSED'
Test-Case 'P4: the MENU row reads' { (Get-SbMenuRowReading $menuRow).Ok } 'True'
Test-Case 'P4: items == enabled + disabled on the real row' { $r = Get-SbMenuRowReading $menuRow; $r.Items - ($r.Enabled + $r.Disabled) } '0'
Test-Case 'P4: state-age is read (it is a constant the row keeps deliberately)' { (Get-SbMenuRowReading $menuRow).StateAge } '0'
Test-Case 'P4: missed is read' { (Get-SbMenuRowReading $menuRow).Missed } '0'
# ⛔ THE ARITHMETIC MUTANT. Without this the sum clause is satisfied by a reader
# that returned the same number three times.
Test-Case 'P4: CONTROL -- a row whose counts do not close is still READ, and its arithmetic fails' { $r = Get-SbMenuRowReading ($menuRow -replace 'disabled=12', 'disabled=11'); "$($r.Ok):$($r.Items - ($r.Enabled + $r.Disabled))" } 'True:1'
# ⭐ `shortcuts-unparsed=` -- flask's fourth finding, given a reader. The
# fixture above is kenai's VERBATIM row and PREDATES the field, so it is the
# bisected-build arm for free; `$menuRowSc` is the shape the shell writes now.
$menuRowSc = "$menuRow shortcuts-unparsed=2"
Test-Case 'P4.3: the count is read when the row carries it' { (Get-SbMenuRowReading $menuRowSc).ShortcutsUnparsed } '2'
Test-Case 'P4.3: ...and the row still reads as a whole' { (Get-SbMenuRowReading $menuRowSc).Ok } 'True'
# ⛔ ABSENT IS NOT ZERO. A reader returning 0 for a row that never carried the
# field would report "every accelerator attached" about a build that cannot
# say. `ShortcutsApply` is the same $false-means-declines rule `raised=` uses.
Test-Case 'P4.3: CONTROL -- kenai''s real row PREDATES the field and declines it' { (Get-SbMenuRowReading $menuRow).ShortcutsApply } 'False'
Test-Case 'P4.3: ...declining, NOT reporting zero' { (Get-SbMenuRowReading $menuRow).ShortcutsUnparsed } '-1'
Test-Case 'P4.3: a row reporting genuinely zero APPLIES' { (Get-SbMenuRowReading "$menuRow shortcuts-unparsed=0").ShortcutsApply } 'True'
Test-Case 'P4.3: CONTROL -- a malformed count declines rather than reading' { (Get-SbMenuRowReading "$menuRow shortcuts-unparsed=xyz").ShortcutsApply } 'False'
Test-Case 'P4: CONTROL -- a MENU row missing a field REFUSES rather than reading -1' { (Get-SbMenuRowReading ($menuRow -replace ' missed=0', '')).Ok } 'False'
Test-Case 'P4: ...and names the field it could not read' { if ((Get-SbMenuRowReading ($menuRow -replace ' missed=0', '')).Reason -match 'missed') { 'named' } else { 'not named' } } 'named'

# ---------------------------------------------------------------------------
# P4.2 -- A LOST MENU NOTIFICATION, READ FROM BOTH ENDS
# ---------------------------------------------------------------------------
#
# ⛔ W2-7 REDDENED P4.2 ON A RUN THAT LOST NOTHING. kenai 2026-09-16, the q6 replay:
# MENU rows `seq 1 . 2 . 6 (missed=3) . 6 . 6 . 6`. `OnMenuChanged` reads the
# NEWEST `Menu`, so one notification drew seq 6 and reported the gap, and the
# three after it re-read seq 6 -- six rows for six publications, and nothing
# lost. The old clause asserted `missed=0` on every row and could not tell that
# from a loss. And the loss it exists for, a LAST notification that never
# arrives (a stale menubar), leaves no UI-side row at all.
#
# ⛔ THESE ROWS ARE WHAT THE NEW C# FORMAT STRINGS COMPOSE, NOT VERBATIM OFF THE
# BOX: no box has run this build. The first sitting on it replaces them, and a
# reader that disagrees with a real row is this file's defect.
$p42Tids = 'ui-tid=2 render-tid=4 paint-tid=4 present-tid=4 render-has-dispatcher=false'
function New-SbP42Pub([int]$Seq, [string]$Cause) {
    return "15:02:11`tMENU PUBLISHED seq=$Seq cause=$Cause $p42Tids"
}
function New-SbP42Menu([int]$Seq, [int]$Missed, [int]$Delivered, [int]$Coalesced) {
    return ("15:02:11`tMENU rebuilds=$Seq items=55 enabled=50 disabled=5 seq=$Seq state-age=0 " +
        "missed=$Missed delivered=$Delivered coalesced=$Coalesced shortcuts-unparsed=2")
}
# W2-7's run as this build writes it: the open and startup publications, the
# replay's four (select_all, click, again, undo), and six deliveries -- the
# first of the last four drawing seq 6, the other three finding it drawn.
$p42W27 = @(
    (New-SbP42Pub 1 'open'), (New-SbP42Pub 2 'startup'),
    (New-SbP42Menu 1 0 1 0), (New-SbP42Menu 2 0 2 0),
    (New-SbP42Pub 3 'mutation'), (New-SbP42Pub 4 'panel'), (New-SbP42Pub 5 'panel'), (New-SbP42Pub 6 'mutation'),
    (New-SbP42Menu 6 3 3 0), (New-SbP42Menu 6 0 4 1), (New-SbP42Menu 6 0 5 2), (New-SbP42Menu 6 0 6 3))
# Notification 4 dropped: five deliveries, and the menubar still reaches seq 6.
$p42LostMid = @($p42W27[0..8]) + (New-SbP42Menu 6 0 4 1) + (New-SbP42Menu 6 0 5 2)
# Notification 6 dropped after 3-5 were drawn: the menubar stops at seq 5.
$p42Stale = @($p42W27[0..3]) + (New-SbP42Pub 3 'mutation') + (New-SbP42Pub 4 'panel') + (New-SbP42Pub 5 'panel') +
    (New-SbP42Menu 5 2 3 0) + (New-SbP42Menu 5 0 4 1) + (New-SbP42Menu 5 0 5 2) + (New-SbP42Pub 6 'mutation')

Test-Case 'P4.2: CONTROL -- the MENU row pattern does not match a MENU PUBLISHED row' { if ((New-SbP42Pub 1 'open') -match (Get-SbRowPattern 'MENU' ' rebuilds=')) { 'matched' } else { 'MISSED' } } 'MISSED'
Test-Case 'P4.2: the publications are read, in order' { (Get-SbMenuPublished $p42W27).Seqs -join ',' } '1,2,3,4,5,6'
Test-Case 'P4.2: CONTROL -- a MENU row is not read as a publication' { (Get-SbMenuPublished @((New-SbP42Menu 1 0 1 0))).Seqs.Count } '0'
Test-Case 'P4.2: a publication with an unreadable seq is COUNTED unreadable, never skipped' { (Get-SbMenuPublished @("15:02:11`tMENU PUBLISHED seq=x cause=open $p42Tids")).Unreadable } '1'
Test-Case 'P4.2: delivered= is read' { (Get-SbMenuRowReading (New-SbP42Menu 6 0 5 2)).Delivered } '5'
Test-Case 'P4.2: coalesced= is read' { (Get-SbMenuRowReading (New-SbP42Menu 6 0 5 2)).Coalesced } '2'
Test-Case 'P4.2: ...and the pair applies' { (Get-SbMenuRowReading (New-SbP42Menu 6 0 5 2)).DeliveryApplies } 'True'
Test-Case 'P4.2: CONTROL -- kenai''s real row PREDATES the pair, reads, and declines it' { $r = Get-SbMenuRowReading $menuRow; "$($r.Ok):$($r.DeliveryApplies):$($r.Delivered)" } 'True:False:-1'
Test-Case 'P4.2: CONTROL -- half a pair declines' { (Get-SbMenuRowReading ((New-SbP42Menu 6 0 5 2) -replace ' coalesced=2', '')).DeliveryApplies } 'False'
Test-Case 'P4.2: W2-7''s coalesce -- six deliveries of six publications -- PASSES' { (Get-SbMenuDeliveryVerdict $p42W27).Verdict } 'PASS'
Test-Case 'P4.2: CONTROL -- those same rows carry missed=3, which the OLD clause read as a loss' { $s = 0; foreach ($r in $p42W27) { $m = Get-SbMenuRowReading $r; if ($m.Ok) { $s += $m.Missed } }; $s } '3'
Test-Case 'P4.2: a notification lost MID-BURST FAILS' { (Get-SbMenuDeliveryVerdict $p42LostMid).Verdict } 'FAIL'
Test-Case 'P4.2: ...naming the count that never arrived, not a stale menubar' { $d = (Get-SbMenuDeliveryVerdict $p42LostMid).Detail; if ($d -match '^1 menu notification\(s\) never arrived' -and $d -notmatch 'STALE') { 'named' } else { $d } } 'named'
Test-Case 'P4.2: the LAST notification lost -- a STALE MENUBAR -- FAILS' { (Get-SbMenuDeliveryVerdict $p42Stale).Verdict } 'FAIL'
Test-Case 'P4.2: ...and says STALE, naming both seqs' { $d = (Get-SbMenuDeliveryVerdict $p42Stale).Detail; if ($d -match '^STALE MENUBAR' -and $d -match 'seq 6' -and $d -match 'seq 5') { 'named' } else { $d } } 'named'
Test-Case 'P4.2: CONTROL -- the stale run''s last row delivered all it saw, so only the published seq catches it' { $r = Get-SbMenuRowReading $p42Stale[-2]; "$($r.Seq):$($r.Delivered)" } '5:5'
Test-Case 'P4.2: publications and NO MENU row FAIL -- once the producer speaks, absent is not zero' { (Get-SbMenuDeliveryVerdict @($p42W27[0], $p42W27[1])).Verdict } 'FAIL'
Test-Case 'P4.2: CONTROL -- kenai''s pre-producer row alone is NOT RUN, and says why' { $v = Get-SbMenuDeliveryVerdict @($menuRow); if ($v.Verdict -eq 'NOT RUN' -and $v.Detail -match 'predates') { 'declined' } else { "$($v.Verdict): $($v.Detail)" } } 'declined'
Test-Case 'P4.2: a run with no menu at all is NOT RUN' { (Get-SbMenuDeliveryVerdict @($abiRow)).Verdict } 'NOT RUN'
Test-Case 'P4.2: publications beside an older build''s MENU rows are NOT RUN, never compared with a default' { (Get-SbMenuDeliveryVerdict @($p42W27[0], $p42W27[1], $menuRow)).Verdict } 'NOT RUN'
Test-Case 'P4.2: two processes in one slice (seq 1,2,1,2) are NOT RUN, never compared' { $v = Get-SbMenuDeliveryVerdict (@($p42W27[0..3]) + @($p42W27[0..3])); if ($v.Verdict -eq 'NOT RUN' -and $v.Detail -match '1,2,1,2') { 'declined' } else { "$($v.Verdict): $($v.Detail)" } } 'declined'
Test-Case 'P4.2: more deliveries than publications FAIL as the instrument''s own defect' { $v = Get-SbMenuDeliveryVerdict (@($p42W27) + (New-SbP42Menu 6 0 7 4)); if ($v.Verdict -eq 'FAIL' -and $v.Detail -match 'instrument') { 'named' } else { "$($v.Verdict): $($v.Detail)" } } 'named'
Test-Case 'P4.2: every verdict above carries a detail and the P4.2 key' { $bad = 0; foreach ($x in @($p42W27, $p42LostMid, $p42Stale, @($menuRow), @($abiRow))) { $v = Get-SbMenuDeliveryVerdict $x; if ([string]::IsNullOrWhiteSpace($v.Detail) -or ($v.Name -split ' ')[0] -ne 'P4.2') { $bad++ } }; $bad } '0'
Test-Case 'P4.2 wait: the delivered W2-7 run is settled' { Test-SbMenuSettled $p42W27 } 'True'
Test-Case 'P4.2 wait: the same run read BEFORE its last delivery is not' { Test-SbMenuSettled $p42W27[0..10] } 'False'
Test-Case 'P4.2 wait: publications with no MENU row yet are not settled' { Test-SbMenuSettled @($p42W27[0], $p42W27[1]) } 'False'
Test-Case 'P4.2 wait: a run that published nothing owes no wait' { Test-SbMenuSettled @($abiRow) } 'True'
Test-Case 'P4.2 wait: CONTROL -- an early read of W2-7 judges it STALE, which is why the wait exists' { (Get-SbMenuDeliveryVerdict $p42W27[0..7]).Detail -match '^STALE' } 'True'

# ---------------------------------------------------------------------------
# `Get-SbSceneRefusals` -- THE READER TWO WAITS INSIDE A RUN NOW DEPEND ON
# ---------------------------------------------------------------------------
#
# ⛔ IT SHIPPED WITH NO ARM AT ALL, AND THE MUTANT IS THE ARGUMENT FOR THESE
# CASES. Make the function `return @()` unconditionally and BOTH inside-run
# waits silently revert to burning their full 90 s -- while this file stays at
# its full count, `check_scene_tables` stays OK and CI stays green, because the
# only consumers are two `Wait-SbRow` calls that need a desktop to reach. A
# producer needs a consumer that can RED.
#
# ⭐ AND THE CASES BELOW ARE BEHAVIOURAL, NOT SHAPE CHECKS. `RUSTFAIL RETAINED `
# was prescribed in a routed ruling on 2026-09-09 on the strength of its nine
# sibling scenes, and at that moment it matched NOTHING that scene could print.
# A pattern is only worth what it matches, so every case here drives it against
# a row.

# ⛔ `@(...)` AROUND THE CALL BEFORE `[0]`, AND IT IS NOT DECORATION. A
# one-element array leaves a function as a SCALAR, and `'RUSTFAIL RETAINED '[0]`
# is the CHARACTER 'R' -- which matches every row on this page, so the positive
# arm would pass for the wrong reason and the control would fail.
$refusalRow = "02:03:01`tRUSTFAIL RETAINED FAILED: no swapchain ui-tid=0 render-tid=0"
$refusalOther = "02:03:01`tRUSTFAIL POINTER FAILED: no swapchain ui-tid=0 render-tid=0"
$successRow = "02:03:01`tRUSTOK RETAINED 'tiger.svg' (1024 bytes) in the HELD engine; loads(shell)=1"

Test-Case 'REFUSALS: a declared scene yields its class pattern' { (Get-SbSceneRefusals 'retained') -join '|' } 'RUSTFAIL RETAINED '
Test-Case 'REFUSALS: the pattern MATCHES that scene''s refusal row' { if ($refusalRow -match @(Get-SbSceneRefusals 'retained')[0]) { 'matched' } else { 'MISSED' } } 'matched'
# ⛔ THE ARM THAT STOPS A WAIT ENDING EARLY. `Done` and `Refused` answer
# different questions precisely because a success pattern here would end a wait
# on a row saying nothing about its own subject.
Test-Case 'REFUSALS: CONTROL -- it does NOT match that scene''s SUCCESS row' { if ($successRow -match @(Get-SbSceneRefusals 'retained')[0]) { 'matched' } else { 'MISSED' } } 'MISSED'
Test-Case 'REFUSALS: CONTROL -- it does NOT match another scene''s refusal row' { if ($refusalOther -match @(Get-SbSceneRefusals 'retained')[0]) { 'matched' } else { 'MISSED' } } 'MISSED'
# ⛔⛔ THE PAIR BELOW IS THE ONE WORTH READING, AND IT IS A DEFECT #145 SHIPPED.
# `+` is NOT safe against this reader. A PowerShell function whose output
# stream is empty evaluates to `$null` in a parenthesised call, so
# `@('DUMP ...') + (Get-SbSceneRefusals $Scene)` was a TWO-element list for
# every scene with no `Refused` key -- and `[string[]]` then turned the second
# element into `''`, a pattern that matches EVERY row. A wait built that way
# ends at 0s on the last unrelated line and reports it as its subject.
# `Get-SbWaitPatterns` is the fix and these are its arms.
Test-Case 'PATTERNS: a declared scene contributes its refusal beside the caller''s own' { (Get-SbWaitPatterns @('DUMP sb-doc-before\.json bytes=') 'retained') -join '|' } 'DUMP sb-doc-before\.json bytes=|RUSTFAIL RETAINED '
Test-Case 'PATTERNS: an unknown scene leaves the caller''s list EXACTLY as it was' { (Get-SbWaitPatterns @('DUMP sb-doc-before\.json bytes=') 'no-such-scene') -join '|' } 'DUMP sb-doc-before\.json bytes='
Test-Case 'PATTERNS: ...and contributes NO empty pattern -- the defect itself' { $p = Get-SbWaitPatterns @('DUMP sb-doc-before\.json bytes=') 'no-such-scene'; @($p | Where-Object { [string]::IsNullOrWhiteSpace($_) }).Count } '0'
# ⛔ AND THE BACKSTOP, WHICH CLOSES THE CLASS RATHER THAN THE INSTANCE: any
# caller that reaches the row reader with an empty pattern is REFUSED BY NAME.
# `'' -match ''` is true for every row, so the silent version of this returns a
# confident answer about the wrong line.
Test-Case 'PATTERNS: CONTROL -- an empty pattern REFUSES rather than matching every row' { try { Select-SbRow @('a','b') ''; 'matched' } catch { if ("$($_.Exception.Message)" -match 'refusing to match every row') { 'refused' } else { 'wrong refusal' } } } 'refused'
Test-Case 'PATTERNS: CONTROL -- a real pattern still selects' { Select-SbRow @('alpha','beta') 'be' } 'beta'
# ⛔ THE ANTI-VACUITY ARM, AND IT IS THE ONE THAT KILLS THE `return @()` MUTANT.
# Every case above names ONE scene; a reader that answered only for `retained`
# would pass all of them. This one asks the whole table, and it reds for a
# neutered reader AND for an entry that loses its key.
# ⭐ `scripts/check_scene_refusal_labels.py` is the other half: it holds the C#
# side, that every refusal a scene can return begins with the prefix these
# patterns anchor on. Neither half is checkable from where the other lives.
Test-Case 'REFUSALS: EVERY scene in the table yields a non-empty pattern list' {
    $missing = @()
    foreach ($s in $sceneSpec.Keys) { if ((Get-SbSceneRefusals $s).Count -lt 1) { $missing += $s } }
    if ($missing.Count -eq 0) { "all $($sceneSpec.Keys.Count)" } else { "MISSING: $($missing -join ',')" }
} "all $($sceneSpec.Keys.Count)"
Test-Case 'REFUSALS: CONTROL -- the table is not empty, so the case above is not vacuous' { if ($sceneSpec.Keys.Count -ge 8) { 'populated' } else { "only $($sceneSpec.Keys.Count)" } } 'populated'

# ---------------------------------------------------------------------------
# `Get-SbSceneVerdict` -- THE COMPLETION LINE CLASSIFIES, IT DOES NOT COMPLETE
# ---------------------------------------------------------------------------
#
# ⛔ THE CASE THAT MATTERS IS `refusedAndDone`, AND IT IS THE MEASURED DEFECT,
# NOT A HYPOTHETICAL. On kenai 2026-09-09 a `retained` run on a bad document
# refused in under a second AND had its `A'` row written anyway, because the
# `SB_RESIZE` walk runs independently of the scene's return value. The verdict
# line read `ok  : scene 'retained' completed` over a hash of a blank white
# surface. Both rows are in the region; the refusal must win.
#
# ⭐ AND THE ORDER OF THE ROWS IS DELIBERATELY WRONG-WAY-ROUND IN THAT FIXTURE:
# `A'` comes AFTER the refusal. The whole point of the ruling is that arrival
# order stops being an input, so the fixture is built to fail a reader that
# takes "whichever came last".

$refusedRow  = "02:03:01`tRUSTFAIL RETAINED NOT RUN: uncalibrated SVG 'x.svg' -- O1 compares hashes"
$aPrimeRow   = "02:03:02`tA' surface=1000x600 hash=deadbeef"
$retainedOk  = "02:03:02`tRUSTOK RETAINED 'tiger.svg' (1024 bytes) in the HELD engine"
$refusedAndDone = @($refusedRow, $aPrimeRow)

Test-Case 'VERDICT: a clean run with a Done row reads DONE' { (Get-SbSceneVerdict @($retainedOk, $aPrimeRow) 'retained' $aPrimeRow).Verdict } 'DONE'
Test-Case 'VERDICT: no Done row and no refusal reads TIMEOUT' { (Get-SbSceneVerdict @($retainedOk) 'retained' $null).Verdict } 'TIMEOUT'
# ⛔⛔ THE MEASURED DEFECT. Before the classifier this returned "completed".
Test-Case 'VERDICT: a refusal WITH a Done row reads REFUSED, not DONE' { (Get-SbSceneVerdict $refusedAndDone 'retained' $aPrimeRow).Verdict } 'REFUSED'
Test-Case 'VERDICT: ...and it quotes the SCENE''s row, not the row that ended the wait' { (Get-SbSceneVerdict $refusedAndDone 'retained' $aPrimeRow).Row.Trim() } $refusedRow.Trim()
# ⭐ ORDER IS NOT AN INPUT: the same two rows the other way round, same verdict.
Test-Case 'VERDICT: CONTROL -- reversing the row order changes nothing' { (Get-SbSceneVerdict @($aPrimeRow, $refusedRow) 'retained' $aPrimeRow).Verdict } 'REFUSED'
# ⛔ A REFUSAL WITH NO Done ROW IS STILL REFUSED, NEVER TIMEOUT. The two have
# different remedies and a timeout's sentence tells the reader nothing.
Test-Case 'VERDICT: a refusal with NO Done row is REFUSED, not TIMEOUT' { (Get-SbSceneVerdict @($refusedRow) 'retained' $null).Verdict } 'REFUSED'
# ⛔ CROSS-SCENE CONTROL, AND IT IS THE ARM THAT MAKES STEP (0) LOAD-BEARING:
# another scene's refusal must NOT convict this one. Before every refusal path
# carried its scene's prefix, this is the arm that could not have been written.
Test-Case 'VERDICT: CONTROL -- another scene''s refusal does not convict this one' { (Get-SbSceneVerdict @("02:03:01`tRUSTFAIL POINTER FAILED: no swapchain", $aPrimeRow) 'retained' $aPrimeRow).Verdict } 'DONE'
# ⭐ AND THE SUCCESS ROW OF THE SAME SCENE IS NOT A REFUSAL -- `RUSTOK` vs
# `RUSTFAIL` is the whole discriminator, and a pattern missing the verdict
# prefix would convict every healthy run.
Test-Case 'VERDICT: CONTROL -- the scene''s own SUCCESS row is not a refusal' { (Get-SbSceneVerdict @($retainedOk, $aPrimeRow) 'retained' $aPrimeRow).Verdict } 'DONE'
Test-Case 'VERDICT: an unknown scene has no refusals, so a Done row still reads DONE' { (Get-SbSceneVerdict @($refusedRow) 'no-such-scene' $aPrimeRow).Verdict } 'DONE'

# ---------------------------------------------------------------------------
# THE O4 ARM SUMMARY LINE (STATUS-flask section 72, jas) -- `Format-SbArmSummary`
# ---------------------------------------------------------------------------
#
# ⛔ WHY IT IS A PURE FUNCTION AND WHY ITS ARMS LIVE HERE. The line it builds is
# the one a reader parses to tell "the whole arm ran" from "one key is missing",
# and it is emitted by `verify_window.ps1`, which cannot run without a Windows
# desktop. CI runs THIS file on Windows with no app. Same argument as the chooser.
#
# ⛔⛔ AND IT DOES NOT COUNT BY THE ANCHORED PREFIX ALONE, WHICH IS WHAT THE
# COMMISSION ASKED FOR. `^<prefix>(\.| )` is right for `O4.C2` and WRONG for the
# bare `O4`: the `:768` loop DECLARES `O4.C1 gesture` and `O4.C2 gesture` as
# NOT RUN in every run, and both of those anchor-match `^O4(\.| )`. A run whose
# arm is `O4` would have counted its two scoped-OUT siblings as its own keys and
# reported 13 where the arm is 11 -- the section 66 lesson (`O4.` hides inside
# `O4.C2.`) firing one level further up than the commission spotted it.
# ⇒ A KEY BELONGS TO THE **LONGEST DECLARED ARM** THAT ANCHOR-MATCHES IT. That
# rule subsumes the anchored rule, gives the same answer for `O4.C2`, and is the
# only one that is correct for all three arms. Arms A7/A7b are that case.
function New-SbArmFixture([string[]]$Spec) {
    $l = New-Object System.Collections.Generic.List[object]
    foreach ($s in $Spec) {
        $p = $s -split '\|'
        $l.Add([pscustomobject]@{ Name = $p[0]; Verdict = $p[1]; Detail = ''; Row = '' })
    }
    ,$l
}
$ARMS3 = @('O4', 'O4.C1', 'O4.C2')

# A1 -- THE COMMISSION'S OWN CASE: `O4.C2.1` and `O4.C21.x` must count ONE.
$fxAnchor = Get-SbFixture { New-SbArmFixture @('O4.C2.1|PASS', 'O4.C21.x|PASS') }
Test-Case 'ARM: anchored -- O4.C21.x does NOT count under O4.C2' `
    { (Format-SbArmSummary $fxAnchor 'O4.C2' '' $ARMS3).Split(':')[1].Trim().Split(' ')[0] } '1'
# A1b -- MUTATION CONTROL: the fixture is not vacuous. An UNANCHORED `StartsWith`
#        count over the same two rows is 2, so A1 is discriminating, not decorative.
Test-Case 'ARM: MUTATION CONTROL -- an unanchored count over that fixture would be 2' `
    { @($fxAnchor | Where-Object { $_.Name.StartsWith('O4.C2') }).Count } '2'

# A2 -- AN ARM THAT SELECTED NOTHING PRINTS `0 key(s)`. It must never omit the line:
#       an absent line and a zero are the two states this whole file exists to separate.
$fxNone = Get-SbFixture { New-SbArmFixture @('O9.1|PASS') }
Test-Case 'ARM: an arm that selected nothing still prints its line, with 0 key(s)' `
    { if ((Format-SbArmSummary $fxNone 'O4.C2' '' $ARMS3) -match '(\d+) key\(s\)') { $Matches[1] } else { 'NO LINE' } } '0'

# A3 -- THE THREE VERDICTS SPLIT, and NOT RUN is counted as itself.
$fxMixed = Get-SbFixture { New-SbArmFixture @('O4.C2 gesture|NOT RUN', 'O4.C2.1|PASS', 'O4.C2.2|FAIL', 'O4.C2.3|PASS') }
Test-Case 'ARM: the split reads 2 PASS, 1 FAIL, 1 NOT RUN' `
    { if ((Format-SbArmSummary $fxMixed 'O4.C2' '' $ARMS3) -match '\((\d+) PASS, (\d+) FAIL, (\d+) NOT RUN\)') { "$($Matches[1])/$($Matches[2])/$($Matches[3])" } else { 'NO MATCH' } } '2/1/1'
# A3b -- and the total is the sum, i.e. the line CLOSES, same law as the summary above it.
Test-Case 'ARM: the key count equals PASS+FAIL+NOT RUN (the line closes)' `
    { if ((Format-SbArmSummary $fxMixed 'O4.C2' '' $ARMS3) -match '(\d+) key\(s\) verdicted under it \((\d+) PASS, (\d+) FAIL, (\d+) NOT RUN\)') { [int]$Matches[1] - ([int]$Matches[2] + [int]$Matches[3] + [int]$Matches[4]) } else { 'NO MATCH' } } '0'

# A4 -- A SPACE SUFFIX IS A SUFFIX. `O4.C2 gesture` is the key the whole arm hangs on.
Test-Case 'ARM: the space-separated suffix (O4.C2 gesture) is counted' `
    { $f = New-SbArmFixture @('O4.C2 gesture|PASS'); (Format-SbArmSummary $f 'O4.C2' '' $ARMS3) -match '1 key\(s\)' } 'True'
# A4b -- CONTROL: the BARE prefix with no suffix at all is NOT a key of the arm.
Test-Case 'ARM: CONTROL -- a bare "O4.C2" with no suffix is not counted' `
    { $f = New-SbArmFixture @('O4.C2|PASS'); (Format-SbArmSummary $f 'O4.C2' '' $ARMS3) -match '0 key\(s\)' } 'True'

# A5 -- THE UNSELECTED ARMS ARE DECLARED, in the order the :768 loop declares them.
Test-Case 'ARM: the unselected arms are named' `
    { if ((Format-SbArmSummary $fxMixed 'O4.C2' '' $ARMS3) -match 'unselected arms declared: (.+) ---$') { $Matches[1] } else { 'NO MATCH' } } 'O4, O4.C1'

# A6 -- THE WHOLE LINE, BYTE FOR BYTE, IN THE SHAPE THE COMMISSION SPECIFIED.
#       11 keys is the FULL arm on a gesture run (12 suffixes, the gesture verdicts the other 11).
$fx11 = Get-SbFixture {
    New-SbArmFixture (@('O4.C2 gesture|PASS') + (1..10 | ForEach-Object { "O4.C2.$_|PASS" }) +
                      @('O4 gesture|NOT RUN', 'O4.C1 gesture|NOT RUN'))
}
Test-Case 'ARM: the full line, exactly as section 72 specified it' `
    { Format-SbArmSummary $fx11 'O4.C2' ' [SB_SYNTH_DRAG seam control]' $ARMS3 } `
    "  --- O4 arm 'O4.C2' [SB_SYNTH_DRAG seam control]: 11 key(s) verdicted under it (11 PASS, 0 FAIL, 0 NOT RUN); unselected arms declared: O4, O4.C1 ---"

# A7 -- ⛔ THE CORRECTION. Same fixture, but the run's arm is the BARE `O4`. Its own
#       own key is `O4 gesture` and nothing else: the two DECLARED siblings, and every
#       key hanging off them, belong to THEM. Anchored-only reads 13 here; the arm is 1.
Test-Case 'ARM: the bare O4 owns ONLY its own key, never its declared siblings' `
    { if ((Format-SbArmSummary $fx11 'O4' '' $ARMS3) -match '(\d+) key\(s\)') { $Matches[1] } else { 'NO MATCH' } } '1'
# A7b -- MUTATION CONTROL: anchored-only over that same fixture annexes 13, so A7
#        is pinning a real difference and not restating A2.
Test-Case 'ARM: MUTATION CONTROL -- anchored-only would have annexed all 13 to O4' `
    { @($fx11 | Where-Object { $_.Name -match '^O4(\.| )' }).Count } '13'
# A7c -- and the bare O4 DOES own its own suffixes when they are present.
Test-Case 'ARM: CONTROL -- the bare O4 still owns O4.1 and O4 gesture' `
    { $f = New-SbArmFixture @('O4 gesture|PASS', 'O4.1|PASS', 'O4.C2.1|PASS')
      if ((Format-SbArmSummary $f 'O4' '' $ARMS3) -match '(\d+) key\(s\)') { $Matches[1] } else { 'NO MATCH' } } '2'

# A8 -- A REGEX METACHARACTER IN AN ARM NAME IS A NAME, NOT A PATTERN.
Test-Case 'ARM: a prefix is escaped, never used as a pattern' `
    { $f = New-SbArmFixture @('O4xC2.1|PASS'); (Format-SbArmSummary $f 'O4.C2' '' @('O4.C2')) -match '0 key\(s\)' } 'True'

# ---------------------------------------------------------------------------
# Q6 -- THE ALIGN PANE, READ OFF ITS OWN ROWS (W2-6)
# ---------------------------------------------------------------------------
#
# ⛔ NO BOX HAS RUN W2-5 OR W2-6, SO THESE ROWS ARE NOT VERBATIM OFF kenai. Each
# is the literal its C# format string composes -- `Canvas.ApplyPanelOpen`,
# `ApplyPanelClick`, `ApplyPanelSynth`, `ApplyOp`, the hash row in
# `RepaintOnce`; `MainWindow.BuildPane`, `ReportPaneIcons`, `DrawPane` -- filled
# with what the real Align plan carries at 228 on this sitting's document
# (22 leaves: 4 text, 17 icon buttons, 1 input; 17 icons; height 168; 10960
# bytes; measured through `jas_panel_plan`). W2-7's first sitting is what
# replaces them with the box's own lines, and a reader that disagrees with a
# real row is this file's defect, not the app's.
function New-SbQ6Row([string]$Status) {
    return "15:02:11`tSB_MODE=(default:offscreen)`tSB_SIZE=(window)`tSB_FRAMES=(default:60)`t" + $Status
}
$q6Tids = 'ui-tid=2 render-tid=4 paint-tid=4 present-tid=4 render-has-dispatcher=false'
$q6Who = 'panel=align_panel_content widget=align_left_button'
function New-SbQ6Channel([string]$Class) {
    return '{"panel_event":"' + $Class + '","detail":"align_left_button"}'
}
function New-SbQ6Hash([string]$Label, [string]$Hex, [string]$Surface = '2502x1350') {
    return "RUSTOK $Label surface=$Surface hash=$Hex engines-created=1 engines-freed=0 loads(shell)=1 $q6Tids"
}
$q6HashA = '1' * 64
$q6HashS = '2' * 64
$q6HashM = '3' * 64
$q6DocA = 'a' * 16
$q6DocS = 'b' * 16
$q6DocM = 'c' * 16
function New-SbQ6Done([string]$Docs, [string]$Selected = '4') {
    return "PANEL SYNTH DONE $q6Who selected=$Selected doc-sha=$Docs $q6Tids"
}

# The whole run, in the order the shell writes it. `$Over` replaces a step by
# key, and a `$null` value DELETES it, so every variant below is a one-key
# mutation of the healthy run and nothing else.
function New-SbQ6Fixture([hashtable]$Over = @{}) {
    $steps = [ordered]@{
        open    = "PANEL OPEN panel=align_panel_content avail-w=228 leaves=22 chrome=0 containers=0 unjoined=0 withheld=0 icons=17 icons-missing=0 height=168 crossings=2 bytes=10960 plan-bytes=10960 seq=1 $q6Tids"
        built   = 'PANEL BUILT panel=align_panel_content build=1 leaves=22 texts=4 buttons=17 inputs=1 unmaterialized=0 unaddressable=0 icon-loads=17 icon-text=0'
        repaint = "RUSTOK REPAINT events_total=3 distinct_sizes=1 arrivals=none frames=1 cause=hash resizes-in-drain=0 surface=2502x1350 paint=1.20ms present=0.40ms occluded=0 loads(shell)=1 $q6Tids"
        h0      = (New-SbQ6Hash 'SYNTH-H0' $q6HashA)
        c0      = "PANEL CLICK REFUSED $q6Who via=synth:no-selection channel=$(New-SbQ6Channel 'Disabled') $q6Tids"
        h0b     = (New-SbQ6Hash 'SYNTH-H0B' $q6HashA)
        select  = "RUSTOK SYNTH-SELECT-ALL applied=0 can-undo=false can-redo=false $q6Tids"
        hs      = (New-SbQ6Hash 'SYNTH-HS' $q6HashS)
        c1      = "PANEL CLICK $q6Who via=synth:click outcome=changed changed-rows=0 doc-changed=true delta-mismatch=0 channel=(clear) $q6Tids"
        h1      = (New-SbQ6Hash 'SYNTH-H1' $q6HashM)
        c2      = "PANEL CLICK $q6Who via=synth:again outcome=unchanged changed-rows=0 doc-changed=false delta-mismatch=0 channel=$(New-SbQ6Channel 'Unchanged') $q6Tids"
        h1b     = (New-SbQ6Hash 'SYNTH-H1B' $q6HashM)
        undo    = "RUSTOK SYNTH-UNDO applied=1 can-undo=false can-redo=true $q6Tids"
        h2      = (New-SbQ6Hash 'SYNTH-H2' $q6HashS)
        done    = (New-SbQ6Done "$q6DocA/$q6DocA/$q6DocS/$q6DocM/$q6DocM/$q6DocS")
        icons   = 'PANEL ICONS panel=align_panel_content build=1 svg=17 text=0 failed=0 icon=SVG'
        drawn   = 'PANEL DRAWN panel=align_panel_content seq=1 cause=open missed=0 rebuilt=true controls=22 disabled=15 checked=1 hidden=0 pane-dips=236x1350 canvas-dips=1668x900'
    }
    foreach ($k in $Over.Keys) {
        if (-not $steps.Contains($k)) { throw "New-SbQ6Fixture: no step '$k'" }
        $steps[$k] = $Over[$k]
    }
    $out = @()
    foreach ($k in $steps.Keys) {
        if ($null -ne $steps[$k]) { $out += (New-SbQ6Row $steps[$k]) }
    }
    return $out
}
$q6NoSynth = @{ h0 = $null; c0 = $null; h0b = $null; select = $null; hs = $null; c1 = $null
                h1 = $null; c2 = $null; h1b = $null; undo = $null; h2 = $null; done = $null }

# `Q6.1=PASS Q6.2=PASS ...`, in the order the reader emits them.
function Format-SbQ6($Verdicts) {
    return (@($Verdicts) | ForEach-Object { "$(($_.Name -split ' ')[0])=$($_.Verdict)" }) -join ' '
}
function Get-SbQ6Summary([hashtable]$Over = @{}, [string]$Scene = 'app', [string]$Synth = 'align_left_button') {
    return Format-SbQ6 (Get-SbPaneVerdicts (New-SbQ6Fixture $Over) $Scene $Synth)
}
# Does ANY of a wait's patterns select a row? The wait's own question, asked the
# wait's own way (`Wait-SbRow` ends on the first pattern that selects).
function Test-SbQ6WaitEnds($Wait, $Rows) {
    foreach ($p in $Wait.Patterns) { if ($null -ne (Select-SbRow $Rows $p)) { return 'ENDS' } }
    return 'WAITS'
}
$q6AllPass = 'Q6.1=PASS Q6.2=PASS Q6.3=PASS Q6.4=PASS Q6.5=PASS Q6.C1=PASS Q6.C2=PASS'

# ---- the waits: which rows a run must wait for after its completion row ----
# `app`'s completion row is written BEFORE the pane opens, so a reader of the
# rows snapshotted at `Done` would find no pane at all.
Test-Case 'Q6 WAIT: a scene that opens no pane waits for nothing' `
    { @(Get-SbPaneWaits 'retained' 'align_left_button').Count } '0'
Test-Case 'Q6 WAIT: app without the replay waits for the drawn pane only' `
    { (@(Get-SbPaneWaits 'app' '') | ForEach-Object { $_.Label }) -join ' | ' } 'the PANEL DRAWN row'
Test-Case 'Q6 WAIT: app with the replay waits for the replay first, then the pane' `
    { (@(Get-SbPaneWaits 'app' 'align_left_button') | ForEach-Object { $_.Label }) -join ' | ' } 'the PANEL SYNTH DONE row | the PANEL DRAWN row'
# ⛔ THE SHELL'S PREDICATE, NOT A NEARBY ONE: whitespace is UNSET there
# (`string.IsNullOrWhiteSpace`), so a harness waiting on a replay the shell
# never queued would burn its whole timeout on every such run.
Test-Case 'Q6 WAIT: a whitespace knob is unset, exactly as the shell reads it' `
    { @(Get-SbPaneWaits 'app' '   ').Count } '1'
Test-Case 'Q6 WAIT: the pane wait ends on the drawn row' `
    { Test-SbQ6WaitEnds (@(Get-SbPaneWaits 'app' '')[0]) (New-SbQ6Fixture $q6NoSynth) } 'ENDS'
# ⛔ AND IT DOES NOT END ON A CLICK'S RED: a delta mismatch says nothing about
# whether the pane has been drawn, and ending there reads a drawn pane as absent.
Test-Case 'Q6 WAIT: the pane wait does not end on a click row''s RUSTFAIL' `
    { Test-SbQ6WaitEnds (@(Get-SbPaneWaits 'app' '')[0]) @(New-SbQ6Row "RUSTFAIL PANEL CLICK $q6Who via=synth:click outcome=changed changed-rows=1 doc-changed=true delta-mismatch=1 channel=(clear) $q6Tids") } 'WAITS'
Test-Case 'Q6 WAIT: the pane wait ends on the plan''s own refusal' `
    { Test-SbQ6WaitEnds (@(Get-SbPaneWaits 'app' '')[0]) @(New-SbQ6Row "RUSTFAIL PANEL REFUSED panel=align_panel_content cause=open -- jas_panel_plan returned the empty span $q6Tids") } 'ENDS'
Test-Case 'Q6 WAIT: the replay wait ends on the replay''s own refusal' `
    { Test-SbQ6WaitEnds (@(Get-SbPaneWaits 'app' 'x')[0]) @(New-SbQ6Row "RUSTFAIL PANEL SYNTH REFUSED panel=align_panel_content widget=x -- no leaf of the open plan has that id; it has 1: align_left_button $q6Tids") } 'ENDS'
Test-Case 'Q6 WAIT: the replay wait does not end on everything before its last row' `
    { Test-SbQ6WaitEnds (@(Get-SbPaneWaits 'app' 'align_left_button')[0]) (New-SbQ6Fixture @{ done = $null }) } 'WAITS'
Test-Case 'Q6 WAIT: CONTROL -- the replay wait ends on the healthy run' `
    { Test-SbQ6WaitEnds (@(Get-SbPaneWaits 'app' 'align_left_button')[0]) (New-SbQ6Fixture) } 'ENDS'

# ---- the verdicts -----------------------------------------------------------
Test-Case 'Q6: the healthy run passes every clause' { Get-SbQ6Summary } $q6AllPass
Test-Case 'Q6: a scene that opens no pane reads NOT RUN on every clause' `
    { Get-SbQ6Summary $q6NoSynth 'retained' '' } 'Q6.1=NOT RUN Q6.2=NOT RUN Q6.3=NOT RUN Q6.4=NOT RUN Q6.5=NOT RUN Q6.C1=NOT RUN Q6.C2=NOT RUN'
Test-Case 'Q6: app without the replay asserts the open and names the replay NOT RUN' `
    { Get-SbQ6Summary $q6NoSynth 'app' '' } 'Q6.1=PASS Q6.2=PASS Q6.3=PASS Q6.4=NOT RUN Q6.5=NOT RUN Q6.C1=NOT RUN Q6.C2=NOT RUN'
# ⛔ THE KNOB ON A SCENE WITH NO PANE IS A FAILURE, NEVER A QUIET NOT RUN: the
# run was asked for a replay and the shell refused it.
# flask, 2026-09-25: a replay on a NON-Align panel is not judged by Align's
# contract. The one-key mutation is the DONE row's panel; the healthy Align
# fixture above stays all-PASS, which is this case's control.
Test-Case 'Q6: a replay on another panel leaves the four Align clauses NOT RUN' `
    { Get-SbQ6Summary @{ done = ((New-SbQ6Done "$q6DocA/$q6DocA/$q6DocS/$q6DocM/$q6DocM/$q6DocS") -replace 'panel=align_panel_content', 'panel=artboards_panel_content') } 'app' 'ap_new' } 'Q6.1=PASS Q6.2=PASS Q6.3=PASS Q6.4=NOT RUN Q6.5=NOT RUN Q6.C1=NOT RUN Q6.C2=NOT RUN'
Test-Case 'Q6: the replay asked on a scene with no pane FAILS Q6.4' `
    { Get-SbQ6Summary @{} 'retained' 'align_left_button' } 'Q6.1=NOT RUN Q6.2=NOT RUN Q6.3=NOT RUN Q6.4=FAIL Q6.5=NOT RUN Q6.C1=NOT RUN Q6.C2=NOT RUN'

# The open.
Test-Case 'Q6.1: no open row under app FAILS, and what reads it is NOT RUN' `
    { Get-SbQ6Summary @{ open = $null } } 'Q6.1=FAIL Q6.2=NOT RUN Q6.3=NOT RUN Q6.4=PASS Q6.5=PASS Q6.C1=PASS Q6.C2=PASS'
Test-Case 'Q6.1: the plan''s own refusal FAILS and is quoted' `
    { $v = @(Get-SbPaneVerdicts (New-SbQ6Fixture @{ open = "RUSTFAIL PANEL REFUSED panel=align_panel_content cause=open -- jas_panel_plan returned the empty span $q6Tids" }) 'app' '')
      "$($v[0].Verdict) $($v[0].Row -match 'PANEL REFUSED')" } 'FAIL True'
Test-Case 'Q6.1: an unparseable plan FAILS' `
    { Get-SbQ6Summary @{ open = "PANEL OPEN panel=align_panel_content avail-w=228 plan=UNPARSEABLE(JsonException) crossings=2 bytes=10960 plan-bytes=10960 seq=1 $q6Tids" } } 'Q6.1=FAIL Q6.2=PASS Q6.3=NOT RUN Q6.4=PASS Q6.5=PASS Q6.C1=PASS Q6.C2=PASS'
Test-Case 'Q6.1: a bound row the layout never placed FAILS' `
    { Get-SbQ6Summary @{ open = "PANEL OPEN panel=align_panel_content avail-w=228 leaves=22 chrome=0 containers=0 unjoined=1 withheld=0 icons=17 icons-missing=0 height=168 crossings=2 bytes=10960 plan-bytes=10960 seq=1 $q6Tids" } } 'Q6.1=FAIL Q6.2=PASS Q6.3=PASS Q6.4=PASS Q6.5=PASS Q6.C1=PASS Q6.C2=PASS'
Test-Case 'Q6.2: three crossings FAIL' `
    { Get-SbQ6Summary @{ open = "PANEL OPEN panel=align_panel_content avail-w=228 leaves=22 chrome=0 containers=0 unjoined=0 withheld=0 icons=17 icons-missing=0 height=168 crossings=3 bytes=10960 plan-bytes=10960 seq=1 $q6Tids" } } 'Q6.1=PASS Q6.2=FAIL Q6.3=PASS Q6.4=PASS Q6.5=PASS Q6.C1=PASS Q6.C2=PASS'
Test-Case 'Q6.2: an unreadable counter dump is NOT RUN, never a count' `
    { Get-SbQ6Summary @{ open = "PANEL OPEN panel=align_panel_content avail-w=228 leaves=22 chrome=0 containers=0 unjoined=0 withheld=0 icons=17 icons-missing=0 height=168 crossings=UNREADABLE bytes=UNREADABLE plan-bytes=10960 seq=1 $q6Tids" } } 'Q6.1=PASS Q6.2=NOT RUN Q6.3=PASS Q6.4=PASS Q6.5=PASS Q6.C1=PASS Q6.C2=PASS'
Test-Case 'Q6.3: a drawn pane short of one control FAILS' `
    { Get-SbQ6Summary @{ drawn = 'PANEL DRAWN panel=align_panel_content seq=1 cause=open missed=0 rebuilt=true controls=21 disabled=15 checked=1 hidden=0 pane-dips=236x1350 canvas-dips=1668x900' } } 'Q6.1=PASS Q6.2=PASS Q6.3=FAIL Q6.4=PASS Q6.5=PASS Q6.C1=PASS Q6.C2=PASS'
Test-Case 'Q6.3: a build short of one leaf FAILS' `
    { Get-SbQ6Summary @{ built = 'PANEL BUILT panel=align_panel_content build=1 leaves=21 texts=4 buttons=17 inputs=0 unmaterialized=0 unaddressable=0 icon-loads=17 icon-text=0' } } 'Q6.1=PASS Q6.2=PASS Q6.3=FAIL Q6.4=PASS Q6.5=PASS Q6.C1=PASS Q6.C2=PASS'
Test-Case 'Q6.3: a pane never drawn FAILS' `
    { Get-SbQ6Summary @{ drawn = $null } } 'Q6.1=PASS Q6.2=PASS Q6.3=FAIL Q6.4=PASS Q6.5=PASS Q6.C1=PASS Q6.C2=PASS'
Test-Case 'Q6.3: a draw that threw FAILS' `
    { Get-SbQ6Summary @{ drawn = 'RUSTFAIL PANEL DRAW threw KeyNotFoundException: The given key was not present in the dictionary.' } } 'Q6.1=PASS Q6.2=PASS Q6.3=FAIL Q6.4=PASS Q6.5=PASS Q6.C1=PASS Q6.C2=PASS'
# ---- Q6.3 on a list that GROWS: each draw is judged against the plan its
# build drew from (flask §110: `ap_new` grows 7 -> 8 and every correct rebuild
# read as "a control missing"). The open still judges the FIRST build.
$q6Grow = @(New-SbQ6Fixture) + @(
    (New-SbQ6Row 'PANEL BUILT panel=align_panel_content build=2 leaves=23 texts=4 buttons=18 inputs=1 unmaterialized=0 unaddressable=0 icon-loads=17 icon-text=0'),
    (New-SbQ6Row 'PANEL DRAWN panel=align_panel_content seq=2 cause=click missed=0 rebuilt=true controls=23 disabled=15 checked=1 hidden=0 pane-dips=236x1350 canvas-dips=1668x900'))
Test-Case 'Q6.3: a rebuild that GROWS the plan, drawn whole, PASSES' `
    { Format-SbQ6 (Get-SbPaneVerdicts $q6Grow 'app' 'align_left_button') } $q6AllPass
# ---- Q6.3 BESIDE THE TOOLBAR (step 3's gate, 2026-10-11): under SB_TOOLBAR
# the toolbar is a second pane writing its own PANEL BUILT / PANEL DRAWN rows
# into the same log. Live, `-Scenes mw` with SB_TOOLBAR=1 read the Magic Wand
# draws (13 controls) against the TOOLBAR's build (22 leaves) and FAILED Q6.3
# on a healthy pane. Q6.3 judges the pane its PANEL OPEN names, and only that
# one. The rows are that run's, verbatim and in its order. (The Align fixture
# cannot show this: Align has 22 leaves, the same count as the toolbar.)
$mwOpen = 'PANEL OPEN panel=magic_wand_panel_content via=app avail-w=228 leaves=13 chrome=0 containers=0 unjoined=0 withheld=0 icons=0 icons-missing=0 height=164 crossings=2 bytes=2778 plan-bytes=2778 seq=1 ui-tid=2 render-tid=4 paint-tid=4 present-tid=4 render-has-dispatcher=false'
$mwBuilt = 'PANEL BUILT panel=magic_wand_panel_content build=1 leaves=13 texts=4 buttons=0 inputs=4 toggles=5 glyphs=0 swatches=0 spacers=0 previews=0 preview-empty=0 unmaterialized=0 unaddressable=0 icon-loads=0 icon-text=0 options-refused=0 menus=0 items-refused=0'
$tbBuilt = 'PANEL BUILT panel=toolbar_pane build=1 leaves=22 texts=0 buttons=18 inputs=0 toggles=0 glyphs=0 swatches=2 spacers=2 previews=0 preview-empty=0 unmaterialized=0 unaddressable=0 icon-loads=18 icon-text=0 options-refused=0 menus=0 items-refused=0'
function New-SbMwDraw([int]$Seq, [string]$Cause, [int]$Controls = 13) {
    "PANEL DRAWN panel=magic_wand_panel_content seq=$Seq cause=$Cause missed=0 rebuilt=false controls=$Controls disabled=0 checked=4 hidden=0 editing=0 pane-dips=237x913 canvas-dips=1587x913"
}
function New-SbTbDraw([int]$Seq, [string]$Cause) {
    "PANEL DRAWN panel=toolbar_pane seq=$Seq cause=$Cause missed=0 rebuilt=false controls=22 disabled=1 checked=1 hidden=0 editing=0 pane-dips=81x913 canvas-dips=1587x913"
}
function Get-SbQ63([string[]]$Statuses) {
    $rows = @($Statuses | ForEach-Object { New-SbQ6Row $_ })
    $v = @(Get-SbPaneVerdicts $rows 'app' '' | Where-Object { $_.Name -like 'Q6.3*' })[0]
    return $v.Verdict
}
Test-Case 'Q6.3: the live mw-beside-the-toolbar order PASSES -- the toolbar''s build is not the pane''s' `
    { Get-SbQ63 @($mwOpen, $mwBuilt, (New-SbMwDraw 1 'open'), $tbBuilt, (New-SbTbDraw 1 'open'), (New-SbMwDraw 3 'commit'), (New-SbTbDraw 2 'commit'), (New-SbMwDraw 4 'click')) } 'PASS'
Test-Case 'Q6.3: the toolbar built FIRST is not build 1 of the pane -- PASSES' `
    { Get-SbQ63 @($mwOpen, $tbBuilt, (New-SbTbDraw 1 'open'), $mwBuilt, (New-SbMwDraw 1 'open')) } 'PASS'
Test-Case 'Q6.3: CONTROL -- a pane draw one control short still FAILS beside the toolbar' `
    { Get-SbQ63 @($mwOpen, $mwBuilt, (New-SbMwDraw 1 'open'), $tbBuilt, (New-SbTbDraw 1 'open'), (New-SbMwDraw 3 'commit' 12)) } 'FAIL'
Test-Case 'Q6.3: CONTROL -- the same rows with NO toolbar PASS (the fixture is healthy alone)' `
    { Get-SbQ63 @($mwOpen, $mwBuilt, (New-SbMwDraw 1 'open'), (New-SbMwDraw 3 'commit'), (New-SbMwDraw 4 'click')) } 'PASS'
$q6GrowShort = @(New-SbQ6Fixture) + @(
    (New-SbQ6Row 'PANEL BUILT panel=align_panel_content build=2 leaves=23 texts=4 buttons=18 inputs=1 unmaterialized=0 unaddressable=0 icon-loads=17 icon-text=0'),
    (New-SbQ6Row 'PANEL DRAWN panel=align_panel_content seq=2 cause=click missed=0 rebuilt=true controls=22 disabled=15 checked=1 hidden=0 pane-dips=236x1350 canvas-dips=1668x900'))
Test-Case 'Q6.3: a grown rebuild drawn one control short FAILS' `
    { Format-SbQ6 (Get-SbPaneVerdicts $q6GrowShort 'app' 'align_left_button') } 'Q6.1=PASS Q6.2=PASS Q6.3=FAIL Q6.4=PASS Q6.5=PASS Q6.C1=PASS Q6.C2=PASS'
$q6Shrink = @(New-SbQ6Fixture) + @(
    (New-SbQ6Row 'PANEL BUILT panel=align_panel_content build=2 leaves=21 texts=4 buttons=16 inputs=1 unmaterialized=0 unaddressable=0 icon-loads=17 icon-text=0'),
    (New-SbQ6Row 'PANEL DRAWN panel=align_panel_content seq=2 cause=click missed=0 rebuilt=true controls=21 disabled=15 checked=1 hidden=0 pane-dips=236x1350 canvas-dips=1668x900'),
    (New-SbQ6Row 'PANEL DRAWN panel=align_panel_content seq=3 cause=click missed=0 rebuilt=false controls=21 disabled=15 checked=1 hidden=0 pane-dips=236x1350 canvas-dips=1668x900'))
Test-Case 'Q6.3: a rebuild that SHRINKS the plan, and a later draw without a rebuild, PASS' `
    { Format-SbQ6 (Get-SbPaneVerdicts $q6Shrink 'app' 'align_left_button') } $q6AllPass

# The replay.
Test-Case 'Q6: a replay that never finished reads NOT RUN, never PASS' `
    { Get-SbQ6Summary @{ done = $null } } 'Q6.1=PASS Q6.2=PASS Q6.3=PASS Q6.4=NOT RUN Q6.5=NOT RUN Q6.C1=NOT RUN Q6.C2=NOT RUN'
Test-Case 'Q6: a refused replay FAILS Q6.4 and quotes the refusal' `
    { $v = @(Get-SbPaneVerdicts (New-SbQ6Fixture @{ done = "RUSTFAIL PANEL SYNTH REFUSED $q6Who -- the open panel is '(none)' $q6Tids" }) 'app' 'align_left_button')
      "$(Format-SbQ6 $v) $($v[3].Row -match 'SYNTH REFUSED')" } 'Q6.1=PASS Q6.2=PASS Q6.3=PASS Q6.4=FAIL Q6.5=NOT RUN Q6.C1=NOT RUN Q6.C2=NOT RUN True'
Test-Case 'Q6: a replay that threw FAILS Q6.4' `
    { Get-SbQ6Summary @{ done = "RUSTFAIL PANEL SYNTH THREW $q6Who InvalidOperationException: boom $q6Tids" } } 'Q6.1=PASS Q6.2=PASS Q6.3=PASS Q6.4=FAIL Q6.5=NOT RUN Q6.C1=NOT RUN Q6.C2=NOT RUN'
# ⛔ THE ANTI-VACUITY ARMS. An "unchanged" clause is an EQUALITY, and a hash
# that returns a constant satisfies every equality there is. So each equality
# needs its own instrument to have read at least two distinct values somewhere
# in this run, and Q6.5 needs the click to have moved something to restore.
Test-Case 'Q6.4: a click that did not move the canvas FAILS, and there is nothing for Q6.5 to restore' `
    { Get-SbQ6Summary @{ h1 = (New-SbQ6Hash 'SYNTH-H1' $q6HashS); h1b = (New-SbQ6Hash 'SYNTH-H1B' $q6HashS) } } 'Q6.1=PASS Q6.2=PASS Q6.3=PASS Q6.4=FAIL Q6.5=NOT RUN Q6.C1=PASS Q6.C2=PASS'
Test-Case 'Q6: a canvas hash that never varies makes every canvas equality NOT RUN' `
    { Get-SbQ6Summary @{ hs = (New-SbQ6Hash 'SYNTH-HS' $q6HashA); h1 = (New-SbQ6Hash 'SYNTH-H1' $q6HashA)
                         h1b = (New-SbQ6Hash 'SYNTH-H1B' $q6HashA); h2 = (New-SbQ6Hash 'SYNTH-H2' $q6HashA) } } 'Q6.1=PASS Q6.2=PASS Q6.3=PASS Q6.4=FAIL Q6.5=NOT RUN Q6.C1=NOT RUN Q6.C2=NOT RUN'
Test-Case 'Q6: a document digest that never varies makes every document equality NOT RUN' `
    { Get-SbQ6Summary @{ done = (New-SbQ6Done "$q6DocA/$q6DocA/$q6DocA/$q6DocA/$q6DocA/$q6DocA") } } 'Q6.1=PASS Q6.2=PASS Q6.3=PASS Q6.4=FAIL Q6.5=NOT RUN Q6.C1=NOT RUN Q6.C2=NOT RUN'
Test-Case 'Q6.4: a click the core says moved nothing FAILS' `
    { Get-SbQ6Summary @{ c1 = "PANEL CLICK $q6Who via=synth:click outcome=unchanged changed-rows=0 doc-changed=false delta-mismatch=0 channel=$(New-SbQ6Channel 'Unchanged') $q6Tids" } } 'Q6.1=PASS Q6.2=PASS Q6.3=PASS Q6.4=FAIL Q6.5=PASS Q6.C1=PASS Q6.C2=PASS'
Test-Case 'Q6.4: a click whose rows disagree with the plan FAILS' `
    { Get-SbQ6Summary @{ c1 = "RUSTFAIL PANEL CLICK $q6Who via=synth:click outcome=changed changed-rows=1 doc-changed=true delta-mismatch=1 channel=(clear) $q6Tids" } } 'Q6.1=PASS Q6.2=PASS Q6.3=PASS Q6.4=FAIL Q6.5=PASS Q6.C1=PASS Q6.C2=PASS'
Test-Case 'Q6.4: a document the core did not re-serialize differently FAILS' `
    { Get-SbQ6Summary @{ done = (New-SbQ6Done "$q6DocA/$q6DocA/$q6DocS/$q6DocS/$q6DocS/$q6DocS") } } 'Q6.1=PASS Q6.2=PASS Q6.3=PASS Q6.4=FAIL Q6.5=NOT RUN Q6.C1=PASS Q6.C2=PASS'
Test-Case 'Q6.4: fewer than two selected is NOT RUN -- Align has nothing to do' `
    { Get-SbQ6Summary @{ done = (New-SbQ6Done "$q6DocA/$q6DocA/$q6DocS/$q6DocM/$q6DocM/$q6DocS" '1') } } 'Q6.1=PASS Q6.2=PASS Q6.3=PASS Q6.4=NOT RUN Q6.5=PASS Q6.C1=PASS Q6.C2=PASS'
Test-Case 'Q6.4: hashes taken at two surfaces are NOT RUN, never a difference' `
    { Get-SbQ6Summary @{ h1 = (New-SbQ6Hash 'SYNTH-H1' $q6HashM '1000x600') } } 'Q6.1=PASS Q6.2=PASS Q6.3=PASS Q6.4=NOT RUN Q6.5=NOT RUN Q6.C1=PASS Q6.C2=NOT RUN'
# The two ways a hash row is unreadable, one arm each so neither check can be
# dropped unseen: the shell's own RUSTFAIL over a well-formed hash, and a
# RUSTOK row whose hash is not 64 hex digits.
Test-Case 'Q6.4: a hash row the shell marked RUSTFAIL is NOT RUN, whatever it carries' `
    { Get-SbQ6Summary @{ h1 = "RUSTFAIL SYNTH-H1 surface=2502x1350 hash=$q6HashM engines-created=1 engines-freed=0 loads(shell)=1 $q6Tids" } } 'Q6.1=PASS Q6.2=PASS Q6.3=PASS Q6.4=NOT RUN Q6.5=NOT RUN Q6.C1=PASS Q6.C2=NOT RUN'
Test-Case 'Q6.4: a hash that is not 64 hex digits is NOT RUN' `
    { Get-SbQ6Summary @{ h1 = "RUSTOK SYNTH-H1 surface=2502x1350 hash=n/a engines-created=1 engines-freed=0 loads(shell)=1 $q6Tids" } } 'Q6.1=PASS Q6.2=PASS Q6.3=PASS Q6.4=NOT RUN Q6.5=NOT RUN Q6.C1=PASS Q6.C2=NOT RUN'
Test-Case 'Q6.5: an undo that did not restore the canvas FAILS' `
    { Get-SbQ6Summary @{ h2 = (New-SbQ6Hash 'SYNTH-H2' ('4' * 64)) } } 'Q6.1=PASS Q6.2=PASS Q6.3=PASS Q6.4=PASS Q6.5=FAIL Q6.C1=PASS Q6.C2=PASS'
# ⛔ THE SECOND METHOD ON THE SAME CLAIM: identical pixels over a different
# document is a defect the pixel hash alone would pass.
Test-Case 'Q6.5: an undo that restored the pixels and not the document FAILS' `
    { Get-SbQ6Summary @{ done = (New-SbQ6Done "$q6DocA/$q6DocA/$q6DocS/$q6DocM/$q6DocM/$('d' * 16)") } } 'Q6.1=PASS Q6.2=PASS Q6.3=PASS Q6.4=PASS Q6.5=FAIL Q6.C1=PASS Q6.C2=PASS'
Test-Case 'Q6.5: an undo the core says applied nothing FAILS' `
    { Get-SbQ6Summary @{ undo = "RUSTOK SYNTH-UNDO applied=0 can-undo=true can-redo=false $q6Tids" } } 'Q6.1=PASS Q6.2=PASS Q6.3=PASS Q6.4=PASS Q6.5=FAIL Q6.C1=PASS Q6.C2=PASS'
Test-Case 'Q6.5: an undo the core refused FAILS' `
    { Get-SbQ6Summary @{ undo = "RUSTFAIL SYNTH-UNDO status=2 (UNKNOWN) detail= $q6Tids" } } 'Q6.1=PASS Q6.2=PASS Q6.3=PASS Q6.4=PASS Q6.5=FAIL Q6.C1=PASS Q6.C2=PASS'
Test-Case 'Q6.C1: a no-selection click answered Unchanged instead of Disabled FAILS' `
    { Get-SbQ6Summary @{ c0 = "PANEL CLICK REFUSED $q6Who via=synth:no-selection channel=$(New-SbQ6Channel 'Unchanged') $q6Tids" } } 'Q6.1=PASS Q6.2=PASS Q6.3=PASS Q6.4=PASS Q6.5=PASS Q6.C1=FAIL Q6.C2=PASS'
Test-Case 'Q6.C1: a no-selection click that RAN FAILS' `
    { Get-SbQ6Summary @{ c0 = "PANEL CLICK $q6Who via=synth:no-selection outcome=changed changed-rows=0 doc-changed=true delta-mismatch=0 channel=(clear) $q6Tids" } } 'Q6.1=PASS Q6.2=PASS Q6.3=PASS Q6.4=PASS Q6.5=PASS Q6.C1=FAIL Q6.C2=PASS'
Test-Case 'Q6.C1: a refused click that still moved the canvas FAILS' `
    { Get-SbQ6Summary @{ h0b = (New-SbQ6Hash 'SYNTH-H0B' ('5' * 64)) } } 'Q6.1=PASS Q6.2=PASS Q6.3=PASS Q6.4=PASS Q6.5=PASS Q6.C1=FAIL Q6.C2=PASS'
Test-Case 'Q6.C1: a missing hash row is NOT RUN, never an equality' `
    { Get-SbQ6Summary @{ h0b = $null } } 'Q6.1=PASS Q6.2=PASS Q6.3=PASS Q6.4=PASS Q6.5=PASS Q6.C1=NOT RUN Q6.C2=PASS'
Test-Case 'Q6.C1: a missing click row FAILS' `
    { Get-SbQ6Summary @{ c0 = $null } } 'Q6.1=PASS Q6.2=PASS Q6.3=PASS Q6.4=PASS Q6.5=PASS Q6.C1=FAIL Q6.C2=PASS'
Test-Case 'Q6.C2: an aligned selection that moved again FAILS' `
    { Get-SbQ6Summary @{ c2 = "PANEL CLICK $q6Who via=synth:again outcome=changed changed-rows=0 doc-changed=true delta-mismatch=0 channel=(clear) $q6Tids" } } 'Q6.1=PASS Q6.2=PASS Q6.3=PASS Q6.4=PASS Q6.5=PASS Q6.C1=PASS Q6.C2=FAIL'
Test-Case 'Q6.C2: a second click that moved the document FAILS' `
    { Get-SbQ6Summary @{ done = (New-SbQ6Done "$q6DocA/$q6DocA/$q6DocS/$q6DocM/$('e' * 16)/$q6DocS") } } 'Q6.1=PASS Q6.2=PASS Q6.3=PASS Q6.4=PASS Q6.5=PASS Q6.C1=PASS Q6.C2=FAIL'
Test-Case 'Q6: a doc-sha with the wrong number of parts is NOT RUN on every document claim' `
    { Get-SbQ6Summary @{ done = (New-SbQ6Done "$q6DocA/$q6DocA/$q6DocS/$q6DocM/$q6DocM") } } 'Q6.1=PASS Q6.2=PASS Q6.3=PASS Q6.4=NOT RUN Q6.5=NOT RUN Q6.C1=NOT RUN Q6.C2=NOT RUN'
# ⛔ A ROW FROM A HAND IS NOT A ROW FROM THE REPLAY. Provenance is on the row,
# and a reader that ignored it would convict the replay of a person's click.
Test-Case 'Q6: a HAND click is never read as a replay step' `
    { Get-SbQ6Summary @{ c1 = "PANEL CLICK $q6Who via=hand outcome=changed changed-rows=0 doc-changed=true delta-mismatch=0 channel=(clear) $q6Tids" } } 'Q6.1=PASS Q6.2=PASS Q6.3=PASS Q6.4=FAIL Q6.5=PASS Q6.C1=PASS Q6.C2=PASS'

# ---- one arm per decision the cases above leave unwitnessed ----------------
# No pwsh in the authoring seat, so no mutation pass over these readers ran.
# In its place every decision in `Get-SbPaneVerdicts` was walked by hand and
# given an arm that fails if that decision alone flips; these are the ones the
# cases above did not already reach.
Test-Case 'Q6.1: a plan with no leaves FAILS' `
    { Get-SbQ6Summary @{ open = "PANEL OPEN panel=align_panel_content avail-w=228 leaves=0 chrome=0 containers=0 unjoined=0 withheld=0 icons=0 icons-missing=0 height=0 crossings=2 bytes=40 plan-bytes=40 seq=1 $q6Tids" } } 'Q6.1=FAIL Q6.2=PASS Q6.3=FAIL Q6.4=PASS Q6.5=PASS Q6.C1=PASS Q6.C2=PASS'
Test-Case 'Q6.3: a pane that never built FAILS' `
    { Get-SbQ6Summary @{ built = $null } } 'Q6.1=PASS Q6.2=PASS Q6.3=FAIL Q6.4=PASS Q6.5=PASS Q6.C1=PASS Q6.C2=PASS'
Test-Case 'Q6: a digest the core could not give is NOT RUN on every document claim' `
    { Get-SbQ6Summary @{ done = (New-SbQ6Done "$q6DocA/EMPTY/$q6DocS/$q6DocM/$q6DocM/$q6DocS") } } 'Q6.1=PASS Q6.2=PASS Q6.3=PASS Q6.4=NOT RUN Q6.5=NOT RUN Q6.C1=NOT RUN Q6.C2=NOT RUN'
Test-Case 'Q6.4: a change the core says left the document alone FAILS' `
    { Get-SbQ6Summary @{ c1 = "PANEL CLICK $q6Who via=synth:click outcome=changed changed-rows=0 doc-changed=false delta-mismatch=0 channel=(clear) $q6Tids" } } 'Q6.1=PASS Q6.2=PASS Q6.3=PASS Q6.4=FAIL Q6.5=PASS Q6.C1=PASS Q6.C2=PASS'
Test-Case 'Q6.4: a delta mismatch FAILS even on a row that lost its RUSTFAIL' `
    { Get-SbQ6Summary @{ c1 = "PANEL CLICK $q6Who via=synth:click outcome=changed changed-rows=1 doc-changed=true delta-mismatch=1 channel=(clear) $q6Tids" } } 'Q6.1=PASS Q6.2=PASS Q6.3=PASS Q6.4=FAIL Q6.5=PASS Q6.C1=PASS Q6.C2=PASS'
Test-Case 'Q6.5: a replay with no undo row FAILS' `
    { Get-SbQ6Summary @{ undo = $null } } 'Q6.1=PASS Q6.2=PASS Q6.3=PASS Q6.4=PASS Q6.5=FAIL Q6.C1=PASS Q6.C2=PASS'
Test-Case 'Q6.5: a missing after-undo hash is NOT RUN' `
    { Get-SbQ6Summary @{ h2 = $null } } 'Q6.1=PASS Q6.2=PASS Q6.3=PASS Q6.4=PASS Q6.5=NOT RUN Q6.C1=PASS Q6.C2=PASS'
Test-Case 'Q6.C1: a refused click that moved the document FAILS' `
    { Get-SbQ6Summary @{ done = (New-SbQ6Done "$q6DocA/$('f' * 16)/$q6DocS/$q6DocM/$q6DocM/$q6DocS") } } 'Q6.1=PASS Q6.2=PASS Q6.3=PASS Q6.4=PASS Q6.5=PASS Q6.C1=FAIL Q6.C2=PASS'
Test-Case 'Q6.C2: a missing second click FAILS' `
    { Get-SbQ6Summary @{ c2 = $null } } 'Q6.1=PASS Q6.2=PASS Q6.3=PASS Q6.4=PASS Q6.5=PASS Q6.C1=PASS Q6.C2=FAIL'
Test-Case 'Q6.C2: Unchanged over a document the core says changed FAILS' `
    { Get-SbQ6Summary @{ c2 = "PANEL CLICK $q6Who via=synth:again outcome=unchanged changed-rows=0 doc-changed=true delta-mismatch=0 channel=$(New-SbQ6Channel 'Unchanged') $q6Tids" } } 'Q6.1=PASS Q6.2=PASS Q6.3=PASS Q6.4=PASS Q6.5=PASS Q6.C1=PASS Q6.C2=FAIL'
Test-Case 'Q6.C2: an unchanged click with a clear channel FAILS -- the core must SAY so' `
    { Get-SbQ6Summary @{ c2 = "PANEL CLICK $q6Who via=synth:again outcome=unchanged changed-rows=0 doc-changed=false delta-mismatch=0 channel=(clear) $q6Tids" } } 'Q6.1=PASS Q6.2=PASS Q6.3=PASS Q6.4=PASS Q6.5=PASS Q6.C1=PASS Q6.C2=FAIL'
Test-Case 'Q6.C2: a second click the shell marked RUSTFAIL FAILS' `
    { Get-SbQ6Summary @{ c2 = "RUSTFAIL PANEL CLICK $q6Who via=synth:again outcome=unchanged changed-rows=0 doc-changed=false delta-mismatch=UNREADABLE(JsonException) channel=$(New-SbQ6Channel 'Unchanged') $q6Tids" } } 'Q6.1=PASS Q6.2=PASS Q6.3=PASS Q6.4=PASS Q6.5=PASS Q6.C1=PASS Q6.C2=FAIL'
Test-Case 'Q6.C2: a second click that moved the canvas FAILS' `
    { Get-SbQ6Summary @{ h1b = (New-SbQ6Hash 'SYNTH-H1B' ('6' * 64)) } } 'Q6.1=PASS Q6.2=PASS Q6.3=PASS Q6.4=PASS Q6.5=PASS Q6.C1=PASS Q6.C2=FAIL'

# ⛔ EVERY CLAUSE ON EVERY PATH, EXACTLY ONCE. P4.3 vanished on one branch while
# its three siblings said NOT RUN; this is that defect's census, run over every
# variant above rather than over the healthy run alone.
Test-Case 'Q6: every path names all seven clauses exactly once' {
    $variants = @(
        @(@{}, 'app', 'align_left_button'), @($q6NoSynth, 'retained', ''), @($q6NoSynth, 'app', ''),
        @(@{}, 'retained', 'align_left_button'), @(@{ open = $null }, 'app', 'align_left_button'),
        @(@{ done = $null }, 'app', 'align_left_button'),
        @(@{ done = "RUSTFAIL PANEL SYNTH REFUSED $q6Who -- x $q6Tids" }, 'app', 'align_left_button'),
        @(@{ h1 = (New-SbQ6Hash 'SYNTH-H1' $q6HashS) }, 'app', 'align_left_button'),
        @(@{ done = (New-SbQ6Done 'x/y') }, 'app', 'align_left_button'))
    $bad = @()
    foreach ($x in $variants) {
        $names = @(@(Get-SbPaneVerdicts (New-SbQ6Fixture $x[0]) $x[1] $x[2]) | ForEach-Object { ($_.Name -split ' ')[0] })
        $want = 'Q6.1 Q6.2 Q6.3 Q6.4 Q6.5 Q6.C1 Q6.C2'
        if (($names -join ' ') -ne $want) { $bad += "[$($x[1])/$($x[2])] $($names -join ' ')" }
    }
    if ($bad.Count -eq 0) { "all $($variants.Count)" } else { $bad -join '; ' }
} 'all 9'
# ⛔ AND EVERY VERDICT CARRIES A DETAIL: a verdict with no evidence cannot be
# re-adjudicated by the person reading the sitting.
Test-Case 'Q6: every verdict on the healthy run carries a detail' `
    { @(@(Get-SbPaneVerdicts (New-SbQ6Fixture) 'app' 'align_left_button') | Where-Object { [string]::IsNullOrWhiteSpace($_.Detail) }).Count } '0'
# MUTATION CONTROL on the fixture itself: its hashes really are the shapes the
# cases above rely on, so a healthy PASS is not three identical strings.
Test-Case 'Q6: CONTROL -- the healthy fixture''s three canvases are distinct' `
    { @($q6HashA, $q6HashS, $q6HashM | Sort-Object -Unique).Count } '3'

# ---------------------------------------------------------------------------
# Q6.S5 -- FREEZE STOP 5, RE-AIMED (v1.7): OPENING THE PANE RESIZED NOTHING
# ---------------------------------------------------------------------------
#
# ⛔ STOP 5 AS FIRST WRITTEN COULD NOT GO RED. It predicted one resize per pane
# open. W2-5 puts the pane in the FIRST layout, so no route resizes the canvas,
# and kenai read 0 against 7 live REPAINT rows (flask). The stop is re-aimed at
# that zero, and it reads `events_total` because `cause=` is last-writer-wins
# inside a drain: a pointer or a click after a resize overwrites it, while
# `events_total` counts the ARRIVAL.
function New-SbS5Repaint([string]$Total, [string]$Cause, [string]$Head = 'RUSTOK REPAINT') {
    return ("$Head events_total=$Total distinct_sizes=1 arrivals=none frames=1 cause=$Cause resizes-in-drain=0 " +
        "surface=2502x1350 paint=1.20ms present=0.40ms occluded=0 loads(shell)=1 $q6Tids")
}
$s5Calm = @{ repaint = (New-SbS5Repaint '0' 'hash') }
function Get-SbS5([hashtable]$Over, [string]$Scene = 'app', [string]$Synth = 'align_left_button') {
    $o = @{}
    foreach ($k in $s5Calm.Keys) { $o[$k] = $s5Calm[$k] }
    foreach ($k in $Over.Keys) { $o[$k] = $Over[$k] }
    return (Get-SbPaneResizeVerdict (New-SbQ6Fixture $o) $Scene $Synth)
}

Test-Case 'Q6.S5: the q6 run with no resize PASSES' { (Get-SbS5 @{}).Verdict } 'PASS'
Test-Case 'Q6.S5: a resize that ARRIVED, its cause overwritten by a later command, FAILS' { (Get-SbS5 @{ repaint = (New-SbS5Repaint '1' 'pointer') }).Verdict } 'FAIL'
Test-Case 'Q6.S5: CONTROL -- that row carries no cause=resize, so a cause-only reading would pass it' { if ((New-SbS5Repaint '1' 'pointer') -match 'cause=resize') { 'resize' } else { 'no resize cause' } } 'no resize cause'
Test-Case 'Q6.S5: a resize that repainted as cause=resize FAILS' { (Get-SbS5 @{ repaint = (New-SbS5Repaint '1' 'resize') }).Verdict } 'FAIL'
Test-Case 'Q6.S5: ...and the detail names both readings' { $d = (Get-SbS5 @{ repaint = (New-SbS5Repaint '1' 'resize') }).Detail; if ($d -match 'events_total=1 ' -and $d -match 'cause=resize on 1 ') { 'named' } else { $d } } 'named'
Test-Case 'Q6.S5: a cause=resize row beside events_total=0 FAILS rather than trusting either' { (Get-SbS5 @{ repaint = (New-SbS5Repaint '0' 'resize') }).Verdict } 'FAIL'
Test-Case 'Q6.S5: events_total=3 FAILS -- the W2-6 fixture composed that value, and the box has not read it' { (Get-SbS5 @{ repaint = (New-SbS5Repaint '3' 'hash') }).Verdict } 'FAIL'
Test-Case 'Q6.S5: the LAST REPAINT row is the one read -- events_total is a running total' { $rows = @(New-SbQ6Fixture $s5Calm) + (New-SbQ6Row (New-SbS5Repaint '1' 'pointer')); (Get-SbPaneResizeVerdict $rows 'app' 'align_left_button').Verdict } 'FAIL'
Test-Case 'Q6.S5: a REPAINT-FAILED row is still read' { (Get-SbS5 @{ repaint = (New-SbS5Repaint '1' 'hash' 'RUSTFAIL REPAINT-FAILED') }).Verdict } 'FAIL'
Test-Case 'Q6.S5: CONTROL -- ...and a calm one PASSES, so the FAIL above is the total' { (Get-SbS5 @{ repaint = (New-SbS5Repaint '0' 'hash' 'RUSTFAIL REPAINT-FAILED') }).Verdict } 'PASS'
Test-Case 'Q6.S5: NOT RUN on a scene with no pane' { (Get-SbS5 @{} 'retained').Verdict } 'NOT RUN'
Test-Case 'Q6.S5: NOT RUN on an app run with no replay -- a hand may resize that window' { (Get-SbS5 @{} 'app' '').Verdict } 'NOT RUN'
Test-Case 'Q6.S5: CONTROL -- a whitespace knob is unset, as the shell reads it' { (Get-SbS5 @{} 'app' '  ').Verdict } 'NOT RUN'
Test-Case 'Q6.S5: NOT RUN when the pane never opened' { (Get-SbS5 @{ open = $null }).Verdict } 'NOT RUN'
Test-Case 'Q6.S5: NOT RUN with no REPAINT row -- a zero from an instrument that never ran is not a measurement' { $v = Get-SbS5 @{ repaint = $null }; if ($v.Verdict -eq 'NOT RUN' -and $v.Detail -match 'did not run') { 'declined' } else { "$($v.Verdict): $($v.Detail)" } } 'declined'
Test-Case 'Q6.S5: NOT RUN on an unreadable total' { (Get-SbS5 @{ repaint = (New-SbS5Repaint 'x' 'hash') }).Verdict } 'NOT RUN'
Test-Case 'Q6.S5: every path carries the Q6.S5 key and a detail' { $bad = 0; foreach ($v in @((Get-SbS5 @{}), (Get-SbS5 @{} 'retained'), (Get-SbS5 @{ open = $null }), (Get-SbS5 @{ repaint = $null }), (Get-SbS5 @{ repaint = (New-SbS5Repaint '1' 'resize') }))) { if ([string]::IsNullOrWhiteSpace($v.Detail) -or ($v.Name -split ' ')[0] -ne 'Q6.S5') { $bad++ } }; $bad } '0'

# ---------------------------------------------------------------------------
# V1-V6 -- THE MAGIC WAND VALUE REPLAY, READ OFF ITS OWN ROWS (W2b-3)
# ---------------------------------------------------------------------------
#
# ⛔ NO BOX HAS RUN W2b-3, SO THESE ROWS ARE NOT VERBATIM OFF kenai. Each is the
# literal its C# format string composes, copied from the C# and not from the Q6
# fixture above: `MainWindow.Report`'s log line, `Canvas.Tids()`,
# `Canvas.ApplyPanelOpen` (with `PlanReading`), `ClickHead` and the REFUSED /
# SILENT / ran forms of `ApplyPanelClick`, `ApplyMenuRefresh`,
# `ApplyPanelValueSynth` (DONE, REFUSED, THREW), `MainWindow.QueueValueSynth`,
# the SB_PANEL refusal in `StartFirstLayout`, `BuildPane` and `DrawPane`. The
# values are what the engine answers on the sitting's route
# (`panel_behavior_the_value_replay_on_the_sittings_panel`, and a probe of
# `jas_panel_plan` at 228: 13 leaves -- 5 toggles, 4 inputs, 4 texts -- 0 chrome,
# 0 containers, 0 unjoined, 0 withheld, 0 icons, height 164, 2102 bytes; the
# commit's reply carries one changed row and each press's two; the refusal's
# channel is `{"panel_event":"BadValue","detail":"mwp_fill_tolerance"}`). The
# menu `seq` and the tids are fill. A reader that disagrees with a real row is
# this file's defect, not the app's.
#
# ⚠️ WRITTEN RED-FIRST AGAINST STUBS THAT RETURN NOTHING (W2-6's shape). An arm
# whose expected answer IS "nothing" (`0`, `(null)`, `WAITS`, `[]`) passes on the
# stub; every other arm is red until the readers land.
function New-SbMwRow([string]$Status) {
    return "09:14:03`tSB_MODE=(default:offscreen)`tSB_SIZE=(window)`tSB_FRAMES=(default:60)`t" + $Status
}
$mwTids = 'ui-tid=2 render-tid=5 paint-tid=5 present-tid=5 render-has-dispatcher=false'
$mwPanel = 'magic_wand_panel_content'
$mwCommit = 'mwp_fill_tolerance'
$mwPress = 'mwp_fill_color'
$mwIds = 'mwp_blending_mode,mwp_fill_color,mwp_fill_tolerance,mwp_opacity,mwp_opacity_tolerance,mwp_stroke_color,mwp_stroke_tolerance,mwp_stroke_weight,mwp_stroke_weight_tolerance'

# `ClickHead`: panel= widget= via= event= value= (value is `PanelWire.RowValue`).
function New-SbMwHead([string]$Widget, [string]$Via, [string]$EventName, [string]$Value) {
    return "panel=$mwPanel widget=$Widget via=$Via event=$EventName value=$Value"
}
function New-SbMwChannel([string]$Class, [string]$Detail) {
    return '{"panel_event":"' + $Class + '","detail":"' + $Detail + '"}'
}
# A click that ran: `PANEL CLICK {head} outcome= changed-rows= doc-changed=
# delta-mismatch= channel= {tids}`, with `RUSTFAIL ` in front when the
# mismatch is not `0` -- the shell's own rule.
function New-SbMwRan([string]$Widget, [string]$Via, [string]$EventName, [string]$Value, [string]$Changed,
                     [string]$Outcome = 'changed', [string]$Mismatch = '0', [string]$Channel = '(clear)') {
    $head = New-SbMwHead $Widget $Via $EventName $Value
    $row = "PANEL CLICK $head outcome=$Outcome changed-rows=$Changed doc-changed=false delta-mismatch=$Mismatch channel=$Channel $mwTids"
    if ($Mismatch -ne '0') { return "RUSTFAIL $row" }
    return $row
}
function New-SbMwRefused([string]$Widget, [string]$Via, [string]$EventName, [string]$Value, [string]$Class) {
    $head = New-SbMwHead $Widget $Via $EventName $Value
    $channel = New-SbMwChannel $Class $Widget
    return "PANEL CLICK REFUSED $head channel=$channel $mwTids"
}
function New-SbMwDone([string]$Value = '32/32/40/40/40', [string]$Disabled = 'false/false/false/true/false',
                      [string]$Checked = 'true/true/true/false/true', [string]$Commit = 'mwp_fill_tolerance',
                      [string]$Press = 'mwp_fill_color', [string]$Panel = 'magic_wand_panel_content') {
    return "PANEL VALUE SYNTH DONE panel=$Panel commit=$Commit text=`"40`" press=$Press value=$Value disabled=$Disabled checked=$Checked $mwTids"
}
function New-SbMwOpen([string]$Panel = 'magic_wand_panel_content', [string]$Via = 'app', [string]$Reading = 'leaves=13 chrome=0 containers=0 unjoined=0 withheld=0 icons=0 icons-missing=0 height=164') {
    return "PANEL OPEN panel=$Panel via=$Via avail-w=228 $Reading crossings=2 bytes=2102 plan-bytes=2102 seq=1 $mwTids"
}
$mwRefusedDone = "RUSTFAIL PANEL VALUE SYNTH REFUSED panel=$mwPanel commit=$mwCommit text=`"40`" press=mwp_fill_colour -- 'mwp_fill_colour': no leaf of the open plan has that id; it has 9: $mwIds $mwTids"
$mwThrewDone = "RUSTFAIL PANEL VALUE SYNTH THREW panel=$mwPanel commit=$mwCommit text=`"40`" press=$mwPress InvalidOperationException: boom $mwTids"
$mwKnobRefusal = "RUSTFAIL PANEL VALUE SYNTH REFUSED panel=$mwPanel commit-knob=- press-knob=`"mwp_fill_color`" -- SB_PANEL_PRESS is set and SB_PANEL_COMMIT is not; the replay needs both"
$mwSceneRefusal = "RUSTFAIL PANEL VALUE SYNTH REFUSED panel=align_panel_content commit-knob=`"mwp_fill_tolerance:40`" press-knob=`"mwp_fill_color`" -- the value replay needs SB_SCENE=app, the one scene that opens the pane; this run is 'retained'"
$mwFirstRefusal = "RUSTFAIL PANEL FIRST REFUSED panel=`"magic_wand_panel_content`" -- SB_PANEL needs SB_SCENE=app, the one scene that opens the pane; this run is 'retained'"
# Heads and rows the arms below splice into a longer row, built here so no arm
# nests a quoted argument inside a string's subexpression.
$mwBadHead = New-SbMwHead 'mwp_fill_tolerance' 'synth:bad' 'commit' '"abc"'
$mwCommitHead = New-SbMwHead 'mwp_fill_tolerance' 'synth:commit' 'commit' '"40"'
$mwCleanCommit = New-SbMwRan 'mwp_fill_tolerance' 'synth:commit' 'commit' '"40"' '1'

# The whole run, in the order the shell writes it. `$Over` replaces a step by
# key and a `$null` value DELETES it, as Q6's fixture does, so each variant
# below is a named mutation of the healthy run.
function New-SbMwFixture([hashtable]$Over = @{}) {
    $steps = [ordered]@{
        open    = (New-SbMwOpen)
        built   = 'PANEL BUILT panel=magic_wand_panel_content build=1 leaves=13 texts=4 buttons=0 inputs=4 toggles=5 unmaterialized=0 unaddressable=0 icon-loads=0 icon-text=0'
        drawn   = 'PANEL DRAWN panel=magic_wand_panel_content seq=1 cause=open missed=0 rebuilt=true controls=13 disabled=0 checked=4 hidden=0 editing=0 pane-dips=237x1350 canvas-dips=1668x900'
        bad     = (New-SbMwRefused 'mwp_fill_tolerance' 'synth:bad' 'commit' '"abc"' 'BadValue')
        menu1   = "MENU PUBLISHED seq=3 cause=panel $mwTids"
        commit  = (New-SbMwRan 'mwp_fill_tolerance' 'synth:commit' 'commit' '"40"' '1')
        menu2   = "MENU PUBLISHED seq=4 cause=panel $mwTids"
        press   = (New-SbMwRan 'mwp_fill_color' 'synth:press' 'click' '-' '2')
        menu3   = "MENU PUBLISHED seq=5 cause=panel $mwTids"
        again   = (New-SbMwRan 'mwp_fill_color' 'synth:press-again' 'click' '-' '2')
        done    = (New-SbMwDone)
        done2   = $null
        drawn2  = 'PANEL DRAWN panel=magic_wand_panel_content seq=6 cause=synth missed=4 rebuilt=false controls=13 disabled=0 checked=4 hidden=0 editing=0 pane-dips=237x1350 canvas-dips=1668x900'
    }
    foreach ($k in $Over.Keys) {
        if (-not $steps.Contains($k)) { throw "New-SbMwFixture: no step '$k'" }
        $steps[$k] = $Over[$k]
    }
    $out = @()
    foreach ($k in $steps.Keys) {
        if ($null -ne $steps[$k]) { $out += (New-SbMwRow $steps[$k]) }
    }
    return $out
}
$mwNoReplay = @{ bad = $null; menu1 = $null; commit = $null; menu2 = $null; press = $null; menu3 = $null
                 again = $null; done = $null; drawn2 = $null }

# `V1=PASS V2=PASS ...`, in the order the reader emits them.
function Format-SbV($Verdicts) {
    return (@($Verdicts) | ForEach-Object { "$(($_.Name -split ' ')[0])=$($_.Verdict)" }) -join ' '
}
function Get-SbVRun([hashtable]$Over = @{}, [string]$Scene = 'app', [string]$Commit = 'mwp_fill_tolerance:40',
                    [string]$Press = 'mwp_fill_color', [string]$Panel = 'magic_wand_panel_content') {
    return @(Get-SbValueVerdicts (New-SbMwFixture $Over) $Scene $Commit $Press $Panel)
}
function Get-SbVSummary([hashtable]$Over = @{}, [string]$Scene = 'app', [string]$Commit = 'mwp_fill_tolerance:40',
                        [string]$Press = 'mwp_fill_color', [string]$Panel = 'magic_wand_panel_content') {
    return Format-SbV (Get-SbVRun $Over $Scene $Commit $Press $Panel)
}
function Show-SbSplit($Split) {
    if ($null -eq $Split) { return '(null)' }
    return "$($Split.Widget)|$($Split.Text)"
}
# The app-with-knobs wait's answer on `$Rows`, or how many waits were declared
# when it is not exactly one: a "does not end" arm must never pass because no
# wait exists.
function Test-SbVWaitOn($Rows) {
    $w = @(Get-SbValueWaits 'app' 'mwp_fill_tolerance:40' 'mwp_fill_color')
    if ($w.Count -ne 1) { return "$($w.Count) WAIT(S) DECLARED" }
    return Test-SbQ6WaitEnds $w[0] $Rows
}
$vAllPass = 'V1=PASS V2=PASS V3=PASS V4=PASS V5=PASS V6=PASS'
$vAllNotRun = 'V1=NOT RUN V2=NOT RUN V3=NOT RUN V4=NOT RUN V5=NOT RUN V6=NOT RUN'
$vReplayRefused = 'V1=PASS V2=FAIL V3=NOT RUN V4=NOT RUN V5=NOT RUN V6=NOT RUN'
$vNoReadings = 'V1=PASS V2=NOT RUN V3=NOT RUN V4=NOT RUN V5=NOT RUN V6=FAIL'

# ---- the knob, split by the shell's rule (PanelWire.SplitCommitKnob) --------
Test-Case 'V KNOB: the commit knob splits at the first colon' { Show-SbSplit (Split-SbCommitKnob 'mwp_fill_tolerance:40') } 'mwp_fill_tolerance|40'
Test-Case 'V KNOB: a colon after the first stays in the text' { Show-SbSplit (Split-SbCommitKnob 'w:a:b') } 'w|a:b'
Test-Case 'V KNOB: the text is kept verbatim, spaces and all' { Show-SbSplit (Split-SbCommitKnob 'w: 4 0 ') } 'w| 4 0 '
Test-Case 'V KNOB: an empty text is a text' { Show-SbSplit (Split-SbCommitKnob 'w:') } 'w|'
Test-Case 'V KNOB: a knob with no colon is refused' { "$(Show-SbSplit (Split-SbCommitKnob 'w:1')) $(Show-SbSplit (Split-SbCommitKnob 'mwp_fill_tolerance'))" } 'w|1 (null)'
Test-Case 'V KNOB: an empty widget is refused' { "$(Show-SbSplit (Split-SbCommitKnob 'w:1')) $(Show-SbSplit (Split-SbCommitKnob ':40'))" } 'w|1 (null)'
Test-Case 'V KNOB: a whitespace widget is refused, the knob''s own unset predicate' { "$(Show-SbSplit (Split-SbCommitKnob 'w:1')) $(Show-SbSplit (Split-SbCommitKnob '  :40'))" } 'w|1 (null)'
Test-Case 'V KNOB: an empty knob is refused' { "$(Show-SbSplit (Split-SbCommitKnob 'w:1')) $(Show-SbSplit (Split-SbCommitKnob ''))" } 'w|1 (null)'
Test-Case 'V ASKED: either value knob alone is asked' { "$(Test-SbValueAsked 'w:1' '') $(Test-SbValueAsked '' 'p')" } 'True True'
Test-Case 'V ASKED: whitespace knobs are unset' { "$(Test-SbValueAsked ' ' '  ')" } 'False'
Test-Case 'P4.4 REPLAY: Q6''s knob alone runs a replay' { "$(Test-SbPaneReplayAsked 'align_left_button' '' '')" } 'True'
Test-Case 'P4.4 REPLAY: both value knobs run a replay' { "$(Test-SbPaneReplayAsked '' 'w:1' 'p')" } 'True'
Test-Case 'P4.4 REPLAY: one value knob alone runs none -- the shell refuses it' { "$(Test-SbPaneReplayAsked '' 'w:1' '') $(Test-SbPaneReplayAsked '' '' 'p')" } 'False False'
Test-Case 'P4.4 REPLAY: no knob runs none, and whitespace is unset' { "$(Test-SbPaneReplayAsked ' ' ' ' ' ')" } 'False'
Test-Case 'P4.4 REPLAY: the toolbar''s knob runs a replay (a toolbar click republishes the menu too)' { "$(Test-SbPaneReplayAsked '' '' '' 'btn_shape_slot')" } 'True'
Test-Case 'P4.4 REPLAY: a whitespace toolbar knob is unset' { "$(Test-SbPaneReplayAsked '' '' '' ' ')" } 'False'
Test-Case 'P4.4 REPLAY: the panel-menu knob runs a replay (its run republishes the menu, measured: seq 3 against 2)' { "$(Test-SbPaneReplayAsked '' '' '' '' 'dock1:0')" } 'True'
Test-Case 'P4.4 REPLAY: a whitespace panel-menu knob is unset' { "$(Test-SbPaneReplayAsked '' '' '' '' ' ')" } 'False'
Test-Case 'Q6 DOCK: under SB_DOCK the one pane is replaced, so its clauses are NOT RUN, never FAIL' { $v = @(Get-SbPaneVerdicts @() 'app' '' 'Default'); "$(@($v | Where-Object Verdict -eq 'FAIL').Count) $(@($v | Where-Object Verdict -eq 'NOT RUN').Count -eq $v.Count)" } '0 True'
Test-Case 'Q6 DOCK: a replay asked for under SB_DOCK is a FAIL (no one pane to replay on)' { $v = @(Get-SbPaneVerdicts @() 'app' 'align_left_button' 'Default'); "$(@($v | Where-Object Verdict -eq 'FAIL').Count -ge 1)" } 'True'

# ---- V3's grammar: which texts the core writes back byte for byte -----------
Test-Case 'V3 GRAMMAR: an integer is canonical' { "$(Test-SbCanonicalNumber '40')" } 'True'
Test-Case 'V3 GRAMMAR: zero is canonical' { "$(Test-SbCanonicalNumber '0')" } 'True'
Test-Case 'V3 GRAMMAR: a negative decimal is canonical' { "$(Test-SbCanonicalNumber '-2.5')" } 'True'
Test-Case 'V3 GRAMMAR: a zero before the point is not a leading zero' { "$(Test-SbCanonicalNumber '0.5')" } 'True'
Test-Case 'V3 GRAMMAR: a leading zero is not canonical' { "$(Test-SbCanonicalNumber '040')" } 'False'
Test-Case 'V3 GRAMMAR: a trailing .0 is not canonical' { "$(Test-SbCanonicalNumber '5.0')" } 'False'
Test-Case 'V3 GRAMMAR: a trailing zero after the point is not canonical' { "$(Test-SbCanonicalNumber '1.50')" } 'False'
Test-Case 'V3 GRAMMAR: minus zero is not canonical' { "$(Test-SbCanonicalNumber '-0')" } 'False'
Test-Case 'V3 GRAMMAR: letters are outside the grammar' { "$(Test-SbCanonicalNumber 'abc')" } 'False'
Test-Case 'V3 GRAMMAR: the empty text is outside the grammar' { "$(Test-SbCanonicalNumber '')" } 'False'
Test-Case 'V3 GRAMMAR: a leading plus is outside the grammar' { "$(Test-SbCanonicalNumber '+40')" } 'False'
Test-Case 'V3 GRAMMAR: surrounding spaces are outside the grammar' { "$(Test-SbCanonicalNumber ' 40')" } 'False'
Test-Case 'V3 GRAMMAR: a bare trailing point is outside the grammar' { "$(Test-SbCanonicalNumber '40.')" } 'False'
# ⛔ .NET's `$` ALSO MATCHES BEFORE A FINAL NEWLINE, so a `^...$` grammar would
# take "40`n" as 40. The reader anchors with `\z`.
Test-Case 'V3 GRAMMAR: a trailing newline is outside the grammar' { $t = "40`n"; "$(Test-SbCanonicalNumber $t)" } 'False'
Test-Case 'V3 GRAMMAR: a non-ASCII digit is outside the grammar' { $t = [string][char]0x0664 + '0'; "$(Test-SbCanonicalNumber $t)" } 'False'

# ---- the waits ----------------------------------------------------------------
Test-Case 'V WAIT: a scene that opens no pane waits for no value row' { "$(@(Get-SbValueWaits 'app' 'mwp_fill_tolerance:40' 'mwp_fill_color').Count) $(@(Get-SbValueWaits 'retained' 'mwp_fill_tolerance:40' 'mwp_fill_color').Count)" } '1 0'
Test-Case 'V WAIT: app with no value knob waits for no value row' { "$(@(Get-SbValueWaits 'app' 'mwp_fill_tolerance:40' 'mwp_fill_color').Count) $(@(Get-SbValueWaits 'app' '' '').Count)" } '1 0'
Test-Case 'V WAIT: whitespace knobs are unset, exactly as the shell reads them' { "$(@(Get-SbValueWaits 'app' 'mwp_fill_tolerance:40' 'mwp_fill_color').Count) $(@(Get-SbValueWaits 'app' '  ' ' ').Count)" } '1 0'
Test-Case 'V WAIT: app with the value knobs waits for the done row' { (@(Get-SbValueWaits 'app' 'mwp_fill_tolerance:40' 'mwp_fill_color') | ForEach-Object { $_.Label }) -join ' | ' } 'the PANEL VALUE SYNTH DONE row'
Test-Case 'V WAIT: the done wait ends on the healthy run' { Test-SbQ6WaitEnds (@(Get-SbValueWaits 'app' 'mwp_fill_tolerance:40' 'mwp_fill_color')[0]) (New-SbMwFixture) } 'ENDS'
Test-Case 'V WAIT: the done wait does not end on the rows before the done row' { Test-SbVWaitOn (New-SbMwFixture @{ done = $null; drawn2 = $null }) } 'WAITS'
Test-Case 'V WAIT: one knob alone still waits, and ends on the shell''s refusal' { Test-SbQ6WaitEnds (@(Get-SbValueWaits 'app' '' 'mwp_fill_color')[0]) @(New-SbMwRow $mwKnobRefusal) } 'ENDS'
Test-Case 'V WAIT: the done wait ends on the render thread''s refusal' { Test-SbQ6WaitEnds (@(Get-SbValueWaits 'app' 'mwp_fill_tolerance:40' 'mwp_fill_colour')[0]) @(New-SbMwRow $mwRefusedDone) } 'ENDS'
Test-Case 'V WAIT: the done wait ends on the replay''s throw' { Test-SbQ6WaitEnds (@(Get-SbValueWaits 'app' 'mwp_fill_tolerance:40' 'mwp_fill_color')[0]) @(New-SbMwRow $mwThrewDone) } 'ENDS'
# ⛔ AND ON NOTHING ELSE: a plan refusal or a click's red can arrive mid-replay,
# and a wait that ended there would snapshot the rows before the done row.
Test-Case 'V WAIT: the done wait does not end on a click row''s RUSTFAIL' { Test-SbVWaitOn @(New-SbMwRow (New-SbMwRan 'mwp_fill_tolerance' 'synth:commit' 'commit' '"40"' '1' 'changed' '1')) } 'WAITS'
Test-Case 'V WAIT: the done wait does not end on a plan refusal' { Test-SbVWaitOn @(New-SbMwRow "RUSTFAIL PANEL REFUSED panel=$mwPanel cause=synth -- jas_panel_plan returned the empty span $mwTids") } 'WAITS'
Test-Case 'V WAIT: the done wait does not end on Q6''s done row' { Test-SbVWaitOn @(New-SbQ6Row (New-SbQ6Done "$q6DocA/$q6DocA/$q6DocS/$q6DocM/$q6DocM/$q6DocS")) } 'WAITS'
# CONTROLS the other way: Q6's wait is not ended by the value replay's rows.
Test-Case 'V WAIT: CONTROL -- Q6''s replay wait does not end on the value done row' { Test-SbQ6WaitEnds (@(Get-SbPaneWaits 'app' 'align_left_button')[0]) @(New-SbMwRow (New-SbMwDone)) } 'WAITS'
Test-Case 'V WAIT: CONTROL -- Q6''s replay wait does not end on the value refusal' { Test-SbQ6WaitEnds (@(Get-SbPaneWaits 'app' 'align_left_button')[0]) @(New-SbMwRow $mwRefusedDone) } 'WAITS'
Test-Case 'V WAIT: CONTROL -- the pane wait does not end on the SB_PANEL refusal' { Test-SbQ6WaitEnds (@(Get-SbPaneWaits 'app' '')[0]) @(New-SbMwRow $mwFirstRefusal) } 'WAITS'

# ---- the verdicts: which knobs ask for what -----------------------------------
Test-Case 'V: the healthy replay passes every clause' { Get-SbVSummary } $vAllPass
Test-Case 'V: a scene with no pane and no knob reads NOT RUN on every clause' { Get-SbVSummary $mwNoReplay 'retained' '' '' '' } $vAllNotRun
Test-Case 'V: app with no knob reads NOT RUN on every clause' { Get-SbVSummary $mwNoReplay 'app' '' '' '' } $vAllNotRun
Test-Case 'V: whitespace knobs are unset, exactly as the shell reads them' { Get-SbVSummary $mwNoReplay 'app' ' ' '  ' ' ' } $vAllNotRun
Test-Case 'V: app with SB_PANEL alone asserts the open and names the replay NOT RUN' { Get-SbVSummary $mwNoReplay 'app' '' '' 'magic_wand_panel_content' } 'V1=PASS V2=NOT RUN V3=NOT RUN V4=NOT RUN V5=NOT RUN V6=NOT RUN'
# ⛔ A KNOB ON A SCENE WITH NO PANE IS A FAILURE, NEVER A QUIET NOT RUN (Q6's rule).
Test-Case 'V: SB_PANEL on a scene with no pane FAILS V1' { Get-SbVSummary @{ open = $mwFirstRefusal } 'retained' '' '' 'magic_wand_panel_content' } 'V1=FAIL V2=NOT RUN V3=NOT RUN V4=NOT RUN V5=NOT RUN V6=NOT RUN'
Test-Case 'V: ...and V1 quotes the shell''s refusal' { $v = Get-SbVRun @{ open = $mwFirstRefusal } 'retained' '' '' 'magic_wand_panel_content'; "$($v[0].Verdict) $($v[0].Row -match 'PANEL FIRST REFUSED')" } 'FAIL True'
Test-Case 'V: ...and says so when the shell wrote no refusal' { $v = Get-SbVRun $mwNoReplay 'retained' '' '' 'magic_wand_panel_content'; if ($v[0].Verdict -eq 'FAIL' -and $v[0].Detail -match 'wrote NO refusal') { 'named' } else { "$($v[0].Verdict): $($v[0].Detail)" } } 'named'
Test-Case 'V: the value knobs on a scene with no pane FAIL V2' { Get-SbVSummary @{ done = $mwSceneRefusal } 'retained' 'mwp_fill_tolerance:40' 'mwp_fill_color' '' } 'V1=NOT RUN V2=FAIL V3=NOT RUN V4=NOT RUN V5=NOT RUN V6=NOT RUN'
Test-Case 'V: ...and V2 quotes the shell''s refusal' { $v = Get-SbVRun @{ done = $mwSceneRefusal } 'retained' 'mwp_fill_tolerance:40' 'mwp_fill_color' ''; "$($v[1].Verdict) $($v[1].Row -match 'VALUE SYNTH REFUSED')" } 'FAIL True'
Test-Case 'V: ...and says so when the shell wrote no refusal' { $v = Get-SbVRun $mwNoReplay 'retained' 'mwp_fill_tolerance:40' 'mwp_fill_color' ''; if ($v[1].Verdict -eq 'FAIL' -and $v[1].Detail -match 'wrote NO refusal') { 'named' } else { "$($v[1].Verdict): $($v[1].Detail)" } } 'named'
Test-Case 'V: both kinds of knob on a scene with no pane FAIL V1 and V2' { Get-SbVSummary $mwNoReplay 'retained' 'mwp_fill_tolerance:40' 'mwp_fill_color' 'magic_wand_panel_content' } 'V1=FAIL V2=FAIL V3=NOT RUN V4=NOT RUN V5=NOT RUN V6=NOT RUN'

# ---- V1: the open -----------------------------------------------------------------
Test-Case 'V1: no open row FAILS' { Get-SbVSummary @{ open = $null } } 'V1=FAIL V2=PASS V3=PASS V4=PASS V5=PASS V6=PASS'
Test-Case 'V1: the core''s refusal of the plan FAILS and is quoted' { $v = Get-SbVRun @{ open = "RUSTFAIL PANEL REFUSED panel=$mwPanel cause=open -- jas_panel_plan returned the empty span $mwTids" }; "$(Format-SbV $v) $($v[0].Row -match 'PANEL REFUSED')" } 'V1=FAIL V2=PASS V3=PASS V4=PASS V5=PASS V6=PASS True'
Test-Case 'V1: an open of another panel than SB_PANEL FAILS' { Get-SbVSummary @{ open = (New-SbMwOpen 'align_panel_content') } } 'V1=FAIL V2=PASS V3=PASS V4=PASS V5=PASS V6=PASS'
Test-Case 'V1: the panel id compares ordinally, so a case change is another panel' { Get-SbVSummary @{ open = (New-SbMwOpen 'Magic_Wand_Panel_Content') } } 'V1=FAIL V2=PASS V3=PASS V4=PASS V5=PASS V6=PASS'
Test-Case 'V1: a hand''s open is not the app''s open' { Get-SbVSummary @{ open = (New-SbMwOpen 'magic_wand_panel_content' 'hand') } } 'V1=FAIL V2=PASS V3=PASS V4=PASS V5=PASS V6=PASS'
Test-Case 'V1: an open with no leaves FAILS' { Get-SbVSummary @{ open = (New-SbMwOpen 'magic_wand_panel_content' 'app' 'leaves=0 chrome=0 containers=0 unjoined=0 withheld=0 icons=0 icons-missing=0 height=0') } } 'V1=FAIL V2=PASS V3=PASS V4=PASS V5=PASS V6=PASS'
Test-Case 'V1: an open with a bound row the layout never placed FAILS' { Get-SbVSummary @{ open = (New-SbMwOpen 'magic_wand_panel_content' 'app' 'leaves=13 chrome=0 containers=0 unjoined=1 withheld=0 icons=0 icons-missing=0 height=164') } } 'V1=FAIL V2=PASS V3=PASS V4=PASS V5=PASS V6=PASS'
Test-Case 'V1: an open whose plan did not parse FAILS' { Get-SbVSummary @{ open = (New-SbMwOpen 'magic_wand_panel_content' 'app' 'plan=UNPARSEABLE(JsonException)') } } 'V1=FAIL V2=PASS V3=PASS V4=PASS V5=PASS V6=PASS'
Test-Case 'V1: with SB_PANEL unset, the panel the app opened is judged' { Get-SbVSummary @{ open = (New-SbMwOpen 'align_panel_content'); done = (New-SbMwDone -Panel 'align_panel_content') } 'app' 'mwp_fill_tolerance:40' 'mwp_fill_color' '' } $vAllPass
Test-Case 'V1: ...and the detail says SB_PANEL is unset' { $v = Get-SbVRun @{} 'app' 'mwp_fill_tolerance:40' 'mwp_fill_color' ''; if ($v[0].Verdict -eq 'PASS' -and $v[0].Detail -match 'SB_PANEL is unset') { 'named' } else { "$($v[0].Verdict): $($v[0].Detail)" } } 'named'
Test-Case 'V1: ...and an unset SB_PANEL still FAILS an open with no leaves' { Get-SbVSummary @{ open = (New-SbMwOpen 'magic_wand_panel_content' 'app' 'leaves=0 chrome=0 containers=0 unjoined=0 withheld=0 icons=0 icons-missing=0 height=0') } 'app' 'mwp_fill_tolerance:40' 'mwp_fill_color' '' } 'V1=FAIL V2=PASS V3=PASS V4=PASS V5=PASS V6=PASS'

# ---- V2: the refused commit ---------------------------------------------------------
Test-Case 'V2: abc accepted FAILS' { Get-SbVSummary @{ bad = (New-SbMwRan 'mwp_fill_tolerance' 'synth:bad' 'commit' '"abc"' '1') } } 'V1=PASS V2=FAIL V3=PASS V4=PASS V5=PASS V6=PASS'
Test-Case 'V2: abc refused with another class FAILS' { Get-SbVSummary @{ bad = (New-SbMwRefused 'mwp_fill_tolerance' 'synth:bad' 'commit' '"abc"' 'MissingValue') } } 'V1=PASS V2=FAIL V3=PASS V4=PASS V5=PASS V6=PASS'
Test-Case 'V2: abc refused Disabled FAILS -- the class is the claim' { Get-SbVSummary @{ bad = (New-SbMwRefused 'mwp_fill_tolerance' 'synth:bad' 'commit' '"abc"' 'Disabled') } } 'V1=PASS V2=FAIL V3=PASS V4=PASS V5=PASS V6=PASS'
Test-Case 'V2: a silent bad step FAILS' { Get-SbVSummary @{ bad = "RUSTFAIL PANEL CLICK SILENT $mwBadHead -- an empty reply and an empty error channel $mwTids" } } 'V1=PASS V2=FAIL V3=PASS V4=PASS V5=PASS V6=PASS'
Test-Case 'V2: a missing bad row FAILS' { Get-SbVSummary @{ bad = $null } } 'V1=PASS V2=FAIL V3=PASS V4=PASS V5=PASS V6=PASS'
Test-Case 'V2: a bad row on another widget FAILS' { Get-SbVSummary @{ bad = (New-SbMwRefused 'mwp_stroke_tolerance' 'synth:bad' 'commit' '"abc"' 'BadValue') } } 'V1=PASS V2=FAIL V3=PASS V4=PASS V5=PASS V6=PASS'
Test-Case 'V2: a HAND commit is never read as the bad step' { Get-SbVSummary @{ bad = (New-SbMwRefused 'mwp_fill_tolerance' 'hand' 'commit' '"abc"' 'BadValue') } } 'V1=PASS V2=FAIL V3=PASS V4=PASS V5=PASS V6=PASS'
Test-Case 'V2: a refused commit that moved the value FAILS' { Get-SbVSummary @{ done = (New-SbMwDone -Value '32/33/40/40/40') } } 'V1=PASS V2=FAIL V3=PASS V4=PASS V5=PASS V6=PASS'
Test-Case 'V2: a refused commit that moved disabled FAILS' { Get-SbVSummary @{ done = (New-SbMwDone -Disabled 'false/true/false/true/false') } } 'V1=PASS V2=FAIL V3=PASS V4=PASS V5=PASS V6=PASS'
Test-Case 'V2: a refused commit that moved checked FAILS' { Get-SbVSummary @{ done = (New-SbMwDone -Checked 'true/false/true/false/true') } } 'V1=PASS V2=FAIL V3=PASS V4=PASS V5=PASS V6=PASS'
Test-Case 'V2: ...and the detail quotes both readings' { $d = (Get-SbVRun @{ done = (New-SbMwDone -Value '32/33/40/40/40') })[1].Detail; if ($d -match 'value=32/33') { 'quoted' } else { $d } } 'quoted'
Test-Case 'V2: a replay the render thread refused FAILS V2 and quotes it' { $v = Get-SbVRun @{ done = $mwRefusedDone }; "$(Format-SbV $v) $($v[1].Row -match 'VALUE SYNTH REFUSED')" } "$vReplayRefused True"
Test-Case 'V2: a replay that threw FAILS V2' { Get-SbVSummary @{ done = $mwThrewDone } } $vReplayRefused
Test-Case 'V2: a press knob without a commit knob FAILS V2' { Get-SbVSummary @{ done = $mwKnobRefusal } 'app' '' 'mwp_fill_color' } $vReplayRefused
Test-Case 'V2: a commit knob without a press knob FAILS V2' { Get-SbVSummary @{ done = $mwKnobRefusal } 'app' 'mwp_fill_tolerance:40' '' } $vReplayRefused
Test-Case 'V2: a commit knob with no colon FAILS V2' { Get-SbVSummary @{ done = $mwKnobRefusal } 'app' 'mwp_fill_tolerance' 'mwp_fill_color' } $vReplayRefused
Test-Case 'V2: a commit knob with an empty widget FAILS V2' { Get-SbVSummary @{ done = $mwKnobRefusal } 'app' ':40' 'mwp_fill_color' } $vReplayRefused
# ⛔ THE KNOBS ARE JUDGED BY THE SHELL'S RULES, NOT BY WHAT THE SHELL WROTE: a
# pair the shell must refuse is a FAIL even beside a done row.
Test-Case 'V2: a knob pair the shell must refuse FAILS even when a done row arrived' { $v = Get-SbVRun @{} 'app' 'mwp_fill_tolerance:40' ''; if ((Format-SbV $v) -eq $vReplayRefused -and $v[1].Detail -match 'wrote NO refusal') { 'named' } else { "$(Format-SbV $v): $($v[1].Detail)" } } 'named'

# ---- V3: the commit ------------------------------------------------------------------
Test-Case 'V3: a commit that did not reach the text FAILS' { Get-SbVSummary @{ done = (New-SbMwDone -Value '32/32/41/41/41') } } 'V1=PASS V2=PASS V3=FAIL V4=PASS V5=PASS V6=PASS'
Test-Case 'V3: ...and the detail quotes the value and the text' { $d = (Get-SbVRun @{ done = (New-SbMwDone -Value '32/32/41/41/41') })[2].Detail; if ($d -match '41' -and $d -match "'40'") { 'quoted' } else { $d } } 'quoted'
Test-Case 'V3: a commit the core answered Unchanged FAILS' { Get-SbVSummary @{ commit = (New-SbMwRan 'mwp_fill_tolerance' 'synth:commit' 'commit' '"40"' '0' 'unchanged' '0' (New-SbMwChannel 'Unchanged' 'mwp_fill_tolerance')) } } 'V1=PASS V2=PASS V3=FAIL V4=PASS V5=PASS V6=PASS'
Test-Case 'V3: a commit whose rows disagree with the plan FAILS' { Get-SbVSummary @{ commit = (New-SbMwRan 'mwp_fill_tolerance' 'synth:commit' 'commit' '"40"' '1' 'changed' '1') } } 'V1=PASS V2=PASS V3=FAIL V4=PASS V5=PASS V6=PASS'
Test-Case 'V3: a delta mismatch FAILS even on a row that lost its RUSTFAIL' { Get-SbVSummary @{ commit = "PANEL CLICK $mwCommitHead outcome=changed changed-rows=1 doc-changed=false delta-mismatch=1 channel=(clear) $mwTids" } } 'V1=PASS V2=PASS V3=FAIL V4=PASS V5=PASS V6=PASS'
Test-Case 'V3: an unchecked delta FAILS' { Get-SbVSummary @{ commit = (New-SbMwRan 'mwp_fill_tolerance' 'synth:commit' 'commit' '"40"' '1' 'changed' 'UNCHECKED') } } 'V1=PASS V2=PASS V3=FAIL V4=PASS V5=PASS V6=PASS'
Test-Case 'V3: a row the shell marked RUSTFAIL FAILS, whatever it carries' { Get-SbVSummary @{ commit = "RUSTFAIL $mwCleanCommit" } } 'V1=PASS V2=PASS V3=FAIL V4=PASS V5=PASS V6=PASS'
Test-Case 'V3: a commit refused by the core FAILS' { Get-SbVSummary @{ commit = (New-SbMwRefused 'mwp_fill_tolerance' 'synth:commit' 'commit' '"40"' 'BadValue') } } 'V1=PASS V2=PASS V3=FAIL V4=PASS V5=PASS V6=PASS'
Test-Case 'V3: a missing commit row FAILS' { Get-SbVSummary @{ commit = $null } } 'V1=PASS V2=PASS V3=FAIL V4=PASS V5=PASS V6=PASS'
Test-Case 'V3: a commit row on another widget FAILS' { Get-SbVSummary @{ commit = (New-SbMwRan 'mwp_stroke_tolerance' 'synth:commit' 'commit' '"40"' '1') } } 'V1=PASS V2=PASS V3=FAIL V4=PASS V5=PASS V6=PASS'
Test-Case 'V3: a HAND commit is never read as the commit step' { Get-SbVSummary @{ commit = (New-SbMwRan 'mwp_fill_tolerance' 'hand' 'commit' '"40"' '1') } } 'V1=PASS V2=PASS V3=FAIL V4=PASS V5=PASS V6=PASS'
Test-Case 'V3: a text the value already holds is NOT RUN -- the commit could not be seen' { Get-SbVSummary @{} 'app' 'mwp_fill_tolerance:32' } 'V1=PASS V2=PASS V3=NOT RUN V4=PASS V5=PASS V6=PASS'
Test-Case 'V3: a text with a leading zero is NOT RUN' { Get-SbVSummary @{} 'app' 'mwp_fill_tolerance:040' } 'V1=PASS V2=PASS V3=NOT RUN V4=PASS V5=PASS V6=PASS'
Test-Case 'V3: a text with a trailing .0 is NOT RUN' { Get-SbVSummary @{} 'app' 'mwp_fill_tolerance:40.0' } 'V1=PASS V2=PASS V3=NOT RUN V4=PASS V5=PASS V6=PASS'
Test-Case 'V3: a text outside the grammar is NOT RUN' { Get-SbVSummary @{} 'app' 'mwp_fill_tolerance:forty' } 'V1=PASS V2=PASS V3=NOT RUN V4=PASS V5=PASS V6=PASS'
Test-Case 'V3: ...and the detail names the text' { $d = (Get-SbVRun @{} 'app' 'mwp_fill_tolerance:forty')[2].Detail; if ($d -match "'forty'") { 'named' } else { $d } } 'named'
Test-Case 'V3: the text is the one after the FIRST colon' { Get-SbVSummary @{} 'app' 'mwp_fill_tolerance:40:1' } 'V1=PASS V2=PASS V3=NOT RUN V4=PASS V5=PASS V6=PASS'

# ---- V4: the press -------------------------------------------------------------------
# One reading changed per arm. Where the change leaves an instrument reading a
# single value across the run, V5's equality has nothing to prove and says so --
# that second move is the anti-vacuity rule, and the arm names both.
Test-Case 'V4: a press that did not flip checked FAILS, and V5 has nothing to restore' { Get-SbVSummary @{ done = (New-SbMwDone -Checked 'true/true/true/true/true') } } 'V1=PASS V2=NOT RUN V3=PASS V4=FAIL V5=NOT RUN V6=PASS'
Test-Case 'V4: ...and alone, with checked varying elsewhere, only V4 moves' { Get-SbVSummary @{ done = (New-SbMwDone -Checked 'false/false/true/true/true') } } 'V1=PASS V2=PASS V3=PASS V4=FAIL V5=PASS V6=PASS'
Test-Case 'V4: a press that flipped checked and not disabled FAILS' { Get-SbVSummary @{ done = (New-SbMwDone -Disabled 'true/true/false/false/false') } } 'V1=PASS V2=PASS V3=PASS V4=FAIL V5=PASS V6=PASS'
Test-Case 'V4: a press that moved the value FAILS' { Get-SbVSummary @{ done = (New-SbMwDone -Value '32/32/40/41/40') } } 'V1=PASS V2=PASS V3=PASS V4=FAIL V5=PASS V6=PASS'
Test-Case 'V4: a press the core answered Unchanged FAILS' { Get-SbVSummary @{ press = (New-SbMwRan 'mwp_fill_color' 'synth:press' 'click' '-' '0' 'unchanged' '0' (New-SbMwChannel 'Unchanged' 'mwp_fill_color')) } } 'V1=PASS V2=PASS V3=PASS V4=FAIL V5=PASS V6=PASS'
Test-Case 'V4: a press the core refused FAILS' { Get-SbVSummary @{ press = (New-SbMwRefused 'mwp_fill_color' 'synth:press' 'click' '-' 'Disabled') } } 'V1=PASS V2=PASS V3=PASS V4=FAIL V5=PASS V6=PASS'
Test-Case 'V4: a press with a delta mismatch FAILS' { Get-SbVSummary @{ press = (New-SbMwRan 'mwp_fill_color' 'synth:press' 'click' '-' '2' 'changed' '1') } } 'V1=PASS V2=PASS V3=PASS V4=FAIL V5=PASS V6=PASS'
Test-Case 'V4: a press row on another widget FAILS' { Get-SbVSummary @{ press = (New-SbMwRan 'mwp_stroke_color' 'synth:press' 'click' '-' '2') } } 'V1=PASS V2=PASS V3=PASS V4=FAIL V5=PASS V6=PASS'
Test-Case 'V4: a missing press row FAILS -- it is never read off the press-again row' { Get-SbVSummary @{ press = $null } } 'V1=PASS V2=PASS V3=PASS V4=FAIL V5=PASS V6=PASS'
Test-Case 'V4: a HAND press is never read as the press step' { Get-SbVSummary @{ press = (New-SbMwRan 'mwp_fill_color' 'hand' 'click' '-' '2') } } 'V1=PASS V2=PASS V3=PASS V4=FAIL V5=PASS V6=PASS'
# ⛔ THE ANTI-VACUITY ARM. An equality proves nothing from an instrument that
# reads one value throughout, so a value that never moved leaves every value
# equality NOT RUN -- the shape a stubbed or dead reader would produce.
Test-Case 'V: a value that never varied makes every value equality NOT RUN' { Get-SbVSummary @{ done = (New-SbMwDone -Value '40/40/40/40/40') } } 'V1=PASS V2=NOT RUN V3=NOT RUN V4=NOT RUN V5=NOT RUN V6=PASS'
Test-Case 'V: STUB readings are values to V6, and V3 and V4 catch them' { Get-SbVSummary @{ done = (New-SbMwDone -Value 'STUB/STUB/STUB/STUB/STUB' -Disabled 'STUB/STUB/STUB/STUB/STUB' -Checked 'STUB/STUB/STUB/STUB/STUB') } } 'V1=PASS V2=NOT RUN V3=FAIL V4=FAIL V5=NOT RUN V6=PASS'

# ---- V5: the second press ------------------------------------------------------------
Test-Case 'V5: a second press that did not restore checked FAILS' { Get-SbVSummary @{ done = (New-SbMwDone -Checked 'true/true/true/false/false') } } 'V1=PASS V2=PASS V3=PASS V4=PASS V5=FAIL V6=PASS'
Test-Case 'V5: a second press that did not restore disabled FAILS' { Get-SbVSummary @{ done = (New-SbMwDone -Disabled 'false/false/false/true/true') } } 'V1=PASS V2=PASS V3=PASS V4=PASS V5=FAIL V6=PASS'
Test-Case 'V5: a second press that moved the value FAILS' { Get-SbVSummary @{ done = (New-SbMwDone -Value '32/32/40/40/41') } } 'V1=PASS V2=PASS V3=PASS V4=PASS V5=FAIL V6=PASS'
Test-Case 'V5: ...and the detail quotes all three readings' { $d = (Get-SbVRun @{ done = (New-SbMwDone -Value '32/32/40/40/41') })[4].Detail; if ($d -match '41' -and $d -match 'checked=' -and $d -match 'disabled=') { 'quoted' } else { $d } } 'quoted'
Test-Case 'V5: a second press the core answered Unchanged FAILS' { Get-SbVSummary @{ again = (New-SbMwRan 'mwp_fill_color' 'synth:press-again' 'click' '-' '0' 'unchanged' '0' (New-SbMwChannel 'Unchanged' 'mwp_fill_color')) } } 'V1=PASS V2=PASS V3=PASS V4=PASS V5=FAIL V6=PASS'
Test-Case 'V5: a second press with a delta mismatch FAILS' { Get-SbVSummary @{ again = (New-SbMwRan 'mwp_fill_color' 'synth:press-again' 'click' '-' '2' 'changed' '1') } } 'V1=PASS V2=PASS V3=PASS V4=PASS V5=FAIL V6=PASS'
Test-Case 'V5: a second press on another widget FAILS' { Get-SbVSummary @{ again = (New-SbMwRan 'mwp_stroke_color' 'synth:press-again' 'click' '-' '2') } } 'V1=PASS V2=PASS V3=PASS V4=PASS V5=FAIL V6=PASS'
Test-Case 'V5: a missing second press row FAILS' { Get-SbVSummary @{ again = $null } } 'V1=PASS V2=PASS V3=PASS V4=PASS V5=FAIL V6=PASS'
Test-Case 'V5: a disabled reading that never varied is NOT RUN, never an equality' { Get-SbVSummary @{ done = (New-SbMwDone -Disabled 'false/false/false/false/false') } } 'V1=PASS V2=NOT RUN V3=PASS V4=FAIL V5=NOT RUN V6=PASS'

# ---- V6: the done row ----------------------------------------------------------------
Test-Case 'V6: no done row FAILS, and every reading clause is NOT RUN' { Get-SbVSummary @{ done = $null } } $vNoReadings
Test-Case 'V6: two done rows FAIL' { Get-SbVSummary @{ done2 = (New-SbMwDone) } } $vNoReadings
Test-Case 'V6: an ABSENT reading FAILS' { Get-SbVSummary @{ done = (New-SbMwDone -Value '32/32/40/40/ABSENT') } } $vNoReadings
Test-Case 'V6: an UNREADABLE reading FAILS' { Get-SbVSummary @{ done = (New-SbMwDone -Checked 'UNREADABLE/true/true/false/true') } } $vNoReadings
Test-Case 'V6: ...and the detail names the field' { $d = (Get-SbVRun @{ done = (New-SbMwDone -Checked 'UNREADABLE/true/true/false/true') })[5].Detail; if ($d -match 'checked=UNREADABLE') { 'named' } else { $d } } 'named'
Test-Case 'V6: a field with four readings FAILS' { Get-SbVSummary @{ done = (New-SbMwDone -Disabled 'false/false/true/false') } } $vNoReadings
Test-Case 'V6: a reading broken by whitespace FAILS by its part count' { Get-SbVSummary @{ done = (New-SbMwDone -Value '32/32/4 0/40/40') } } $vNoReadings
Test-Case 'V6: a done row with no value field FAILS' { Get-SbVSummary @{ done = "PANEL VALUE SYNTH DONE panel=$mwPanel commit=$mwCommit text=`"40`" press=$mwPress disabled=false/false/false/true/false checked=true/true/true/false/true $mwTids" } } $vNoReadings
Test-Case 'V6: a done row naming another commit widget FAILS' { Get-SbVSummary @{ done = (New-SbMwDone -Commit 'mwp_stroke_tolerance') } } $vNoReadings
Test-Case 'V6: a done row naming another press widget FAILS' { Get-SbVSummary @{ done = (New-SbMwDone -Press 'mwp_stroke_color') } } $vNoReadings
Test-Case 'V6: a done row naming another panel than SB_PANEL FAILS' { Get-SbVSummary @{ done = (New-SbMwDone -Panel 'align_panel_content') } } $vNoReadings
Test-Case 'V6: with SB_PANEL unset, a done row naming another panel than the open FAILS' { Get-SbVSummary @{ done = (New-SbMwDone -Panel 'align_panel_content') } 'app' 'mwp_fill_tolerance:40' 'mwp_fill_color' '' } $vNoReadings
Test-Case 'V6: the done row is matched by its own label, never by Q6''s' { Get-SbVSummary @{ done = (New-SbQ6Done "$q6DocA/$q6DocA/$q6DocS/$q6DocM/$q6DocM/$q6DocS") } } $vNoReadings

# ---- the census, the details, and the controls ---------------------------------------
# ⛔ EVERY CLAUSE ON EVERY PATH, EXACTLY ONCE (Q6's census, for V).
Test-Case 'V: every path names all six clauses exactly once' {
    $variants = @(
        @(@{}, 'app', 'mwp_fill_tolerance:40', 'mwp_fill_color', 'magic_wand_panel_content'),
        @($mwNoReplay, 'retained', '', '', ''), @($mwNoReplay, 'app', '', '', ''),
        @($mwNoReplay, 'app', '', '', 'magic_wand_panel_content'),
        @($mwNoReplay, 'retained', 'mwp_fill_tolerance:40', 'mwp_fill_color', 'magic_wand_panel_content'),
        @(@{ open = $null }, 'app', 'mwp_fill_tolerance:40', 'mwp_fill_color', 'magic_wand_panel_content'),
        @(@{ done = $mwRefusedDone }, 'app', 'mwp_fill_tolerance:40', 'mwp_fill_color', 'magic_wand_panel_content'),
        @(@{}, 'app', 'mwp_fill_tolerance:40', '', 'magic_wand_panel_content'),
        @(@{ done = $null }, 'app', 'mwp_fill_tolerance:40', 'mwp_fill_color', 'magic_wand_panel_content'),
        @(@{ done = (New-SbMwDone -Value '40/40/40/40/40') }, 'app', 'mwp_fill_tolerance:40', 'mwp_fill_color', ''),
        @(@{}, 'app', 'mwp_fill_tolerance:forty', 'mwp_fill_color', 'magic_wand_panel_content'))
    $bad = @()
    foreach ($x in $variants) {
        $names = @(@(Get-SbValueVerdicts (New-SbMwFixture $x[0]) $x[1] $x[2] $x[3] $x[4]) | ForEach-Object { ($_.Name -split ' ')[0] })
        if (($names -join ' ') -ne 'V1 V2 V3 V4 V5 V6') { $bad += "[$($x[1])/$($x[2])/$($x[3])] $($names -join ' ')" }
    }
    if ($bad.Count -eq 0) { "all $($variants.Count)" } else { $bad -join '; ' }
} 'all 11'
# ⛔ AND EVERY VERDICT CARRIES A DETAIL, IN ASCII: the Windows console is cp1252.
# ⛔ THE ARM COUNTS WHAT IT EXAMINED. Its first cut returned only the bad count,
# and on the red-first stubs (3f217295) it PASSED: no verdicts, so none bad.
# Six runs of six clauses is 36; a reader that returns nothing reads 0 of 0.
Test-Case 'V: every verdict on every census path carries an ASCII detail' {
    $bad = 0
    $seen = 0
    foreach ($r in @((Get-SbVRun), (Get-SbVRun $mwNoReplay 'retained' '' '' ''), (Get-SbVRun @{ open = $null }),
                     (Get-SbVRun @{ done = $null }), (Get-SbVRun @{} 'app' 'mwp_fill_tolerance:forty'),
                     (Get-SbVRun $mwNoReplay 'retained' 'mwp_fill_tolerance:40' 'mwp_fill_color' 'magic_wand_panel_content'))) {
        foreach ($v in @($r)) {
            if ($null -eq $v) { continue }
            $seen++
            if ([string]::IsNullOrWhiteSpace($v.Detail) -or ("$($v.Name)$($v.Detail)" -match '[^\x20-\x7E]')) { $bad++ }
        }
    }
    "$bad bad of $seen"
} '0 bad of 36'
Test-Case 'V: the clause names are V1 to V6, in order' { (@($SbValueNames.Values) | ForEach-Object { ($_ -split ' ')[0] }) -join ' ' } 'V1 V2 V3 V4 V5 V6'
# MUTATION CONTROL on the fixture itself: each instrument in the healthy done
# row really reads two values, so the healthy PASS is not an equality of constants.
Test-Case 'V: CONTROL -- the healthy done row''s readings each take two values' {
    $done = New-SbMwDone
    (@('value', 'disabled', 'checked') | ForEach-Object { @((Get-SbField $done $_) -split '/' | Sort-Object -Unique).Count }) -join ' '
} '2 2 2'
# The value run is read by Q6 too, and neither family may misread the other.
Test-Case 'V: CONTROL -- Q6 reads the value run''s pane and names its own replay NOT RUN' { Format-SbQ6 (Get-SbPaneVerdicts (New-SbMwFixture) 'app' '') } 'Q6.1=PASS Q6.2=PASS Q6.3=PASS Q6.4=NOT RUN Q6.5=NOT RUN Q6.C1=NOT RUN Q6.C2=NOT RUN'
Test-Case 'V: CONTROL -- the value replay''s rows are never read as Q6''s replay' { Format-SbQ6 (Get-SbPaneVerdicts (New-SbMwFixture) 'app' 'align_left_button') } 'Q6.1=PASS Q6.2=PASS Q6.3=PASS Q6.4=NOT RUN Q6.5=NOT RUN Q6.C1=NOT RUN Q6.C2=NOT RUN'

# ---------------------------------------------------------------------------
# THE COMPLETION ROW IS PRODUCED BY A KNOB, NOT BY THE SCENE (o6)
# ---------------------------------------------------------------------------
#
# ⛔ `retained` IS ONE SCENE WITH THREE CONFIGURATIONS AND ONLY ONE OF THEM CAN
# WRITE THE ROW THE TABLE WAITS FOR. `$sceneSpec['retained'].Done` is the `A'`
# hash row; `A'` is written ONLY from `OnSurfaceSettled`, which labels a stop
# only when `_resizeStep` is non-zero, and `_resizeSteps` is populated ONLY by
# the `SB_RESIZE` parser (`MainWindow.xaml.cs`). Both `o6` runs deliberately set
# no `SB_RESIZE` -- `sitting.ps1` says so in its own comment, because a driven
# resize would move the surface inside O6.4a's bracket.
#
# ⇒ MEASURED 2026-09-19 over every version that has ever existed: the o6 squeeze
# run has never carried `SB_RESIZE` (10 of 10 versions since its birth at
# `a255a1d2`), and `retained`'s `Done` has never been anything but the `A'`
# pattern (22 of 22 versions, across both files the table has lived in). So both
# o6 runs have waited out the full 150 s and reported `FAIL: NOT RUN: timed out
# waiting for the A' hash row` on EVERY sitting since the scene was born. The
# scene has never passed and could not have -- and the cause is NOT the window
# manager refusing the squeeze (which is true, and is O6.1's business): `A'`
# would be absent even if the squeeze were delivered in full.
#
# ⭐ THIS IS THE `pointer` DEFECT AGAIN. `$sceneSpec['pointer']`'s own comment
# records it for `SB_SYNTH_DRAG` on 2026-09-06 -- *"the wait was asking for a row
# the arm is constructed not to produce"* -- and that repair widened one scene's
# `Done`. `retained` has the same defect for its two o6 configurations and was
# never revisited.
#
# ⛔ AND THE FLAT FIX IS WRONG HERE, WHICH IS WHY THIS IS A FUNCTION AND NOT A
# LONGER LIST. The four `pointer` patterns are mutually exclusive by
# construction; these three are ORDERED. `HAND CLOSED` is written BEFORE the
# resize walk starts (`Canvas.cs` hashes `A-MUT` and posts the completion there),
# so adding it to the table would end the DEFAULT `retained` run early and skip
# the entire walk -- the exact hazard the `pointer` comment names about a bare
# `POINTER ` pattern. The terminal row has to be chosen from the knobs.
#
# The fixture rows below carry `Report`'s own leading TAB, because the patterns
# under test are tab-anchored and a row without it is not a row.
$o6SqueezeRow  = "`tRUSTOK SQUEEZE delivered 1904x0 (requested height 35; min-height policy=1) policy=EVENT"
$o6SqueezeNone = "`tRUSTOK SQUEEZE delivered NONE (requested height 35; min-height policy=1) policy=NONE"
$o6NoPresenter = "`tRUSTFAIL SB_SQUEEZE needs an OverlappedPresenter; this window has Default"
$o6HandClosed  = "`tRUSTOK HAND CLOSED scene=retained pointer=REAL doc=4 loads(shell)=1"
$o6ProbeAccept = "`tRESIZE ACCEPTED 1000x600 policy=PROBE tids=3/4"
$o6ProbeBad    = "`tRUSTFAIL SB_SURFACE_PROBE malformed: 'zz' (want WxH)"
$o6AprimeRow   = "`tRUSTOK A' surface=1904x941 hash=5808b7a6"

function Test-O6Match($Row, $Done) {
    return [bool]@(@($Done) | Where-Object { $Row -match $_ }).Count
}

Test-Case 'o6: a resize walk still waits for the A'' hash row' {
    @((Resolve-SbSceneSpec -Scene 'retained' -Resize '1000x600,original' -Hand $true).Done) -join ' | '
} (@($sceneSpec['retained'].Done) -join ' | ')
Test-Case 'o6: THE DEFAULT RUN MUST NOT COMPLETE ON THE HAND -- it comes before the walk' {
    Test-O6Match $o6HandClosed (Resolve-SbSceneSpec -Scene 'retained' -Resize '1000x600,original' -Hand $true).Done
} 'False'
Test-Case 'o6: the squeeze run ends on the SQUEEZE receipt -- written in every outcome' {
    $d = (Resolve-SbSceneSpec -Scene 'retained' -Squeeze '1').Done
    "$(Test-O6Match $o6SqueezeRow $d) $(Test-O6Match $o6SqueezeNone $d)"
} 'True True'
Test-Case 'o6: the squeeze run also ends on the presenter refusal, after which no receipt can come' {
    Test-O6Match $o6NoPresenter (Resolve-SbSceneSpec -Scene 'retained' -Squeeze '1').Done
} 'True'
Test-Case 'o6: the squeeze run does NOT wait for a row only a resize walk can write' {
    Test-O6Match $o6AprimeRow (Resolve-SbSceneSpec -Scene 'retained' -Squeeze '1').Done
} 'False'
Test-Case 'o6: the probe run ends on HAND CLOSED -- the last row it can produce' {
    Test-O6Match $o6HandClosed (Resolve-SbSceneSpec -Scene 'retained' -Probe '1000x600' -Hand $true).Done
} 'True'
Test-Case 'o6: the probe run does NOT end on the probe''s own row -- the hand has not moved yet' {
    Test-O6Match $o6ProbeAccept (Resolve-SbSceneSpec -Scene 'retained' -Probe '1000x600' -Hand $true).Done
} 'False'
Test-Case 'o6: nor on the probe''s malformed refusal, which is written before the hand' {
    Test-O6Match $o6ProbeBad (Resolve-SbSceneSpec -Scene 'retained' -Probe 'zz' -Hand $true).Done
} 'False'
# ⭐ THE STRUCTURAL ARM, and it states the law rather than a case: among the three
# configurations `sitting.ps1` ACTUALLY RUNS, the `A'` row is waited for only in
# the `SB_RESIZE` one, because that is the only knob that can cause it. Driven
# over all three at once, so a resolver that got one right by accident cannot pass.
#
# ⛔ THE FOURTH CONFIGURATION IS EXCLUDED HERE, AND THE EXCLUSION IS DECLARED
# RATHER THAN QUIET, BECAUSE A SILENT SKIP READS AS COVERAGE. A `retained` run
# with NO knob at all (`verify_window.ps1 -Scene retained` by hand) writes no
# completion row of any kind -- `retained` has no row of its own; every one of
# its rows is knob-produced, and the table's entry is really the `SB_RESIZE`
# configuration's row serving as the default. The resolver deliberately leaves
# that case as it has always behaved rather than inventing an answer for a
# configuration nothing runs, so it is pinned by its OWN arm below instead of
# being folded in here. Writing the law as a flat "if and only if" over all four
# would have stated it over a population that includes a case I chose not to
# change -- which is how a floor ends up phrased over the wrong population.
Test-Case 'o6: among the configurations that run, A'' is waited for ONLY under SB_RESIZE' {
    $rows = @(
        @{ Resize = '1000x600,original'; Squeeze = '';  Probe = '';         Hand = $true  },
        @{ Resize = '';                  Squeeze = '1'; Probe = '';         Hand = $false },
        @{ Resize = '';                  Squeeze = '';  Probe = '1000x600'; Hand = $true  }
    )
    # ⛔ THE VERDICT CARRIES ITS OWN DENOMINATOR, because a bare mismatch count
    # is 0 for a run that examined NOTHING, and a joined 'ok ok ok' silently
    # changes arity the moment a row is added or removed -- which is exactly how
    # this arm first went red: I narrowed the list from four configurations to
    # three and left the expected string at four.
    # ⭐ The `3` below is PINNED ON PURPOSE. It is the anti-vacuity floor, not a
    # value that should track the data: adding a fourth configuration SHOULD red
    # this arm and make someone state what that configuration's answer is.
    $results = @($rows | ForEach-Object {
        $d = (Resolve-SbSceneSpec -Scene 'retained' -Resize $_.Resize -Squeeze $_.Squeeze `
                                  -Probe $_.Probe -Hand $_.Hand).Done
        $wants = -not [string]::IsNullOrWhiteSpace($_.Resize)
        if ((Test-O6Match $o6AprimeRow $d) -eq $wants) { 'ok' } else { 'MISMATCH' }
    })
    "ran $($results.Count), mismatches $(@($results | Where-Object { $_ -ne 'ok' }).Count)"
} 'ran 3, mismatches 0'
# THE FOURTH CONFIGURATION, PINNED DELIBERATELY: a run with no knob at all keeps
# the table's own answer. It is the one case where the resolver still names a row
# that run cannot write -- unchanged from today's behaviour on purpose, because an
# empty `Done` would match EVERY row, which is worse than waiting. Nothing in
# `sitting.ps1` produces this configuration; it exists only for a hand invocation.
Test-Case 'o6: an unknobbed retained run falls back to the table, and never to empty' {
    $d = @((Resolve-SbSceneSpec -Scene 'retained').Done)
    "$($d.Count) $([bool]@($d | Where-Object { [string]::IsNullOrWhiteSpace($_) }).Count)"
} "$(@($sceneSpec['retained'].Done).Count) False"
# Every other scene is untouched, whatever the knobs say.
Test-Case 'o6: another scene is returned unchanged even with the knobs set' {
    @((Resolve-SbSceneSpec -Scene 'benchmark' -Squeeze '1' -Probe '1000x600' -Hand $true).Done) -join ' | '
} (@($sceneSpec['benchmark'].Done) -join ' | ')
Test-Case 'o6: the rest of the spec rides through unchanged' {
    $s = Resolve-SbSceneSpec -Scene 'retained' -Squeeze '1'
    "$($s.Timeout) $(@($s.Refused) -join ',')"
} "$($sceneSpec['retained'].Timeout) $(@($sceneSpec['retained'].Refused) -join ',')"
# ⛔ A HASHTABLE IS A REFERENCE. If the resolver handed back the table's own row
# and a caller assigned to `.Done`, the NEXT run in the same process would wait
# for the previous run's row -- and `sitting.ps1` runs every scene in one process.
Test-Case 'o6: the resolver returns a COPY -- the table cannot be corrupted through it' {
    $before = @($sceneSpec['retained'].Done) -join ' | '
    $s = Resolve-SbSceneSpec -Scene 'retained' -Squeeze '1'
    $s.Done = @('MUTATED')
    (@($sceneSpec['retained'].Done) -join ' | ') -eq $before
} 'True'
# An unknown scene is the caller's error to report, not this function's to guess.
Test-Case 'o6: an unknown scene resolves to nothing rather than inventing a spec' {
    $null -eq (Resolve-SbSceneSpec -Scene 'no-such-scene' -Squeeze '1')
} 'True'
# The printed "waits for" line is read by a person diagnosing a run, so it must
# not keep naming the A' row in a run that cannot write one.
Test-Case 'o6: the label names the row actually waited for' {
    $sq = (Resolve-SbSceneSpec -Scene 'retained' -Squeeze '1').Label
    $pr = (Resolve-SbSceneSpec -Scene 'retained' -Probe '1000x600' -Hand $true).Label
    $aprime = [regex]::Escape("A'")
    "$([bool]($sq -match 'SQUEEZE')) $([bool]($sq -match $aprime)) $([bool]($pr -match 'HAND CLOSED'))"
} 'True False True'
# CONTROL on the fixtures themselves: each row really is matched by the pattern
# the TABLE already ships, so a fixture that matches nothing cannot supply a
# green by being unmatchable.
Test-Case 'o6: CONTROL -- the A'' fixture is matched by the table''s own shipped pattern' {
    Test-O6Match $o6AprimeRow $sceneSpec['retained'].Done
} 'True'
Test-Case 'o6: CONTROL -- the HAND CLOSED fixture is matched by the pointer table''s own pattern' {
    Test-O6Match $o6HandClosed $sceneSpec['pointer'].Done
} 'True'

# ---------------------------------------------------------------------------
# #323's open half: the RENDERED tree's STATE against the plan's, one reading
# each, the same selection. `Compare-SbRenderedTree` reads the core's plan bytes
# (SB_PLAN_OUT) and uia_tree.ps1's dump; it owns the RULE, the shell owns
# nothing here. Visible => the id is on the tree; hidden => absent or offscreen
# (WinUI drops a Collapsed control from UIA); enabled is `bind.disabled` !=
# "true", the only true. An id on only one side is named, never skipped.
# ---------------------------------------------------------------------------
# SB_PLAN_OUT is ONE file every pane overwrites, newest wins. Since the toolbar
# went default-on (#343) the toolbar's plan landed last, and rendered_tree.ps1
# compared the TOOLBAR's plan against the dock's tree for all 16 panels
# (measured 2026-10-12 on f189868d: compared=20 every panel, every mismatch a
# btn_* toolbar id). The file's owner is the LAST `PLAN OUT` row's panel.
$poRow = { param($panel) "19:21:51`tPLAN OUT panel=$panel seq=1 bytes=100" }
Test-Case 'rt-owner: the plan file belongs to the LAST PLAN OUT row (the toolbar, written after the panel)' {
    Get-SbPlanOutOwner @((& $poRow 'color_panel_content'), 'PANEL DRAWN panel=toolbar_pane seq=1', (& $poRow 'toolbar_pane')) } 'toolbar_pane'
Test-Case 'rt-owner: CONTROL -- with no toolbar the panel owns it' {
    Get-SbPlanOutOwner @('PANEL DRAWN panel=color_panel_content seq=1', (& $poRow 'color_panel_content')) } 'color_panel_content'
Test-Case 'rt-owner: no PLAN OUT row owns nothing (a RUSTFAIL PLAN OUT is not a write)' {
    "[$(Get-SbPlanOutOwner @('RUSTFAIL PLAN OUT panel=color_panel_content seq=1 -- IOException: x'))]" } '[]'

function New-SbPlanLeaf([string]$Id, [hashtable]$Values) {
    [ordered]@{ path = @(0); type = 'button'; id = $Id; values = $Values }
}
$rtPlan = Get-SbFixture { [ordered]@{ leaves = @(
    (New-SbPlanLeaf 'a' @{ 'bind.disabled' = 'false' }),
    (New-SbPlanLeaf 'b' @{ 'bind.disabled' = 'true' }),
    (New-SbPlanLeaf 'c' @{ 'bind.visible' = 'false' }),
    (New-SbPlanLeaf ''  @{})
) } | ConvertTo-Json -Depth 6 }
function New-SbUiaDump($Rows) {
    [ordered]@{ pid = 1; session = 1; error = $null; count = @($Rows).Count; rows = @($Rows) } |
        ConvertTo-Json -Depth 4
}
function New-SbUiaRow([string]$Id, [bool]$Enabled, [bool]$Offscreen) {
    [ordered]@{ id = $Id; type = 'Button'; enabled = $Enabled; offscreen = $Offscreen; name = '' }
}
$rtAgree = Get-SbFixture { New-SbUiaDump @((New-SbUiaRow 'a' $true $false), (New-SbUiaRow 'b' $false $false)) }

Test-Case 'rt: a tree that agrees with its plan has no mismatch, and counts what it compared' {
    (Compare-SbRenderedTree -Plan $rtPlan -Uia $rtAgree).Verdict
} 'compared=3 mismatches=0'
Test-Case 'rt: a hidden leaf read OFFSCREEN still agrees' {
    $u = New-SbUiaDump @((New-SbUiaRow 'a' $true $false), (New-SbUiaRow 'b' $false $false), (New-SbUiaRow 'c' $true $true))
    (Compare-SbRenderedTree -Plan $rtPlan -Uia $u).Verdict
} 'compared=3 mismatches=0'
Test-Case 'rt: a control enabled against a disabled plan is named' {
    $u = New-SbUiaDump @((New-SbUiaRow 'a' $true $false), (New-SbUiaRow 'b' $true $false))
    (Compare-SbRenderedTree -Plan $rtPlan -Uia $u).Mismatches -join ';'
} 'b enabled: plan=false rendered=true'
Test-Case 'rt: a hidden leaf that is ON SCREEN is named' {
    $u = New-SbUiaDump @((New-SbUiaRow 'a' $true $false), (New-SbUiaRow 'b' $false $false), (New-SbUiaRow 'c' $true $false))
    (Compare-SbRenderedTree -Plan $rtPlan -Uia $u).Mismatches -join ';'
} 'c visible: plan=false rendered=true'
# O97 (flask STATUS 727): since e347004b (10-17) the panel's host carries the
# panel content id as its AutomationId, so the hand can find a widget inside its
# panel. uia_tree.ps1's walk stops at the first element with an AutomationId (a
# plan widget is a leaf), so it read the host as the panel's only leaf and every
# planned widget as ABSENT. The walk passes THROUGH exactly the one id it is told
# to (rendered_tree.ps1 names its -Panel), and through nothing by guess.
Test-Case 'rt walk: an element with no AutomationId is walked through' {
    Test-SbUiaWalkThrough '' 'align_panel_content'
} $true
Test-Case 'rt walk: the panel host named by -Through is walked through' {
    Test-SbUiaWalkThrough 'align_panel_content' 'align_panel_content'
} $true
Test-Case 'rt walk: a widget id is a leaf' {
    Test-SbUiaWalkThrough 'align_left_button' 'align_panel_content'
} $false
Test-Case 'rt walk: ANOTHER panel host is a leaf, never walked through by its shape' {
    Test-SbUiaWalkThrough 'layers_panel_content' 'align_panel_content'
} $false
Test-Case 'rt walk: with no -Through, a panel host is a leaf (the old walk, unchanged)' {
    Test-SbUiaWalkThrough 'align_panel_content' ''
} $false
Test-Case 'rt walk: the match is exact, case included' {
    Test-SbUiaWalkThrough 'Align_Panel_Content' 'align_panel_content'
} $false
Test-Case 'rt: a visible leaf missing from the tree is named' {
    $u = New-SbUiaDump @((New-SbUiaRow 'b' $false $false))
    (Compare-SbRenderedTree -Plan $rtPlan -Uia $u).Mismatches -join ';'
} 'a visible: plan=true rendered=ABSENT'
Test-Case 'rt: an id the plan does not hold is named, not skipped' {
    $u = New-SbUiaDump @((New-SbUiaRow 'a' $true $false), (New-SbUiaRow 'b' $false $false), (New-SbUiaRow 'zz' $true $false))
    (Compare-SbRenderedTree -Plan $rtPlan -Uia $u).Mismatches -join ';'
} 'zz extra: plan=ABSENT rendered=present'
$rtListPlan = Get-SbFixture { [ordered]@{ leaves = @(
    [ordered]@{ path = @(0); type = 'number_input'; id = 'n'; values = @{ 'bind.disabled' = 'true' }; options = @(@{ kind = 'option'; value = '6' }) },
    [ordered]@{ path = @(1); type = 'number_input'; id = 'm'; values = @{}; options = $null }
) } | ConvertTo-Json -Depth 6 }
Test-Case 'rt: the button of a number field''s list is planned with the field, disabled as it is' {
    $u = New-SbUiaDump @((New-SbUiaRow 'n' $false $false), (New-SbUiaRow 'n_list' $false $false), (New-SbUiaRow 'm' $true $false))
    (Compare-SbRenderedTree -Plan $rtListPlan -Uia $u).Verdict
} 'compared=3 mismatches=0'
Test-Case 'rt: a list''s button that is missing, and one that no list asked for, are named' {
    $u = New-SbUiaDump @((New-SbUiaRow 'n' $false $false), (New-SbUiaRow 'm' $true $false), (New-SbUiaRow 'm_list' $true $false))
    (Compare-SbRenderedTree -Plan $rtListPlan -Uia $u).Mismatches -join ';'
} 'n_list visible: plan=true rendered=ABSENT;m_list extra: plan=ABSENT rendered=present'
Test-Case 'rt: a reader that FAILED is a refusal, never a vacuous agreement' {
    $u = [ordered]@{ pid = 1; session = 0; error = 'no top-level UIA element'; count = 0; rows = @() } | ConvertTo-Json
    (Compare-SbRenderedTree -Plan $rtPlan -Uia $u).Verdict
} 'REFUSED: uia error: no top-level UIA element'
# O97 (flask STATUS 728): the shell draws a hit surface, carrying the entry's id,
# for every `chrome` or `containers` entry whose `events` is non-empty, unless it
# lies under a `hidden` path (PanelWire.HitBoxes, jas section 612). Layers'
# select square (`lp_select`, a chrome entry answering click) is one, and the
# compare read it as an extra because it read leaves only.
$rtSurfPlan = Get-SbFixture { [ordered]@{
    leaves = @((New-SbPlanLeaf 'a' @{ 'bind.disabled' = 'false' }))
    chrome = @(
        [ordered]@{ path = @(3, 0, 8); type = 'container'; id = 'sq'; events = @('click'); values = @{ 'bind.border' = '1px solid #555555' } },
        [ordered]@{ path = @(3, 0); type = 'container'; id = ''; events = @('click'); values = @{} },
        [ordered]@{ path = @(4); type = 'container'; id = 'deco'; events = @(); values = @{} })
    containers = @([ordered]@{ path = @(5); type = 'container'; id = 'row'; events = @('double_click'); values = @{} })
    hidden = @(,@(5))
} | ConvertTo-Json -Depth 6 }
Test-Case 'rt surfaces: an id-carrying chrome entry that answers events is a planned element, and its surface agrees' {
    $u = New-SbUiaDump @((New-SbUiaRow 'a' $true $false), (New-SbUiaRow 'sq' $true $false))
    (Compare-SbRenderedTree -Plan $rtSurfPlan -Uia $u).Verdict
} 'compared=2 mismatches=0'
Test-Case 'rt surfaces: ...and a missing surface is named ABSENT' {
    $u = New-SbUiaDump @((New-SbUiaRow 'a' $true $false))
    (Compare-SbRenderedTree -Plan $rtSurfPlan -Uia $u).Mismatches -join ';'
} 'sq visible: plan=true rendered=ABSENT'
Test-Case 'rt surfaces: a chrome entry with NO events draws no surface, so its id on the tree is an extra' {
    $u = New-SbUiaDump @((New-SbUiaRow 'a' $true $false), (New-SbUiaRow 'sq' $true $false), (New-SbUiaRow 'deco' $true $false))
    (Compare-SbRenderedTree -Plan $rtSurfPlan -Uia $u).Mismatches -join ';'
} 'deco extra: plan=ABSENT rendered=present'
Test-Case 'rt surfaces: a container under a HIDDEN path draws no surface, so its id on the tree is an extra' {
    $u = New-SbUiaDump @((New-SbUiaRow 'a' $true $false), (New-SbUiaRow 'sq' $true $false), (New-SbUiaRow 'row' $true $false))
    (Compare-SbRenderedTree -Plan $rtSurfPlan -Uia $u).Mismatches -join ';'
} 'row extra: plan=ABSENT rendered=present'
Test-Case 'rt: an EMPTY plan is a refusal, never compared=0 mismatches=0' {
    (Compare-SbRenderedTree -Plan '{"leaves":[]}' -Uia $rtAgree).Verdict
} 'REFUSED: the plan has no addressable leaf'
Test-Case 'rt: an id rendered more often than the plan holds it is named ONCE, with both counts' {
    $u = New-SbUiaDump @((New-SbUiaRow 'a' $true $false), (New-SbUiaRow 'a' $true $false), (New-SbUiaRow 'b' $false $false))
    (Compare-SbRenderedTree -Plan $rtPlan -Uia $u).Mismatches -join ';'
} 'a count: plan=1 rendered=2'
# Measured on Windows, concepts_panel_content: the plan itself repeats
# `concept_name` four times (a repeater's rows), and the tree holds four. The
# first form of this rule named each as a duplicate -- four false mismatches.
$rtRepeat = Get-SbFixture { [ordered]@{ leaves = @(
    (New-SbPlanLeaf 'r' @{ 'bind.disabled' = 'false' }),
    (New-SbPlanLeaf 'r' @{ 'bind.disabled' = 'true' })
) } | ConvertTo-Json -Depth 6 }
Test-Case 'rt: an id the PLAN repeats agrees when the tree repeats it as often' {
    $u = New-SbUiaDump @((New-SbUiaRow 'r' $true $false), (New-SbUiaRow 'r' $false $false))
    (Compare-SbRenderedTree -Plan $rtRepeat -Uia $u).Verdict
} 'compared=2 mismatches=0'
Test-Case 'rt: a repeated id is paired IN ORDER, so a swapped state is named by its index' {
    $u = New-SbUiaDump @((New-SbUiaRow 'r' $false $false), (New-SbUiaRow 'r' $true $false))
    (Compare-SbRenderedTree -Plan $rtRepeat -Uia $u).Mismatches -join ';'
} 'r[0] enabled: plan=true rendered=false;r[1] enabled: plan=false rendered=true'
Test-Case 'rt: a repeated id rendered fewer times than planned is named once' {
    $u = New-SbUiaDump @((New-SbUiaRow 'r' $true $false))
    (Compare-SbRenderedTree -Plan $rtRepeat -Uia $u).Mismatches -join ';'
} 'r count: plan=2 rendered=1'

# ---------------------------------------------------------------------------
# docs/TESTING.md section 6: the INPUT SCRIPT, as this driver reads it.
# `Read-SbInputScript` maps a script onto what send_hand.ps1 can deliver --
# one press, k moves evenly spaced on the press->release line, one release --
# and REFUSES BY NAME whatever it cannot deliver exactly, rather than deliver
# a different gesture and compare its read-back. `Compare-SbReadBack` is the
# level-2 oracle: the core's document bytes against the expected bytes.
# ---------------------------------------------------------------------------
function New-SbScript([object[]]$Steps, [string]$Tool = 'selection', $AppState = @{}) {
    [ordered]@{ item = 'selection.drag'; setup_svg = 'complex_document.svg'; tool = $Tool
                app_state = $AppState; steps = $Steps; expected_json = 'selection.drag.expected.json' } |
        ConvertTo-Json -Depth 6
}
$sPress = [ordered]@{ kind = 'press'; x = 36; y = 36 }
$sMove = [ordered]@{ kind = 'move'; x = 72; y = 60; dragging = $true }
$sRelease = [ordered]@{ kind = 'release'; x = 72; y = 60 }
$sRead = [ordered]@{ read = 'document' }
function Show-SbScript($s) {
    if ($null -ne $s.Refusal) { return "REFUSED: $($s.Refusal)" }
    "$($s.Item) svg=$($s.Svg) tool=$($s.Tool) at=($($s.DocX),$($s.DocY)) by=($($s.Dx),$($s.Dy)) k=$($s.Moves) read=$($s.Read) expected=$($s.Expected)$(if ($s.Shift -and $s.Shift -ne 'none') { " shift=$($s.Shift)" })$(if ($s.Alt -and $s.Alt -ne 'none') { " alt=$($s.Alt)" })$(if ($s.KeyText) { " keys=$($s.KeyText)" })$(if ($s.PanelShow) { " panels=$($s.PanelShow)" })$(if ($s.Double -and $s.Double -ne 'none') { " double=$($s.Double)" })"
}

# A script with no `expected_json` used to pass prove_e2e's up-front check:
# `Join-Path <dir> ''` is the script's own DIRECTORY, which Test-Path finds,
# so the run drove the app and then threw reading a directory as the expected
# document (measured 10-20 on a scratch stacked-style script). Refused by name.
Test-Case 'is: a script that names no expected_json is REFUSED by name' {
    $j = New-SbScript @($sPress, $sMove, $sRelease, $sRead) | ConvertFrom-Json
    $j.PSObject.Properties.Remove('expected_json')
    Show-SbScript (Read-SbInputScript ($j | ConvertTo-Json -Depth 6))
} 'REFUSED: the script names no expected_json'
Test-Case 'is: an empty expected_json is REFUSED by name' {
    $j = New-SbScript @($sPress, $sMove, $sRelease, $sRead) | ConvertFrom-Json
    $j.expected_json = ' '
    Show-SbScript (Read-SbInputScript ($j | ConvertTo-Json -Depth 6))
} 'REFUSED: the script names no expected_json'
# Row 275 C1 (jas STATUS-flask 1006 C, census in 1007): a form this driver
# does not deliver is REFUSED BY NAME, never dropped and never misnamed. The
# census found three forms accepted with a key silently ignored (an unknown
# top-level key, an unknown key on a panel step, and a `dialog` key on a step
# that also names a panel, which was delivered as a PANEL step), and two
# refused under another form's name (`panel_menu` read as a pointer step of
# kind '', a dialog step as a panel step with no panel). And the proposed
# scripts were refused for their missing expected_json, which hid all of it:
# the form checks now run first.
function New-SbFormScript([object[]]$Extra, [hashtable]$Top = @{}) {
    $o = [ordered]@{ item = 'selection.drag'; setup_svg = 'complex_document.svg'; tool = 'selection'
                     app_state = @{}; steps = @($sPress, $fRelease) + $Extra + @($sRead); expected_json = 'x.expected.json' }
    foreach ($k in $Top.Keys) { $o[$k] = $Top[$k] }
    $o | ConvertTo-Json -Depth 8
}
$fRelease = [ordered]@{ kind = 'release'; x = 36; y = 36 }
$fPanel = [ordered]@{ panel = 'artboards_panel_content'; widget = 'ap_options'; event = 'click' }
Test-Case 'is: an unknown top-level key is REFUSED by name, not dropped' {
    Show-SbScript (Read-SbInputScript (New-SbFormScript @() @{ zork = 1 }))
} "REFUSED: top-level key 'zork' is not a script key (docs/TESTING.md section 6)"
Test-Case 'is: a top-level key of a form this driver does not deliver (expected_state_json) is REFUSED by name' {
    Show-SbScript (Read-SbInputScript (New-SbFormScript @() @{ expected_state_json = 's.json' }))
} "REFUSED: top-level key 'expected_state_json': this driver does not deliver it yet"
Test-Case 'is: the proposed key is a script key (a PROPOSED script says why it is one)' {
    Show-SbScript (Read-SbInputScript (New-SbFormScript @() @{ proposed = 'row 275' }))
} 'selection.drag svg=complex_document.svg tool=selection at=(36,36) by=(0,0) k=0 read=document expected=x.expected.json'
Test-Case 'is: a panel_menu step is read as a panel_menu step, not as a pointer step of kind ''''' {
    Show-SbScript (Read-SbInputScript (New-SbFormScript @([ordered]@{ panel_menu = 'artboards_panel_content'; action = 'open_artboard_options' })))
} 'selection.drag svg=complex_document.svg tool=selection at=(36,36) by=(0,0) k=0 read=document expected=x.expected.json panels=panel_menu:artboards_panel_content/open_artboard_options'
Test-Case 'is: a dialog step is read as a dialog step, never as a panel step with no panel' {
    Show-SbScript (Read-SbInputScript (New-SbFormScript @([ordered]@{ dialog = 'artboard_options'; widget = 'ao_fill_dropdown'; event = 'commit'; value = 'white' })))
} 'selection.drag svg=complex_document.svg tool=selection at=(36,36) by=(0,0) k=0 read=document expected=x.expected.json panels=dialog:artboard_options/ao_fill_dropdown:commit=white'
Test-Case 'is: a dialog step that ALSO names a panel is a dialog step, never delivered as a panel step' {
    Show-SbScript (Read-SbInputScript (New-SbFormScript @([ordered]@{ panel = 'artboards_panel_content'; dialog = 'artboard_options'; widget = 'ao_ok'; event = 'click' })))
} "REFUSED: step 2 dialog step key 'panel' is not a dialog-step key"
Test-Case 'is: an unknown key on a panel step is REFUSED by name, not dropped' {
    $p = [ordered]@{}; foreach ($k in $fPanel.Keys) { $p[$k] = $fPanel[$k] }; $p['zork'] = 1
    Show-SbScript (Read-SbInputScript (New-SbFormScript @($p)))
} "REFUSED: step 2 panel step key 'zork' is not a panel-step key"
Test-Case 'is: a panel step key this driver does not deliver (hover_ms) is REFUSED by name, not dropped' {
    $p = [ordered]@{}; foreach ($k in $fPanel.Keys) { $p[$k] = $fPanel[$k] }; $p['hover_ms'] = 400
    Show-SbScript (Read-SbInputScript (New-SbFormScript @($p)))
} "REFUSED: step 2 panel step key 'hover_ms': this driver does not deliver it yet"
Test-Case 'is: a press held (hold_ms) is REFUSED by name, not delivered as a click' {
    $j = New-SbFormScript @() | ConvertFrom-Json
    $j.steps[0] | Add-Member -NotePropertyName hold_ms -NotePropertyValue 400
    Show-SbScript (Read-SbInputScript ($j | ConvertTo-Json -Depth 8))
} "REFUSED: step 0 pointer step key 'hold_ms': this driver does not deliver it yet"
Test-Case 'is: read=state with keys is REFUSED by name for its keys, not read as a bare read' {
    $j = New-SbFormScript @([ordered]@{ read = 'state'; keys = @('active_tool') })
    Show-SbScript (Read-SbInputScript $j)
} "REFUSED: step 2 read step key 'keys': this driver does not deliver it yet"
# Over the REAL files: both proposed scripts name their FIRST undelivered form,
# not a missing expected_json hiding it. Since row 275's expectations they carry
# a top-level expected_dialog list, which this driver reads since row 275 C2,
# so the form named was their panel_menu step until row 284 delivered it; now it
# is their seeded app_state (jas 1027 item 2's seed door).
$fRoot = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
foreach ($fp in 'fill_white', 'preset_a4') {
    $want = if ($fp -eq 'fill_white') { 'ao_fill_dropdown:commit=white' } else { 'ao_preset:commit=a4' }
    Test-Case "is: the admitted artboard_options.$fp is ACCEPTED whole (no gesture, the dock, the seed)" {
        $t = [System.IO.File]::ReadAllText((Join-Path $fRoot "test_fixtures\input_scripts\artboard_options.$fp.json"), [System.Text.Encoding]::UTF8)
        $r = Read-SbInputScript $t
        if ($null -ne $r.Refusal) { "REFUSED: $($r.Refusal)" } else { "nogesture=$($r.NoGesture) mode=$($r.Mode) panels=$($r.PanelShow) reads-after=$(@($r.DialogReads) -join ',') expect=$(@($r.ExpectedDialog) -join ',') seed=$($r.AppState)" }
    } "nogesture=True mode=dock panels=panel_menu:artboards_panel_content/open_artboard_options;dialog:artboard_options/$want;dialog:artboard_options/ao_ok:click reads-after=1,3 expect=artboard_options,none seed={`"panels`":{`"artboards_panel_content`":{`"artboards_panel_selection`":[`"zs8ap4x3`"]}}}"
}
# And the control: no SHIPPED script is refused by the new form checks (they
# would have stopped gating), and the read found the corpus at all.
Test-Case 'is: no shipped input script is refused by a form check, over the whole corpus' {
    $files = @(Get-ChildItem (Join-Path $fRoot 'test_fixtures\input_scripts') -Filter '*.json' | Where-Object { $_.Name -notlike '*.expected.json' })
    $hit = @($files | Where-Object {
        $r = Read-SbInputScript ([System.IO.File]::ReadAllText($_.FullName, [System.Text.Encoding]::UTF8))
        $null -ne $r.Refusal -and $r.Refusal -match "key '|is a \w+ step: this driver does not deliver"
    } | ForEach-Object { $_.Name })
    "read=$(if ($files.Count -ge 100) { 'corpus' } else { $files.Count }) refused-by-form=$($hit.Count)$(if ($hit.Count) { ' ' + ($hit -join ',') })"
} 'read=corpus refused-by-form=0'

# ROW 275 C2 (STATUS-flask 1006 C, jas 1009 (3)): THE DIALOG STEP and
# `{"read": "dialog"}` against `expected_dialog`. A dialog step is delivered
# after the gesture, in script order with the panel steps, by the widget's id
# inside the OPEN dialog. Each dialog read is the `dialog=` field of the probe
# the act before it wrote, so the reader records, per read, how many probing
# acts follow the release before it. `expected_dialog` is one value for one
# read, or a list with one entry per read in step order (null: none open).
$fOpen = [ordered]@{ panel = 'artboards_panel_content'; widget = 'ap_options'; event = 'click' }
$fFill = [ordered]@{ dialog = 'artboard_options'; widget = 'ao_fill_dropdown'; event = 'commit'; value = 'white' }
$fOk = [ordered]@{ dialog = 'artboard_options'; widget = 'ao_ok'; event = 'click' }
$fReadDialog = [ordered]@{ read = 'dialog' }
function Show-SbDialogPlan($r) {
    if ($null -ne $r.Refusal) { return "REFUSED: $($r.Refusal)" }
    "panels=$($r.PanelShow) dialogs=$($r.Dialogs) reads-after=$(@($r.DialogReads) -join ',') expect=$(@($r.ExpectedDialog) -join ',')"
}
Test-Case 'is: a dialog step and two dialog reads with a list expected_dialog are accepted and carried in order' {
    Show-SbDialogPlan (Read-SbInputScript (New-SbFormScript @($fOpen, $fReadDialog, $fFill, $fOk, $fReadDialog) @{ expected_dialog = @('artboard_options', $null) }))
} 'panels=artboards_panel_content/ap_options:click;dialog:artboard_options/ao_fill_dropdown:commit=white;dialog:artboard_options/ao_ok:click dialogs=2 reads-after=1,3 expect=artboard_options,none'
Test-Case 'is: one dialog read takes a scalar expected_dialog' {
    Show-SbDialogPlan (Read-SbInputScript (New-SbFormScript @($fOpen, $fReadDialog) @{ expected_dialog = 'artboard_options' }))
} 'panels=artboards_panel_content/ap_options:click dialogs=0 reads-after=1 expect=artboard_options'
Test-Case 'is: one dialog read takes a null scalar (no dialog open)' {
    Show-SbDialogPlan (Read-SbInputScript (New-SbFormScript @($fReadDialog) @{ expected_dialog = $null }))
} 'panels= dialogs=0 reads-after=0 expect=none'
Test-Case 'is: a scalar expected_dialog with two dialog reads is REFUSED by name' {
    Show-SbDialogPlan (Read-SbInputScript (New-SbFormScript @($fOpen, $fReadDialog, $fOk, $fReadDialog) @{ expected_dialog = 'artboard_options' }))
} 'REFUSED: expected_dialog is one value and the script reads dialog 2 times: name one entry per read, as a list'
Test-Case 'is: a list expected_dialog of the wrong length is REFUSED by name' {
    Show-SbDialogPlan (Read-SbInputScript (New-SbFormScript @($fOpen, $fReadDialog, $fOk, $fReadDialog) @{ expected_dialog = @('artboard_options') }))
} 'REFUSED: expected_dialog lists 1 entry and the script reads dialog 2 times'
Test-Case 'is: an expected_dialog entry that is neither a dialog id nor null is REFUSED by name' {
    Show-SbDialogPlan (Read-SbInputScript (New-SbFormScript @($fReadDialog) @{ expected_dialog = 7 }))
} "REFUSED: expected_dialog entry 1 ('7') is neither a dialog id nor null"
Test-Case 'is: a dialog read with no expected_dialog is REFUSED by name' {
    Show-SbDialogPlan (Read-SbInputScript (New-SbFormScript @($fOpen, $fReadDialog)))
} 'REFUSED: the script reads dialog 1 time(s) and names no expected_dialog'
Test-Case 'is: an expected_dialog with no dialog read is REFUSED by name' {
    Show-SbDialogPlan (Read-SbInputScript (New-SbFormScript @($fOpen) @{ expected_dialog = 'artboard_options' }))
} 'REFUSED: expected_dialog is given and the script has no read=dialog step'
Test-Case 'is: a dialog step before the gesture ends is REFUSED by name' {
    $j = New-SbFormScript @() | ConvertFrom-Json
    $j.steps = @($sPress, $fOk, $fRelease, $sRead)
    Show-SbDialogPlan (Read-SbInputScript ($j | ConvertTo-Json -Depth 8))
} 'REFUSED: step 1 dialog artboard_options/ao_ok comes before the gesture ends: send_hand.ps1 delivers dialog steps only after the release'
Test-Case 'is: a dialog read before the gesture ends is REFUSED by name' {
    $j = New-SbFormScript @() @{ expected_dialog = $null } | ConvertFrom-Json
    $j.steps = @($sPress, $fReadDialog, $fRelease, $sRead)
    Show-SbDialogPlan (Read-SbInputScript ($j | ConvertTo-Json -Depth 8))
} 'REFUSED: step 1 read dialog comes before the gesture ends: a dialog read is the probe an act after the release writes'
Test-Case 'is: a dialog commit with no string value is REFUSED by name' {
    Show-SbDialogPlan (Read-SbInputScript (New-SbFormScript @($fOpen, [ordered]@{ dialog = 'artboard_options'; widget = 'ao_fill_dropdown'; event = 'commit' }, $fReadDialog) @{ expected_dialog = 'artboard_options' }))
} 'REFUSED: step 3 dialog artboard_options/ao_fill_dropdown commit carries no string value'
Test-Case 'is: a dialog step event other than click or commit is REFUSED by name' {
    Show-SbDialogPlan (Read-SbInputScript (New-SbFormScript @($fOpen, [ordered]@{ dialog = 'artboard_options'; widget = 'ao_ok'; event = 'double_click' })))
} "REFUSED: step 3 dialog artboard_options/ao_ok event 'double_click': this driver delivers click and commit"
# The dialog-read VERDICT (prove_e2e), over the shell's PROBE rows: read k is
# the probe BaseSeq + its reads-after, and its `dialog=` field (none: closed).
$dRows = @(
    'PROBE seq=1 surface=1x1 frame=f doc-sha=a dialog=none selection=[] plan=p',
    'PROBE seq=2 surface=1x1 frame=f doc-sha=a dialog=artboard_options selection=[] plan=p',
    'PROBE seq=3 surface=1x1 frame=f doc-sha=a dialog=artboard_options selection=[] plan=p',
    'PROBE seq=4 surface=1x1 frame=f doc-sha=b dialog=none selection=[] plan=p')
Test-Case 'dialog reads: each read is its own probe, and both agree' {
    Get-SbDialogReadVerdict -Rows $dRows -BaseSeq 1 -Reads @(1, 3) -Expected @('artboard_options', 'none')
} 'PASS(reads=2)'
Test-Case 'dialog reads: a read that disagrees FAILS, naming the read, its probe and both values' {
    Get-SbDialogReadVerdict -Rows $dRows -BaseSeq 1 -Reads @(1, 2) -Expected @('artboard_options', 'none')
} 'FAIL(read 2 at probe 3: dialog=artboard_options want=none)'
Test-Case 'dialog reads: a probe that never came FAILS by name' {
    Get-SbDialogReadVerdict -Rows $dRows -BaseSeq 1 -Reads @(9) -Expected @('none')
} 'FAIL(read 1: no PROBE seq=10 row)'
Test-Case 'dialog reads: a PROBE row with no dialog= field (a shell before row 275 C2) FAILS, never passes as none' {
    Get-SbDialogReadVerdict -Rows @('PROBE seq=2 surface=1x1 frame=f doc-sha=a selection=[] plan=p') -BaseSeq 1 -Reads @(1) -Expected @('none')
} 'FAIL(read 1 at probe 2: the PROBE row carries no dialog= field)'
Test-Case 'dialog reads: seq=1 is not seq=12 (the probe number is a whole token)' {
    Get-SbDialogReadVerdict -Rows @('PROBE seq=12 surface=1x1 frame=f doc-sha=a dialog=none selection=[] plan=p') -BaseSeq 1 -Reads @(0) -Expected @('none')
} 'FAIL(read 1: no PROBE seq=1 row)'
# jas STATUS-flask 1047 item 1: a probe read with no document open (doc_state
# none, since #1160) is refused by name, and its null selection is never
# @($null)'s one element.
Test-Case 'probe doc: a closed document (doc_state none) is refused by name; open and pre-#1160 probes are read' {
    $pc = '{"doc_state":"none","selection":null,"doc":null}' | ConvertFrom-Json
    $po = '{"doc_state":"open","selection":[]}' | ConvertFrom-Json
    $pp = '{"selection":[]}' | ConvertFrom-Json
    @("$(Get-SbProbeDocRefusal $pc)", "$(Get-SbProbeDocRefusal $po)", "$(Get-SbProbeDocRefusal $pp)") -join '|'
} 'doc=none: no document was open at the read||'
Test-Case 'probe selection: counted only from an array, so null is 0 and never one' {
    @(@('null', '[]', '[{"path":[0,1]}]', '[{"path":[0,1]},{"path":[0,2]}]') | ForEach-Object {
        Get-SbProbeSelectionCount ('{"selection":' + $_ + '}' | ConvertFrom-Json) }) -join '|'
} '0|0|1|2'
# jas STATUS-flask 1057 item 3: the doc=none guard's PERMANENT driver. (a) A
# REAL closed-document probe and its certificate line, captured on Windows
# (selftest_fixtures/closed_doc, README there): the guard refuses that probe by
# name, the certificate carries exactly that refusal, and its selection counts
# 0. (b) prove_e2e.ps1 CALLS the guard, inside an `if` that exits, before its
# first selection count and read-back, read from the script's own syntax
# tree, so deleting the call reds here, not only in a nightly.
Test-Case 'doc=none driver: the captured closed-document probe is refused by name, and its certificate carries that refusal' {
    $fx = Join-Path (Join-Path $PSScriptRoot 'selftest_fixtures') 'closed_doc'
    $pr = [System.IO.File]::ReadAllText((Join-Path $fx 'probe.json'), [System.Text.Encoding]::UTF8) | ConvertFrom-Json
    $cert = ([System.IO.File]::ReadAllText((Join-Path $fx 'cert.txt'), [System.Text.Encoding]::UTF8)).Trim()
    $why = Get-SbProbeDocRefusal $pr
    "refusal=[$why] cert-carries-it=$($null -ne $why -and $cert.EndsWith(' verdict=NOT RUN -- ' + $why)) selection=$(Get-SbProbeSelectionCount $pr)"
} 'refusal=[doc=none: no document was open at the read] cert-carries-it=True selection=0'
Test-Case 'doc=none driver: prove_e2e calls the guard, in an if that exits, before it counts a selection or reads back' {
    $errs = $null
    $ast = [System.Management.Automation.Language.Parser]::ParseFile((Join-Path $PSScriptRoot 'prove_e2e.ps1'), [ref]$null, [ref]$errs)
    $cmds = @($ast.FindAll({ param($n) $n -is [System.Management.Automation.Language.CommandAst] }, $true))
    $at = { param($name) @($cmds | Where-Object { $_.GetCommandName() -eq $name } | ForEach-Object { $_.Extent.StartOffset } | Sort-Object) }
    $guard = @(& $at 'Get-SbProbeDocRefusal')
    $sel = @(& $at 'Get-SbProbeSelectionCount'); $rb = @(& $at 'Compare-SbReadBack')
    $exits = $false
    if ($guard.Count -gt 0) {
        $call = @($cmds | Where-Object { $_.GetCommandName() -eq 'Get-SbProbeDocRefusal' })[0]
        $if = $call.Parent
        while ($null -ne $if -and $if -isnot [System.Management.Automation.Language.IfStatementAst]) { $if = $if.Parent }
        if ($null -ne $if) { $exits = @($if.Clauses[0].Item2.FindAll({ param($n) $n -is [System.Management.Automation.Language.ExitStatementAst] }, $true)).Count -gt 0 }
    }
    "parse-errors=$(@($errs).Count) guard=$(if ($guard.Count) { 'found' } else { 'MISSING' }) exits=$exits before-selection=$($guard.Count -gt 0 -and $sel.Count -gt 0 -and $guard[0] -lt $sel[0]) before-readback=$($guard.Count -gt 0 -and $rb.Count -gt 0 -and $guard[0] -lt $rb[0])"
} 'parse-errors=0 guard=found exits=True before-selection=True before-readback=True'
# ONE PROBE PER ACT (flask STATUS-flask 1124): the wait for the script's last
# probe is a loop of 1-second slices up to -TimeoutSeconds, and the NOT RUN
# line printed the last SLICE's `Waited`, so the 11-28 nightly read "no PROBE
# seq=3 row within 1s" after the whole wait. The line must name the hand's
# total wait, `$handSw`.
Test-Case 'probe per act: the no-PROBE NOT RUN line names the total wait, not the last 1-s slice' {
    $src = [System.IO.File]::ReadAllText((Join-Path $PSScriptRoot 'prove_e2e.ps1'), [System.Text.Encoding]::UTF8)
    $line = @($src -split "`n" | Where-Object { $_ -like '*verdict=NOT RUN -- no PROBE seq=*' }) | Select-Object -First 1
    "found=$($null -ne $line) total=$($null -ne $line -and $line.Contains('$handSw.Elapsed')) slice=$($null -ne $line -and $line.Contains('$pr.Waited'))"
} 'found=True total=True slice=False'
# ROW 309b (jas STATUS-flask 1077): a row surface's plan path moved from its
# Name (now the plan summary a screen reader speaks, or empty) to its HelpText.
# send_hand.ps1's row collector must match `surface [` on HelpText and carry
# HelpText as each row's key; a matcher left on Name finds no row at all.
Test-Case 'row 309b: send_hand collects row surfaces by HelpText, never by Name' {
    $errs = $null
    $ast = [System.Management.Automation.Language.Parser]::ParseFile((Join-Path $PSScriptRoot 'send_hand.ps1'), [ref]$null, [ref]$errs)
    $pat = '^surface \['
    $matchers = @($ast.FindAll({ param($n) $n -is [System.Management.Automation.Language.BinaryExpressionAst] -and
        $n.Right -is [System.Management.Automation.Language.StringConstantExpressionAst] -and $n.Right.Value -eq $pat }, $true))
    $on = @($matchers | ForEach-Object { if ($_.Left -is [System.Management.Automation.Language.MemberExpressionAst]) { $_.Left.Member.Value } else { '?' } }) -join ','
    $assign = @($ast.FindAll({ param($n) $n -is [System.Management.Automation.Language.AssignmentStatementAst] -and $n.Left.Extent.Text -eq '$surfs' }, $true))
    $key = @($assign | ForEach-Object { if ($_.Extent.Text -match 'Name = \$_\.Current\.(\w+)') { $Matches[1] } else { '?' } }) -join ','
    "parse-errors=$(@($errs).Count) surface-matchers=$($matchers.Count) on=$on surfs-key=$key"
} 'parse-errors=0 surface-matchers=1 on=HelpText surfs-key=HelpText'
Test-Case 'dialog reads: reads and expectations of different lengths FAIL by name, never compare against an empty want' {
    Get-SbDialogReadVerdict -Rows $dRows -BaseSeq 1 -Reads @(1, 3) -Expected @('artboard_options')
} 'FAIL(2 dialog read(s) and 1 expected entry: the reader pairs them one to one)'
Test-Case 'dialog reads: a script with none reads none' {
    Get-SbDialogReadVerdict -Rows $dRows -BaseSeq 1 -Reads @() -Expected @()
} 'none'

# ROW 275 C3 (jas's #1125 review): dialog reads pair with probes BY COUNT. A
# step the shell may defer for the clipboard (a paste: the engine asks for the
# clipboard, the shell reads it and RESENDS the act, which probes then) can
# land its probe after a later act's, so a dialog read after one could pair
# with the wrong probe and pass. Until reads pair by the act's own row, that
# shape is refused by name. The paste set is the spec's, and the census below
# re-derives it from the yaml, so a new clipboard action reds this file.
$cKeyPaste = [ordered]@{ key = 'V'; ctrl = $true }
$cKeyDelete = [ordered]@{ key = 'Delete' }
$cMenuPaste = [ordered]@{ menu = 'menu_paste' }
Test-Case 'is: a dialog read after a paste KEY is REFUSED by name (it may pair with the wrong probe)' {
    Show-SbDialogPlan (Read-SbInputScript (New-SbFormScript @($cKeyPaste, $fOpen, $fReadDialog) @{ expected_dialog = 'artboard_options' }))
} 'REFUSED: step 4 read dialog comes after step 2 (key ctrl+V), which the shell may defer for the clipboard: this driver pairs dialog reads with probes by count, so it refuses that shape'
Test-Case 'is: a dialog read after a paste MENU step is REFUSED by name' {
    Show-SbDialogPlan (Read-SbInputScript (New-SbFormScript @($cMenuPaste, $fOpen, $fReadDialog) @{ expected_dialog = 'artboard_options' }))
} 'REFUSED: step 4 read dialog comes after step 2 (menu menu_paste), which the shell may defer for the clipboard: this driver pairs dialog reads with probes by count, so it refuses that shape'
Test-Case 'is: a dialog read BEFORE a paste is accepted (only a read after one can mis-pair)' {
    Show-SbDialogPlan (Read-SbInputScript (New-SbFormScript @($fOpen, $fReadDialog, $cMenuPaste) @{ expected_dialog = 'artboard_options' }))
} 'panels=artboards_panel_content/ap_options:click;menu:menu_paste dialogs=0 reads-after=1 expect=artboard_options'
Test-Case 'is: a dialog read after a key that is not a paste is accepted' {
    Show-SbDialogPlan (Read-SbInputScript (New-SbFormScript @($cKeyDelete, $fOpen, $fReadDialog) @{ expected_dialog = 'artboard_options' }))
} 'panels=artboards_panel_content/ap_options:click dialogs=0 reads-after=2 expect=artboard_options'
# The census: every action whose effects read `param.clipboard`
# (workspace/actions.yaml), every menubar item that runs one, and every
# shortcut bound to one, is in the reader's lists, and nothing else is.
Test-Case 'is: the clipboard-deferred steps are exactly the spec''s paste actions, by menu item and by shortcut' {
    $ws = Join-Path $fRoot 'workspace'
    $acts = [System.IO.File]::ReadAllText((Join-Path $ws 'actions.yaml'), [System.Text.Encoding]::UTF8)
    $blocks = [regex]::Split($acts, '(?m)^(?=  [a-z_]+:\s*$)')
    $clipActs = @($blocks | Where-Object { $_ -match 'param\.clipboard' } | ForEach-Object { [regex]::Match($_, '^  ([a-z_]+):').Groups[1].Value } | Where-Object { $_ })
    $mb = [System.IO.File]::ReadAllText((Join-Path $ws 'menubar.yaml'), [System.Text.Encoding]::UTF8)
    $menus = @([regex]::Matches($mb, 'id:\s*(\w+),[^}\n]*?action:\s*(\w+)') | Where-Object { $clipActs -ccontains $_.Groups[2].Value } | ForEach-Object { $_.Groups[1].Value } | Sort-Object)
    $sc = [System.IO.File]::ReadAllText((Join-Path $ws 'shortcuts.yaml'), [System.Text.Encoding]::UTF8)
    $chords = @([regex]::Matches($sc, 'key:\s*"([^"]+)",\s*action:\s*(\w+)') | Where-Object { $clipActs -ccontains $_.Groups[2].Value } | ForEach-Object {
        $parts = $_.Groups[1].Value -split '\+'
        $mods = @($parts[0..($parts.Count - 2)] | ForEach-Object { $_.ToLowerInvariant() })
        (@(@('ctrl', 'shift', 'alt') | Where-Object { $mods -ccontains $_ }) + @($parts[-1])) -join '+'
    } | Sort-Object)
    "actions=$($clipActs -join ',') menus-match=$((($menus -join ',') -ceq ((@($SbClipboardMenus) | Sort-Object) -join ','))) chords-match=$((($chords -join ',') -ceq ((@($SbClipboardKeyChords) | Sort-Object) -join ','))) menus=$($menus.Count) chords=$($chords.Count)"
} 'actions=paste,paste_preserving_layers,paste_in_place menus-match=True chords-match=True menus=3 chords=2'

# ROW E (jas STATUS-flask 1013/1014): `"row": [i, j, ...]` ON A PANEL STEP.
# UIA gives a Layers row's widgets no row identity (flask 1014 census), so the
# row is resolved in two joins, each refused by name when it is not unique:
# (1) the row PATH -> the drawn row k, in the newest probe's plan: the one
# `bind.source` item whose `path` is the row (lp_preview's `bind.element_path`
# is the second witness); (2) k -> the widget, by UIA rect containment in the
# row's own hit surface `surface [<foreach path>,k]`, which must be on screen,
# overlap no other row, and hold exactly one such widget, which no other row
# holds. A label guard refuses a stale plan; it cannot tell two rows of one
# label apart, so the containment is unique on its own (jas 11-26 02:5x).
$eRow = [ordered]@{ panel = 'layers_panel_content'; widget = 'lp_eye'; event = 'click'; row = @(0) }
Test-Case 'is: a panel step with a row is carried, and its row shown' {
    Show-SbScript (Read-SbInputScript (New-SbFormScript @($eRow)))
} 'selection.drag svg=complex_document.svg tool=selection at=(36,36) by=(0,0) k=0 read=document expected=x.expected.json panels=layers_panel_content/lp_eye@[0]:click'
Test-Case 'is: a row that is not a non-empty list of non-negative integers is REFUSED by name' {
    @(@(), @(-1), @(1.5), 'x') | ForEach-Object {
        $p = [ordered]@{ panel = 'layers_panel_content'; widget = 'lp_eye'; event = 'click'; row = $_ }
        $r = Read-SbInputScript (New-SbFormScript @($p))
        if ($null -ne $r.Refusal -and $r.Refusal -like 'step 2 panel layers_panel_content/lp_eye row *') { 'R' } else { "A($($r.Refusal))" }
    } | ForEach-Object -Begin { $o = '' } -Process { $o += $_ } -End { $o }
} 'RRRR'
# Join 1, over a plan shaped as the shell writes it (flask 1014: lp_tree at [3]).
$ePlan = @{
    leaves = @(
        @{ id = 'lp_preview'; path = @(3, 0, 5); values = @{ 'bind.element_path' = '[1]' } },
        @{ id = 'lp_preview'; path = @(3, 1, 5); values = @{ 'bind.element_path' = '[1,0]' } },
        @{ id = 'lp_preview'; path = @(3, 2, 5); values = @{ 'bind.element_path' = '[0]' } })
    containers = @(@{ id = 'lp_tree'; path = @(3); values = @{ 'bind.source' = '[{"path":[1],"name":"Text","type_label":"Layer"},{"path":[1,0],"name":"","type_label":"Text"},{"path":[0],"name":"Shapes","type_label":"Layer"}]' } })
} | ConvertTo-Json -Depth 8
function Show-SbPlanRow($r) { if ($r.Refusal) { "REFUSED: $($r.Refusal)" } else { "k=$($r.K) surface=$($r.Surface) label=$($r.Label) rows=$($r.Rows)" } }
Test-Case 'row join 1: a drawn row resolves to its index, surface and label (a named row, an unnamed one)' {
    (Show-SbPlanRow (Resolve-SbPlanRow -PlanJson $ePlan -Row @(1))) + ' | ' + (Show-SbPlanRow (Resolve-SbPlanRow -PlanJson $ePlan -Row @(1, 0)))
} 'k=0 surface=surface [3,0] label=Text rows=3 | k=1 surface=surface [3,1] label=<Text> rows=3'
Test-Case 'row join 1: a row that is NOT DRAWN (collapsed under its parent, or no such element) is REFUSED by name' {
    Show-SbPlanRow (Resolve-SbPlanRow -PlanJson $ePlan -Row @(0, 2))
} 'REFUSED: row [0,2] is not a drawn row in the plan (collapsed under its parent, filtered out, or no such element): a row the panel does not draw cannot be pressed'
Test-Case 'row join 1: the second witness disagreeing (lp_preview names another element) is REFUSED by name' {
    $bad = $ePlan -replace '"bind.element_path":\s*"\[1,0\]"', '"bind.element_path": "[0,0]"'
    Show-SbPlanRow (Resolve-SbPlanRow -PlanJson $bad -Row @(1, 0))
} "REFUSED: row [1,0] is drawn row 1 of [3], but that row's bind.element_path reads [0,0]: the plan's two witnesses disagree"
Test-Case 'row join 1: a row two foreach sources both draw is REFUSED by name' {
    $two = $ePlan | ConvertFrom-Json
    $two.containers = @($two.containers[0], [pscustomobject]@{ id = 'other'; path = @(4); values = [pscustomobject]@{ 'bind.source' = '[{"path":[1]}]' } })
    Show-SbPlanRow (Resolve-SbPlanRow -PlanJson ($two | ConvertTo-Json -Depth 8) -Row @(1))
} 'REFUSED: row [1] is drawn 2 times in the plan ([3] row 0, [4] row 0): this driver will not guess which one'
Test-Case 'row join 1: a plan that does not parse is REFUSED by name' {
    Show-SbPlanRow (Resolve-SbPlanRow -PlanJson '{not json' -Row @(1))
} 'REFUSED: the plan does not parse'
# Join 2, over UIA rects as the census measured them (physical px).
function New-SbRect([string]$Name, [double]$X, [double]$Y, [double]$W, [double]$H, [bool]$Off = $false) {
    [pscustomobject]@{ Name = $Name; X = $X; Y = $Y; W = $W; H = $H; Offscreen = $Off }
}
$eSurf = @((New-SbRect 'surface [3,0]' 2559 749 342 36), (New-SbRect 'surface [3,1]' 2559 785 342 36), (New-SbRect 'surface [3,2]' 2559 821 342 36))
$eEyes = @((New-SbRect 'lp_eye' 2568 755 24 24), (New-SbRect 'lp_eye' 2592 791 24 24), (New-SbRect 'lp_eye' 2568 827 24 24))
function Show-SbRowPick($r) { if ($r.Refusal) { "REFUSED: $($r.Refusal)" } else { "widget=$($r.Index)" } }
Test-Case 'row join 2: the widget inside the row surface, and only that one, is picked' {
    Show-SbRowPick (Select-SbRowWidget -Surfaces $eSurf -Widgets $eEyes -Want 'surface [3,1]' -Widget 'lp_eye')
} 'widget=1'
Test-Case 'row join 2: a row surface that is not in the UI is REFUSED by name' {
    Show-SbRowPick (Select-SbRowWidget -Surfaces $eSurf -Widgets $eEyes -Want 'surface [3,5]' -Widget 'lp_eye')
} "REFUSED: the row's surface 'surface [3,5]' is not in the UI: a row the panel does not draw cannot be pressed"
Test-Case 'row join 2: a row SCROLLED OUT (offscreen, or no rect) is REFUSED by name' {
    $s = @($eSurf[0], (New-SbRect 'surface [3,1]' 2559 785 342 36 $true), $eSurf[2])
    (Show-SbRowPick (Select-SbRowWidget -Surfaces $s -Widgets $eEyes -Want 'surface [3,1]' -Widget 'lp_eye')) + ' | ' +
    (Show-SbRowPick (Select-SbRowWidget -Surfaces @($eSurf[0], (New-SbRect 'surface [3,1]' 0 0 0 0), $eSurf[2]) -Widgets $eEyes -Want 'surface [3,1]' -Widget 'lp_eye'))
} "REFUSED: the row's surface 'surface [3,1]' has no rect on screen (scrolled out of the panel): it cannot be pressed | REFUSED: the row's surface 'surface [3,1]' has no rect on screen (scrolled out of the panel): it cannot be pressed"
Test-Case 'row join 2: two row surfaces that OVERLAP are REFUSED by name (containment would not be unique)' {
    $s = @($eSurf[0], (New-SbRect 'surface [3,1]' 2559 770 342 36), $eSurf[2])
    Show-SbRowPick (Select-SbRowWidget -Surfaces $s -Widgets $eEyes -Want 'surface [3,1]' -Widget 'lp_eye')
} "REFUSED: the row's surface 'surface [3,1]' overlaps 'surface [3,0]': a widget's row cannot be told by its rect"
Test-Case 'row join 2: no such widget inside the row is REFUSED by name' {
    Show-SbRowPick (Select-SbRowWidget -Surfaces $eSurf -Widgets @($eEyes[0], $eEyes[2]) -Want 'surface [3,1]' -Widget 'lp_eye')
} "REFUSED: no 'lp_eye' lies inside 'surface [3,1]' (2 found in the panel, none in that row)"
Test-Case 'row join 2: two such widgets inside the row are REFUSED by name' {
    Show-SbRowPick (Select-SbRowWidget -Surfaces $eSurf -Widgets @($eEyes[0], $eEyes[1], (New-SbRect 'lp_eye' 2650 791 24 24), $eEyes[2]) -Want 'surface [3,1]' -Widget 'lp_eye')
} "REFUSED: 2 'lp_eye' lie inside 'surface [3,1]': this driver will not guess which one a person meant"
Test-Case 'row join 2: a widget that also lies in ANOTHER row is REFUSED by name (two same-label rows stay apart)' {
    $s = @($eSurf[0], $eSurf[1], (New-SbRect 'surface [4,0]' 2559 785 342 36))
    Show-SbRowPick (Select-SbRowWidget -Surfaces $s -Widgets $eEyes -Want 'surface [3,1]' -Widget 'lp_eye')
} "REFUSED: the row's surface 'surface [3,1]' overlaps 'surface [4,0]': a widget's row cannot be told by its rect"

# ROW F (jas STATUS-flask 1016/1018): `"at": [i, ...]` ON A PANEL STEP, a
# widget inside a generic `foreach` repeat by each enclosing repeat's iteration
# index, outermost first. The plan names each repeat it expands (`repeats`,
# #1131): iteration k's widgets sit under `path + [k]`. A repeat of document
# elements (`elements: true`, the Layers tree) is `row`'s, and `at` there is
# refused, as both level-1 runners refuse it. The join to the widget is E's:
# rect containment in the iteration's surface, with E's guards.
$fAt = [ordered]@{ panel = 'artboards_panel_content'; widget = 'ap_options'; event = 'click'; at = @(1) }
Test-Case 'is: a panel step with an at is carried, and its at shown' {
    Show-SbScript (Read-SbInputScript (New-SbFormScript @($fAt)))
} 'selection.drag svg=complex_document.svg tool=selection at=(36,36) by=(0,0) k=0 read=document expected=x.expected.json panels=artboards_panel_content/ap_options#[1]:click'
Test-Case 'is: a step naming both row and at is REFUSED by name (one address per widget)' {
    $p = [ordered]@{ panel = 'layers_panel_content'; widget = 'lp_eye'; event = 'click'; row = @(0); at = @(0) }
    Show-SbScript (Read-SbInputScript (New-SbFormScript @($p)))
} 'REFUSED: step 2 panel layers_panel_content/lp_eye names both row and at: a widget has one address'
Test-Case 'is: an at on a commit (a text or pick step) is REFUSED by name' {
    $p = [ordered]@{ panel = 'artboards_panel_content'; widget = 'ap_name'; event = 'commit'; value = 'x'; at = @(0) }
    Show-SbScript (Read-SbInputScript (New-SbFormScript @($p)))
} 'REFUSED: step 2 panel artboards_panel_content/ap_name at is delivered on a click only, as the level-1 runners deliver it'
Test-Case 'is: an at that is not a non-empty list of non-negative integers is REFUSED by name' {
    $p = [ordered]@{ panel = 'artboards_panel_content'; widget = 'ap_options'; event = 'click'; at = @(-1) }
    Show-SbScript (Read-SbInputScript (New-SbFormScript @($p)))
} 'REFUSED: step 2 panel artboards_panel_content/ap_options at must be a non-empty list of non-negative integers (an iteration index per enclosing repeat)'
# The join, over a plan shaped as #1131 writes it.
$fPlan = @{
    leaves = @(
        @{ id = 'ap_name'; path = @(0, 0, 1) }, @{ id = 'ap_options'; path = @(0, 0, 3) },
        @{ id = 'ap_name'; path = @(0, 1, 1) }, @{ id = 'ap_options'; path = @(0, 1, 3) },
        @{ id = 'ap_new'; path = @(1, 4) }, @{ id = 'lp_eye'; path = @(2, 0, 1) })
    containers = @()
    repeats = @(@{ path = @(0); id = 'ap_list'; rows = 2; elements = $false }, @{ path = @(2); id = 'lp_tree'; rows = 1; elements = $true })
} | ConvertTo-Json -Depth 8
function Show-SbPlanAt($r) { if ($r.Refusal) { "REFUSED: $($r.Refusal)" } else { "surface=$($r.Surface) repeat=$($r.Foreach) rows=$($r.Rows)" } }
Test-Case 'at join: an iteration resolves to its surface under the repeat' {
    (Show-SbPlanAt (Resolve-SbPlanAt -PlanJson $fPlan -At @(1) -Widget 'ap_options')) + ' | ' + (Show-SbPlanAt (Resolve-SbPlanAt -PlanJson $fPlan -At @(0) -Widget 'ap_name'))
} 'surface=surface [0,1] repeat=[0] rows=2 | surface=surface [0,0] repeat=[0] rows=2'
Test-Case 'at join: an index past the rows is REFUSED by name' {
    Show-SbPlanAt (Resolve-SbPlanAt -PlanJson $fPlan -At @(2) -Widget 'ap_options')
} "REFUSED: at [2] is past the rows: repeat [0] (ap_list) draws 2"
Test-Case 'at join: a count of indices other than the enclosing repeats is REFUSED by name' {
    Show-SbPlanAt (Resolve-SbPlanAt -PlanJson $fPlan -At @(0, 0) -Widget 'ap_options')
} "REFUSED: at [0,0] names 2 indices and 'ap_options' sits in 1 repeat ([0] ap_list): name one per enclosing repeat, outermost first"
Test-Case 'at join: a widget in no repeat (or a plan with no repeats key) is REFUSED by name' {
    $none = ($fPlan | ConvertFrom-Json); $none.PSObject.Properties.Remove('repeats')
    (Show-SbPlanAt (Resolve-SbPlanAt -PlanJson $fPlan -At @(0) -Widget 'ap_new')) + ' | ' + (Show-SbPlanAt (Resolve-SbPlanAt -PlanJson ($none | ConvertTo-Json -Depth 8) -At @(0) -Widget 'ap_options'))
} "REFUSED: 'ap_new' sits in no repeat the plan expands: at names an iteration of one | REFUSED: 'ap_options' sits in no repeat the plan expands: at names an iteration of one"
Test-Case 'at join: a repeat of document elements is REFUSED by name (it is row''s)' {
    Show-SbPlanAt (Resolve-SbPlanAt -PlanJson $fPlan -At @(0) -Widget 'lp_eye')
} "REFUSED: repeat [2] (lp_tree) is a repeat of document elements: name the row by 'row', not 'at'"
Test-Case 'at join: a widget the plan does not hold is REFUSED by name' {
    Show-SbPlanAt (Resolve-SbPlanAt -PlanJson $fPlan -At @(0) -Widget 'zz')
} "REFUSED: no 'zz' in the plan"
Test-Case 'at join: nested repeats, outermost first' {
    $n = @{ leaves = @(@{ id = 'cell'; path = @(0, 1, 2, 2, 0) }, @{ id = 'cell'; path = @(0, 1, 2, 0, 0) }, @{ id = 'cell'; path = @(0, 0, 2, 0, 0) })
            containers = @()
            repeats = @(@{ path = @(0); id = 'outer'; rows = 2; elements = $false }, @{ path = @(0, 0, 2); id = 'inner'; rows = 1; elements = $false }, @{ path = @(0, 1, 2); id = 'inner'; rows = 3; elements = $false }) } | ConvertTo-Json -Depth 8
    (Show-SbPlanAt (Resolve-SbPlanAt -PlanJson $n -At @(1, 2) -Widget 'cell')) + ' | ' + (Show-SbPlanAt (Resolve-SbPlanAt -PlanJson $n -At @(0, 1) -Widget 'cell'))
} 'surface=surface [0,1,2,2] repeat=[0,1,2] rows=3 | REFUSED: at [0,1] is past the rows: repeat [0,0,2] (inner) draws 1'
# jas STATUS-flask 1020, N1 and N2 (#1132 review). N1: a widget whose path IS
# the iteration node (`path + [k]`, the iteration's own container) resolves;
# the equality arm of the hits filter must be live, not swallowed into the
# script block's arguments after `&`. N2: an inner repeat at exactly
# `outer + [k]` (the template is itself a foreach) has an EMPTY suffix, and a
# repeat at the root path `[]` has an empty prefix; neither may count down.
Test-Case 'at join N1: a widget AT the iteration node itself (path + [k]) resolves, not "holds none"' {
    $p = @{ leaves = @(); containers = @(@{ id = 'ap_row'; path = @(0, 0) }, @{ id = 'ap_row'; path = @(0, 1) })
            repeats = @(@{ path = @(0); id = 'ap_list'; rows = 2; elements = $false }) } | ConvertTo-Json -Depth 8
    Show-SbPlanAt (Resolve-SbPlanAt -PlanJson $p -At @(1) -Widget 'ap_row')
} 'surface=surface [0,1] repeat=[0] rows=2'
Test-Case 'at join N2: an inner repeat at exactly outer + [k] (an empty suffix) resolves' {
    $p = @{ leaves = @(@{ id = 'cell'; path = @(0, 1, 2) }, @{ id = 'cell'; path = @(0, 0, 0) })
            containers = @()
            repeats = @(@{ path = @(0); id = 'outer'; rows = 2; elements = $false }, @{ path = @(0, 0); id = 'inner'; rows = 1; elements = $false }, @{ path = @(0, 1); id = 'inner'; rows = 3; elements = $false }) } | ConvertTo-Json -Depth 8
    Show-SbPlanAt (Resolve-SbPlanAt -PlanJson $p -At @(1, 2) -Widget 'cell')
} 'surface=surface [0,1,2] repeat=[0,1] rows=3'
Test-Case 'at join N2: a repeat at the root path [] (an empty prefix) resolves' {
    $p = @{ leaves = @(@{ id = 'x'; path = @(0, 0) }, @{ id = 'x'; path = @(1, 0) }); containers = @()
            repeats = @(@{ path = @(); id = 'root'; rows = 2; elements = $false }) } | ConvertTo-Json -Depth 8
    Show-SbPlanAt (Resolve-SbPlanAt -PlanJson $p -At @(1) -Widget 'x')
} 'surface=surface [1] repeat=[] rows=2'

Test-Case 'at join: a plan that does not parse is REFUSED by name' {
    Show-SbPlanAt (Resolve-SbPlanAt -PlanJson '{nope' -At @(0) -Widget 'ap_name')
} 'REFUSED: the plan does not parse'

# ROW 284 (jas STATUS-flask 1027 item 1): A PANEL_MENU STEP, delivered by the
# person's route in the DOCK: the panel's tab, the group's menu button, then
# the one item that dispatches the step's action. The engine's menu rows
# (`jas_panel_menu`) carry each item's action and no params, and a click
# dispatches the declared params by index, so an item is chosen by its action
# alone: a step that names params, or an action two items dispatch, is refused
# by name. The single pane has no group menu, so there it is refused by name.
$pmStep = [ordered]@{ panel_menu = 'artboards_panel_content'; action = 'open_artboard_options' }
Test-Case 'pm: a panel_menu step is carried, shown, and makes the script a DOCK script' {
    $r = Read-SbInputScript (New-SbFormScript @($pmStep))
    "$(Show-SbScript $r) mode=$($r.Mode) menus=$($r.PanelMenus)"
} 'selection.drag svg=complex_document.svg tool=selection at=(36,36) by=(0,0) k=0 read=document expected=x.expected.json panels=panel_menu:artboards_panel_content/open_artboard_options mode=dock menus=1'
Test-Case 'pm: a script with no panel_menu step stays a single-pane script' {
    (Read-SbInputScript (New-SbFormScript @($fOpen))).Mode
} 'single'
Test-Case 'pm: a panel_menu step that names params is REFUSED by name (the engine reports none to compare)' {
    $p = [ordered]@{ panel_menu = 'artboards_panel_content'; action = 'open_artboard_options'; params = @{ artboard_id = 'x' } }
    Show-SbScript (Read-SbInputScript (New-SbFormScript @($p)))
} "REFUSED: step 2 panel_menu step key 'params': this driver does not deliver it yet"
Test-Case 'pm: a panel_menu step with no panel or no action is REFUSED by name' {
    Show-SbScript (Read-SbInputScript (New-SbFormScript @([ordered]@{ panel_menu = 'artboards_panel_content' })))
} 'REFUSED: step 2 panel_menu step names no panel or no action'
Test-Case 'pm: a panel_menu step before the gesture ends is REFUSED by name' {
    $j = New-SbFormScript @() | ConvertFrom-Json
    $j.steps = @($sPress, $pmStep, $fRelease, $sRead)
    Show-SbScript (Read-SbInputScript ($j | ConvertTo-Json -Depth 8))
} 'REFUSED: step 1 panel_menu artboards_panel_content/open_artboard_options comes before the gesture ends: send_hand.ps1 delivers panel_menu steps only after the release'
Test-Case 'pm: a row or at step in a DOCK script is REFUSED by name (its plan is the single pane''s)' {
    Show-SbScript (Read-SbInputScript (New-SbFormScript @($pmStep, $eRow)))
} 'REFUSED: step 3 panel layers_panel_content/lp_eye names a row or at in a script with a panel_menu step: this driver reads a row from the single pane''s plan, and a panel_menu step launches the dock'
# The hand's two choices, pure: the tab (and so its group), then the item.
function Show-SbPick($r) { if ($r.Refusal) { "REFUSED: $($r.Refusal)" } else { "group=$($r.Group)" } }
Test-Case 'pm hand: the dock tab of the panel names its group' {
    Show-SbPick (Select-SbDockTab -TabIds @('dock0_tab_color_panel_content', 'dock4_tab_artboards_panel_content', 'dock4_tab_layers_panel_content') -Panel 'artboards_panel_content')
} 'group=dock4'
Test-Case 'pm hand: NO dock tab for the panel (the single pane) is REFUSED by name' {
    Show-SbPick (Select-SbDockTab -TabIds @() -Panel 'artboards_panel_content')
} "REFUSED: no dock tab shows 'artboards_panel_content': a panel_menu step needs the dock, and the single pane has no group menu"
Test-Case 'pm hand: a panel tabbed in two groups is REFUSED by name' {
    Show-SbPick (Select-SbDockTab -TabIds @('dock1_tab_artboards_panel_content', 'dock4_tab_artboards_panel_content') -Panel 'artboards_panel_content')
} "REFUSED: 'artboards_panel_content' is tabbed in 2 dock groups (dock1, dock4): this driver will not guess which menu a person meant"
function Show-SbItem($r) { if ($r.Refusal) { "REFUSED: $($r.Refusal)" } else { "item=$($r.Index)" } }
Test-Case 'pm hand: the one item that dispatches the action is picked' {
    Show-SbItem (Select-SbMenuItemByAction -ItemIds @('rename_artboard', 'open_artboard_options', 'delete_artboards') -Action 'open_artboard_options' -Panel 'artboards_panel_content')
} 'item=1'
Test-Case 'pm hand: no item dispatching the action is REFUSED by name' {
    Show-SbItem (Select-SbMenuItemByAction -ItemIds @('rename_artboard') -Action 'open_artboard_options' -Panel 'artboards_panel_content')
} "REFUSED: no item of 'artboards_panel_content''s menu dispatches 'open_artboard_options' (1 item(s) shown)"
Test-Case 'pm hand: an action two items dispatch is REFUSED by name (their params differ, and none are reported)' {
    Show-SbItem (Select-SbMenuItemByAction -ItemIds @('set_mode', 'set_mode') -Action 'set_mode' -Panel 'color_panel_content')
} "REFUSED: 2 items of 'color_panel_content''s menu dispatch 'set_mode': they differ only by params, which the engine does not report"
# THE CLASS AUDIT (jas STATUS-flask 1024 item 1, after the web L2 red of #1137):
# a reader is driven over the WHOLE shipped corpus of its producer's real
# bytes, never only over a hand-built fixture, so a producer that drops or
# adds a field reds here before a live run refuses it. Two such corpora are on
# disk: the input scripts (the reader prove_e2e runs on them), and the 116 e2e
# baselines' probes, each holding the live document the engine wrote
# (`jas_document_json`) beside its `doc_sha`.
$aRoot = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
# A. Every shipped input script is ACCEPTED by Read-SbInputScript (the form
# census above holds only the form refusals; a script refused for any other
# reason would stop gating and reach no arm until the nightly said NOT RUN).
Test-Case 'audit A: every shipped input script is ACCEPTED by the reader prove_e2e runs (the whole corpus)' {
    $files = @(Get-ChildItem (Join-Path $aRoot 'test_fixtures\input_scripts') -Filter '*.json' | Where-Object { $_.Name -notlike '*.expected.json' })
    $refused = @($files | Where-Object {
        $null -ne (Read-SbInputScript ([System.IO.File]::ReadAllText($_.FullName, [System.Text.Encoding]::UTF8))).Refusal
    } | ForEach-Object { $_.BaseName })
    "read=$(if ($files.Count -ge 100) { 'corpus' } else { $files.Count }) refused=$($refused.Count)$(if ($refused.Count) { ' ' + (($refused | Select-Object -First 5) -join ',') })"
} 'read=corpus refused=0'
# C. Compare-SbReadBack (the run's read-back comparator) over every baseline's
# LIVE document, the engine's raw bytes sliced from the probe body and proved
# byte-exact by the probe's own doc_sha, against its script's golden. The
# comparator's laws (the open's artboard set aside, minted ids) meet the
# producer's real bytes 116 times, not only the hand-built strings above.
function Get-SbProbeDoc([string]$Body) {
    $a = $Body.IndexOf('"doc":'); $b = $Body.LastIndexOf(',"plan":')
    if ($a -lt 0 -or $b -lt $a) { return $null }
    $got = $Body.Substring($a + 6, $b - $a - 6)
    $sha = [BitConverter]::ToString([System.Security.Cryptography.SHA256]::Create().ComputeHash([System.Text.Encoding]::UTF8.GetBytes($got))).Replace('-', '').ToLowerInvariant().Substring(0, 16)
    $rec = [regex]::Match($Body, '"doc_sha":"([0-9a-f]+)"').Groups[1].Value
    if ($sha -cne $rec) { return $null }
    $got
}
# A golden can move while the Windows box is off. Its record is then the old
# document, and nobody may write a new one by hand: it says what the running app
# said. `e2e_baselines/awaiting_refreeze.json` names such an item with the first
# 16 of its golden's sha-256. An item it names may differ; one that passes, one
# whose golden has moved again, and one that is no baseline are each a failure.
function Get-SbDocAudit([string]$Scripts, [string]$Baselines) {
    $bad = New-Object System.Collections.Generic.List[string]; $n = 0
    $await = @{}
    $af = Join-Path $Baselines 'awaiting_refreeze.json'
    if (Test-Path $af) {
        $aj = [System.IO.File]::ReadAllText($af, [System.Text.Encoding]::UTF8) | ConvertFrom-Json
        foreach ($e in @($aj.items)) { $await[$e.item] = $e.golden_sha }
    }
    $dirs = @(Get-ChildItem $Baselines -Directory)
    foreach ($d in $dirs) {
        $sc = Join-Path $Scripts "$($d.Name).json"
        $pf = Join-Path $d.FullName 'probe.json'
        if (-not (Test-Path $sc) -or -not (Test-Path $pf)) { $bad.Add("$($d.Name):missing"); continue }
        $s = [System.IO.File]::ReadAllText($sc, [System.Text.Encoding]::UTF8) | ConvertFrom-Json
        $got = Get-SbProbeDoc ([System.IO.File]::ReadAllText($pf, [System.Text.Encoding]::UTF8))
        if ($null -eq $got) { $bad.Add("$($d.Name):no doc slice matching doc_sha"); continue }
        $want = [System.IO.File]::ReadAllText((Join-Path $Scripts $s.expected_json), [System.Text.Encoding]::UTF8)
        $n++
        $v = Compare-SbReadBack -Got $got -Want $want
        if (-not $await.ContainsKey($d.Name)) {
            if ($v -notlike 'PASS*') { $bad.Add("$($d.Name):$v") }
            continue
        }
        $sha = $await[$d.Name]
        $await.Remove($d.Name)
        $now = [BitConverter]::ToString([System.Security.Cryptography.SHA256]::Create().ComputeHash([System.Text.Encoding]::UTF8.GetBytes($want))).Replace('-', '').ToLowerInvariant().Substring(0, 16)
        if ($v -like 'PASS*') { $bad.Add("$($d.Name):awaits a refreeze and needs none") }
        elseif ($now -cne $sha) { $bad.Add("$($d.Name):awaits a refreeze for the golden $sha and it is $now") }
    }
    foreach ($k in @($await.Keys)) { $bad.Add("$($k):awaits a refreeze and is no baseline") }
    "compared=$(if ($n -ge 100) { 'corpus' } else { $n }) failed=$($bad.Count)$(if ($bad.Count) { ' ' + (($bad | Select-Object -First 3) -join ' | ') })"
}
Test-Case 'audit C: every baseline''s live document passes the read-back comparator against its golden (the whole baseline corpus)' {
    Get-SbDocAudit (Join-Path $aRoot 'test_fixtures\input_scripts') (Join-Path $aRoot 'prototypes\sb_winui\e2e_baselines')
} 'compared=corpus failed=0'
# One item of the corpus whose golden is moved on purpose, so the only thing that
# varies between these cases is what the ledger says of it.
function Get-SbAwaitCase([bool]$MoveGolden, [string]$LedgerItem, [string]$LedgerSha) {
    $t = Join-Path ([System.IO.Path]::GetTempPath()) ('sb-await-' + [guid]::NewGuid().ToString('N'))
    try {
        $ts = Join-Path $t 'scripts'; $tb = Join-Path $t 'baselines'; $ti = Join-Path $tb 'align.bottom'
        New-Item -ItemType Directory -Force -Path $ts, $ti | Out-Null
        Copy-Item (Join-Path $aRoot 'prototypes\sb_winui\e2e_baselines\align.bottom\probe.json') $ti
        $from = Join-Path $aRoot 'test_fixtures\input_scripts'
        Copy-Item (Join-Path $from 'align.bottom.json') $ts
        $golden = [System.IO.File]::ReadAllText((Join-Path $from 'align.bottom.expected.json'), [System.Text.Encoding]::UTF8)
        if ($MoveGolden) { $golden = $golden.Replace('"selected_layer":0', '"selected_layer":7') }
        [System.IO.File]::WriteAllText((Join-Path $ts 'align.bottom.expected.json'), $golden)
        $sha = [BitConverter]::ToString([System.Security.Cryptography.SHA256]::Create().ComputeHash([System.Text.Encoding]::UTF8.GetBytes($golden))).Replace('-', '').ToLowerInvariant().Substring(0, 16)
        if ($LedgerItem) {
            $rec = if ($LedgerSha) { $LedgerSha } else { $sha }
            [System.IO.File]::WriteAllText((Join-Path $tb 'awaiting_refreeze.json'), '{"items":[{"item":"' + $LedgerItem + '","golden_sha":"' + $rec + '"}]}')
        }
        $r = Get-SbDocAudit $ts $tb
        if ($r.Contains('FAIL(')) { $r.Substring(0, $r.IndexOf('FAIL(') + 4) } else { $r.Replace($sha, 'NOW') }
    } finally { Remove-Item -Recurse -Force $t -ErrorAction SilentlyContinue }
}
Test-Case 'audit C: CONTROL -- an item whose golden stands passes, and one whose golden moved fails' {
    (Get-SbAwaitCase $false '' '') + ' / ' + (Get-SbAwaitCase $true '' '')
} 'compared=1 failed=0 / compared=1 failed=1 align.bottom:FAIL'
Test-Case 'audit C: a moved golden that the ledger names by its sha awaits its refreeze' {
    Get-SbAwaitCase $true 'align.bottom' ''
} 'compared=1 failed=0'
Test-Case 'audit C: a golden that moved again is not the one the ledger names' {
    Get-SbAwaitCase $true 'align.bottom' '0000000000000000'
} 'compared=1 failed=1 align.bottom:awaits a refreeze for the golden 0000000000000000 and it is NOW'
Test-Case 'audit C: a ledger row outlives its refreeze' {
    Get-SbAwaitCase $false 'align.bottom' ''
} 'compared=1 failed=1 align.bottom:awaits a refreeze and needs none'
Test-Case 'audit C: a ledger row names no baseline' {
    Get-SbAwaitCase $false 'align.botom' ''
} 'compared=1 failed=1 align.botom:awaits a refreeze and is no baseline'

# E. jas STATUS-flask 1047 item 3 (row 293's twin): the input scripts and the
# e2e baselines are ONE population. Audit C fails a baseline with no script;
# nothing failed a shipped script with no baseline until the nightly read
# `NOT RUN -- no frozen baseline` (#1156's two admitted scripts). Both
# directories are globbed and pinned EQUAL here, and the control proves the
# pairing names an extra script and an orphan baseline.
function Get-SbCorpusPairing([string]$Scripts, [string]$Baselines) {
    $s = @(Get-ChildItem $Scripts -Filter '*.json' | Where-Object { $_.Name -notlike '*.expected.json' } | ForEach-Object { $_.BaseName } | Sort-Object)
    $b = @(Get-ChildItem $Baselines -Directory | Where-Object { Test-Path (Join-Path $_.FullName 'baseline.json') } | ForEach-Object { $_.Name } | Sort-Object)
    $noBase = @($s | Where-Object { $b -cnotcontains $_ })
    $noScript = @($b | Where-Object { $s -cnotcontains $_ })
    $show = { param($xs) if ($xs.Count) { $xs -join ',' } else { '-' } }
    "scripts=$(if ($s.Count -ge 100) { 'corpus' } else { $s.Count }) no-baseline=$(& $show $noBase) no-script=$(& $show $noScript)"
}
Test-Case 'audit E: every shipped input script has a frozen e2e baseline, and every baseline a script' {
    Get-SbCorpusPairing (Join-Path $aRoot 'test_fixtures\input_scripts') (Join-Path $aRoot 'prototypes\sb_winui\e2e_baselines')
} 'scripts=corpus no-baseline=- no-script=-'
Test-Case 'audit E: CONTROL -- a script added with no baseline, and a baseline with no script, are named' {
    $t = Join-Path ([System.IO.Path]::GetTempPath()) ('sb-pairing-' + [guid]::NewGuid().ToString('N'))
    try {
        $ts = Join-Path $t 'scripts'; $tb = Join-Path $t 'baselines'
        New-Item -ItemType Directory -Force -Path $ts, $tb | Out-Null
        foreach ($n in @('a.one', 'b.two', 'zz.extra')) { Set-Content -Path (Join-Path $ts "$n.json") -Value '{}' -Encoding ascii }
        Set-Content -Path (Join-Path $ts 'a.one.expected.json') -Value '{}' -Encoding ascii
        foreach ($n in @('a.one', 'b.two', 'zz.orphan')) {
            New-Item -ItemType Directory -Force -Path (Join-Path $tb $n) | Out-Null
            Set-Content -Path (Join-Path (Join-Path $tb $n) 'baseline.json') -Value '{}' -Encoding ascii
        }
        New-Item -ItemType Directory -Force -Path (Join-Path $tb 'not.a.baseline') | Out-Null
        Set-Content -Path (Join-Path $tb 'shell_gaps.json') -Value '{}' -Encoding ascii
        Get-SbCorpusPairing $ts $tb
    } finally { Remove-Item -Recurse -Force $t -ErrorAction SilentlyContinue }
} 'scripts=3 no-baseline=zz.extra no-script=zz.orphan'

# ROW 284 (jas STATUS-flask 1027 item 2, ruled in 1029): THE NO-GESTURE FORM
# and THE APP_STATE SEED. A script with NO pointer step sends no gesture: its
# late steps start at probe 0, and the drive reads no POINTER row. It must
# still read something and act at all. Its app_state is read in the ruled form
# only (`panels.<content id>.<key>`, what Rust's replay and the Mac apply) and
# crosses to the shell whole, as SB_PANEL_SEED; any other form is refused by name.
function New-SbNoGestureScript([object[]]$Steps, [hashtable]$Top = @{}) {
    $o = [ordered]@{ item = 'ng'; setup_svg = 'paragraph_justified.svg'; tool = 'selection'; app_state = @{}; steps = $Steps; expected_json = 'ng.expected.json' }
    foreach ($k in $Top.Keys) { $o[$k] = $Top[$k] }
    $o | ConvertTo-Json -Depth 8
}
function Show-SbNg($r) {
    if ($null -ne $r.Refusal) { return "REFUSED: $($r.Refusal)" }
    "nogesture=$($r.NoGesture) mode=$($r.Mode) panels=$($r.PanelShow) reads-after=$(@($r.DialogReads) -join ',') seed=$($r.AppState)"
}
Test-Case 'ng: a script with no pointer step is a NO-GESTURE script; its late steps run from probe 0' {
    Show-SbNg (Read-SbInputScript (New-SbNoGestureScript @($pmStep, $fReadDialog, $sRead) @{ expected_dialog = 'artboard_options' }))
} 'nogesture=True mode=dock panels=panel_menu:artboards_panel_content/open_artboard_options reads-after=1 seed='
Test-Case 'ng: a script WITH a gesture is not a no-gesture script' {
    (Read-SbInputScript (New-SbFormScript @($fOpen))).NoGesture
} 'False'
Test-Case 'ng: a no-gesture script that acts on nothing is REFUSED by name' {
    Show-SbNg (Read-SbInputScript (New-SbNoGestureScript @($sRead)))
} 'REFUSED: the script has no pointer step and no act: it would read the setup only'
Test-Case 'ng: a no-gesture script with no read is still REFUSED by name' {
    Show-SbNg (Read-SbInputScript (New-SbNoGestureScript @($pmStep)))
} 'REFUSED: no read step: a script that reads nothing proves nothing'
Test-Case 'seed: the ruled app_state crosses whole, compact' {
    Show-SbNg (Read-SbInputScript (New-SbNoGestureScript @($pmStep, $sRead) @{ app_state = [ordered]@{ panels = [ordered]@{ artboards_panel_content = [ordered]@{ artboards_panel_selection = @('zs8ap4x3') } } } }))
} 'nogesture=True mode=dock panels=panel_menu:artboards_panel_content/open_artboard_options reads-after= seed={"panels":{"artboards_panel_content":{"artboards_panel_selection":["zs8ap4x3"]}}}'
Test-Case 'seed: an app_state key that is not the ruled form is REFUSED by name' {
    Show-SbNg (Read-SbInputScript (New-SbNoGestureScript @($pmStep, $sRead) @{ app_state = @{ fill_color = '#fff' } }))
} "REFUSED: app_state.fill_color is not a ruled form: seed a panel's declared state as app_state.panels.<content id>.<key>"
Test-Case 'seed: a panels entry that is not an object is REFUSED by name' {
    Show-SbNg (Read-SbInputScript (New-SbNoGestureScript @($pmStep, $sRead) @{ app_state = @{ panels = @{ artboards_panel_content = 3 } } }))
} 'REFUSED: app_state.panels.artboards_panel_content is not an object'

Test-Case 'is: the first script maps onto one drag, k=1' {
    Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, $sRead)))
} 'selection.drag svg=complex_document.svg tool=selection at=(36,36) by=(36,24) k=1 read=document expected=selection.drag.expected.json'
# G11 STEP 3 (jas sections 756, 758): a `double_click` step is delivered in ONE
# form only, the browser's order at one point -- press, release, press,
# release, double_click -- optionally followed by ONE click there (the form that
# makes the double observable in a document read: the click after it selects
# the isolated child). send_hand.ps1 sends two real clicks inside the system
# double-click time, so the shell's DoubleTapped fires. Any other placement is
# refused by name, never delivered as something it is not.
$dPress = [ordered]@{ kind = 'press'; x = 36; y = 36 }
$dRelease = [ordered]@{ kind = 'release'; x = 36; y = 36 }
$dDouble = [ordered]@{ kind = 'double_click'; x = 36; y = 36 }
Test-Case 'is: G11 double then a click maps onto a click-pair double and one click after' {
    Show-SbScript (Read-SbInputScript (New-SbScript @($dPress, $dRelease, $dPress, $dRelease, $dDouble, $dPress, $dRelease, $sRead)))
} 'selection.drag svg=complex_document.svg tool=selection at=(36,36) by=(0,0) k=0 read=document expected=selection.drag.expected.json double=then-click'
Test-Case 'is: G11 double with no click after maps onto the double alone' {
    Show-SbScript (Read-SbInputScript (New-SbScript @($dPress, $dRelease, $dPress, $dRelease, $dDouble, $sRead)))
} 'selection.drag svg=complex_document.svg tool=selection at=(36,36) by=(0,0) k=0 read=document expected=selection.drag.expected.json double=double'
Test-Case 'is: a double_click away from its two clicks is REFUSED by name' {
    $far = [ordered]@{ kind = 'double_click'; x = 40; y = 36 }
    Show-SbScript (Read-SbInputScript (New-SbScript @($dPress, $dRelease, $dPress, $dRelease, $far, $sRead)))
} 'REFUSED: the double_click at (40,36) is not where its two clicks were (36,36): send_hand.ps1 delivers a double-click at one point'
Test-Case 'is: a double_click with no two clicks before it is REFUSED by name' {
    Show-SbScript (Read-SbInputScript (New-SbScript @($dPress, $dRelease, $dDouble, $sRead)))
} 'REFUSED: a double_click is delivered only as press, release, press, release, double_click at one point, optionally followed by one click there'
Test-Case 'is: a drag after a double_click is a later gesture, also one that starts where the double was (row 534)' {
    $dMove = [ordered]@{ kind = 'move'; x = 60; y = 52; dragging = $true }
    $dRel2 = [ordered]@{ kind = 'release'; x = 60; y = 52 }
    Show-SbScript (Read-SbInputScript (New-SbScript @($dPress, $dRelease, $dPress, $dRelease, $dDouble, $dPress, $dMove, $dRel2, $sRead)))
} 'selection.drag svg=complex_document.svg tool=selection at=(36,36) by=(0,0) k=0 read=document expected=selection.drag.expected.json panels=drag@(36,36)(60,52) double=double'
Test-Case 'is: moves evenly spaced on the line map onto k=3' {
    $m1 = [ordered]@{ kind = 'move'; x = 48; y = 44; dragging = $true }
    $m2 = [ordered]@{ kind = 'move'; x = 60; y = 52; dragging = $true }
    (Read-SbInputScript (New-SbScript @($sPress, $m1, $m2, $sMove, $sRelease, $sRead))).Moves
} '3'
Test-Case 'is: a move OFF the line is refused, never delivered as a straight drag' {
    $m1 = [ordered]@{ kind = 'move'; x = 40; y = 58; dragging = $true }
    Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $m1, $sMove, $sRelease, $sRead)))
} 'REFUSED: move 1 of 2 at (40,58) is not at 1/2 of the press->release line (54,48); send_hand.ps1 delivers only evenly spaced moves'
Test-Case 'is: a script with no read step is refused (section 6)' {
    Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease)))
} 'REFUSED: no read step: a script that reads nothing proves nothing'
Test-Case 'is: a read this driver cannot take is refused by name' {
    Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, [ordered]@{ read = 'pixels' })))
} "REFUSED: read 'pixels': this driver compares only read=document and read=dialog"
Test-Case 'is: a release away from the last move is refused' {
    $r2 = [ordered]@{ kind = 'release'; x = 80; y = 60 }
    Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $sMove, $r2, $sRead)))
} 'REFUSED: release at (80,60) is not where the last move ended (72,60)'
Test-Case 'is: a modifier is refused, never dropped' {
    $p2 = [ordered]@{ kind = 'press'; x = 36; y = 36; mods = @('shift') }
    Show-SbScript (Read-SbInputScript (New-SbScript @($p2, $sMove, $sRelease, $sRead)))
} 'REFUSED: step 0 carries modifiers (shift): send_hand.ps1 injects none'
# §331 node 1: the script form carries modifiers as NAMED booleans on the step
# (`"shift": true`, TESTING.md section 6, every gesture corpus), never as `mods`.
# A named modifier the driver cannot inject is refused by name, never dropped.
Test-Case 'is: shift on the press ALONE is refused by name: it is not held to the release' {
    $p2 = [ordered]@{ kind = 'press'; x = 36; y = 36; shift = $true }
    Show-SbScript (Read-SbInputScript (New-SbScript @($p2, $sMove, $sRelease, $sRead)))
} 'REFUSED: shift on step(s) 0 is not held to the release: send_hand.ps1 holds shift from the press or from the first move, through the release'
Test-Case 'is: alt on the press ALONE is refused by name: it is not held to the release' {
    $p2 = [ordered]@{ kind = 'press'; x = 36; y = 36; alt = $true }
    Show-SbScript (Read-SbInputScript (New-SbScript @($p2, $sMove, $sRelease, $sRead)))
} 'REFUSED: alt on step(s) 0 is not held to the release: send_hand.ps1 holds alt from the press or from the first move, through the release'
Test-Case 'is: a named ctrl = true on a press is refused, never dropped' {
    $p2 = [ordered]@{ kind = 'press'; x = 36; y = 36; ctrl = $true }
    Show-SbScript (Read-SbInputScript (New-SbScript @($p2, $sMove, $sRelease, $sRead)))
} 'REFUSED: step 0 carries modifiers (ctrl): send_hand.ps1 injects none'
Test-Case 'is: a named meta = true on a press is refused, never dropped' {
    $p2 = [ordered]@{ kind = 'press'; x = 36; y = 36; meta = $true }
    Show-SbScript (Read-SbInputScript (New-SbScript @($p2, $sMove, $sRelease, $sRead)))
} 'REFUSED: step 0 carries modifiers (meta): send_hand.ps1 injects none'
Test-Case 'is: shift on a move but not the release is refused by name' {
    $m2 = [ordered]@{ kind = 'move'; x = 72; y = 60; dragging = $true; shift = $true }
    Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $m2, $sRelease, $sRead)))
} 'REFUSED: shift on step(s) 1 is not held to the release: send_hand.ps1 holds shift from the press or from the first move, through the release'
Test-Case 'is: shift with ctrl names ctrl, the one this driver cannot inject' {
    $p2 = [ordered]@{ kind = 'press'; x = 36; y = 36; shift = $true; ctrl = $true }
    Show-SbScript (Read-SbInputScript (New-SbScript @($p2, $sMove, $sRelease, $sRead)))
} 'REFUSED: step 0 carries modifiers (ctrl): send_hand.ps1 injects none'
Test-Case 'is: a named modifier that is not a boolean is refused, never read as false' {
    $p2 = [ordered]@{ kind = 'press'; x = 36; y = 36; shift = 1 }
    Show-SbScript (Read-SbInputScript (New-SbScript @($p2, $sMove, $sRelease, $sRead)))
} 'REFUSED: step 0 shift is not a boolean'
# §331 node 5: shift is DELIVERED, held from the press or from the first move
# through the release; draw_rect_shift.json presses without it.
Test-Case 'is: shift held from the first move through the release is delivered, the corpus form (draw_rect_shift.json)' {
    $m2 = [ordered]@{ kind = 'move'; x = 72; y = 60; dragging = $true; shift = $true }
    $r2 = [ordered]@{ kind = 'release'; x = 72; y = 60; shift = $true }
    Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $m2, $r2, $sRead)))
} 'selection.drag svg=complex_document.svg tool=selection at=(36,36) by=(36,24) k=1 read=document expected=selection.drag.expected.json shift=move'
Test-Case 'is: shift on every step is delivered from the press' {
    $p2 = [ordered]@{ kind = 'press'; x = 36; y = 36; shift = $true }
    $m2 = [ordered]@{ kind = 'move'; x = 72; y = 60; dragging = $true; shift = $true }
    $r2 = [ordered]@{ kind = 'release'; x = 72; y = 60; shift = $true }
    Show-SbScript (Read-SbInputScript (New-SbScript @($p2, $m2, $r2, $sRead)))
} 'selection.drag svg=complex_document.svg tool=selection at=(36,36) by=(36,24) k=1 read=document expected=selection.drag.expected.json shift=press'
Test-Case 'is: shift with a gap is refused by name, never delivered as held' {
    $p2 = [ordered]@{ kind = 'press'; x = 36; y = 36; shift = $true }
    $r2 = [ordered]@{ kind = 'release'; x = 72; y = 60; shift = $true }
    Show-SbScript (Read-SbInputScript (New-SbScript @($p2, $sMove, $r2, $sRead)))
} 'REFUSED: shift on step(s) 0,2 is not held to the release: send_hand.ps1 holds shift from the press or from the first move, through the release'
Test-Case 'is: alt held from the first move through the release is delivered (§338 node 11)' {
    $m2 = [ordered]@{ kind = 'move'; x = 72; y = 60; dragging = $true; alt = $true }
    $r2 = [ordered]@{ kind = 'release'; x = 72; y = 60; alt = $true }
    Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $m2, $r2, $sRead)))
} 'selection.drag svg=complex_document.svg tool=selection at=(36,36) by=(36,24) k=1 read=document expected=selection.drag.expected.json alt=move'
Test-Case 'is: alt on every step is delivered from the press, the drag-to-copy form' {
    $p2 = [ordered]@{ kind = 'press'; x = 36; y = 36; alt = $true }
    $m2 = [ordered]@{ kind = 'move'; x = 72; y = 60; dragging = $true; alt = $true }
    $r2 = [ordered]@{ kind = 'release'; x = 72; y = 60; alt = $true }
    Show-SbScript (Read-SbInputScript (New-SbScript @($p2, $m2, $r2, $sRead)))
} 'selection.drag svg=complex_document.svg tool=selection at=(36,36) by=(36,24) k=1 read=document expected=selection.drag.expected.json alt=press'
Test-Case 'is: shift and alt held together are both delivered' {
    $p2 = [ordered]@{ kind = 'press'; x = 36; y = 36; alt = $true; shift = $true }
    $m2 = [ordered]@{ kind = 'move'; x = 72; y = 60; dragging = $true; alt = $true; shift = $true }
    $r2 = [ordered]@{ kind = 'release'; x = 72; y = 60; alt = $true; shift = $true }
    Show-SbScript (Read-SbInputScript (New-SbScript @($p2, $m2, $r2, $sRead)))
} 'selection.drag svg=complex_document.svg tool=selection at=(36,36) by=(36,24) k=1 read=document expected=selection.drag.expected.json shift=press alt=press'
Test-Case 'is: ctrl held on every pointer step is still refused: only shift and alt are delivered' {
    $m2 = [ordered]@{ kind = 'move'; x = 72; y = 60; dragging = $true; ctrl = $true }
    $r2 = [ordered]@{ kind = 'release'; x = 72; y = 60; ctrl = $true }
    Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $m2, $r2, $sRead)))
} 'REFUSED: step 1 carries modifiers (ctrl): send_hand.ps1 injects none'
# flask section 348 node 8: a CLICK is press + release at one point with no move (k=0),
# the gesture the user makes; SendInput delivers no motion for a zero-length move.
# A DRAG sent without moves must refuse: a click form must never certify a drag.
Test-Case 'is: a click, press and release at one point with no move, is k=0' {
    $r2 = [ordered]@{ kind = 'release'; x = 36; y = 36 }
    Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $r2, $sRead)))
} 'selection.drag svg=complex_document.svg tool=selection at=(36,36) by=(0,0) k=0 read=document expected=selection.drag.expected.json'
Test-Case 'is: a DRAG sent as a click (released elsewhere, no move) is refused by name' {
    Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $sRelease, $sRead)))
} 'REFUSED: a press at (36,36) and a release at (72,60) with no move is a drag, not a click: a drag needs at least one move'
Test-Case 'is: CONTROL -- a named modifier set false is no modifier and passes' {
    $p2 = [ordered]@{ kind = 'press'; x = 36; y = 36; shift = $false; alt = $false; ctrl = $false; meta = $false }
    Show-SbScript (Read-SbInputScript (New-SbScript @($p2, $sMove, $sRelease, $sRead)))
} 'selection.drag svg=complex_document.svg tool=selection at=(36,36) by=(36,24) k=1 read=document expected=selection.drag.expected.json'
Test-Case 'is: a key or panel step is refused by name' {
    $k = [ordered]@{ kind = 'key'; chord = 'Ctrl+Z' }
    Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, $k, $sRead)))
} "REFUSED: step 3 kind 'key': this driver delivers only press, move, release, double_click"
# §333 node 6: KEY steps, the key corpus's chord form ({"key": "Z", "ctrl": true}),
# delivered AFTER the gesture by send_hand.ps1's key injector.
Test-Case 'is: a key step after the gesture is accepted and carried' {
    $k = [ordered]@{ key = 'Delete' }
    Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, $k, $sRead)))
} 'selection.drag svg=complex_document.svg tool=selection at=(36,36) by=(36,24) k=1 read=document expected=selection.drag.expected.json keys=Delete'
Test-Case 'is: a chord carries its modifiers in order, and two keys are both carried' {
    $k1 = [ordered]@{ key = 'Delete' }
    $k2 = [ordered]@{ key = 'Z'; ctrl = $true; shift = $true }
    Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, $k1, $k2, $sRead)))
} 'selection.drag svg=complex_document.svg tool=selection at=(36,36) by=(36,24) k=1 read=document expected=selection.drag.expected.json keys=Delete;ctrl+shift+Z'
Test-Case 'is: a key with meta is refused, as level 1 refuses it' {
    $k = [ordered]@{ key = 'Z'; meta = $true }
    Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, $k, $sRead)))
} 'REFUSED: step 3 key Z carries meta: level 1 refuses meta, and so does this driver'
Test-Case 'is: a key step BEFORE the gesture ends is refused by name: the driver cannot interleave' {
    $k = [ordered]@{ key = 'Delete' }
    Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $k, $sMove, $sRelease, $sRead)))
} 'REFUSED: step 1 key Delete comes before the gesture ends: send_hand.ps1 delivers keys only after the release'
Test-Case 'is: a key the injector has no virtual key for is refused by name' {
    $k = [ordered]@{ key = 'F13' }
    Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, $k, $sRead)))
} 'REFUSED: step 3 key F13: the key injector has no virtual key for it'
Test-Case 'is: an arrow key step (the nudge, jas #627) is accepted and carried with its modifier' {
    $k1 = [ordered]@{ key = 'ArrowRight' }
    $k2 = [ordered]@{ key = 'ArrowDown'; shift = $true }
    Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, $k1, $k2, $sRead)))
} 'selection.drag svg=complex_document.svg tool=selection at=(36,36) by=(36,24) k=1 read=document expected=selection.drag.expected.json keys=ArrowRight;shift+ArrowDown'
Test-Case 'is: an arrow name is case-exact, as every other key name is' {
    $k = [ordered]@{ key = 'arrowright' }
    Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, $k, $sRead)))
} 'REFUSED: step 3 key arrowright: the key injector has no virtual key for it'
# The ONE table the reader admits by and send_hand.ps1 injects by: a name the
# reader admits must be a name the injector can send, so both read it here.
Test-Case 'vk: the four arrows are VK_LEFT..VK_DOWN and EXTENDED (else Shift+arrow is the keypad)' {
    (@('ArrowLeft', 'ArrowUp', 'ArrowRight', 'ArrowDown') | ForEach-Object { $v = Get-SbKeyVk $_; '{0}=0x{1:X2}/{2}' -f $_, $v.Vk, $v.Extended }) -join ' '
} 'ArrowLeft=0x25/True ArrowUp=0x26/True ArrowRight=0x27/True ArrowDown=0x28/True'
Test-Case 'vk: the keys that were already sent keep their codes, not extended' {
    (@('Delete', 'Backspace', 'Enter', 'Escape', 'Tab', 'z', '7') | ForEach-Object { $v = Get-SbKeyVk $_; '{0}=0x{1:X2}/{2}' -f $_, $v.Vk, $v.Extended }) -join ' '
} 'Delete=0x2E/False Backspace=0x08/False Enter=0x0D/False Escape=0x1B/False Tab=0x09/False z=0x5A/False 7=0x37/False'
Test-Case 'vk: a name with no virtual key answers null, never a guess' {
    (@('F13', 'arrowright', 'Space', '') | ForEach-Object { if ($null -eq (Get-SbKeyVk $_)) { "$_=null" } else { "$_=MAPPED" } }) -join ' '
} 'F13=null arrowright=null Space=null =null'
Test-Case 'is: a key modifier that is not a boolean is refused' {
    $k = [ordered]@{ key = 'Z'; ctrl = 'yes' }
    Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, $k, $sRead)))
} 'REFUSED: step 3 key Z ctrl is not a boolean'
# jas section 373 (node 7): PANEL steps, {"panel", "widget", "event", "value"},
# delivered LAST by send_hand.ps1 through UI Automation (docs/TESTING.md
# section 6 orders pointer, key, panel).
$pAlign = [ordered]@{ panel = 'align_panel_content'; widget = 'align_left_button'; event = 'click' }
$pCommit = [ordered]@{ panel = 'magic_wand_panel_content'; widget = 'fill_tolerance'; event = 'commit'; value = '40' }
Test-Case 'is: a panel step after the gesture is accepted and carried' {
    Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, $pAlign, $sRead)))
} 'selection.drag svg=complex_document.svg tool=selection at=(36,36) by=(36,24) k=1 read=document expected=selection.drag.expected.json panels=align_panel_content/align_left_button:click'
Test-Case 'is: a key then two panel steps on one panel are all carried, in order' {
    $k = [ordered]@{ key = 'Delete' }
    $pSpacing = [ordered]@{ panel = 'align_panel_content'; widget = 'distribute_spacing_value'; event = 'commit'; value = '40' }
    Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, $k, $pAlign, $pSpacing, $sRead)))
} 'selection.drag svg=complex_document.svg tool=selection at=(36,36) by=(36,24) k=1 read=document expected=selection.drag.expected.json keys=Delete panels=align_panel_content/align_left_button:click;align_panel_content/distribute_spacing_value:commit=40'
# The window shows ONE panel, and the certificate opens it at launch
# (SB_PANEL, jas section 378): the script's panel is carried, and a script
# whose panel steps name two panels is refused by name.
Test-Case 'is: the panel the steps name is carried' {
    $s = Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, $pCommit, $sRead))
    "[$($s.Panel)]"
} '[magic_wand_panel_content]'
Test-Case 'is: a script with no panel step names no panel, and the shell keeps its default' {
    "[$((Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, $sRead))).Panel)]"
} '[]'
Test-Case 'is: panel steps on two panels are refused by name: the hand opens one panel' {
    Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, $pAlign, $pCommit, $sRead)))
} 'REFUSED: step 4 panel magic_wand_panel_content/fill_tolerance names a second panel (step 3 named align_panel_content): the hand opens one panel, through the pane''s selector'
Test-Case 'is: the panel steps cross -File as one base64 string that decodes to the steps' {
    $pSpacing = [ordered]@{ panel = 'align_panel_content'; widget = 'distribute_spacing_value'; event = 'commit'; value = '40' }
    $s = Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, $pAlign, $pSpacing, $sRead))
    $back = ConvertFrom-SbPanelText $s.PanelText
    "$($s.Panels) $(@($back).Count) $(@($back | ForEach-Object { "$($_.panel)|$($_.widget)|$($_.event)|$($_.value)" }) -join ';')"
} '2 2 align_panel_content|align_left_button|click|;align_panel_content|distribute_spacing_value|commit|40'
Test-Case 'is: a commit value with a quote and a semicolon survives the crossing' {
    $v = [ordered]@{ panel = 'p'; widget = 'w'; event = 'commit'; value = 'a"b;c' }
    (ConvertFrom-SbPanelText (Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, $v, $sRead))).PanelText).value
} 'a"b;c'
Test-Case 'is: a panel step BEFORE the gesture ends is refused by name' {
    Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $pAlign, $sMove, $sRelease, $sRead)))
} 'REFUSED: step 1 panel align_panel_content/align_left_button comes before the gesture ends: send_hand.ps1 delivers panel steps only after the release'
Test-Case 'is: a key right AFTER a panel step is refused by name: the focus a panel step leaves is not the canvas''s' {
    $k = [ordered]@{ key = 'Delete' }
    Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, $pAlign, $k, $sRead)))
} 'REFUSED: step 4 key Delete comes right after a panel, menu or dialog step, which may leave the keyboard focus off the canvas: send_hand.ps1 sends a key only after a gesture or another key'
Test-Case 'is: a late press with no release is refused by name' {
    Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, $pAlign, $sPress, $sRead)))
} 'REFUSED: the gesture that starts at step 4 is not one press, its moves, one release: step 5 is not a move or a release'
# NODE 29 (flask section 443): a CLICK after a panel or menu step, the shape the
# key-object scripts need (marquee, `align to key object`, click the key, Align).
# It rides the late list in script order and the hand delivers it there.
$cPress = [ordered]@{ kind = 'press'; x = 50; y = 34 }
$cRelease = [ordered]@{ kind = 'release'; x = 50; y = 34 }
$pKey = [ordered]@{ panel = 'align_panel_content'; widget = 'align_to_key_object_button'; event = 'click' }
Test-Case 'is: a late CLICK rides the late list in script order' {
    $s = Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, $pKey, $cPress, $cRelease, $pAlign, $sRead))
    "$(Show-SbScript $s) clicks=$($s.Clicks) panels=$($s.Panels)"
} 'selection.drag svg=complex_document.svg tool=selection at=(36,36) by=(36,24) k=1 read=document expected=selection.drag.expected.json panels=align_panel_content/align_to_key_object_button:click;click@(50,34);align_panel_content/align_left_button:click clicks=1 panels=2'
Test-Case 'is: a late click crosses -File with its point' {
    $s = Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, $pKey, $cPress, $cRelease, $pAlign, $sRead))
    @(ConvertFrom-SbPanelText $s.PanelText | ForEach-Object { if ($_.click) { "click($($_.x),$($_.y))" } else { $_.widget } }) -join ';'
} 'align_to_key_object_button;click(50,34);align_left_button'
Test-Case 'is: a late DRAG after a panel step rides the late list with every point of its path' {
    $m = [ordered]@{ kind = 'move'; x = 60; y = 40; dragging = $true }
    $r = [ordered]@{ kind = 'release'; x = 60; y = 40 }
    Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, $pKey, $cPress, $m, $r, $sRead)))
} 'selection.drag svg=complex_document.svg tool=selection at=(36,36) by=(36,24) k=1 read=document expected=selection.drag.expected.json panels=align_panel_content/align_to_key_object_button:click;drag@(50,34)(60,40)'
Test-Case 'is: a late press and release at different points is refused by name' {
    $r = [ordered]@{ kind = 'release'; x = 51; y = 34 }
    Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, $pKey, $cPress, $r, $sRead)))
} 'REFUSED: a press at (50,34) and a release at (51,34) with no move is a drag, not a click: a drag needs at least one move'
Test-Case 'is: a late click carrying shift is refused by name' {
    $p = [ordered]@{ kind = 'press'; x = 50; y = 34; shift = $true }
    $r = [ordered]@{ kind = 'release'; x = 50; y = 34; shift = $true }
    Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, $pKey, $p, $r, $sRead)))
} 'REFUSED: step 4 holds shift in a later gesture: send_hand.ps1 holds shift and alt only in the first one'
Test-Case 'is: a key after a late click rides the late list: the click put the focus on the canvas' {
    $k = [ordered]@{ key = 'Delete' }
    Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, $pKey, $cPress, $cRelease, $k, $sRead)))
} 'selection.drag svg=complex_document.svg tool=selection at=(36,36) by=(36,24) k=1 read=document expected=selection.drag.expected.json panels=align_panel_content/align_to_key_object_button:click;click@(50,34);key:Delete'

# ROW 518: A SCRIPT WHOSE GESTURES AND KEYS ALTERNATE (turn, move, turn again;
# drag one shape, drag another, undo). The first gesture and the keys right
# after it go as they always did; every later gesture and every key after one
# rides the late list, so the list stays the script's one order. A later
# gesture carries its own points, so its path need not be straight or evenly
# spaced. It holds no modifier, and its press is never sent inside the system
# double-click time (Get-SbTapGapMs), so two clicks stay two clicks.
$gPress = [ordered]@{ kind = 'press'; x = 110; y = 36 }
$dPress2 = [ordered]@{ kind = 'press'; x = 36; y = 36 }
$dRelease2 = [ordered]@{ kind = 'release'; x = 36; y = 36 }
$dDouble2 = [ordered]@{ kind = 'double_click'; x = 36; y = 36 }
$mGroup2 = [ordered]@{ menu = 'menu_group' }
$gMove1 = [ordered]@{ kind = 'move'; x = 102; y = 50; dragging = $true }
$gMove2 = [ordered]@{ kind = 'move'; x = 80; y = 56.5; dragging = $true }
$gRelease = [ordered]@{ kind = 'release'; x = 80; y = 56.5 }
$kR = [ordered]@{ key = 'r' }; $kV = [ordered]@{ key = 'v' }
$kUndo = [ordered]@{ key = 'Z'; ctrl = $true }
$g518c = 'selection.drag svg=complex_document.svg tool=selection at=(36,36) by=(0,0) k=0 read=document expected=selection.drag.expected.json'
$g518 = 'selection.drag svg=complex_document.svg tool=selection at=(36,36) by=(36,24) k=1 read=document expected=selection.drag.expected.json'
Test-Case 'alt: two drags and then a key are carried in the script''s order' {
    Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, $gPress, $gMove1, $gMove2, $gRelease, $kUndo, $sRead)))
} "$g518 panels=drag@(110,36)(102,50)(80,56.5);key:ctrl+Z"
Test-Case 'alt: gesture, key, gesture, key, gesture keeps its order: the first keys are keys, the rest are late' {
    Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, $kR, $gPress, $gMove1, $gMove2, $gRelease, $kV, $cPress, $cRelease, $kR, $kUndo, $sRead)))
} "$g518 keys=r panels=drag@(110,36)(102,50)(80,56.5);key:v;click@(50,34);key:r;key:ctrl+Z"
Test-Case 'alt: two clicks at one point with no double_click step are two clicks, the second one late' {
    Show-SbScript (Read-SbInputScript (New-SbScript @($dPress2, $dRelease2, $dPress2, $dRelease2, $sRead)))
} 'selection.drag svg=complex_document.svg tool=selection at=(36,36) by=(0,0) k=0 read=document expected=selection.drag.expected.json panels=click@(36,36)'
Test-Case 'alt: the late gestures and keys cross -File with their points and chords' {
    $s = Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, $gPress, $gMove1, $gMove2, $gRelease, $kUndo, $cPress, $cRelease, $sRead))
    @(ConvertFrom-SbPanelText $s.PanelText | ForEach-Object {
        if ($_.drag) { "drag($($_.x),$($_.y)) xs=$(@($_.xs) -join '/') ys=$(@($_.ys) -join '/')" }
        elseif ($_.click) { "click($($_.x),$($_.y))" } elseif ($_.key) { "key=$($_.key)" } else { 'OTHER' } }) -join ';'
} 'drag(110,36) xs=102/80 ys=50/56.5;key=ctrl+Z;click(50,34)'
Test-Case 'alt: a late drag of ONE move crosses -File with its one point' {
    $r = [ordered]@{ kind = 'release'; x = 102; y = 50 }
    $s = Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, $gPress, $gMove1, $r, $sRead))
    $d = @(ConvertFrom-SbPanelText $s.PanelText)
    "n=$($d.Count) k=$(@($d[0].xs).Count) to=($(@($d[0].xs)[0]),$(@($d[0].ys)[0]))"
} 'n=1 k=1 to=(102,50)'
Test-Case 'alt: a menu step then a drag then a key are carried in order, and each kind is counted' {
    $s = Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, $mGroup2, $gPress, $gMove1, $gMove2, $gRelease, $kUndo, $sRead))
    "$($s.PanelShow) menus=$($s.Menus) panels=$($s.Panels) clicks=$($s.Clicks) keys=$($s.Keys) late=$(@(ConvertFrom-SbPanelText $s.PanelText).Count)"
} 'menu:menu_group;drag@(110,36)(102,50)(80,56.5);key:ctrl+Z menus=1 panels=0 clicks=0 keys=0 late=3'
Test-Case 'alt: a dialog read counts every probing act before it, the late ones too' {
    $o = New-SbScript @($sPress, $sMove, $sRelease, $kR, $gPress, $gMove1, $gMove2, $gRelease, $kV, [ordered]@{ read = 'dialog' }, $sRead) | ConvertFrom-Json
    $o | Add-Member -NotePropertyName expected_dialog -NotePropertyValue $null
    $s = Read-SbInputScript ($o | ConvertTo-Json -Depth 8)
    if ($s.Refusal) { "REFUSED: $($s.Refusal)" } else { "reads-after=$(@($s.DialogReads) -join ',')" }
} 'reads-after=3'
Test-Case 'alt: a late paste key the shell may defer refuses a dialog read after it, by its own step' {
    $paste = [ordered]@{ key = 'V'; ctrl = $true }
    $o = New-SbScript @($sPress, $sMove, $sRelease, $cPress, $cRelease, $paste, [ordered]@{ read = 'dialog' }, $sRead) | ConvertFrom-Json
    $o | Add-Member -NotePropertyName expected_dialog -NotePropertyValue $null
    Show-SbScript (Read-SbInputScript ($o | ConvertTo-Json -Depth 8))
} 'REFUSED: step 6 read dialog comes after step 5 (key ctrl+V), which the shell may defer for the clipboard: this driver pairs dialog reads with probes by count, so it refuses that shape'
Test-Case 'alt: a key INSIDE a later gesture is refused by name' {
    Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, $gPress, $kV, $gMove1, $gMove2, $gRelease, $sRead)))
} 'REFUSED: the gesture that starts at step 3 is not one press, its moves, one release: step 4 is not a move or a release'
Test-Case 'alt: a later gesture the script never releases is refused by name' {
    Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, $sRead, $gPress, $gMove1)))
} 'REFUSED: the gesture that starts at step 4 is not one press, its moves, one release: the script ends before its release'
Test-Case 'alt: a move with no press after the first gesture is refused by name' {
    Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, $gMove1, $gRelease, $sRead)))
} 'REFUSED: the gesture that starts at step 3 is not one press, its moves, one release: step 3 is not a press'
Test-Case 'alt: a double_click in a later gesture is refused by name, never sent as a click' {
    $dbl = [ordered]@{ kind = 'double_click'; x = 50; y = 34 }
    Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, $kV, $cPress, $cRelease, $cPress, $cRelease, $dbl, $sRead)))
} 'REFUSED: the gesture that starts at step 8 is not one press, its moves, one release: step 8 is not a press'
Test-Case 'alt: a double_click after two plain gestures and a key is refused at its own step: the first gesture is not a double''s' {
    $dbl = [ordered]@{ kind = 'double_click'; x = 50; y = 34 }
    Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, $cPress, $cRelease, $kV, $cPress, $cRelease, $cPress, $cRelease, $dbl, $sRead)))
} 'REFUSED: the gesture that starts at step 10 is not one press, its moves, one release: step 10 is not a press'
Test-Case 'alt: a script that opens with a double_click and its click alternates too, after a key and after a menu step' {
    $open = @($dPress2, $dRelease2, $dPress2, $dRelease2, $dDouble2, $dPress2, $dRelease2)
    @((Show-SbScript (Read-SbInputScript (New-SbScript ($open + @($kV, $cPress, $cRelease, $sRead))))),
      (Show-SbScript (Read-SbInputScript (New-SbScript ($open + @($mGroup2, $cPress, $cRelease, $sRead)))))) -join ' | '
} "$g518c keys=v panels=click@(50,34) double=then-click | $g518c panels=menu:menu_group;click@(50,34) double=then-click"
Test-Case 'alt: the double and its click are one gesture and the next one is late, with no key between (row 534)' {
    $open = @($dPress2, $dRelease2, $dPress2, $dRelease2, $dDouble2, $dPress2, $dRelease2)
    @((Show-SbScript (Read-SbInputScript (New-SbScript ($open + @($cPress, $cRelease, $kV, $sRead))))),
      (Show-SbScript (Read-SbInputScript (New-SbScript ($open + @($sRead, $dPress2, $dRelease2, $sRead)))))) -join ' | '
} "$g518c panels=click@(50,34);key:v double=then-click | $g518c panels=click@(36,36) double=then-click"
Test-Case 'alt: a click elsewhere right after a double is a later click, not the double''s own (row 534)' {
    $open = @($dPress2, $dRelease2, $dPress2, $dRelease2, $dDouble2)
    $x = [ordered]@{ kind = 'press'; x = 36; y = 34 }; $xr = [ordered]@{ kind = 'release'; x = 36; y = 34 }
    @((Show-SbScript (Read-SbInputScript (New-SbScript ($open + @($cPress, $cRelease, $sRead))))),
      (Show-SbScript (Read-SbInputScript (New-SbScript ($open + @($x, $xr, $sRead)))))) -join ' | '
} "$g518c panels=click@(50,34) double=double | $g518c panels=click@(36,34) double=double"
Test-Case 'alt: a double_click that opens no script is still refused by its form (row 534)' {
    Show-SbScript (Read-SbInputScript (New-SbScript @($cPress, $cRelease, $dPress2, $dRelease2, $dPress2, $dRelease2, $dDouble2, $sRead)))
} 'REFUSED: a double_click is delivered only as press, release, press, release, double_click at one point, optionally followed by one click there'
Test-Case 'alt: a read between the double''s clicks does not end its gesture' {
    Show-SbScript (Read-SbInputScript (New-SbScript @($dPress2, $dRelease2, $sRead, $dPress2, $dRelease2, $dDouble2, $sRead)))
} "$g518c double=double"
Test-Case 'alt: a later release away from its last move is refused by name, along x or along y' {
    @(@(81, 56.5), @(80, 57) | ForEach-Object {
        $r = [ordered]@{ kind = 'release'; x = $_[0]; y = $_[1] }
        Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, $gPress, $gMove1, $gMove2, $r, $sRead)))
    }) -join ' | '
} 'REFUSED: release at (81,56.5) is not where the last move ended (80,56.5) | REFUSED: release at (80,57) is not where the last move ended (80,56.5)'
Test-Case 'alt: a later move to the point before it is refused by name: SendInput delivers no motion for it' {
    $still = [ordered]@{ kind = 'move'; x = 110; y = 36; dragging = $true }
    Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, $gPress, $still, $gMove2, $gRelease, $sRead)))
} 'REFUSED: step 4 moves to (110,36), where the pointer already is: send_hand.ps1 cannot deliver a move that does not move'
Test-Case 'alt: alt held in a later drag is refused by name, never dropped' {
    $m = [ordered]@{ kind = 'move'; x = 102; y = 50; dragging = $true; alt = $true }
    Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, $gPress, $m, $gMove2, $gRelease, $sRead)))
} 'REFUSED: step 4 holds alt in a later gesture: send_hand.ps1 holds shift and alt only in the first one'
Test-Case 'alt: ctrl, a mods list and a modifier that is not a boolean in a later gesture are refused as in the first' {
    $c = [ordered]@{ kind = 'move'; x = 102; y = 50; dragging = $true; ctrl = $true }
    $m = [ordered]@{ kind = 'press'; x = 110; y = 36; mods = @('shift') }
    $n = [ordered]@{ kind = 'release'; x = 80; y = 56.5; shift = 1 }
    @((Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, $gPress, $c, $gMove2, $gRelease, $sRead)))),
      (Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, $m, $gMove1, $gMove2, $gRelease, $sRead)))),
      (Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, $gPress, $gMove1, $gMove2, $n, $sRead))))) -join ' | '
} 'REFUSED: step 4 carries modifiers (ctrl): send_hand.ps1 injects none | REFUSED: step 3 carries modifiers (shift): send_hand.ps1 injects none | REFUSED: step 6 shift is not a boolean'
Test-Case 'alt: a late key with meta, and one with no virtual key, are refused as a first key is' {
    $k1 = [ordered]@{ key = 'Z'; meta = $true }; $k2 = [ordered]@{ key = 'F13' }
    @((Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, $cPress, $cRelease, $k1, $sRead)))),
      (Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, $cPress, $cRelease, $k2, $sRead))))) -join ' | '
} 'REFUSED: step 5 key Z carries meta: level 1 refuses meta, and so does this driver | REFUSED: step 5 key F13: the key injector has no virtual key for it'
# The wait before a later press: the system double-click time and a margin,
# less what has already passed since the button last came up, never negative.
Test-Case 'alt: the tap gap is what is left of the double-click time and its margin' {
    "$(Get-SbTapGapMs -SinceUpMs 0 -DoubleClickMs 500) $(Get-SbTapGapMs -SinceUpMs 400 -DoubleClickMs 500) $(Get-SbTapGapMs -SinceUpMs 650 -DoubleClickMs 500) $(Get-SbTapGapMs -SinceUpMs 9000 -DoubleClickMs 500)"
} '650 250 0 0'
# The drive check of a later gesture, over the shell's own POINTER rows (copied
# from the Windows box's log, 1.5x): the first gesture's, then the later one's.
$rowFirst = 'POINTER REAL press=1 move=1 release=1 double=0 dup-frames=0 raised=1 id=1 device=Mouse hit=PANEL tool=0 pointer=REAL doc=HELD loads(shell)=1 press@=(54.0,54.0) release@=(108.0,90.0) selected=1 surface=2379x1333 scale=1.5 ui-tid=2'
$rowDrag = 'POINTER REAL press=1 move=2 release=1 double=0 dup-frames=0 raised=2 id=1 device=Mouse hit=PANEL tool=0 pointer=REAL doc=HELD loads(shell)=1 press@=(225.0,150.0) release@=(345.0,150.0) selected=0 surface=2379x1333 scale=1.5 ui-tid=2'
$rowClick = 'POINTER REAL press=1 move=0 release=1 double=0 dup-frames=0 raised=0 id=1 device=Mouse hit=PANEL tool=0 pointer=REAL doc=HELD loads(shell)=1 press@=(75.0,51.0) release@=(75.0,51.0) selected=1 surface=2379x1333 scale=1.5 ui-tid=2'
$lateDrag = [pscustomobject]@{ drag = $true; x = 150; y = 100; xs = @(190, 230); ys = @(130, 100) }
$lateClick = [pscustomobject]@{ click = $true; x = 50; y = 34 }
function Show-SbLateRow($Row, $Step) { $w = Test-SbLateGestureRow -First $rowFirst -Row $Row -Step $Step -DocX 36 -DocY 36; if ($null -eq $w) { 'PASS' } else { $w } }
Test-Case 'alt row: a drag''s row with its moves, its place and its travel passes, and so does a click''s' {
    "$(Show-SbLateRow $rowDrag $lateDrag) $(Show-SbLateRow $rowClick $lateClick)"
} 'PASS PASS'
Test-Case 'alt row: a move too many, a press elsewhere, a travel too short are each named' {
    @((Show-SbLateRow ($rowDrag -replace ' move=2 ', ' move=3 ') $lateDrag),
      (Show-SbLateRow ($rowDrag.Replace('press@=(225.0,150.0) release@=(345.0,150.0)', 'press@=(240.0,150.0) release@=(360.0,150.0)')) $lateDrag),
      (Show-SbLateRow ($rowDrag.Replace('release@=(345.0,150.0)', 'release@=(345.0,135.0)')) $lateDrag)) -join ' | '
} 'move=3 offset=(114,64) by=(80,0) double=0 want move=2 offset=(114,64) by=(80,0) double=0 | move=2 offset=(124,64) by=(80,0) double=0 want move=2 offset=(114,64) by=(80,0) double=0 | move=2 offset=(114,64) by=(80,-10) double=0 want move=2 offset=(114,64) by=(80,0) double=0'
Test-Case 'alt row: a press elsewhere along y alone, and a travel short along x alone, are each named' {
    @((Show-SbLateRow ($rowDrag.Replace('press@=(225.0,150.0) release@=(345.0,150.0)', 'press@=(225.0,165.0) release@=(345.0,165.0)')) $lateDrag),
      (Show-SbLateRow ($rowDrag.Replace('release@=(345.0,150.0)', 'release@=(330.0,150.0)')) $lateDrag)) -join ' | '
} 'move=2 offset=(114,74) by=(80,0) double=0 want move=2 offset=(114,64) by=(80,0) double=0 | move=2 offset=(114,64) by=(70,0) double=0 want move=2 offset=(114,64) by=(80,0) double=0'
Test-Case 'alt row: a later click that moved, or that the shell took as a double, is named' {
    @((Show-SbLateRow ($rowClick -replace ' move=0 ', ' move=1 ') $lateClick),
      (Show-SbLateRow ($rowClick -replace ' double=0 ', ' double=1 ') $lateClick)) -join ' | '
} 'move=1 offset=(14,-2) by=(0,0) double=0 want move=0 offset=(14,-2) by=(0,0) double=0 | move=0 offset=(14,-2) by=(0,0) double=1 want move=0 offset=(14,-2) by=(0,0) double=0'
Test-Case 'alt row: one device pixel of rounding passes and two do not' {
    @((Show-SbLateRow ($rowDrag.Replace('press@=(225.0,150.0)', 'press@=(226.0,150.0)')) $lateDrag),
      (Show-SbLateRow ($rowDrag.Replace('press@=(225.0,150.0)', 'press@=(227.0,150.0)')) $lateDrag).Split(' ')[1]) -join ' '
} 'PASS offset=(115.33,64)'
Test-Case 'alt row: a row with no readable point is named, never a pass' {
    Show-SbLateRow ($rowDrag.Replace('press@=(225.0,150.0) ', '')) $lateDrag
} 'the POINTER row carries no readable press@, release@ or scale'
Test-Case 'alt: the two scripts this form was built for read whole' {
    $root = Split-Path (Split-Path $PSScriptRoot -Parent) -Parent
    @('rotate.turn_move_turn', 'selection.drag_two_shapes_then_undo' | ForEach-Object {
        $s = Read-SbInputScript ([System.IO.File]::ReadAllText((Join-Path $root "test_fixtures\input_scripts\$_.json"), [System.Text.Encoding]::UTF8))
        if ($null -ne $s.Refusal) { "$_ REFUSED: $($s.Refusal)" } else { "$_ k=$($s.Moves) keys=$($s.KeyText) late=$($s.PanelShow)" }
    }) -join ' | '
} 'rotate.turn_move_turn k=0 keys=r late=drag@(180,126)(172,146)(150,156);key:v;drag@(150,126)(180,126)(210,126);key:r;drag@(240,126)(232,146)(210,156) | selection.drag_two_shapes_then_undo k=2 keys= late=drag@(110,36)(110,46)(110,56);key:ctrl+Z'
Test-Case 'is: the two key-object corpus scripts read, one late click each' {
    $root = Split-Path (Split-Path $PSScriptRoot -Parent) -Parent
    @('align.left_to_key_object', 'distribute.horizontal_spacing_key_object' | ForEach-Object {
        $s = Read-SbInputScript ([System.IO.File]::ReadAllText((Join-Path $root "test_fixtures\input_scripts\$_.json"), [System.Text.Encoding]::UTF8))
        if ($null -ne $s.Refusal) { "$_ REFUSED: $($s.Refusal)" } else { "$_ clicks=$($s.Clicks) late=$($s.PanelShow)" }
    }) -join ' | '
} 'align.left_to_key_object clicks=1 late=align_panel_content/align_to_key_object_button:click;click@(50,34);align_panel_content/align_left_button:click | distribute.horizontal_spacing_key_object clicks=1 late=align_panel_content/align_to_key_object_button:click;click@(50,34);align_panel_content/distribute_spacing_value:commit=10;align_panel_content/distribute_horizontal_spacing_button:click'
Test-Case 'is: a panel step with an event other than click or commit is refused' {
    $p = [ordered]@{ panel = 'align_panel_content'; widget = 'align_left_button'; event = 'toggle' }
    Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, $p, $sRead)))
} "REFUSED: step 3 panel align_panel_content/align_left_button event 'toggle': this driver delivers click and commit"
Test-Case 'is: a commit with no value is refused, never committed empty' {
    $p = [ordered]@{ panel = 'magic_wand_panel_content'; widget = 'fill_tolerance'; event = 'commit' }
    Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, $p, $sRead)))
} 'REFUSED: step 3 panel magic_wand_panel_content/fill_tolerance commit carries no string value'
Test-Case 'is: a click that carries a value is refused, never dropped' {
    $p = [ordered]@{ panel = 'align_panel_content'; widget = 'align_left_button'; event = 'click'; value = '1' }
    Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, $p, $sRead)))
} 'REFUSED: step 3 panel align_panel_content/align_left_button click carries a value: only a commit has one'
Test-Case 'is: a panel step that names no widget is refused' {
    $p = [ordered]@{ panel = 'align_panel_content'; widget = ''; event = 'click' }
    Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, $p, $sRead)))
} 'REFUSED: step 3 panel step names no panel or no widget'
# jas sections 389/392 (node 13): MENU steps, {"menu": "<node id>"}, after the
# pointer and key steps and in script order with any panel steps
# (docs/TESTING.md section 6). The hand runs each through the WinUI menubar by
# UI Automation.
$mGroup = [ordered]@{ menu = 'menu_group' }
Test-Case 'is: a menu step after the gesture is accepted and carried' {
    Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, $mGroup, $sRead)))
} 'selection.drag svg=complex_document.svg tool=selection at=(36,36) by=(36,24) k=1 read=document expected=selection.drag.expected.json panels=menu:menu_group'
Test-Case 'is: menu and panel steps keep their script order, and each kind is counted' {
    $s = Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, $mGroup, $pAlign, $sRead))
    "$($s.Menus) $($s.Panels) $($s.PanelShow) [$($s.Panel)]"
} '1 1 menu:menu_group;align_panel_content/align_left_button:click [align_panel_content]'
Test-Case 'is: a menu step crosses -File in the same string as the panel steps' {
    $s = Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, $pAlign, $mGroup, $sRead))
    @(ConvertFrom-SbPanelText $s.PanelText | ForEach-Object { if ($_.menu) { "menu=$($_.menu)" } else { "panel=$($_.panel)" } }) -join ';'
} 'panel=align_panel_content;menu=menu_group'
Test-Case 'is: a menu step BEFORE the gesture ends is refused by name' {
    Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $mGroup, $sMove, $sRelease, $sRead)))
} 'REFUSED: step 1 menu menu_group comes before the gesture ends: send_hand.ps1 delivers menu steps only after the release'
Test-Case 'is: a key right AFTER a menu step is refused by name' {
    $k = [ordered]@{ key = 'Delete' }
    Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, $mGroup, $k, $sRead)))
} 'REFUSED: step 4 key Delete comes right after a panel, menu or dialog step, which may leave the keyboard focus off the canvas: send_hand.ps1 sends a key only after a gesture or another key'
Test-Case 'is: a press after a menu step that is never released is refused by name' {
    Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, $mGroup, $sPress, $sRead)))
} 'REFUSED: the gesture that starts at step 4 is not one press, its moves, one release: step 5 is not a move or a release'
Test-Case 'is: a menu step that names no item is refused' {
    Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, [ordered]@{ menu = '' }, $sRead)))
} 'REFUSED: step 3 menu step names no item'

# What the hand does with what UI Automation found for one menu step, after
# opening each top menu in turn. The fixture rows are the shapes measured on
# the box: a top item is a MenuBarItem exposing [Invoke, ExpandCollapse,
# ScrollItem]; a flyout item a MenuFlyoutItem exposing Invoke.
function Show-SbMenu($a) { if ($null -ne $a.Refusal) { "REFUSED: $($a.Refusal)" } else { $a.Action } }
Test-Case 'mi: an enabled item found once is Invoked' {
    Show-SbMenu (Select-SbMenuItem -Item 'menu_group' -Found 1 -Enabled $true -Patterns @('InvokePatternIdentifiers.Pattern'))
} 'Invoke'
Test-Case 'mi: an item no menu holds is refused by name' {
    Show-SbMenu (Select-SbMenuItem -Item 'menu_grup' -Found 0 -Enabled $false -Patterns @())
} "REFUSED: menu item 'menu_grup' is not found in any menu of the menubar: no item has that AutomationId"
Test-Case 'mi: an item found twice is refused, never guessed between' {
    Show-SbMenu (Select-SbMenuItem -Item 'menu_group' -Found 2 -Enabled $true -Patterns @('InvokePatternIdentifiers.Pattern'))
} "REFUSED: menu item 'menu_group' is found 2 times: this driver will not guess which one a person meant"
Test-Case 'mi: a disabled item is refused: a person cannot choose it either' {
    Show-SbMenu (Select-SbMenuItem -Item 'menu_group' -Found 1 -Enabled $false -Patterns @('InvokePatternIdentifiers.Pattern'))
} "REFUSED: menu item 'menu_group' is disabled: a person cannot choose it"
Test-Case 'mi: an item with no Invoke pattern is refused' {
    Show-SbMenu (Select-SbMenuItem -Item 'menu_group' -Found 1 -Enabled $true -Patterns @('ScrollItemPatternIdentifiers.Pattern'))
} "REFUSED: menu item 'menu_group' has no Invoke pattern: it has [ScrollItem]"

# What send_hand.ps1 does with the elements UI Automation found. Each fixture's
# pattern list is a ROW MEASURED ON THE BOX (2026-10-17, the align panel with
# nothing selected): align_left_button is a Button exposing
# [InvokePatternIdentifiers.Pattern, ScrollItemPatternIdentifiers.Pattern],
# disabled; distribute_spacing_value a TextBox exposing
# [ValuePatternIdentifiers.Pattern, TextPatternIdentifiers.Pattern,
# ScrollItemPatternIdentifiers.Pattern]; and (2026-10-17, the stroke panel)
# stk_dashed a CheckBox exposing [TogglePatternIdentifiers.Pattern,
# ScrollItemPatternIdentifiers.Pattern]. A SelectionItem control was not
# measured; its row uses the same programmatic-name form.
$uiaButton = @('InvokePatternIdentifiers.Pattern', 'ScrollItemPatternIdentifiers.Pattern')
$uiaTextBox = @('ValuePatternIdentifiers.Pattern', 'TextPatternIdentifiers.Pattern', 'ScrollItemPatternIdentifiers.Pattern')
$uiaCheckBox = @('TogglePatternIdentifiers.Pattern', 'ScrollItemPatternIdentifiers.Pattern')
function Show-SbPanelAction($a) { if ($null -ne $a.Refusal) { "REFUSED: $($a.Refusal)" } else { $a.Action } }
Test-Case 'pa: an enabled button is clicked through Invoke' {
    Show-SbPanelAction (Select-SbPanelAction -Panel 'align_panel_content' -Widget 'align_left_button' -Event 'click' -PanelCount 1 -WidgetCount 1 -Enabled $true -ControlType 'ControlType.Button' -Patterns $uiaButton)
} 'Invoke'
Test-Case 'pa: a text box is committed through Value' {
    Show-SbPanelAction (Select-SbPanelAction -Panel 'align_panel_content' -Widget 'distribute_spacing_value' -Event 'commit' -PanelCount 1 -WidgetCount 1 -Enabled $true -ControlType 'ControlType.Edit' -Patterns $uiaTextBox)
} 'Value'
# NODE 31 (flask section 445): an EDITABLE combo (grad_angle_combo, measured on
# the Windows box: Selection, Value, ExpandCollapse, ScrollItem, ItemContainer) was taken
# through Value, and SetValue on a text that names an item selects nothing, so
# the shell's SelectionChanged never ran. Its items are plain text (PaneView
# keeps text items for an editable box), so it is chosen by NAME.
$uiaEditCombo = @('SelectionPatternIdentifiers.Pattern', 'ValuePatternIdentifiers.Pattern', 'ExpandCollapsePatternIdentifiers.Pattern', 'ScrollItemPatternIdentifiers.Pattern', 'ItemContainerPatternIdentifiers.Pattern')
Test-Case 'pa: an editable combo is committed by choosing its item by name' {
    Show-SbPanelAction (Select-SbPanelAction -Panel 'gradient_panel_content' -Widget 'grad_angle_combo' -Event 'commit' -PanelCount 1 -WidgetCount 1 -Enabled $true -ControlType 'ControlType.ComboBox' -Patterns $uiaEditCombo)
} 'ChooseByName'
Test-Case 'pa: CONTROL -- an edit box that also exposes Selection is still committed through Value' {
    Show-SbPanelAction (Select-SbPanelAction -Panel 'p' -Widget 'w' -Event 'commit' -PanelCount 1 -WidgetCount 1 -Enabled $true -ControlType 'ControlType.Edit' -Patterns $uiaEditCombo)
} 'Value'
Test-Case 'pa: a toggle is clicked through Toggle, a selection item through Select' {
    $t = Select-SbPanelAction -Panel 'stroke_panel_content' -Widget 'stk_dashed' -Event 'click' -PanelCount 1 -WidgetCount 1 -Enabled $true -ControlType 'ControlType.CheckBox' -Patterns $uiaCheckBox
    $r = Select-SbPanelAction -Panel 'p' -Widget 'r' -Event 'click' -PanelCount 1 -WidgetCount 1 -Enabled $true -ControlType 'ControlType.RadioButton' -Patterns @('SelectionItemPatternIdentifiers.Pattern')
    "$(Show-SbPanelAction $t) $(Show-SbPanelAction $r)"
} 'Toggle SelectionItem'
Test-Case 'pa: a misspelt widget id is refused as not found' {
    Show-SbPanelAction (Select-SbPanelAction -Panel 'align_panel_content' -Widget 'align_lefft_button' -Event 'click' -PanelCount 1 -WidgetCount 0 -Enabled $false -ControlType '' -Patterns @())
} "REFUSED: widget 'align_lefft_button' is not found in panel 'align_panel_content': no element there has that AutomationId"
Test-Case 'pa: a widget id found twice is refused, never guessed between' {
    Show-SbPanelAction (Select-SbPanelAction -Panel 'align_panel_content' -Widget 'align_left_button' -Event 'click' -PanelCount 1 -WidgetCount 2 -Enabled $true -ControlType 'ControlType.Button' -Patterns $uiaButton)
} "REFUSED: widget 'align_left_button' is found 2 times in panel 'align_panel_content': this driver will not guess which one a person meant"
Test-Case 'pa: a panel that is not shown is refused as not found' {
    Show-SbPanelAction (Select-SbPanelAction -Panel 'magic_wand_panel_content' -Widget 'fill_tolerance' -Event 'commit' -PanelCount 0 -WidgetCount 0 -Enabled $false -ControlType '' -Patterns @())
} "REFUSED: panel 'magic_wand_panel_content' is not found: no element has that AutomationId (is it the panel the window shows?)"
Test-Case 'pa: a panel id found twice is refused' {
    Show-SbPanelAction (Select-SbPanelAction -Panel 'align_panel_content' -Widget 'align_left_button' -Event 'click' -PanelCount 2 -WidgetCount 1 -Enabled $true -ControlType 'ControlType.Button' -Patterns $uiaButton)
} "REFUSED: panel 'align_panel_content' is found 2 times: this driver will not guess which one a person meant"
Test-Case 'pa: a disabled control is refused: a person cannot click it either' {
    Show-SbPanelAction (Select-SbPanelAction -Panel 'align_panel_content' -Widget 'align_left_button' -Event 'click' -PanelCount 1 -WidgetCount 1 -Enabled $false -ControlType 'ControlType.Button' -Patterns $uiaButton)
} "REFUSED: widget 'align_left_button' (ControlType.Button) is disabled: a person cannot click it"
Test-Case 'pa: a click on a text box is refused: it has no pattern for a click' {
    Show-SbPanelAction (Select-SbPanelAction -Panel 'align_panel_content' -Widget 'distribute_spacing_value' -Event 'click' -PanelCount 1 -WidgetCount 1 -Enabled $true -ControlType 'ControlType.Edit' -Patterns $uiaTextBox)
} "REFUSED: widget 'distribute_spacing_value' (ControlType.Edit) has no Invoke, Toggle or SelectionItem pattern for a click: it has [Value, Text, ScrollItem]"
Test-Case 'pa: a commit on a button is refused: it has no Value pattern' {
    Show-SbPanelAction (Select-SbPanelAction -Panel 'align_panel_content' -Widget 'align_left_button' -Event 'commit' -PanelCount 1 -WidgetCount 1 -Enabled $true -ControlType 'ControlType.Button' -Patterns $uiaButton)
} "REFUSED: widget 'align_left_button' (ControlType.Button) has no Value pattern for a commit: it has [Invoke, ScrollItem]"
# jas section 381 (node 10): a SELECT commit. A WinUI ComboBox has no Value
# pattern: measured on the box (2026-10-17, the stroke panel), stk_profile
# and both arrowhead selects are each a ComboBox exposing
# [SelectionPatternIdentifiers.Pattern, ExpandCollapsePatternIdentifiers.Pattern,
# ScrollItemPatternIdentifiers.Pattern, ItemContainerPatternIdentifiers.Pattern].
# A commit on one is a CHOOSE: expand it, select the item whose AutomationId
# is the OPTION'S VALUE (the shell sets it), never its label.
$uiaComboBox = @('SelectionPatternIdentifiers.Pattern', 'ExpandCollapsePatternIdentifiers.Pattern', 'ScrollItemPatternIdentifiers.Pattern', 'ItemContainerPatternIdentifiers.Pattern')
Test-Case 'pa: a commit on a select (ComboBox) is a Choose, by the option value' {
    Show-SbPanelAction (Select-SbPanelAction -Panel 'opacity_panel_content' -Widget 'op_mode' -Event 'commit' -PanelCount 1 -WidgetCount 1 -Enabled $true -ControlType 'ControlType.ComboBox' -Patterns $uiaComboBox)
} 'Choose'
Test-Case 'pa: a click on a select is refused: a person picks from it with a commit' {
    Show-SbPanelAction (Select-SbPanelAction -Panel 'opacity_panel_content' -Widget 'op_mode' -Event 'click' -PanelCount 1 -WidgetCount 1 -Enabled $true -ControlType 'ControlType.ComboBox' -Patterns $uiaComboBox)
} "REFUSED: widget 'op_mode' (ControlType.ComboBox) has no Invoke, Toggle or SelectionItem pattern for a click: it has [Selection, ExpandCollapse, ScrollItem, ItemContainer]"
function Show-SbChoice($a) { if ($null -ne $a.Refusal) { "REFUSED: $($a.Refusal)" } else { $a.Action } }
# The item row MEASURED on the box (2026-10-17, op_mode's `multiply` once the
# list was open): [SelectionItemPatternIdentifiers.Pattern,
# ScrollItemPatternIdentifiers.Pattern, VirtualizedItemPatternIdentifiers.Pattern].
$uiaComboItem = @('SelectionItemPatternIdentifiers.Pattern', 'ScrollItemPatternIdentifiers.Pattern', 'VirtualizedItemPatternIdentifiers.Pattern')
# NODE 32 (flask section 451): a value no item names is TYPED into the combo's
# own text box (its template's EditableText) and committed by Enter, which is
# the combo's TextSubmitted, the path a person's typing takes. Measured: the
# combo's own Value reads '' while EditableText holds the shown text, so a
# SetValue on the combo reaches nothing.
Test-Case 'ci: an editable combo value that no item names is typed' {
    Show-SbChoice (Select-SbChoiceItem -Widget 'grad_stop_location_combo' -Value '30' -ItemCount 0 -Patterns @() -By 'name')
} 'Type'
Test-Case 'ci: CONTROL -- a select (by id) value no item carries is still refused by name' {
    Show-SbChoice (Select-SbChoiceItem -Widget 'op_mode' -Value 'mulitply' -ItemCount 0 -Patterns @())
} "REFUSED: value 'mulitply' is not an option of widget 'op_mode': no item in its list has that AutomationId"
Test-Case 'ci: an item chosen by name, found once, is selected' {
    Show-SbChoice (Select-SbChoiceItem -Widget 'grad_angle_combo' -Value '45' -ItemCount 1 -Patterns @('SelectionItemPatternIdentifiers.Pattern') -By 'name')
} 'Select'
Test-Case 'ch: the one item whose AutomationId is the value is selected' {
    Show-SbChoice (Select-SbChoiceItem -Widget 'op_mode' -Value 'multiply' -ItemCount 1 -Patterns $uiaComboItem)
} 'Select'
Test-Case 'ch: a value the list does not hold is refused by name' {
    Show-SbChoice (Select-SbChoiceItem -Widget 'op_mode' -Value 'mulitply' -ItemCount 0 -Patterns @())
} "REFUSED: value 'mulitply' is not an option of widget 'op_mode': no item in its list has that AutomationId"
Test-Case 'ch: a LABEL is refused as not an option: the value is the option''s value, never its label' {
    Show-SbChoice (Select-SbChoiceItem -Widget 'op_mode' -Value 'Multiply' -ItemCount 0 -Patterns @())
} "REFUSED: value 'Multiply' is not an option of widget 'op_mode': no item in its list has that AutomationId"
Test-Case 'ch: a value two items carry is refused, never guessed between' {
    Show-SbChoice (Select-SbChoiceItem -Widget 'op_mode' -Value 'multiply' -ItemCount 2 -Patterns @('SelectionItemPatternIdentifiers.Pattern'))
} "REFUSED: value 'multiply' is carried by 2 items of widget 'op_mode': this driver will not guess which one a person meant"
Test-Case 'ch: an item with no SelectionItem pattern is refused' {
    Show-SbChoice (Select-SbChoiceItem -Widget 'op_mode' -Value 'multiply' -ItemCount 1 -Patterns @('ScrollItemPatternIdentifiers.Pattern'))
} "REFUSED: the item 'multiply' of widget 'op_mode' has no SelectionItem pattern: it has [ScrollItem]"
# jas section 383 (node 11): the hand OPENS the script's panel the way a person
# does, by choosing it in the pane's selector, instead of SB_PANEL at launch.
# Measured on the box (2026-10-17): PanePicker is a ComboBox exposing
# [Selection, ExpandCollapse, ScrollItem, ItemContainer]; open, its 16 items
# each expose [SelectionItem, ScrollItem, VirtualizedItem], and the shell now
# gives each the panel CONTENT id as its AutomationId.
function Show-SbPanelOpen($a) { if ($null -ne $a.Refusal) { "REFUSED: $($a.Refusal)" } else { $a.Action } }
Test-Case 'po: a panel already shown is not opened again' {
    Show-SbPanelOpen (Select-SbPanelOpen -Panel 'align_panel_content' -PanelCount 1 -PickerCount 1 -PickerPatterns $uiaComboBox)
} 'Shown'
Test-Case 'po: a panel not shown is chosen in the pane selector' {
    Show-SbPanelOpen (Select-SbPanelOpen -Panel 'stroke_panel_content' -PanelCount 0 -PickerCount 1 -PickerPatterns $uiaComboBox)
} 'Choose'
Test-Case 'po: a panel not shown with no selector to open it is refused by name' {
    Show-SbPanelOpen (Select-SbPanelOpen -Panel 'stroke_panel_content' -PanelCount 0 -PickerCount 0 -PickerPatterns @())
} "REFUSED: panel 'stroke_panel_content' is not shown, and no PanePicker is found to open it"
Test-Case 'po: two selectors are refused, never guessed between' {
    Show-SbPanelOpen (Select-SbPanelOpen -Panel 'stroke_panel_content' -PanelCount 0 -PickerCount 2 -PickerPatterns $uiaComboBox)
} "REFUSED: panel 'stroke_panel_content' is not shown, and PanePicker is found 2 times: this driver will not guess which one a person meant"
Test-Case 'po: a selector a person cannot open and choose from is refused' {
    Show-SbPanelOpen (Select-SbPanelOpen -Panel 'stroke_panel_content' -PanelCount 0 -PickerCount 1 -PickerPatterns @('ScrollItemPatternIdentifiers.Pattern'))
} "REFUSED: panel 'stroke_panel_content' is not shown, and PanePicker has no ExpandCollapse and Selection patterns to choose it: it has [ScrollItem]"
Test-Case 'po: a panel shown twice is refused, never guessed between' {
    Show-SbPanelOpen (Select-SbPanelOpen -Panel 'align_panel_content' -PanelCount 2 -PickerCount 1 -PickerPatterns $uiaComboBox)
} "REFUSED: panel 'align_panel_content' is found 2 times: this driver will not guess which one a person meant"
# ROW 585: one element listed twice is one element, and two are two.
function New-SbFakeElement([string]$Name, [int[]]$Id) {
    $e = [pscustomobject]@{ Name = $Name; Id = $Id }
    $e | Add-Member -MemberType ScriptMethod -Name GetRuntimeId -Value { if ($null -eq $this.Id) { throw 'the element is gone' }; $this.Id }
    $e
}
Test-Case 'row 585: one element a search lists twice is counted once, and two of one name are two' {
    $one = New-SbFakeElement 'stroke' @(42, 7, 4, 227); $again = New-SbFakeElement 'stroke' @(42, 7, 4, 227)
    $other = New-SbFakeElement 'stroke' @(42, 7, 4, 228); $gone = New-SbFakeElement 'gone' $null
    $n = { param($list) $r = @(Select-SbDistinctElement $list); "$($r.Count)[$(@($r | ForEach-Object { $_.GetRuntimeId() -join '.' }) -join ' ')]" }
    "twice=$(& $n @($one, $again)) two=$(& $n @($other, $one, $again)) one=$(& $n @($one)) none=$(& $n @()) gone=$(& $n @($gone, $one))"
} 'twice=1[42.7.4.227] two=2[42.7.4.228 42.7.4.227] one=1[42.7.4.227] none=0[] gone=1[42.7.4.227]'
Test-Case 'row 585: every search of send_hand goes through the one that counts elements' {
    $errs = $null
    $ast = [System.Management.Automation.Language.Parser]::ParseFile((Join-Path $PSScriptRoot 'send_hand.ps1'), [ref]$null, [ref]$errs)
    $calls = @($ast.FindAll({ param($n) $n -is [System.Management.Automation.Language.InvokeMemberExpressionAst] -and "$($n.Member)" -eq 'FindAll' }, $true))
    $in = @($calls | ForEach-Object { $p = $_.Parent; while ($null -ne $p -and $p -isnot [System.Management.Automation.Language.FunctionDefinitionAst]) { $p = $p.Parent }; if ($null -eq $p) { '(none)' } else { $p.Name } }) -join ','
    $uses = @($ast.FindAll({ param($n) $n -is [System.Management.Automation.Language.CommandAst] -and $n.GetCommandName() -in 'Find-SbAll', 'Find-SbById' }, $true)).Count
    "parse-errors=$(@($errs).Count) FindAll-in=$in searches-at-least-15=$($uses -ge 15)"
} 'parse-errors=0 FindAll-in=Find-SbAll searches-at-least-15=True'
Test-Case 'po: a panel the selector does not list is refused by name' {
    Show-SbChoice (Select-SbChoiceItem -Widget 'PanePicker' -Value 'strok_panel_content' -ItemCount 0 -Patterns @())
} "REFUSED: value 'strok_panel_content' is not an option of widget 'PanePicker': no item in its list has that AutomationId"
Test-Case 'is: a named tool passes through, for the shell to resolve against the core (SB_TOOL by name)' {
    Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, $sRead) -Tool 'rect'))
} 'selection.drag svg=complex_document.svg tool=rect at=(36,36) by=(36,24) k=1 read=document expected=selection.drag.expected.json'
Test-Case 'is: a script that names no tool is refused, never defaulted to selection' {
    Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, $sRead) -Tool ''))
} "REFUSED: the script names no tool"
Test-Case 'is: a non-empty app_state is refused, never ignored' {
    Show-SbScript (Read-SbInputScript (New-SbScript @($sPress, $sMove, $sRelease, $sRead) -AppState @{ fill_color = '#ff0000' }))
} "REFUSED: app_state.fill_color is not a ruled form: seed a panel's declared state as app_state.panels.<content id>.<key>"
Test-Case 'is: a script that does not parse is refused' {
    Show-SbScript (Read-SbInputScript '{not json')
} 'REFUSED: the script does not parse'

Test-Case 'rb: equal bytes PASS, with the count' {
    Compare-SbReadBack -Got '{"a":1.0}' -Want '{"a":1.0}'
} 'PASS(bytes=9)'
Test-Case 'rb: 1.0 against 1 is a FAIL at the byte, never a numeric equality' {
    Compare-SbReadBack -Got '{"a":1}' -Want '{"a":1.0}'
} 'FAIL(at byte 6 of got=7 want=9: got "}" want ".0}")'
Test-Case 'rb: an empty read-back is NOT RUN, never a FAIL or a PASS' {
    Compare-SbReadBack -Got '' -Want '{"a":1.0}'
} 'NOT RUN(empty read-back)'
Test-Case 'rb: a longer read-back FAILS where the expected ends' {
    Compare-SbReadBack -Got '{"a":1.0}x' -Want '{"a":1.0}'
} 'FAIL(at byte 9 of got=10 want=9: got "x" want "")'

# THE OPEN'S ARTBOARD (flask STATUS 319). Every reference runner builds a
# script's setup with the codec (`svg_to_document`), which adds no artboard, so
# no `*.expected.json` names one. The shell opens the setup as a person does
# (`jas_load_svg` -> `try_open_svg_document`, #461), which adds the
# at-least-one artboard with a FRESH id (ARTBOARDS.md), random per run. The
# read-back sets aside exactly that artboard, only when the expected names
# none, and refuses by name anything else in its place.
function New-SbRbArtboard([string]$Id, [string]$Name = 'Artboard 1') {
    '{"fill":"transparent","height":792.0,"id":"' + $Id + '","name":"' + $Name +
        '","show_center_mark":false,"show_cross_hairs":false,"show_video_safe_areas":false,"video_ruler_pixel_aspect_ratio":1.0,"width":612.0,"x":0.0,"y":0.0}'
}
function New-SbRbGot([string[]]$Artboards, [string]$Rest = '"layers":[]}') {
    '{"artboards":[' + ($Artboards -join ',') + '],' + $Rest
}
Test-Case 'rb: the open''s one artboard is set aside when the expected names none, and the receipt says so' {
    Compare-SbReadBack -Got (New-SbRbGot @(New-SbRbArtboard '8mlh5odx')) -Want '{"layers":[]}'
} 'PASS(bytes=13; the open''s artboard set aside)'
Test-Case 'rb: two runs whose open minted different ids read the same verdict' {
    $a = Compare-SbReadBack -Got (New-SbRbGot @(New-SbRbArtboard '8mlh5odx')) -Want '{"layers":[]}'
    $b = Compare-SbReadBack -Got (New-SbRbGot @(New-SbRbArtboard 'mnjytnxx')) -Want '{"layers":[]}'
    "same=$($a -ceq $b)"
} 'same=True'
Test-Case 'rb: an expected that names artboards is compared byte for byte, the id included' {
    Compare-SbReadBack -Got (New-SbRbGot @(New-SbRbArtboard '8mlh5odx')) -Want (New-SbRbGot @(New-SbRbArtboard 'mnjytnxx'))
} 'FAIL(at byte 57 of got=248 want=248: got "8mlh5odx","name":"Artboa" want "mnjytnxx","name":"Artboa")'
Test-Case 'rb: two artboards where the expected names none is a FAIL by name, never a set-aside' {
    Compare-SbReadBack -Got (New-SbRbGot @((New-SbRbArtboard '8mlh5odx'), (New-SbRbArtboard 'mnjytnxx' 'Artboard 2'))) -Want '{"layers":[]}'
} 'FAIL(the read-back carries 2 artboards where the expected names none; the open adds exactly one)'
Test-Case 'rb: an artboard not named as the open names it is a FAIL by name' {
    Compare-SbReadBack -Got (New-SbRbGot @(New-SbRbArtboard '8mlh5odx' 'Artboard 2')) -Want '{"layers":[]}'
} 'FAIL(an artboard the expected does not name, and not the one the open adds: id "8mlh5odx" name "Artboard 2")'
Test-Case 'rb: an artboard whose id is not a minted one is a FAIL by name' {
    Compare-SbReadBack -Got (New-SbRbGot @(New-SbRbArtboard 'AB12')) -Want '{"layers":[]}'
} 'FAIL(an artboard the expected does not name, and not the one the open adds: id "AB12" name "Artboard 1")'
Test-Case 'rb: what follows the set-aside artboard is still compared byte for byte' {
    Compare-SbReadBack -Got (New-SbRbGot @(New-SbRbArtboard '8mlh5odx')) -Want '{"layers":[1]}'
} 'FAIL(at byte 11 of got=13 want=14: got "]}" want "1]}"; the open''s artboard set aside)'
Test-Case 'rb: an artboards member this reader cannot delimit is a FAIL by name' {
    Compare-SbReadBack -Got '{"artboards":[{"name":"a]b"}],"layers":[]}' -Want '{"layers":[]}'
} 'FAIL(the read-back opens with an artboards member this reader cannot delimit)'
Test-Case 'rb: a fresh minted id at each token is accepted, and the receipt says so' {
    Compare-SbReadBack -Got '{"layers":[{"id":"l006y7om"},{"id":"7xkxpudp"}]}' -Want '{"layers":[{"id":"<minted>"},{"id":"<minted>"}]}'
} 'PASS(bytes=48; minted ids accepted)'
Test-Case 'rb: one minted id carried twice is a FAIL by name: a mint is fresh' {
    Compare-SbReadBack -Got '{"layers":[{"id":"l006y7om"},{"id":"l006y7om"}]}' -Want '{"layers":[{"id":"<minted>"},{"id":"<minted>"}]}'
} 'FAIL(the minted id "l006y7om" is carried twice; a mint is fresh)'
Test-Case 'rb: a minted id that is not 8-character base36 is a FAIL by name' {
    Compare-SbReadBack -Got '{"layers":[{"id":"L006Y7OM"},{"id":"7xkxpudp"}]}' -Want '{"layers":[{"id":"<minted>"},{"id":"<minted>"}]}'
} 'FAIL(a minted id is not an 8-character base-36 id: "L006Y7OM")'
Test-Case 'rb: a read-back missing an id the expected names is a FAIL by name' {
    Compare-SbReadBack -Got '{"layers":[{"id":"l006y7om"},{}]}' -Want '{"layers":[{"id":"<minted>"},{"id":"<minted>"}]}'
} 'FAIL(the read-back carries 1 ids where the expected names 2)'
Test-Case 'rb: a literal id beside a token is still compared byte for byte' {
    Compare-SbReadBack -Got '{"layers":[{"id":"changed1"},{"id":"7xkxpudp"}]}' -Want '{"layers":[{"id":"keepthis"},{"id":"<minted>"}]}'
} 'FAIL(at byte 18 of got=48 want=48: got "changed1"},{"id":"<minte" want "keepthis"},{"id":"<minte"; minted ids accepted)'
Test-Case 'rb: with no token, ids are compared byte for byte' {
    Compare-SbReadBack -Got '{"layers":[{"id":"l006y7om"},{"id":"7xkxpudp"}]}' -Want '{"layers":[{"id":"aaaaaaaa"},{"id":"bbbbbbbb"}]}'
} 'FAIL(at byte 18 of got=48 want=48: got "l006y7om"},{"id":"7xkxpu" want "aaaaaaaa"},{"id":"bbbbbb")'

# ---------------------------------------------------------------------------
# Q6.D -- THE DOCK OPENED AND DREW EVERY TAB GROUP (jas's #316 review, item 1)
#
# Under SB_DOCK the seven Q6 clauses go NOT RUN (the dock replaces the one pane
# they read), and before this clause nothing read the dock's own rows: a
# refused dock read 0 FAIL. The rows below are a live `SB_DOCK=Default` run and
# a live `SB_DOCK=NoSuchLayout` run on the Windows box, 2026-10-11, at main
# cbebdc56 on a freshly built cdylib.
$dkOpen  = "DOCK OPEN name=Default groups=5 panels=11 $q6Tids"
$dkDrawn = 'DOCK DRAWN name=Default groups=5 tabs=11'
$dkPanes = @(
    "PANE OPEN key=dock0 panel=color_panel_content avail-w=228 leaves=80 chrome=0 containers=5 unjoined=0 withheld=0 icons=5 icons-missing=0 height=400 seq=1 $q6Tids",
    "PANE OPEN key=dock1 panel=align_panel_content avail-w=228 leaves=22 chrome=0 containers=0 unjoined=0 withheld=0 icons=17 icons-missing=0 height=168 seq=1 $q6Tids",
    "PANE OPEN key=dock2 panel=character_panel_content avail-w=228 leaves=37 chrome=0 containers=0 unjoined=0 withheld=0 icons=22 icons-missing=0 height=284 seq=1 $q6Tids",
    "PANE OPEN key=dock3 panel=stroke_panel_content avail-w=228 leaves=46 chrome=0 containers=0 unjoined=0 withheld=0 icons=17 icons-missing=0 height=315 seq=1 $q6Tids",
    "PANE OPEN key=dock4 panel=artboards_panel_content avail-w=228 leaves=11 chrome=1 containers=0 unjoined=0 withheld=0 icons=6 icons-missing=0 height=57 seq=1 $q6Tids")
$dkRefused = "RUSTFAIL DOCK REFUSED name=NoSuchLayout -- jas_dock_layout returned the empty span $q6Tids"
function New-SbDockRows([string[]]$Statuses) { return @($Statuses | ForEach-Object { New-SbQ6Row $_ }) }
$dkHealthy = @($dkOpen, $dkDrawn) + $dkPanes
function Get-SbDk([string[]]$Statuses, [string]$Scene = 'app', [string]$Dock = 'Default') {
    return (Get-SbDockVerdict (New-SbDockRows $Statuses) $Scene $Dock)
}

Test-Case 'Q6.D: the live Default dock PASSES' { (Get-SbDk $dkHealthy).Verdict } 'PASS'
Test-Case 'Q6.D: ...and the detail names the groups, panels, panes and tabs it read' {
    $d = (Get-SbDk $dkHealthy).Detail
    if ($d -match 'groups=5' -and $d -match 'panels=11' -and $d -match 'tabs=11' -and $d -match 'dock0-dock4') { 'named' } else { $d }
} 'named'
Test-Case 'Q6.D: SB_DOCK unset is NOT RUN, by name' { (Get-SbDk $dkHealthy 'app' '').Verdict } 'NOT RUN'
Test-Case 'Q6.D: SB_DOCK of whitespace is unset, as the shell reads it' { (Get-SbDk $dkHealthy 'app' '  ').Verdict } 'NOT RUN'
Test-Case 'Q6.D: the live REFUSED dock FAILS -- the defect this clause exists for' { (Get-SbDk @($dkRefused)).Verdict } 'FAIL'
Test-Case 'Q6.D: ...and quotes the refusal row' { (Get-SbDk @($dkRefused)).Row -match 'RUSTFAIL DOCK REFUSED name=NoSuchLayout' } 'True'
Test-Case 'Q6.D: CONTROL -- the refused run carries no DOCK OPEN, PANE OPEN or DOCK DRAWN row' {
    @((New-SbDockRows @($dkRefused)) | Where-Object { $_ -match "`t(DOCK OPEN|DOCK DRAWN|PANE OPEN) " }).Count
} '0'
Test-Case 'Q6.D: a dock asked for and a shell that wrote NOTHING FAILS' { (Get-SbDk @()).Verdict } 'FAIL'
Test-Case 'Q6.D: DOCK OPEN with no DOCK DRAWN FAILS' { (Get-SbDk (@($dkOpen) + $dkPanes)).Verdict } 'FAIL'
Test-Case 'Q6.D: DOCK DRAWN short of a group FAILS' { (Get-SbDk (@($dkOpen, 'DOCK DRAWN name=Default groups=4 tabs=9') + $dkPanes)).Verdict } 'FAIL'
Test-Case 'Q6.D: a group whose pane never opened FAILS' { (Get-SbDk (@($dkOpen, $dkDrawn) + $dkPanes[0..3])).Verdict } 'FAIL'
Test-Case 'Q6.D: ...and names the missing key' { (Get-SbDk (@($dkOpen, $dkDrawn) + $dkPanes[0..3])).Detail -match 'dock4' } 'True'
Test-Case 'Q6.D: a group pane the core refused FAILS beside an otherwise healthy run' {
    (Get-SbDk ($dkHealthy + "RUSTFAIL PANE REFUSED key=dock2 panel=character_panel_content cause=open -- jas_panel_plan returned the empty span $q6Tids")).Verdict
} 'FAIL'
Test-Case 'Q6.D: a group frame the UI refused to draw FAILS' { (Get-SbDk ($dkHealthy + 'RUSTFAIL DOCK DRAW refused -- dock3 has 2 panel(s) and active=5')).Verdict } 'FAIL'
Test-Case 'Q6.D: a group pane whose draw threw FAILS' { (Get-SbDk ($dkHealthy + 'RUSTFAIL PANE key=dock1 DRAW threw InvalidOperationException: x')).Verdict } 'FAIL'
Test-Case 'Q6.D: the render thread dying FAILS (the stale-cdylib run that found this gap)' {
    (Get-SbDk @("RUSTFAIL render thread died: EntryPointNotFoundException: Unable to find an entry point named 'jas_dock_layout' in DLL 'jas_dioxus'. $q6Tids")).Verdict
} 'FAIL'
Test-Case 'Q6.D: CONTROL -- a TOOLBAR failure is not the dock''s' { (Get-SbDk ($dkHealthy + 'RUSTFAIL TOOLBAR DRAW threw InvalidOperationException: x')).Verdict } 'PASS'

# ---- Q6.DC: A DOCK GROUP COLLAPSES AND EXPANDS (the owner's note 3, 2026-10-11:
# "we don't yet have the panel controls for collapsing panel groups"). The shell
# replays SB_DOCK_COLLAPSE=<key> through the chevron's own method, collapse then
# expand, and each row READS the body's visibility after the toggle.
$dcDown = 'DOCK GROUP key=dock1 collapsed=true body=hidden via=synth'
$dcUp   = 'DOCK GROUP key=dock1 collapsed=false body=visible via=synth'
function Get-SbDc([string[]]$Extra, [string]$Collapse = 'dock1', [string]$Dock = 'Default', [string]$Scene = 'app') {
    return (Get-SbDockCollapseVerdict (New-SbDockRows ($dkHealthy + $Extra)) $Scene $Dock $Collapse)
}
Test-Case 'Q6.DC: collapse then expand, each read off the body, PASSES' { (Get-SbDc @($dcDown, $dcUp)).Verdict } 'PASS'
Test-Case 'Q6.DC: SB_DOCK_COLLAPSE unset is NOT RUN, by name' { (Get-SbDc @() '').Verdict } 'NOT RUN'
Test-Case 'Q6.DC: the knob with no dock FAILS -- there is no group to collapse' { (Get-SbDc @() 'dock1' '').Verdict } 'FAIL'
Test-Case 'Q6.DC: the knob off app FAILS' { (Get-SbDc @() 'dock1' 'Default' 'document').Verdict } 'FAIL'
Test-Case 'Q6.DC: no DOCK GROUP row FAILS -- the chevron was never driven' { (Get-SbDc @()).Verdict } 'FAIL'
Test-Case 'Q6.DC: a collapse whose body stayed VISIBLE FAILS -- the chevron that hides nothing' { (Get-SbDc @('DOCK GROUP key=dock1 collapsed=true body=visible via=synth', $dcUp)).Verdict } 'FAIL'
Test-Case 'Q6.DC: an expand whose body stayed HIDDEN FAILS -- a group that will not come back' { (Get-SbDc @($dcDown, 'DOCK GROUP key=dock1 collapsed=false body=hidden via=synth')).Verdict } 'FAIL'
Test-Case 'Q6.DC: a collapse with no expand FAILS' { (Get-SbDc @($dcDown)).Verdict } 'FAIL'
Test-Case 'Q6.DC: rows for ANOTHER group FAIL -- the knob named dock1' { (Get-SbDc @(($dcDown -replace 'dock1', 'dock2'), ($dcUp -replace 'dock1', 'dock2'))).Verdict } 'FAIL'
Test-Case 'Q6.DC: the shell''s refusal FAILS and is quoted' {
    $v = Get-SbDc @('RUSTFAIL DOCK COLLAPSE REFUSED key=dock9 -- the dock has 5 group(s)') 'dock9'
    "$($v.Verdict) $($v.Row -match 'dock9')"
} 'FAIL True'
Test-Case 'Q6.D: a refused COLLAPSE knob is Q6.DC''s, not a broken dock -- Q6.D still PASSES' {
    (Get-SbDk ($dkHealthy + 'RUSTFAIL DOCK COLLAPSE REFUSED key=dock9 -- the dock has 5 group(s)')).Verdict
} 'PASS'
Test-Case 'Q6.D: CONTROL -- a refused DOCK itself still FAILS beside it' {
    (Get-SbDk ($dkHealthy + 'RUSTFAIL DOCK DRAW threw InvalidOperationException: x')).Verdict
} 'FAIL'
Test-Case 'Q6.DC: CONTROL -- a HAND chevron row is not the replay' { (Get-SbDc @(($dcDown -replace 'synth', 'hand'), ($dcUp -replace 'synth', 'hand'))).Verdict } 'FAIL'
Test-Case 'Q6.D: SB_DOCK set on a scene that opens no pane FAILS -- the shell ignores the knob there' { (Get-SbDk @() 'retained').Verdict } 'FAIL'

# ---- Q6.FL: TWO GROUPS FLOAT, ONE MOVES AND IS RAISED, BOTH REDOCK (FP-6's
# scene, the floating-panels freeze 10-21 section 2). `SB_DOCK_FLOAT_TOUR=<a>,<b>`
# detaches two anchored groups (the higher index first, so the lower key stays
# valid), moves the FIRST float to (300, 260), raises it over the second, then
# redocks the first and the second, each step through the gesture's own method
# and each issued only once the previous answer is PLACED. Every READ row is the
# engine's floating state after that step, as the shell drew it.
$flSteps = @(
    'FLOAT TOUR STEP n=1 op=detach_group group=dock3 x=300 y=40 via=synth',
    'FLOAT TOUR READ n=1 docks=1 at=[1@300,40z0]',
    'FLOAT TOUR STEP n=2 op=detach_group group=dock1 x=520 y=40 via=synth',
    'FLOAT TOUR READ n=2 docks=2 at=[1@300,40z0;2@520,40z1]',
    'FLOAT TOUR STEP n=3 op=set_floating_position dock=1 x=300 y=260 via=synth',
    'FLOAT TOUR READ n=3 docks=2 at=[1@300,260z0;2@520,40z1]',
    'FLOAT TOUR STEP n=4 op=bring_to_front dock=1 via=synth',
    'FLOAT TOUR READ n=4 docks=2 at=[1@300,260z2;2@520,40z1]',
    'FLOAT TOUR STEP n=5 op=redock dock=1 via=synth',
    'FLOAT TOUR READ n=5 docks=1 at=[2@520,40z1]',
    'FLOAT TOUR STEP n=6 op=redock dock=2 via=synth',
    'FLOAT TOUR READ n=6 docks=0 at=[]',
    'FLOAT TOUR DONE steps=6 groups=5 tabs=11')
function Get-SbFl([string[]]$Extra, [string]$Tour = 'dock1,dock3', [string]$Dock = 'Default', [string]$Scene = 'app') {
    return (Get-SbDockFloatTourVerdict (New-SbDockRows ($dkHealthy + $Extra)) $Scene $Dock $Tour)
}
function Set-SbFlRow([int]$Index, [string]$Row) { $s = @($flSteps); $s[$Index] = $Row; return $s }
Test-Case 'Q6.FL: the whole tour, every step read off the engine, PASSES' { (Get-SbFl $flSteps).Verdict } 'PASS'
Test-Case 'Q6.FL: ...and the detail names both docks and the raise' {
    $d = (Get-SbFl $flSteps).Detail
    if ($d -match 'dock 1' -and $d -match 'dock 2' -and $d -match 'z2 over z1') { 'named' } else { $d }
} 'named'
Test-Case 'Q6.FL: SB_DOCK_FLOAT_TOUR unset is NOT RUN, by name' { (Get-SbFl @() '').Verdict } 'NOT RUN'
Test-Case 'Q6.FL: the knob with no dock FAILS -- there is nothing to float' { (Get-SbFl $flSteps 'dock1,dock3' '').Verdict } 'FAIL'
Test-Case 'Q6.FL: the knob off app FAILS' { (Get-SbFl $flSteps 'dock1,dock3' 'Default' 'document').Verdict } 'FAIL'
Test-Case 'Q6.FL: no tour row at all FAILS -- the tour was never driven' { (Get-SbFl @()).Verdict } 'FAIL'
Test-Case 'Q6.FL: a tour that stopped after step 4 FAILS and names step 5' {
    $v = Get-SbFl $flSteps[0..7]
    "$($v.Verdict) $($v.Detail -match 'step 5')"
} 'FAIL True'
Test-Case 'Q6.FL: a detach that floated nothing FAILS' { (Get-SbFl (Set-SbFlRow 1 'FLOAT TOUR READ n=1 docks=0 at=[]')).Verdict } 'FAIL'
Test-Case 'Q6.FL: a move the engine did not take FAILS -- the dock stayed at (300, 40)' {
    (Get-SbFl (Set-SbFlRow 5 'FLOAT TOUR READ n=3 docks=2 at=[1@300,40z0;2@520,40z1]')).Verdict
} 'FAIL'
Test-Case 'Q6.FL: a move that moved the OTHER dock FAILS' {
    (Get-SbFl (Set-SbFlRow 5 'FLOAT TOUR READ n=3 docks=2 at=[1@300,40z0;2@300,260z1]')).Verdict
} 'FAIL'
Test-Case 'Q6.FL: a raise that left the dock UNDER the other FAILS' {
    (Get-SbFl (Set-SbFlRow 7 'FLOAT TOUR READ n=4 docks=2 at=[1@300,260z0;2@520,40z1]')).Verdict
} 'FAIL'
Test-Case 'Q6.FL: a redock that removed the WRONG dock FAILS' {
    (Get-SbFl (Set-SbFlRow 9 'FLOAT TOUR READ n=5 docks=1 at=[1@300,260z2]')).Verdict
} 'FAIL'
Test-Case 'Q6.FL: a dock still floating at the end FAILS' {
    (Get-SbFl (Set-SbFlRow 11 'FLOAT TOUR READ n=6 docks=1 at=[2@520,40z1]')).Verdict
} 'FAIL'
Test-Case 'Q6.FL: a redocked dock short of a group FAILS -- a group the tour lost' {
    (Get-SbFl (Set-SbFlRow 12 'FLOAT TOUR DONE steps=6 groups=4 tabs=9')).Verdict
} 'FAIL'
Test-Case 'Q6.FL: a redocked dock short of a TAB FAILS' {
    (Get-SbFl (Set-SbFlRow 12 'FLOAT TOUR DONE steps=6 groups=5 tabs=10')).Verdict
} 'FAIL'
Test-Case 'Q6.FL: an engine refusal of a step FAILS and is quoted' {
    $v = Get-SbFl ($flSteps[0..5] + 'RUSTFAIL DOCK OP REFUSED group=float1 via=synth channel={"layout_op":"BadLayoutOp"}')
    "$($v.Verdict) $($v.Row -match 'BadLayoutOp')"
} 'FAIL True'
Test-Case 'Q6.FL: the shell''s refusal of the knob FAILS and is quoted' {
    $v = Get-SbFl @('RUSTFAIL FLOAT TOUR REFUSED value=dock9,dock1 -- want two distinct keys of the 5 anchored group(s)') 'dock9,dock1'
    "$($v.Verdict) $($v.Row -match 'dock9')"
} 'FAIL True'
Test-Case 'Q6.FL: CONTROL -- a HAND drag of the same dock is not the tour' {
    (Get-SbFl ($flSteps[0..3] + 'FLOAT DOCK DRAG id=1 x=300 y=260 via=hand')).Verdict
} 'FAIL'
Test-Case 'Q6.FL: an unreadable at= list FAILS, never reads as no docks' {
    (Get-SbFl (Set-SbFlRow 3 'FLOAT TOUR READ n=2 docks=2 at=[garbage]')).Verdict
} 'FAIL'
Test-Case 'Q6.FL: docks= disagreeing with the at= list FAILS' {
    (Get-SbFl (Set-SbFlRow 3 'FLOAT TOUR READ n=2 docks=2 at=[1@300,40z0]')).Verdict
} 'FAIL'
# jas STATUS-flask 750: a move and a raise keep every key's panels, so they are
# drawn IN PLACE; a whole-dock republish between their STEP and READ is the
# zip-in-list-order defect, measured live (the mutant's run wrote DOCK LAYOUT at step 4).
$flRepublish = 'DOCK LAYOUT name=Default groups=3 floating=2 floating-groups=2 cause=op ' + $q6Tids
function Add-SbFlRowAfter([int]$Index, [string]$Row) { $s = @($flSteps); return @($s[0..$Index]) + $Row + @($s[($Index + 1)..($s.Count - 1)]) }
Test-Case 'Q6.FL: a RAISE that republished the whole dock FAILS -- the zip-in-list-order mutant, live 11-09' {
    $v = Get-SbFl (Add-SbFlRowAfter 6 $flRepublish)
    "$($v.Verdict) $($v.Detail -match 'step 4')"
} 'FAIL True'
Test-Case 'Q6.FL: a MOVE that republished the whole dock FAILS' { (Get-SbFl (Add-SbFlRowAfter 4 $flRepublish)).Verdict } 'FAIL'
Test-Case 'Q6.FL: CONTROL -- a detach''s republish is its own, and still PASSES' {
    (Get-SbFl (Add-SbFlRowAfter 0 ($flRepublish -replace 'floating=2', 'floating=1'))).Verdict
} 'PASS'
Test-Case 'Q6.D: a refused FLOAT TOUR knob is Q6.FL''s, not a broken dock -- Q6.D still PASSES' {
    (Get-SbDk ($dkHealthy + 'RUSTFAIL FLOAT TOUR REFUSED value=dock9,dock1 -- x')).Verdict
} 'PASS'
# ---------------------------------------------------------------------------
# Q6.PM -- A DOCK GROUP'S PANEL MENU, READ AND RUN IN THE ENGINE (2026-10-12)
# ---------------------------------------------------------------------------
# `SB_PANEL_MENU_SYNTH=<group>:<index>` reads the group's menu (`jas_panel_menu`)
# and runs that item (`jas_dispatch_action {panel, menu_index}`), through the
# same commands the button and the flyout send. The rows are the live ones.
$pmRead = 'PANEL MENU READ group=dock1 panel=align_panel_content via=synth items=3 separators=2 checked=[] ' + $q6Tids
$pmRan  = 'PANEL MENU RAN group=dock1 panel=align_panel_content index=0 via=synth outcome=changed changed-rows=1 doc-changed=false channel=(clear) ' + $q6Tids
function Get-SbPm([string[]]$Extra, [string]$Knob = 'dock1:0', [string]$Dock = 'Default', [string]$Scene = 'app') {
    return (Get-SbPanelMenuVerdict (New-SbDockRows ($dkHealthy + $Extra)) $Scene $Dock $Knob)
}
Test-Case 'Q6.PM: the menu read and its item run, the state moved, PASSES' { (Get-SbPm @($pmRead, $pmRan)).Verdict } 'PASS'
Test-Case 'Q6.PM: ...and the detail names the panel, the item and the count read' {
    $d = (Get-SbPm @($pmRead, $pmRan)).Detail
    if ($d -match 'align_panel_content' -and $d -match 'index 0' -and $d -match '3 item') { 'named' } else { $d }
} 'named'
Test-Case 'Q6.PM: SB_PANEL_MENU_SYNTH unset is NOT RUN, by name' { (Get-SbPm @() '').Verdict } 'NOT RUN'
Test-Case 'Q6.PM: the knob with no dock FAILS -- there is no group' { (Get-SbPm @() 'dock1:0' '').Verdict } 'FAIL'
Test-Case 'Q6.PM: the knob off app FAILS' { (Get-SbPm @() 'dock1:0' 'Default' 'document').Verdict } 'FAIL'
Test-Case 'Q6.PM: no READ row FAILS -- the menu was never read' { (Get-SbPm @($pmRan)).Verdict } 'FAIL'
Test-Case 'Q6.PM: a READ with no items FAILS -- an empty menu drew nothing' { (Get-SbPm @(($pmRead -replace 'items=3', 'items=0'), $pmRan)).Verdict } 'FAIL'
Test-Case 'Q6.PM: a read and no run FAILS' { (Get-SbPm @($pmRead)).Verdict } 'FAIL'
Test-Case 'Q6.PM: an engine refusal of the item FAILS and is quoted' {
    $v = Get-SbPm @($pmRead, 'PANEL MENU REFUSED group=dock1 panel=align_panel_content index=0 via=synth channel={"panel_event":"MissingAction","detail":""} ' + $q6Tids)
    "$($v.Verdict) $($v.Row -match 'MissingAction')"
} 'FAIL True'
Test-Case 'Q6.PM: a run that moved NOTHING FAILS -- the colour mode switch, measured live 2026-10-12' {
    $v = Get-SbPm @(($pmRead -replace 'dock1', 'dock0'), 'PANEL MENU RAN group=dock0 panel=color_panel_content index=0 via=synth outcome=unchanged changed-rows=0 doc-changed=false channel={"panel_event":"Unchanged","detail":"set_color_panel_mode"} ' + $q6Tids) 'dock0:0'
    "$($v.Verdict) $($v.Detail -match 'set_color_panel_mode')"
} 'FAIL True'
Test-Case 'Q6.PM: choosing the item ALREADY CHECKED is NOT RUN -- a no-op by design, measured live (HSB, the default mode)' {
    $read = ($pmRead -replace 'dock1', 'dock0' -replace 'align_panel_content', 'color_panel_content' -replace 'checked=\[\]', 'checked=[2]')
    $ran = 'PANEL MENU RAN group=dock0 panel=color_panel_content index=2 via=synth outcome=unchanged changed-rows=0 doc-changed=false channel={"panel_event":"Unchanged","detail":"set_color_panel_mode"} ' + $q6Tids
    $v = Get-SbPm @($read, $ran) 'dock0:2'
    "$($v.Verdict) $($v.Detail -match 'already checked')"
} 'NOT RUN True'
Test-Case 'Q6.PM: CONTROL -- an UNCHECKED item that moves nothing still FAILS' {
    $read = ($pmRead -replace 'dock1', 'dock0' -replace 'align_panel_content', 'color_panel_content' -replace 'checked=\[\]', 'checked=[2]')
    $ran = 'PANEL MENU RAN group=dock0 panel=color_panel_content index=0 via=synth outcome=unchanged changed-rows=0 doc-changed=false channel={"panel_event":"Unchanged","detail":"set_color_panel_mode"} ' + $q6Tids
    (Get-SbPm @($read, $ran) 'dock0:0').Verdict
} 'FAIL'
Test-Case 'Q6.PM: a run of ANOTHER index FAILS -- the knob named index 0' { (Get-SbPm @($pmRead, ($pmRan -replace 'index=0', 'index=2'))).Verdict } 'FAIL'
Test-Case 'Q6.PM: rows for ANOTHER group FAIL -- the knob named dock1' { (Get-SbPm @(($pmRead -replace 'dock1', 'dock2'), ($pmRan -replace 'dock1', 'dock2'))).Verdict } 'FAIL'
Test-Case 'Q6.PM: CONTROL -- a HAND run is not the replay' { (Get-SbPm @(($pmRead -replace 'synth', 'hand'), ($pmRan -replace 'synth', 'hand'))).Verdict } 'FAIL'
Test-Case 'Q6.PM: the shell''s refusal of the knob FAILS and is quoted' {
    $v = Get-SbPm @('RUSTFAIL PANEL MENU SYNTH REFUSED group=dock9 -- the dock has 5 group(s)') 'dock9:0'
    "$($v.Verdict) $($v.Row -match 'dock9')"
} 'FAIL True'
Test-Case 'Q6.D: a refused PANEL MENU knob is Q6.PM''s, not a broken dock -- Q6.D still PASSES' {
    (Get-SbDk ($dkHealthy + 'RUSTFAIL PANEL MENU SYNTH REFUSED group=dock9 -- the dock has 5 group(s)')).Verdict
} 'PASS'

# ...and the WAIT: a docked run writes no PANEL DRAWN, so waiting on it timed out
# (60 s) and the clause above read whatever had arrived by then.
Test-Case 'Q6.D WAIT: a docked run waits on DOCK DRAWN, not PANEL DRAWN' { (@(Get-SbPaneWaits 'app' '' 'Default') | ForEach-Object { $_.Label }) -join ' | ' } 'the DOCK DRAWN row'
Test-Case 'Q6.D WAIT: CONTROL -- an undocked run still waits on PANEL DRAWN' { (@(Get-SbPaneWaits 'app' '' '  ') | ForEach-Object { $_.Label }) -join ' | ' } 'the PANEL DRAWN row'
Test-Case 'Q6.D WAIT: ends on the live healthy dock' { Test-SbQ6WaitEnds (@(Get-SbPaneWaits 'app' '' 'Default')[0]) (New-SbDockRows $dkHealthy) } 'ENDS'
Test-Case 'Q6.D WAIT: ends on the live refused dock' { Test-SbQ6WaitEnds (@(Get-SbPaneWaits 'app' '' 'NoSuchLayout')[0]) (New-SbDockRows @($dkRefused)) } 'ENDS'
Test-Case 'Q6.D WAIT: ends on the render thread dying' { Test-SbQ6WaitEnds (@(Get-SbPaneWaits 'app' '' 'Default')[0]) (New-SbDockRows @("RUSTFAIL render thread died: EntryPointNotFoundException: x $q6Tids")) } 'ENDS'
Test-Case 'Q6.D WAIT: WAITS on DOCK OPEN alone' { Test-SbQ6WaitEnds (@(Get-SbPaneWaits 'app' '' 'Default')[0]) (New-SbDockRows (@($dkOpen) + $dkPanes)) } 'WAITS'
# ⛔ DOCK DRAWN IS NOT THE DOCK's LAST ROW. Measured live (sitting, SB_DOCK=Default):
# the UI writes DOCK DRAWN when the group FRAMES exist, and each group's
# PANE OPEN key=dock<i> follows it, so the first live run read dock1-dock4 as
# missing and FAILED a healthy dock. `Test-SbDockSettled` is polled after the
# wait, as `Test-SbMenuSettled` is: settled when every group's pane opened,
# when a dock failure row arrived, or when no DOCK OPEN came at all.
Test-Case 'Q6.D SETTLED: the live healthy dock is settled' { Test-SbDockSettled (New-SbDockRows $dkHealthy) } 'True'
Test-Case 'Q6.D SETTLED: the live ORDER -- DOCK DRAWN with dock1-dock4 still to come -- is NOT settled' { Test-SbDockSettled (New-SbDockRows (@($dkOpen, $dkDrawn) + $dkPanes[0])) } 'False'
Test-Case 'Q6.D SETTLED: settled in any key order' { Test-SbDockSettled (New-SbDockRows (@($dkOpen, $dkDrawn) + $dkPanes[4,2,0,3,1])) } 'True'
Test-Case 'Q6.D SETTLED: a dock failure row settles it' { Test-SbDockSettled (New-SbDockRows (@($dkOpen, $dkDrawn, "RUSTFAIL PANE REFUSED key=dock2 panel=x cause=open -- y $q6Tids") + $dkPanes[0])) } 'True'
Test-Case 'Q6.D SETTLED: no DOCK OPEN at all is settled -- nothing more is coming' { Test-SbDockSettled (New-SbDockRows @($dkRefused)) } 'True'
Test-Case 'Q6.D: CONTROL -- the live ORDER, read before it settles, FAILS (what the first live run did)' { (Get-SbDk (@($dkOpen, $dkDrawn) + $dkPanes[0])).Verdict } 'FAIL'

# ---------------------------------------------------------------------------
# THE DESKTOP-PIXELS ARM: "an empty station is near-uniform black" (verify_window).
# The floor was 100 colours, and on 2026-10-11 every `app` sitting FAILED it on
# a real desktop: the capture (viewed) held the app window, the drawn document
# and the desktop icons, at mean luma 200.0 with 71 colours -- a solid-black
# desktop beside a solid-white canvas leaves only the anti-aliasing. History
# read 900 to 10,500 colours over a wallpaper. The rule now names what it means.
Test-Case 'px: a uniform black frame is an empty station' { Test-SbDesktopPixels 0.0 1 } 'FAIL'
Test-Case 'px: black with a cursor sprite is an empty station' { Test-SbDesktopPixels 2.1 9 } 'FAIL'
Test-Case 'px: near-black noise is an empty station' { Test-SbDesktopPixels 3.0 5000 } 'FAIL'
Test-Case 'px: a uniform frame of ANY colour is not a desktop' { Test-SbDesktopPixels 255.0 1 } 'FAIL'
Test-Case 'px: the live 10-11 desktop (black background, white canvas) is real' { Test-SbDesktopPixels 200.0 71 } 'ok'
Test-Case 'px: the live 10-11 docked desktop is real' { Test-SbDesktopPixels 155.7 70 } 'ok'
Test-Case 'px: the 10-10 wallpaper desktop is real' { Test-SbDesktopPixels 142.5 10494 } 'ok'
Test-Case 'px: CONTROL -- the old floor of 100 colours FAILED the live 10-11 desktop' { if (71 -gt 100) { 'ok' } else { 'FAIL' } } 'FAIL'

# ---------------------------------------------------------------------------
# The cdylib lane is ONE constant: sitting.ps1 and prove_e2e.ps1 both build it,
# and the last lane to touch target/ decides what the shell loads (#335).
# ---------------------------------------------------------------------------
$SbLaneLiteral = '--features d2d,ffi --lib'
function Get-SbLaneHardcoders {
  @(Get-ChildItem -Path $PSScriptRoot -Filter '*.ps1' | Where-Object { $_.Name -ne 'harness_selftest.ps1' } |
    Where-Object { (Get-Content $_.FullName -Raw).Contains($SbLaneLiteral) } | ForEach-Object { $_.Name })
}
Test-Case 'lane: the cdylib lane is the d2d+ffi library' { $SbCdylibLane -join ' ' } 'build --no-default-features --features d2d,ffi --lib'
Test-Case 'lane: no script spells the lane out instead of reading $SbCdylibLane' { (Get-SbLaneHardcoders) -join ',' } ''
Test-Case 'lane: CONTROL -- the census literal matches the old spelled-out line' { 'cargo build --no-default-features --features d2d,ffi --lib'.Contains($SbLaneLiteral) } $true
$SbLogProbe = Join-Path ([IO.Path]::GetTempPath()) ('sb-lane-' + [guid]::NewGuid().ToString('N'))
Test-Case 'lane: the build log names a file in a directory that now exists (fresh clone)' { $l = New-SbBuildLog $SbLogProbe 'b.txt'; "$((Split-Path $l -Leaf)) $(Test-Path (Split-Path $l -Parent))" } 'b.txt True'
Remove-Item $SbLogProbe -Recurse -Force -ErrorAction SilentlyContinue

# ---------------------------------------------------------------------------
# The paint arm: a run that the shell REFUSED to paint is not a run that drew
# its frame. Measured 10-20: a stacked superscript + underline logged
# doc-changed=true on every click while ffi_paint refused the whole frame
# (`RUSTFAIL REPAINT-FAILED ... failure=DOCUMENT INCOMPLETE`), so the screen
# kept the PREVIOUS frame and a frame hash frozen from it froze the wrong picture.
# Rows below are the real shapes from that sitting's sb-runs.log.
# ---------------------------------------------------------------------------
$SbPaintOk   = 'SB_MODE=(default:offscreen)	RUSTOK REPAINT events_total=1 distinct_sizes=1 arrivals=0 frames=1 cause=pointer surface=2379x1333 paint=1.94ms present=3.46ms'
$SbPaintFail = 'SB_MODE=(default:offscreen)	RUSTFAIL REPAINT-FAILED events_total=72 frames=1 cause=panel surface=1908x675 paint=0.70ms present=0.00ms render-has-dispatcher=false failure=DOCUMENT INCOMPLETE -- the document holds an element the native walk cannot draw'
$SbPaintClick = 'SB_MODE=(default:offscreen)	PANEL CLICK panel=character_panel_content widget=ch_underline via=hand event=click value=- outcome=changed changed-rows=1 doc-changed=true'
Test-Case 'paint: every repaint drew -> PASS with the count' { Get-SbPaintVerdict @($SbPaintOk, $SbPaintClick, $SbPaintOk) } 'PASS(ok=2)'
Test-Case 'paint: ONE refused repaint among drawn ones -> FAIL naming the reason' { Get-SbPaintVerdict @($SbPaintOk, $SbPaintClick, $SbPaintFail, $SbPaintOk) } 'FAIL(repaint-failed=1 ok=2 failure=DOCUMENT INCOMPLETE)'
Test-Case 'paint: refused only -> FAIL, not a pass on zero drawn' { Get-SbPaintVerdict @($SbPaintFail, $SbPaintFail) } 'FAIL(repaint-failed=2 ok=0 failure=DOCUMENT INCOMPLETE)'
Test-Case 'paint: no repaint row at all -> FAIL, a run that drew nothing certifies nothing' { Get-SbPaintVerdict @($SbPaintClick) } 'FAIL(no RUSTOK REPAINT row after the mark)'
Test-Case 'paint: no rows -> FAIL' { Get-SbPaintVerdict @() } 'FAIL(no RUSTOK REPAINT row after the mark)'
Test-Case 'paint: CONTROL -- a REPAINT-FAILED row is not counted as a drawn repaint' { @(Select-SbRows @($SbPaintFail) 'RUSTOK REPAINT ').Count } 0
Test-Case 'paint: CONTROL -- the failure pattern matches the real row' { @(Select-SbRows @($SbPaintFail) 'RUSTFAIL REPAINT-FAILED ').Count } 1
Test-Case 'paint: a failure with no reason field still FAILS' { Get-SbPaintVerdict @($SbPaintOk, 'RUSTFAIL REPAINT-FAILED events_total=1 frames=1') } 'FAIL(repaint-failed=1 ok=1 failure=UNNAMED)'

# ---------------------------------------------------------------------------
# O97 RUNG A (council 2026-10-31): THE SHELL'S OWN GAP COUNTS, ASSERTED.
# The 10-30 sitting's findings 2, 4, 5 and 13 were each PRINTED by the shell on
# the sitting build (MENU shortcuts-unparsed, PANEL ICONS text=, PANEL BUILT
# unmaterialized=) and asserted by nothing, so 116/116 certified while he found
# them. Fixtures are built from the Report format strings in MainWindow.xaml.cs
# and PaneView.cs, field for field.
# ---------------------------------------------------------------------------
$SbGapMenu0  = 'SB_MODE=(default:offscreen)	MENU rebuilds=1 items=44 enabled=40 disabled=4 seq=1 state-age=0 missed=0 delivered=1 coalesced=0 shortcuts-unparsed=0'
$SbGapMenu2  = 'SB_MODE=(default:offscreen)	MENU rebuilds=3 items=44 enabled=40 disabled=4 seq=3 state-age=0 missed=0 delivered=3 coalesced=0 shortcuts-unparsed=2'
$SbGapBuiltL = 'SB_MODE=(default:offscreen)	PANEL BUILT panel=layers_panel_content build=1 leaves=20 texts=3 text-clicks=0 buttons=4 inputs=2 toggles=1 glyphs=0 swatches=0 spacers=0 separators=0 previews=0 preview-empty=0 gradients=0 unmaterialized=16 boxes=0 boxes-active=0 unaddressable=0 icon-loads=0 icon-text=0 options-refused=0 menus=0 items-refused=0 surfaces=0 clipped=0 clip-walked=40'
$SbGapBuiltL0 = 'SB_MODE=(default:offscreen)	PANEL BUILT panel=layers_panel_content build=2 leaves=20 texts=3 text-clicks=0 buttons=4 inputs=2 toggles=1 glyphs=0 swatches=0 spacers=0 separators=0 previews=0 preview-empty=0 gradients=0 unmaterialized=0 boxes=0 boxes-active=0 unaddressable=0 icon-loads=0 icon-text=0 options-refused=0 menus=0 items-refused=0 surfaces=0 clipped=0 clip-walked=40'
$SbGapBuiltA = 'SB_MODE=(default:offscreen)	PANEL BUILT panel=align_panel_content build=1 leaves=20 texts=3 text-clicks=0 buttons=4 inputs=2 toggles=1 glyphs=0 swatches=0 spacers=0 separators=0 previews=0 preview-empty=0 gradients=0 unmaterialized=0 boxes=0 boxes-active=0 unaddressable=0 icon-loads=0 icon-text=0 options-refused=0 menus=0 items-refused=0 surfaces=0 clipped=0 clip-walked=40'
$SbGapBuiltC = 'SB_MODE=(default:offscreen)	PANEL BUILT panel=color_picker build=1 leaves=20 texts=3 text-clicks=0 buttons=4 inputs=2 toggles=1 glyphs=0 swatches=0 spacers=0 separators=0 previews=0 preview-empty=0 gradients=0 unmaterialized=2 boxes=0 boxes-active=0 unaddressable=0 icon-loads=0 icon-text=0 options-refused=0 menus=0 items-refused=0 surfaces=0 clipped=0 clip-walked=40'
$SbGapIconsL = 'SB_MODE=(default:offscreen)	PANEL ICONS panel=layers_panel_content build=1 svg=2 text=36 failed=0 icon=TEXT preview-svg=0 preview-failed=0'
$SbGapIconsL0 = 'SB_MODE=(default:offscreen)	PANEL ICONS panel=layers_panel_content build=2 svg=28 text=0 failed=0 icon=SVG preview-svg=0 preview-failed=0'
$SbGapIconsA = 'SB_MODE=(default:offscreen)	PANEL ICONS panel=align_panel_content build=1 svg=9 text=0 failed=0 icon=SVG preview-svg=0 preview-failed=0'
# O97 rung B: the four PANEL BUILT fixtures above are the sitting's rows plus
# `clipped=0 clip-walked=40`, the two fields the clip walk adds (c31178b9 had no
# walk); the swatch_options rows are finding 15 as the walk would write it.
$SbGapBuiltS = 'SB_MODE=(default:offscreen)	PANEL BUILT panel=swatch_options build=3 leaves=12 texts=4 text-clicks=0 buttons=2 inputs=3 toggles=0 glyphs=0 swatches=1 spacers=0 separators=0 previews=0 preview-empty=0 gradients=0 unmaterialized=0 boxes=0 boxes-active=0 unaddressable=0 icon-loads=0 icon-text=0 options-refused=0 menus=0 items-refused=0 surfaces=0 clipped=2 clip-walked=55'
$SbGapBuiltS0 = $SbGapBuiltS -replace 'build=3', 'build=4' -replace 'clipped=2', 'clipped=0'
# O97 rung C: every built panel's draw writes a PANEL STACKED row (the
# structural read). These are the CLEAN rows the rung A and B arms carry, one
# per PANEL BUILT fixture, so those arms judge what they judged before.
$SbStackL = 'SB_MODE=(default:offscreen)	PANEL STACKED panel=layers_panel_content seq=1 build=1 z-planned=0 z-read=0 z-probes=0 z-unresolved=0 borders-judged=0 misdrawn=0'
$SbStackL0 = 'SB_MODE=(default:offscreen)	PANEL STACKED panel=layers_panel_content seq=2 build=2 z-planned=0 z-read=0 z-probes=0 z-unresolved=0 borders-judged=0 misdrawn=0'
$SbStackA = 'SB_MODE=(default:offscreen)	PANEL STACKED panel=align_panel_content seq=1 build=1 z-planned=0 z-read=0 z-probes=0 z-unresolved=0 borders-judged=0 misdrawn=0'
$SbStackC = 'SB_MODE=(default:offscreen)	PANEL STACKED panel=color_picker seq=1 build=1 z-planned=0 z-read=0 z-probes=0 z-unresolved=0 borders-judged=0 misdrawn=0'
$SbStackS = 'SB_MODE=(default:offscreen)	PANEL STACKED panel=swatch_options seq=3 build=3 z-planned=0 z-read=0 z-probes=0 z-unresolved=0 borders-judged=0 misdrawn=0'
$SbStackS0 = 'SB_MODE=(default:offscreen)	PANEL STACKED panel=swatch_options seq=4 build=4 z-planned=0 z-read=0 z-probes=0 z-unresolved=0 borders-judged=0 misdrawn=0'
$SbGapClipR = 'SB_MODE=(default:offscreen)	PANEL CLIPPED panel=swatch_options build=3 id=so_r_ws plan=119x12 over=0,10,0,10'
$SbGapClipG = 'SB_MODE=(default:offscreen)	PANEL CLIPPED panel=swatch_options build=3 id=so_g_ws plan=119x12 over=0,10,0,10'
$SbGapLedgerSitting = [pscustomobject]@{ unparsed = $true; unmaterialized = @('color_picker', 'layers_panel_content'); icon_text = @('layers_panel_content') }
$SbGapLedgerNone = [pscustomobject]@{ unparsed = $false; unmaterialized = @(); icon_text = @() }
Test-Case 'gaps: CONTROL -- the PANEL BUILT fixture carries the field the reader reads' { Get-SbField $SbGapBuiltL 'unmaterialized' } '16'
Test-Case 'gaps: CONTROL -- the MENU fixture carries the field the reader reads' { Get-SbField $SbGapMenu2 'shortcuts-unparsed' } '2'
Test-Case 'gaps: the sitting build read with NO ledger -> the reading, never a pass' { Get-SbShellGapVerdict @($SbGapMenu2, $SbGapBuiltL, $SbStackL, $SbGapBuiltA, $SbStackA, $SbGapBuiltC, $SbStackC, $SbGapIconsL, $SbGapIconsA) $null } 'NOT RUN(no ledger; reading: unparsed=2 unmaterialized=color_picker:2,layers_panel_content:16 icon-text=layers_panel_content:36)'
Test-Case 'gaps: the sitting build against a ledger naming its gaps -> PASS listing them' { Get-SbShellGapVerdict @($SbGapMenu2, $SbGapBuiltL, $SbStackL, $SbGapBuiltA, $SbStackA, $SbGapBuiltC, $SbStackC, $SbGapIconsL, $SbGapIconsA) $SbGapLedgerSitting } 'PASS(known: unparsed unmaterialized=color_picker,layers_panel_content icon-text=layers_panel_content; panels=3)'
Test-Case 'gaps: the sitting build against an EMPTY ledger -> FAIL naming each new gap (findings 2, 4, 5, 13)' { Get-SbShellGapVerdict @($SbGapMenu2, $SbGapBuiltL, $SbStackL, $SbGapBuiltA, $SbStackA, $SbGapBuiltC, $SbStackC, $SbGapIconsL, $SbGapIconsA) $SbGapLedgerNone } 'FAIL(new: unparsed=2 unmaterialized=color_picker:2,layers_panel_content:16 icon-text=layers_panel_content:36)'
Test-Case 'gaps: a clean build against an empty ledger -> PASS' { Get-SbShellGapVerdict @($SbGapMenu0, $SbGapBuiltA, $SbStackA, $SbGapIconsA) $SbGapLedgerNone } 'PASS(known: none; panels=1)'
Test-Case 'gaps: a ledgered gap that is GONE -> FAIL, so the ledger shrinks (a ratchet both ways)' { Get-SbShellGapVerdict @($SbGapMenu0, $SbGapBuiltL0, $SbStackL0, $SbGapIconsL0) $SbGapLedgerSitting } 'FAIL(fixed, strike from the ledger: unparsed unmaterialized=layers_panel_content icon-text=layers_panel_content)'
Test-Case 'gaps: a panel REBUILT clean is judged by its LAST build' { Get-SbShellGapVerdict @($SbGapMenu0, $SbGapBuiltL, $SbStackL, $SbGapBuiltL0, $SbStackL0, $SbGapIconsL, $SbGapIconsL0) $SbGapLedgerNone } 'PASS(known: none; panels=1)'
Test-Case 'gaps: a ledgered panel NOT BUILT this run is not judged' { Get-SbShellGapVerdict @($SbGapMenu2, $SbGapBuiltA, $SbStackA, $SbGapIconsA) $SbGapLedgerSitting } 'PASS(known: unparsed; panels=1)'
Test-Case 'gaps: no MENU row -> NOT RUN, the unparsed count was never read' { Get-SbShellGapVerdict @($SbGapBuiltA, $SbStackA, $SbGapIconsA) $SbGapLedgerNone } 'NOT RUN(no MENU row with shortcuts-unparsed=)'
Test-Case 'gaps: no PANEL BUILT row -> NOT RUN, nothing was built to count' { Get-SbShellGapVerdict @($SbGapMenu0) $SbGapLedgerNone } 'NOT RUN(no PANEL BUILT row)'
Test-Case 'gaps: a PANEL BUILT row without unmaterialized= -> NOT RUN naming the panel, never a zero' { Get-SbShellGapVerdict @($SbGapMenu0, ($SbGapBuiltA -replace ' unmaterialized=0', '')) $SbGapLedgerNone } 'NOT RUN(PANEL BUILT panel=align_panel_content carries no readable unmaterialized=)'
Test-Case 'gaps: icon failures count with icon text (an icon that failed to load drew as text)' { Get-SbShellGapVerdict @($SbGapMenu0, $SbGapBuiltA, $SbStackA, ($SbGapIconsA -replace ' failed=0', ' failed=1')) $SbGapLedgerNone } 'FAIL(new: icon-text=align_panel_content:1)'
Test-Case 'gaps: a RUSTOK-prefixed row reads the same (the verdict prefix is optional)' { Get-SbShellGapVerdict @(($SbGapMenu2 -replace "`tMENU ", "`tRUSTOK MENU "), $SbGapBuiltA, $SbStackA, $SbGapIconsA) $SbGapLedgerNone } 'FAIL(new: unparsed=2)'
Test-Case 'gaps: a frozen ledger is the old ledger plus this run, never minus a panel it did not build' { $l = New-SbShellGapLedger (Get-SbShellGaps @($SbGapMenu0, $SbGapBuiltL, $SbStackL, $SbGapBuiltA, $SbStackA, $SbGapIconsL)) ([pscustomobject]@{ unparsed = $true; unmaterialized = @('color_picker'); icon_text = @() }); "$($l.unparsed) $($l.unmaterialized -join ',') $($l.icon_text -join ',')" } 'True color_picker,layers_panel_content layers_panel_content'
Test-Case 'gaps: a ledger frozen from the sitting build then judges that build PASS (seed, then ratchet)' { $rows = @($SbGapMenu2, $SbGapBuiltL, $SbStackL, $SbGapBuiltA, $SbStackA, $SbGapBuiltC, $SbStackC, $SbGapIconsL, $SbGapIconsA); Get-SbShellGapVerdict $rows (New-SbShellGapLedger (Get-SbShellGaps $rows) $null) } 'PASS(known: unparsed unmaterialized=color_picker,layers_panel_content icon-text=layers_panel_content; panels=3)'
Test-Case 'gaps: a ledger read from JSON with EMPTY lists judges a clean build PASS' { Get-SbShellGapVerdict @($SbGapMenu0, $SbGapBuiltA, $SbStackA, $SbGapIconsA) ('{"unparsed": false, "unmaterialized": [], "icon_text": []}' | ConvertFrom-Json) } 'PASS(known: none; panels=1)'
$SbClipRows = @($SbGapMenu0, $SbGapBuiltS, $SbStackS, $SbGapClipR, $SbGapClipG)
$SbClipLedgerBoth = [pscustomobject]@{ unparsed = $false; unmaterialized = @(); icon_text = @(); clipped = @('swatch_options/so_g_ws', 'swatch_options/so_r_ws') }
Test-Case 'clip: CONTROL -- the PANEL BUILT fixture carries the fields the reader reads' { "$(Get-SbField $SbGapBuiltS 'clipped') $(Get-SbField $SbGapBuiltS 'clip-walked') $(Get-SbField $SbGapClipR 'id')" } '2 55 so_r_ws'
Test-Case 'clip: finding 15 read with NO ledger -> the reading, keyed panel/id, never a pass' { Get-SbShellGapVerdict $SbClipRows $null } 'NOT RUN(no ledger; reading: clipped=swatch_options/so_g_ws,swatch_options/so_r_ws)'
Test-Case 'clip: finding 15 against an EMPTY ledger -> FAIL naming each clipped leaf' { Get-SbShellGapVerdict $SbClipRows $SbGapLedgerNone } 'FAIL(new: clipped=swatch_options/so_g_ws,swatch_options/so_r_ws)'
Test-Case 'clip: a ledgered clip does not hide a SECOND clip in the same panel (keyed by leaf, not panel)' { Get-SbShellGapVerdict $SbClipRows ([pscustomobject]@{ unparsed = $false; unmaterialized = @(); icon_text = @(); clipped = @('swatch_options/so_r_ws') }) } 'FAIL(new: clipped=swatch_options/so_g_ws)'
Test-Case 'clip: both clips ledgered -> PASS listing them' { Get-SbShellGapVerdict $SbClipRows $SbClipLedgerBoth } 'PASS(known: clipped=swatch_options/so_g_ws,swatch_options/so_r_ws; panels=1)'
Test-Case 'clip: a ledgered clip that is GONE when its panel rebuilt -> FAIL as fixed (red backwards: #770 restores this)' { Get-SbShellGapVerdict @($SbGapMenu0, $SbGapBuiltS, $SbStackS, $SbGapClipR, $SbGapClipG, $SbGapBuiltS0, $SbStackS0) $SbClipLedgerBoth } 'FAIL(fixed, strike from the ledger: clipped=swatch_options/so_g_ws,swatch_options/so_r_ws)'
Test-Case 'clip: a ledgered clip whose panel was NOT BUILT this run is not judged' { Get-SbShellGapVerdict @($SbGapMenu0, $SbGapBuiltA, $SbStackA, $SbGapIconsA) $SbClipLedgerBoth } 'PASS(known: none; panels=1)'
Test-Case 'clip: a clip row from an EARLIER build of the panel is not counted' { Get-SbShellGapVerdict @($SbGapMenu0, $SbGapBuiltS, $SbStackS, $SbGapClipR, $SbGapClipG, $SbGapBuiltS0, $SbStackS0) $SbGapLedgerNone } 'PASS(known: none; panels=1)'
Test-Case 'clip: a PANEL BUILT row without clipped= -> NOT RUN naming the panel, never a zero' { Get-SbShellGapVerdict @($SbGapMenu0, ($SbGapBuiltA -replace ' clipped=0', '')) $SbGapLedgerNone } 'NOT RUN(PANEL BUILT panel=align_panel_content carries no readable clipped= and clip-walked=)'
Test-Case 'clip: a walk that examined NOTHING on a panel with leaves -> NOT RUN, never "nothing clipped"' { Get-SbShellGapVerdict @($SbGapMenu0, ($SbGapBuiltA -replace 'clip-walked=40', 'clip-walked=0')) $SbGapLedgerNone } 'NOT RUN(PANEL BUILT panel=align_panel_content build=1 walked no descendant for its clip check (clip-walked=0, leaves=20))'
Test-Case 'clip: a count that disagrees with its rows -> NOT RUN (the producer''s two witnesses disagree)' { Get-SbShellGapVerdict @($SbGapMenu0, $SbGapBuiltS, $SbStackS, $SbGapClipR) $SbGapLedgerNone } 'NOT RUN(PANEL BUILT panel=swatch_options says clipped=2 but 1 PANEL CLIPPED row(s) carry its build)'
Test-Case 'clip: a JSON ledger with NO clipped key judges a clip NEW (a missing list is not an off switch)' { Get-SbShellGapVerdict $SbClipRows ('{"unparsed": false, "unmaterialized": [], "icon_text": []}' | ConvertFrom-Json) } 'FAIL(new: clipped=swatch_options/so_g_ws,swatch_options/so_r_ws)'
Test-Case 'clip: a frozen ledger keeps the old clips and adds this run''s' { $l = New-SbShellGapLedger (Get-SbShellGaps $SbClipRows) ([pscustomobject]@{ unparsed = $false; unmaterialized = @(); icon_text = @(); clipped = @('color_panel_content/cp_h') }); $l.clipped -join ',' } 'color_panel_content/cp_h,swatch_options/so_g_ws,swatch_options/so_r_ws'
Test-Case 'clip: a ledger frozen from finding 15 then judges that build PASS (seed, then ratchet)' { Get-SbShellGapVerdict $SbClipRows (New-SbShellGapLedger (Get-SbShellGaps $SbClipRows) $null) } 'PASS(known: clipped=swatch_options/so_g_ws,swatch_options/so_r_ws; panels=1)'
# O97 RUNG C (design 2026-10-31 §3): THE STRUCTURAL READ. Fixtures are the
# PaneView.ReportStacking format strings, field for field: finding 12 is the
# Color panel's fill/stroke widget with fill_on_top on (the plan puts fill_swatch
# over stroke_swatch at the overlap's centre, 27.2x27.2) and the compositor met
# stroke_swatch first; finding 6 is two Layers rows whose select squares drew no
# border. Seq 8 is the same panel drawn clean (red backwards: #768 restores it).
$SbGapBuiltK = $SbGapBuiltA -replace 'align_panel_content', 'color_panel_content'
$SbStackK7 = 'SB_MODE=(default:offscreen)	PANEL STACKED panel=color_panel_content seq=7 build=1 z-planned=2 z-read=2 z-probes=1 z-unresolved=0 borders-judged=0 misdrawn=1'
$SbStackK8 = 'SB_MODE=(default:offscreen)	PANEL STACKED panel=color_panel_content seq=8 build=1 z-planned=2 z-read=2 z-probes=1 z-unresolved=0 borders-judged=0 misdrawn=0'
$SbMisZ7 = 'SB_MODE=(default:offscreen)	PANEL MISDRAWN panel=color_panel_content seq=7 kind=zorder id=fill_swatch under=stroke_swatch drawn=stroke_swatch at=27.2x27.2'
$SbStackLB = 'SB_MODE=(default:offscreen)	PANEL STACKED panel=layers_panel_content seq=2 build=2 z-planned=0 z-read=0 z-probes=0 z-unresolved=0 borders-judged=2 misdrawn=2'
$SbMisB1 = 'SB_MODE=(default:offscreen)	PANEL MISDRAWN panel=layers_panel_content seq=2 kind=border id=lp_select path=0.0.2 why=none'
$SbMisB2 = 'SB_MODE=(default:offscreen)	PANEL MISDRAWN panel=layers_panel_content seq=2 kind=border id=lp_select path=0.1.2 why=none'
$SbZRows = @($SbGapMenu0, $SbGapBuiltK, $SbStackK7, $SbMisZ7)
$SbZLedger = [pscustomobject]@{ unparsed = $false; unmaterialized = @(); icon_text = @(); misdrawn = @('color_panel_content/zorder/fill_swatch') }
Test-Case 'stack: CONTROL -- the fixtures carry the fields the reader reads' { "$(Get-SbField $SbStackK7 'seq') $(Get-SbField $SbStackK7 'z-read') $(Get-SbField $SbStackK7 'misdrawn') $(Get-SbField $SbMisZ7 'kind') $(Get-SbField $SbMisZ7 'id')" } '7 2 1 zorder fill_swatch'
Test-Case 'stack: finding 12 read with NO ledger -> the reading, keyed panel/kind/id, never a pass' { Get-SbShellGapVerdict $SbZRows $null } 'NOT RUN(no ledger; reading: misdrawn=color_panel_content/zorder/fill_swatch)'
Test-Case 'stack: finding 12 against an EMPTY ledger -> FAIL naming the misdrawn leaf' { Get-SbShellGapVerdict $SbZRows $SbGapLedgerNone } 'FAIL(new: misdrawn=color_panel_content/zorder/fill_swatch)'
Test-Case 'stack: finding 6, two rows whose select squares drew no border -> FAIL, one key for the repeated id' { Get-SbShellGapVerdict @($SbGapMenu0, $SbGapBuiltL0, $SbStackLB, $SbMisB1, $SbMisB2) $SbGapLedgerNone } 'FAIL(new: misdrawn=layers_panel_content/border/lp_select)'
Test-Case 'stack: a ledgered misdraw GONE at the panel''s last draw -> FAIL as fixed (red backwards)' { Get-SbShellGapVerdict @($SbZRows + $SbStackK8) $SbZLedger } 'FAIL(fixed, strike from the ledger: misdrawn=color_panel_content/zorder/fill_swatch)'
Test-Case 'stack: a misdrawn row from an EARLIER draw of the panel is not counted' { Get-SbShellGapVerdict @($SbZRows + $SbStackK8) $SbGapLedgerNone } 'PASS(known: none; panels=1)'
Test-Case 'stack: a ledgered misdraw whose panel did not draw this run is not judged' { Get-SbShellGapVerdict @($SbGapMenu0, $SbGapBuiltA, $SbStackA) $SbZLedger } 'PASS(known: none; panels=1)'
Test-Case 'stack: a built panel with NO STACKED row -> NOT RUN, never "nothing misdrawn"' { Get-SbShellGapVerdict @($SbGapMenu0, $SbGapBuiltA) $SbGapLedgerNone } 'NOT RUN(PANEL BUILT panel=align_panel_content has no PANEL STACKED row (the structural read did not run))'
Test-Case 'stack: a probe the compositor could not resolve -> NOT RUN naming the draw' { Get-SbShellGapVerdict @($SbGapMenu0, $SbGapBuiltK, ($SbStackK8 -replace 'z-unresolved=0', 'z-unresolved=1')) $SbGapLedgerNone } 'NOT RUN(PANEL STACKED panel=color_panel_content seq=8 has z-unresolved=1: a draw-order probe met neither leaf)'
Test-Case 'stack: a planned z the shell could not read -> NOT RUN (a reader that read none is no pass)' { Get-SbShellGapVerdict @($SbGapMenu0, $SbGapBuiltK, ($SbStackK8 -replace 'z-read=2', 'z-read=0')) $SbGapLedgerNone } 'NOT RUN(PANEL STACKED panel=color_panel_content seq=8 read 0 of 2 planned z_index value(s))'
Test-Case 'stack: a count that disagrees with its rows -> NOT RUN (the producer''s two witnesses disagree)' { Get-SbShellGapVerdict @($SbGapMenu0, $SbGapBuiltK, $SbStackK7) $SbGapLedgerNone } 'NOT RUN(PANEL STACKED panel=color_panel_content says misdrawn=1 but 0 PANEL MISDRAWN row(s) carry its seq)'
Test-Case 'stack: an unknown kind -> NOT RUN, never a silent class' { Get-SbShellGapVerdict @($SbGapMenu0, $SbGapBuiltK, $SbStackK7, ($SbMisZ7 -replace 'kind=zorder', 'kind=pixel')) $SbGapLedgerNone } "NOT RUN(PANEL MISDRAWN panel=color_panel_content carries no known kind= (read 'pixel'))"
Test-Case 'stack: a STACKED row missing a count -> NOT RUN naming the field, never a zero' { Get-SbShellGapVerdict @($SbGapMenu0, $SbGapBuiltK, ($SbStackK7 -replace ' z-probes=1', ''), $SbMisZ7) $SbGapLedgerNone } 'NOT RUN(PANEL STACKED panel=color_panel_content carries no readable z-probes=)'
Test-Case 'stack: a JSON ledger with NO misdrawn key judges a misdraw NEW (a missing list is not an off switch)' { Get-SbShellGapVerdict $SbZRows ('{"unparsed": false, "unmaterialized": [], "icon_text": [], "clipped": []}' | ConvertFrom-Json) } 'FAIL(new: misdrawn=color_panel_content/zorder/fill_swatch)'
Test-Case 'stack: a frozen ledger keeps the old misdraws and adds this run''s' { $l = New-SbShellGapLedger (Get-SbShellGaps $SbZRows) ([pscustomobject]@{ unparsed = $false; unmaterialized = @(); icon_text = @(); misdrawn = @('layers_panel_content/border/lp_select') }); $l.misdrawn -join ',' } 'color_panel_content/zorder/fill_swatch,layers_panel_content/border/lp_select'
Test-Case 'stack: a ledger frozen from finding 12 then judges that build PASS (seed, then ratchet)' { Get-SbShellGapVerdict $SbZRows (New-SbShellGapLedger (Get-SbShellGaps $SbZRows) $null) } 'PASS(known: misdrawn=color_panel_content/zorder/fill_swatch; panels=1)'

# O97 read=tree, step 1: the CENSUS of what each plan kind renders as. The plan
# leaf carries `type` (the widget kind) and the UIA row carries `type` (the
# ControlType), joined by id. No expected map is typed here: the map is MEASURED
# on the box over every panel first, then frozen from that measurement. A
# placeholder (an unbuilt kind) renders as a Text, so `element_preview->Text`
# in the census is finding 5 read off the tree.
# ---------------------------------------------------------------------------
function New-SbKindLeaf([string]$Id, [string]$Type) { [ordered]@{ path = @(0); type = $Type; id = $Id; values = @{} } }
function New-SbKindRow([string]$Id, [string]$Type) { [ordered]@{ id = $Id; type = $Type; enabled = $true; offscreen = $false; name = '' } }
$kPlan = [ordered]@{ leaves = @((New-SbKindLeaf 'b1' 'button'), (New-SbKindLeaf 'b2' 'button'), (New-SbKindLeaf 'p1' 'element_preview'), (New-SbKindLeaf 't1' 'toggle'), (New-SbKindLeaf '' 'text')) } | ConvertTo-Json -Depth 6
$kUia = [ordered]@{ pid = 1; session = 1; error = $null; count = 3; rows = @((New-SbKindRow 'b1' 'Button'), (New-SbKindRow 'b2' 'Button'), (New-SbKindRow 'p1' 'Text')) } | ConvertTo-Json -Depth 4
Test-Case 'kinds: the census joins plan kind to UIA type by id, counted, sorted' { Get-SbRenderedKinds -Plan $kPlan -Uia $kUia } 'button->Button:2 element_preview->Text:1 toggle->ABSENT:1'
Test-Case 'kinds: an id-less leaf is not in the census (it cannot be joined)' { (Get-SbRenderedKinds -Plan $kPlan -Uia $kUia) -match 'text->' } 'False'
Test-Case 'kinds: a uia error is a REFUSAL, never an empty census' { Get-SbRenderedKinds -Plan $kPlan -Uia ([ordered]@{ pid = 1; error = 'no top-level UIA element'; rows = @() } | ConvertTo-Json) } 'REFUSED: uia error: no top-level UIA element'
Test-Case 'kinds: a plan with no addressable leaf is a REFUSAL' { Get-SbRenderedKinds -Plan ([ordered]@{ leaves = @((New-SbKindLeaf '' 'text')) } | ConvertTo-Json -Depth 6) -Uia $kUia } 'REFUSED: the plan has no addressable leaf'
Test-Case 'kinds: a repeated id counts every rendered copy against its kind' { Get-SbRenderedKinds -Plan ([ordered]@{ leaves = @((New-SbKindLeaf 'r' 'icon_button'), (New-SbKindLeaf 'r' 'icon_button')) } | ConvertTo-Json -Depth 6) -Uia ([ordered]@{ pid = 1; error = $null; rows = @((New-SbKindRow 'r' 'Button'), (New-SbKindRow 'r' 'Text')) } | ConvertTo-Json -Depth 4) } 'icon_button->Button:1 icon_button->Text:1'

# O97 read=tree, step 2: the census judged against the MEASURED map
# (e2e_baselines/uia_kinds.json, derived from flask STATUS 728's 16 KINDS
# lines). A pair the map allows passes; a ledgered known-bad pair passes NAMED;
# any other pair FAILS as new. One-way: a known pair absent from ONE panel's
# census is not evidence it is fixed, so nothing is struck by this verdict.
$kMap = '{"allowed": {"icon_button": ["Button"], "checkbox": ["Button", "CheckBox"], "text": ["Text"]}, "known": ["element_preview->Text"]}' | ConvertFrom-Json
Test-Case 'kinds verdict: allowed pairs only -> PASS with the pair count' { Test-SbRenderedKinds 'checkbox->Button:12 checkbox->CheckBox:1 icon_button->Button:3' $kMap } 'PASS(pairs=3; known: none)'
Test-Case 'kinds verdict: a ledgered known pair passes, NAMED' { Test-SbRenderedKinds 'element_preview->Text:1 icon_button->Button:3' $kMap } 'PASS(pairs=2; known: element_preview->Text)'
Test-Case 'kinds verdict: a placeholder of a kind the map allows elsewhere FAILS as new' { Test-SbRenderedKinds 'icon_button->Text:1 icon_button->Button:2' $kMap } 'FAIL(new: icon_button->Text:1)'
Test-Case 'kinds verdict: a kind the map has never seen FAILS as new' { Test-SbRenderedKinds 'tree_view->Custom:1' $kMap } 'FAIL(new: tree_view->Custom:1)'
Test-Case 'kinds verdict: a visible leaf that did not render FAILS as new' { Test-SbRenderedKinds 'text->ABSENT:1' $kMap } 'FAIL(new: text->ABSENT:1)'
Test-Case 'kinds verdict: a refused census is NOT RUN, never a pass' { Test-SbRenderedKinds 'REFUSED: the plan does not parse' $kMap } 'NOT RUN(REFUSED: the plan does not parse)'
Test-Case 'kinds verdict: an empty census is NOT RUN, never a pass' { Test-SbRenderedKinds '' $kMap } 'NOT RUN(empty census)'
Test-Case 'kinds verdict: no map is NOT RUN carrying the census' { Test-SbRenderedKinds 'icon_button->Button:3' $null } 'NOT RUN(no map; census: icon_button->Button:3)'
# separator-peer (flask STATUS 732): the separator renders as Separator, so the map allows it and no longer lists separator->ABSENT as known: 17 kinds, 2 known.
# The engine-opened dialogs (flask STATUS 795, jas 796): four kinds the 16 panels
# never carried, measured on the box: radio -> RadioButton (built so on purpose,
# PaneView.cs), and reference_point_widget, color_gradient and color_hue_bar ->
# Custom (custom-drawn, as color_bar is). radio_group and icon_button_group read
# ABSENT there: their rows (RadioGroupRow, IconGroupRow) were StackPanels with no
# automation peer, so the leaf's id reached no reader. Each now has a Group peer,
# measured through -EngineOpen (color_picker, artboard_options): 23 kinds, 2 known.
Test-Case 'kinds verdict: CONTROL -- the shipped map parses and names every kind flask measured' { $m = Get-Content -Raw (Join-Path $PSScriptRoot 'e2e_baselines\uia_kinds.json') | ConvertFrom-Json; "$(@($m.allowed.PSObject.Properties).Count) $(@($m.known).Count)" } '26 0'
# jas STATUS-flask 967: a placeholder is a PlaceholderTile since #1008, whose peer
# reports Custom (the O97 nightly 11-20 read placeholder->Custom:2 under
# opacity_panel_content, and flask re-read it at c6986144). No shell path still
# draws a placeholder as Text, so placeholder->Text is struck from known: 26 kinds, 0 known.
Test-Case 'kinds verdict: the shipped map passes the Opacity panel census flask read on the box (STATUS-flask 967)' { $m = Get-Content -Raw (Join-Path $PSScriptRoot 'e2e_baselines\uia_kinds.json') | ConvertFrom-Json; Test-SbRenderedKinds 'button->Button:1 checkbox->CheckBox:2 icon_button->Button:2 number_input->Edit:1 placeholder->Custom:2 select->ComboBox:1' $m } 'PASS(pairs=6; known: none)'
Test-Case 'kinds verdict: a placeholder drawn as Text again FAILS as new (the struck known pair)' { $m = Get-Content -Raw (Join-Path $PSScriptRoot 'e2e_baselines\uia_kinds.json') | ConvertFrom-Json; Test-SbRenderedKinds 'placeholder->Text:1' $m } 'FAIL(new: placeholder->Text:1)'

Test-Case 'ledger text: CRLF becomes LF, with exactly one trailing LF (flask STATUS 730)' { $t = ConvertTo-SbLfText ("{`r`n  `"a`": 1`r`n}`r`n`r`n"); "$($t.Contains("`r")) $($t.EndsWith("}`n")) $($t.Length)" } 'False True 13'
Test-Case 'ledger text: an LF-only text without a trailing LF gains one' { (ConvertTo-SbLfText "x`ny").Length } '4'

# O97 nightly, the box preflight (flask STATUS 739; the helm's ruling on it):
# a box that cannot take a run reads NOT RUN, never red, so a modal or a
# pending reboot can never be tallied as failures. The snapshot is what
# Read-SbBoxSnapshot gathers: session 0's half (console session, explorer's
# sessions, LogonUI, the reboot keys) and the rows box_windows.ps1 writes from
# session 1, the only session that can see the desktop.
function New-SbBoxSnap {
    param([int]$Console = 1, [int[]]$Explorer = @(1), [bool]$LogonUI = $false, [int[]]$LogonUISessions = $null,
          [int[]]$Consent = @(),
          [string[]]$Reboot = @(), $Rows = @('BOX WINDOWS session=1 screen=0,0,2560,1440 topmost=1',
                                           'TOPMOST process=explorer rect=0,1392,2560,1440 class=Shell_TrayWnd'))
    # -LogonUI $true is shorthand for a LogonUI in the console session.
    $lui = if ($null -ne $LogonUISessions) { $LogonUISessions } elseif ($LogonUI) { @($Console) } else { @() }
    return @{ ConsoleSession = $Console; ExplorerSessions = $Explorer; LogonUISessions = $lui;
              ConsentSessions = $Consent; RebootPending = $Reboot; WindowRows = $Rows }
}
$boxHead = 'BOX WINDOWS session=1 screen=0,0,2560,1440 topmost=2'
$boxTray = 'TOPMOST process=explorer rect=0,1392,2560,1440 class=Shell_TrayWnd'
Test-Case 'box: an unlocked desktop with only the taskbar topmost is READY' { Get-SbBoxReadiness (New-SbBoxSnap) } 'READY'
Test-Case 'box: LogonUI running is NOT RUN (locked), never red' { Get-SbBoxReadiness (New-SbBoxSnap -LogonUI $true) } 'NOT RUN(box: locked: LogonUI is running)'
Test-Case 'box: a pending reboot is NOT RUN naming its source' { Get-SbBoxReadiness (New-SbBoxSnap -Reboot @('WU RebootRequired')) } 'NOT RUN(box: reboot pending: WU RebootRequired)'
Test-Case 'box: two reboot sources are both named' { Get-SbBoxReadiness (New-SbBoxSnap -Reboot @('WU RebootRequired', 'CBS RebootPending')) } 'NOT RUN(box: reboot pending: WU RebootRequired, CBS RebootPending)'
Test-Case 'box: a full-screen topmost modal (the 10-13 post-update dim) is NOT RUN naming it' {
    Get-SbBoxReadiness (New-SbBoxSnap -Rows @($boxHead, $boxTray, 'TOPMOST process=PickerHost rect=0,0,2560,1440 class=Shell_SystemDim')) } 'NOT RUN(box: a topmost window is up: class=Shell_SystemDim process=PickerHost owner=unread rect=0,0,2560,1440)'
Test-Case 'box: a class name with a space is read whole (class is the last field)' {
    Get-SbBoxReadiness (New-SbBoxSnap -Rows @($boxHead, $boxTray, 'TOPMOST process=setup rect=100,100,600,400 class=Some Dialog Class')) } 'NOT RUN(box: a topmost window is up: class=Some Dialog Class process=setup owner=unread rect=100,100,600,400)'
Test-Case 'box: a topmost window entirely off the screen (minimized) is not an intruder' {
    Get-SbBoxReadiness (New-SbBoxSnap -Rows @($boxHead, $boxTray, 'TOPMOST process=tool rect=-32000,-32000,-31840,-31972 class=ToolWnd')) } 'READY'
Test-Case 'box: a topmost window touching the screen by its edge only is not an intruder' {
    Get-SbBoxReadiness (New-SbBoxSnap -Rows @($boxHead, $boxTray, 'TOPMOST process=tool rect=2560,0,2800,200 class=ToolWnd')) } 'READY'
# Row 199 (flask STATUS-flask 978): every app stop leaves the taskbar's hover
# popup up until the next input -- explorer, Xaml_WindowedPopupClass, owned by
# Shell_TrayWnd, 54x42 at 1032,1347 on the box -- and the gate read it as an
# intruder, so a night that re-reads the box after a red item went NOT RUN.
# Only THAT shape is excused: the taskbar's owner, and no larger than 96x96.
$boxPop = 'TOPMOST process=explorer rect=1032,1347,1086,1389 owner=Shell_TrayWnd class=Xaml_WindowedPopupClass'
Test-Case 'box: the taskbar hover popup (owner Shell_TrayWnd, 54x42) is not an intruder' {
    Get-SbBoxReadiness (New-SbBoxSnap -Rows @($boxHead, $boxTray, $boxPop)) } 'READY'
Test-Case 'box: the same popup with no owner field (an older read) is still an intruder' {
    Get-SbBoxReadiness (New-SbBoxSnap -Rows @($boxHead, $boxTray, 'TOPMOST process=explorer rect=1032,1347,1086,1389 class=Xaml_WindowedPopupClass')) } 'NOT RUN(box: a topmost window is up: class=Xaml_WindowedPopupClass process=explorer owner=unread rect=1032,1347,1086,1389)'
Test-Case 'box: a taskbar-owned popup larger than 96x96 is an intruder' {
    Get-SbBoxReadiness (New-SbBoxSnap -Rows @($boxHead, $boxTray, 'TOPMOST process=explorer rect=800,600,1400,1000 owner=Shell_TrayWnd class=Xaml_WindowedPopupClass')) } 'NOT RUN(box: a topmost window is up: class=Xaml_WindowedPopupClass process=explorer owner=Shell_TrayWnd rect=800,600,1400,1000)'
Test-Case 'box: a small popup owned by anything else is an intruder' {
    Get-SbBoxReadiness (New-SbBoxSnap -Rows @($boxHead, $boxTray, 'TOPMOST process=explorer rect=1032,1347,1086,1389 owner=none class=Xaml_WindowedPopupClass')) } 'NOT RUN(box: a topmost window is up: class=Xaml_WindowedPopupClass process=explorer owner=none rect=1032,1347,1086,1389)'
# jas STATUS-flask 980: the excuse names the PROCESS and the CLASS too, each
# pinned by its own arm. The rect is in the window read's own unit: box_windows
# runs DPI-unaware (screen=2560x1440 on a 3840x2160 panel), so a 54x42 popup
# reads 54x42 at any display scale; a DPI-AWARE reader would read it larger.
Test-Case 'box: a small taskbar-owned popup from another process is an intruder' {
    Get-SbBoxReadiness (New-SbBoxSnap -Rows @($boxHead, $boxTray, 'TOPMOST process=setup rect=1032,1347,1086,1389 owner=Shell_TrayWnd class=Xaml_WindowedPopupClass')) } 'NOT RUN(box: a topmost window is up: class=Xaml_WindowedPopupClass process=setup owner=Shell_TrayWnd rect=1032,1347,1086,1389)'
Test-Case 'box: a small taskbar-owned explorer window of another class is an intruder' {
    Get-SbBoxReadiness (New-SbBoxSnap -Rows @($boxHead, $boxTray, 'TOPMOST process=explorer rect=1032,1347,1086,1389 owner=Shell_TrayWnd class=PickerHost')) } 'NOT RUN(box: a topmost window is up: class=PickerHost process=explorer owner=Shell_TrayWnd rect=1032,1347,1086,1389)'
Test-Case 'box: an owner field before a class with spaces still reads the whole class' {
    Get-SbBoxReadiness (New-SbBoxSnap -Rows @($boxHead, $boxTray, 'TOPMOST process=setup rect=100,100,600,400 owner=none class=Some Dialog Class')) } 'NOT RUN(box: a topmost window is up: class=Some Dialog Class process=setup owner=none rect=100,100,600,400)'
Test-Case 'box: no window rows at all is NOT RUN, never READY (the read did not run)' { Get-SbBoxReadiness (New-SbBoxSnap -Rows $null) } 'NOT RUN(box: the session-1 window read wrote no BOX WINDOWS row)'
Test-Case 'box: TOPMOST rows without the header are NOT RUN, never READY' { Get-SbBoxReadiness (New-SbBoxSnap -Rows @($boxTray)) } 'NOT RUN(box: the session-1 window read wrote no BOX WINDOWS row)'
Test-Case 'box: a window read from another session is NOT RUN (it saw another desktop)' {
    Get-SbBoxReadiness (New-SbBoxSnap -Rows @('BOX WINDOWS session=0 screen=0,0,1024,768 topmost=0')) } 'NOT RUN(box: the window read ran in session 0, not console session 1)'
Test-Case 'box: a torn read (fewer TOPMOST rows than its header counts) is NOT RUN' {
    Get-SbBoxReadiness (New-SbBoxSnap -Rows @($boxHead, $boxTray)) } 'NOT RUN(box: the window read is torn: topmost=2 but 1 TOPMOST row(s))'
Test-Case 'box: an unreadable TOPMOST row is NOT RUN naming it, never skipped' {
    Get-SbBoxReadiness (New-SbBoxSnap -Rows @($boxHead, $boxTray, 'TOPMOST process=x rect=a,b,c,d class=Y')) } "NOT RUN(box: unreadable window row: 'TOPMOST process=x rect=a,b,c,d class=Y')"
Test-Case 'box: no explorer in the console session is NOT RUN (no interactive user)' { Get-SbBoxReadiness (New-SbBoxSnap -Explorer @(2)) } 'NOT RUN(box: no interactive user: explorer is not running in console session 1)'
Test-Case 'box: every reason is named, in a fixed order' {
    Get-SbBoxReadiness (New-SbBoxSnap -LogonUI $true -Reboot @('CBS RebootPending') -Rows @($boxHead, $boxTray, 'TOPMOST process=PickerHost rect=0,0,2560,1440 class=Shell_SystemDim')) } 'NOT RUN(box: locked: LogonUI is running; reboot pending: CBS RebootPending; a topmost window is up: class=Shell_SystemDim process=PickerHost owner=unread rect=0,0,2560,1440)'
# jas's two LOWs on #825. LOW 1: LogonUI is judged by SESSION, so a login
# screen in another session (RDP) is not the console's lock. LOW 2: a UAC
# prompt is drawn on the secure desktop, which a session-1 window read cannot
# see, but consent.exe runs in the session it prompts, so it is read there.
Test-Case 'box: a LogonUI in another session (an RDP login screen) is not the console''s lock' { Get-SbBoxReadiness (New-SbBoxSnap -LogonUISessions @(2)) } 'READY'
Test-Case 'box: a LogonUI in the console session is locked' { Get-SbBoxReadiness (New-SbBoxSnap -LogonUISessions @(2, 1)) } 'NOT RUN(box: locked: LogonUI is running)'
# The screen saver, which took every press of the nightly from 2026-12-26 on.
Test-Case 'saver: none up, nothing to do, whatever it would ask' { "$(Get-SbSaverStep 'no' 'no') $(Get-SbSaverStep 'no' 'yes') $(Get-SbSaverStep 'no' 'unreadable')" } 'none none none'
Test-Case 'saver: one without a password is ended, one with it or that cannot be read is a lock' { "$(Get-SbSaverStep 'yes' 'no') $(Get-SbSaverStep 'yes' 'yes') $(Get-SbSaverStep 'yes' 'unreadable')" } 'end locked locked'
Test-Case 'saver: unreadable is never none' { Get-SbSaverStep 'unreadable' 'no' } 'unreadable'
# In Windows PowerShell itself, which runs the harness on the box: there the call
# threw while it returned a number, and under pwsh it did not.
Test-Case 'saver: Windows PowerShell can ask it to end' {
    $said = & powershell -NoProfile -ExecutionPolicy Bypass -Command ". '$PSScriptRoot\screen_saver.ps1'; Initialize-SbSaver; try { [SbSaver]::End() } catch { 'threw' }"
    "$said" -cmatch '^(unreadable|\d+)$'
} 'True'
function Test-SaverBox([string]$Running, [string]$Asks) {
    Get-SbBoxReadiness (New-SbBoxSnap -Rows @('BOX WINDOWS session=1 screen=0,0,2560,1440 topmost=1', $boxTray, (Get-SbSaverRow $Running $Asks)))
}
Test-Case 'box: a screen saver that asks for a password is NOT RUN (locked)' { Test-SaverBox 'yes' 'yes' } 'NOT RUN(box: locked: a screen saver that asks for a password is up)'
Test-Case 'box: a screen saver that could not be read is NOT RUN' { Test-SaverBox 'unreadable' 'no' } 'NOT RUN(box: whether a screen saver is up could not be read)'
Test-Case 'box: a screen saver without a password is no reason, and no saver is none' { "$(Test-SaverBox 'yes' 'no') $(Test-SaverBox 'no' 'yes')" } 'READY READY'
Test-Case 'box: a UAC prompt (consent.exe) in the console session is NOT RUN' { Get-SbBoxReadiness (New-SbBoxSnap -Consent @(1)) } 'NOT RUN(box: a UAC prompt is up: consent.exe)'
Test-Case 'box: consent.exe in another session is not this console''s prompt' { Get-SbBoxReadiness (New-SbBoxSnap -Consent @(2)) } 'READY'

# jas's LOW on #826: the shell launches TOPMOST, so if it outlives a failed
# item, the stop re-read would see its own window and end the night NOT RUN,
# though an app that will not quit is an app defect (RED). The re-read names
# the shell to ignore; the start's read ignores nothing and stays strict.
$boxShell = 'TOPMOST process=SbWinUi rect=0,0,1600,1000 class=WinUIDesktopWin32WindowClass'
Test-Case 'box: the stop re-read ignores the shell''s own topmost window (an app that outlived its item stays RED)' {
    Get-SbBoxReadiness (New-SbBoxSnap -Rows @($boxHead, $boxTray, $boxShell)) -IgnoreProcess @('SbWinUi') } 'READY'
Test-Case 'box: with nothing ignored, the shell''s own topmost window is an intruder (the start stays strict)' {
    Get-SbBoxReadiness (New-SbBoxSnap -Rows @($boxHead, $boxTray, $boxShell)) } 'NOT RUN(box: a topmost window is up: class=WinUIDesktopWin32WindowClass process=SbWinUi owner=unread rect=0,0,1600,1000)'
Test-Case 'box: ignoring the shell hides no other process''s window' {
    Get-SbBoxReadiness (New-SbBoxSnap -Rows @('BOX WINDOWS session=1 screen=0,0,2560,1440 topmost=3', $boxTray, $boxShell, 'TOPMOST process=PickerHost rect=0,0,2560,1440 class=Shell_SystemDim')) -IgnoreProcess @('SbWinUi') } 'NOT RUN(box: a topmost window is up: class=Shell_SystemDim process=PickerHost owner=unread rect=0,0,2560,1440)'

# The nightly's quiet gate: the run drives the console's real mouse, so a box
# someone used in the last -MinIdleSeconds is NOT RUN (in use), never driven.
# box_windows.ps1 reads the console session's last input as a BOX IDLE row.
# The gate is opt-in: 0 (the default, an on-demand run) never asks.
$boxIdle = @('BOX WINDOWS session=1 screen=0,0,2560,1440 topmost=1', $boxTray, 'BOX IDLE seconds=1800')
Test-Case 'box quiet: idle past the floor is READY' { Get-SbBoxReadiness (New-SbBoxSnap -Rows $boxIdle) -MinIdleSeconds 600 } 'READY'
Test-Case 'box quiet: input inside the floor is NOT RUN (in use), never driven' {
    Get-SbBoxReadiness (New-SbBoxSnap -Rows @($boxIdle[0], $boxTray, 'BOX IDLE seconds=42')) -MinIdleSeconds 600 } 'NOT RUN(box: in use: the last input was 42 s ago, under 600)'
Test-Case 'box quiet: a floor with no BOX IDLE row is NOT RUN, never READY' {
    Get-SbBoxReadiness (New-SbBoxSnap) -MinIdleSeconds 600 } 'NOT RUN(box: the window read wrote no BOX IDLE row)'
Test-Case 'box quiet: an unreadable BOX IDLE row is NOT RUN naming it' {
    Get-SbBoxReadiness (New-SbBoxSnap -Rows @($boxIdle[0], $boxTray, 'BOX IDLE seconds=soon')) -MinIdleSeconds 600 } "NOT RUN(box: unreadable window row: 'BOX IDLE seconds=soon')"
Test-Case 'box quiet: no floor (0) never asks, so a read without the row is READY' { Get-SbBoxReadiness (New-SbBoxSnap) -MinIdleSeconds 0 } 'READY'
Test-Case 'box quiet: in use is named after the window findings' {
    Get-SbBoxReadiness (New-SbBoxSnap -Reboot @('WU RebootRequired') -Rows @($boxIdle[0], $boxTray, 'BOX IDLE seconds=5')) -MinIdleSeconds 600 } 'NOT RUN(box: reboot pending: WU RebootRequired; in use: the last input was 5 s ago, under 600)'

# THE START'S RE-CHECK. On 2026-12-11, 12-12 and 12-13 the nightly read the box
# once, at 22:16, found an explorer popup up, and ended NOT RUN; the receipts did
# not say which popup, because the refusal named neither its owner nor its rect
# (both are named now, in the arms above). Such a popup stays up until the next
# input (flask STATUS-flask 978), and an unattended box gets none, so waiting
# alone never clears it. Measured on the box on 12-16 by hovering along the
# taskbar: the clock's tooltip reads 200x74 and the tray's 105x42 to 137x58,
# owner Shell_TrayWnd, all past the 96x96 the gate excuses; one was still up 12 s
# after the last move, and one move took it down. So the start does two things:
# * when an explorer popup is the ONLY thing between the box and READY, and the
#   quiet gate says nobody is there, the pointer is moved once and the box is
#   read again (Test-SbBoxNudge decides; box_windows.ps1 -Nudge moves);
# * a box that is still not ready is read again every few minutes until
#   -RecheckMinutes, so a person who leaves at 22:20 no longer costs the night.
$boxHead3 = 'BOX WINDOWS session=1 screen=0,0,2560,1440 topmost=3'
$boxTip = 'TOPMOST process=explorer rect=2364,1315,2564,1389 owner=Shell_TrayWnd class=Xaml_WindowedPopupClass'
$boxCalm = 'BOX IDLE seconds=1800'
$boxBusy = 'BOX IDLE seconds=42'
$snTip = New-SbBoxSnap -Rows @($boxHead, $boxTray, $boxTip, $boxCalm)
$snReady = New-SbBoxSnap -Rows @($boxIdle[0], $boxTray, $boxCalm)
$snBusy = New-SbBoxSnap -Rows @($boxIdle[0], $boxTray, $boxBusy)
Test-Case 'box nudge: an explorer popup alone, on a quiet box, is worth one pointer move' { Test-SbBoxNudge $snTip 600 } 'True'
Test-Case 'box nudge: a READY box is never nudged' { Test-SbBoxNudge $snReady 600 } 'False'
Test-Case 'box nudge: with someone at the box (input inside the floor) the pointer is left alone' {
    Test-SbBoxNudge (New-SbBoxSnap -Rows @($boxHead, $boxTray, $boxTip, $boxBusy)) 600 } 'False'
Test-Case 'box nudge: with no quiet floor (0, an attended run) the pointer is left alone' { Test-SbBoxNudge $snTip 0 } 'False'
Test-Case 'box nudge: a popup beside a pending reboot is not nudged (the move could not make it READY)' {
    Test-SbBoxNudge (New-SbBoxSnap -Reboot @('WU RebootRequired') -Rows @($boxHead, $boxTray, $boxTip, $boxCalm)) 600 } 'False'
Test-Case 'box nudge: a popup beside another intruder is not nudged' {
    Test-SbBoxNudge (New-SbBoxSnap -Rows @($boxHead3, $boxTray, $boxTip, 'TOPMOST process=PickerHost rect=0,0,2560,1440 owner=none class=Shell_SystemDim', $boxCalm)) 600 } 'False'
Test-Case 'box nudge: another process''s popup of the same class is not nudged' {
    Test-SbBoxNudge (New-SbBoxSnap -Rows @($boxHead, $boxTray, 'TOPMOST process=setup rect=2364,1315,2564,1389 owner=none class=Xaml_WindowedPopupClass', $boxCalm)) 600 } 'False'
Test-Case 'box nudge: another explorer window is not nudged' {
    Test-SbBoxNudge (New-SbBoxSnap -Rows @($boxHead, $boxTray, 'TOPMOST process=explorer rect=0,0,2560,1440 owner=none class=XamlExplorerHostIslandWindow', $boxCalm)) 600 } 'False'

# The wait itself, over scripted reads: each read takes the next snapshot (the
# last one repeats), a nudging read is counted, and the clock moves only when
# the wait sleeps. Every arm prints how many reads, nudges and minutes it took,
# so a wait that never looked again cannot pass for one that did.
function Invoke-SbBoxWait($BoxSnaps, [int]$Recheck, [int]$Floor = 600, [switch]$First) {
    $tape = @{ at = 0; nudges = 0; slept = 0 }
    $w = Wait-SbBoxReady -MinIdleSeconds $Floor -RecheckMinutes $Recheck -EveryMinutes 5 `
        -Read { param([bool]$Move) if ($Move) { $tape.nudges++ }; $one = $BoxSnaps[[math]::Min($tape.at, $BoxSnaps.Count - 1)]; $tape.at++; $one } `
        -Sleep { param([int]$Pause) $tape.slept += $Pause } `
        -Minutes { $tape.slept }
    if ($First) { return $w.First }
    "$($w.Verdict) reads=$($w.Reads)/$($tape.at) nudges=$($tape.nudges) slept=$($tape.slept)"
}
Test-Case 'box wait: a READY box is read once, with no nudge and no wait' { Invoke-SbBoxWait @($snReady) 45 } 'READY reads=1/1 nudges=0 slept=0'
Test-Case 'box wait: the popup of 12-11 is cleared by one pointer move and the night runs' { Invoke-SbBoxWait @($snTip, $snReady) 45 } 'READY reads=2/2 nudges=1 slept=0'
Test-Case 'box wait: the read after the nudge does not count the nudge as someone at the box' { Invoke-SbBoxWait @($snTip, $snBusy) 45 } 'READY reads=2/2 nudges=1 slept=0'
Test-Case 'box wait: a person who leaves costs the wait, not the night' { Invoke-SbBoxWait @($snBusy, $snBusy, $snReady) 45 } 'READY reads=3/3 nudges=0 slept=10'
Test-Case 'box wait: a person who stays is NOT RUN at the limit, read to its end' { Invoke-SbBoxWait @($snBusy) 45 } 'NOT RUN(box: in use: the last input was 42 s ago, under 600) reads=10/10 nudges=0 slept=45'
Test-Case 'box wait: a popup the move does not clear is nudged ONCE, then read to the limit' { Invoke-SbBoxWait @($snTip) 45 } 'NOT RUN(box: a topmost window is up: class=Xaml_WindowedPopupClass process=explorer owner=Shell_TrayWnd rect=2364,1315,2564,1389) reads=11/11 nudges=1 slept=45'
Test-Case 'box wait: a limit of 0 reads once and refuses, as the nightly did' { Invoke-SbBoxWait @($snBusy, $snReady) 0 } 'NOT RUN(box: in use: the last input was 42 s ago, under 600) reads=1/1 nudges=0 slept=0'
Test-Case 'box wait: an attended run (no quiet floor) is refused at once, never waited or nudged' { Invoke-SbBoxWait @($snTip, $snReady) 45 0 } 'NOT RUN(box: a topmost window is up: class=Xaml_WindowedPopupClass process=explorer owner=Shell_TrayWnd rect=2364,1315,2564,1389) reads=1/1 nudges=0 slept=0'
Test-Case 'box wait: First is the FIRST read''s verdict, not the last refusal before READY' {
    Invoke-SbBoxWait @($snBusy, (New-SbBoxSnap -LogonUI $true), $snReady) 45 -First } 'NOT RUN(box: in use: the last input was 42 s ago, under 600)'
# The receipt keeps what the wait saw first. A night that was ready at once
# writes no line, so its receipt is today's, byte for byte.
Test-Case 'box wait: the receipt line names the reads, the minutes, the nudge and the FIRST verdict' {
    Get-SbBoxRecheckLine @{ Verdict = 'READY'; Reads = 3; Nudged = ''; First = 'NOT RUN(box: locked: LogonUI is running)' } 10.04
} 'BOX-RECHECK reads=3 minutes=10 nudged=0 first=NOT RUN(box: locked: LogonUI is running) (report: line 1 carries the last read)'
Test-Case 'box wait: one read writes no receipt line' { Get-SbBoxRecheckLine @{ Verdict = 'READY'; Reads = 1; Nudged = ''; First = 'READY' } 0.1 } ''
# Whether the move reached the session's input is the moving read's own row, so
# it rides the receipt; a read that wrote no such row says that instead.
$boxTipNo = 'NOT RUN(box: a topmost window is up: class=Xaml_WindowedPopupClass process=explorer owner=Shell_TrayWnd rect=2364,1315,2564,1389)'
function Get-SbBoxWaitLine($Moved) {
    $tip = $snTip
    # The limit is 0: this clock never moves, so with a limit above it a box that
    # stayed not ready would be read for ever, and a regression would hang the
    # suite instead of failing it.
    Get-SbBoxRecheckLine (Wait-SbBoxReady -MinIdleSeconds 600 -RecheckMinutes 0 -Sleep { } -Minutes { 0 } `
        -Read { param([bool]$Move) if ($Move) { $Moved } else { $tip } }) 0.2
}
Test-Case 'box wait: the move''s own evidence rides the receipt line' {
    Get-SbBoxWaitLine (New-SbBoxSnap -Rows @($boxIdle[0], $boxTray, 'BOX NUDGE idle-before=1800 idle-after=2', 'BOX IDLE seconds=2'))
} "BOX-RECHECK reads=2 minutes=0.2 nudged=1[idle-before=1800 idle-after=2] first=$boxTipNo (report: line 1 carries the last read)"
Test-Case 'box wait: a moving read that wrote no BOX NUDGE row says so' {
    Get-SbBoxWaitLine $snBusy
} "BOX-RECHECK reads=2 minutes=0.2 nudged=1[no BOX NUDGE row] first=$boxTipNo (report: line 1 carries the last read)"

# The nightly's verdict over one run: GREEN, RED, or NOT RUN, kept apart. NOT
# RUN when the box was not ready at the start, or went not ready mid-run (the
# runner re-reads the box after any failure and stops), or the run is torn.
# RED names the counts and the first failure; a red goes to jas's queue.
$cOk = 'E2E-CERT v1 item=a.drag verdict=CERTIFIED gaps=PASS screenshot=x date=2026-11-01'
$cOk2 = 'E2E-CERT v1 item=b.drag verdict=CERTIFIED gaps=PASS screenshot=x date=2026-11-01'
$cNo = 'E2E-CERT v1 item=c.drag verdict=REFUSED: the selection moved 0 px date=2026-11-01'
$pOk = @{ Panel = 'align_panel_content'; Exit = 0 }
$pBad = @{ Panel = 'color_panel_content'; Exit = 1 }
# GREEN is the bare word, then a space, then the counts: the dashboard's reader
# (seat 096a73fa6) takes `verdict=GREEN` followed by a space or the end, and a
# parenthesis only after RED or NOT RUN.
Test-Case 'nightly: every item certified and every panel exit 0 is GREEN, a space, then the counts' {
    Get-SbNightlyVerdict -Box 'READY' -Items @($cOk, $cOk2) -ItemsWanted 2 -Panels @($pOk) -PanelsWanted 1 } 'GREEN items=2/2 panels=1/1'
Test-Case 'nightly: a box not ready at the start is its NOT RUN, whatever else is passed' {
    Get-SbNightlyVerdict -Box 'NOT RUN(box: locked: LogonUI is running)' -Items @() -ItemsWanted 2 -Panels @() -PanelsWanted 1 } 'NOT RUN(box: locked: LogonUI is running)'
Test-Case 'nightly: a mid-run stop is NOT RUN, never red, though items failed' {
    Get-SbNightlyVerdict -Box 'READY' -Stop 'NOT RUN(box went not ready after item c.drag: reboot pending: WU RebootRequired)' -Items @($cOk, $cNo) -ItemsWanted 2 -Panels @() -PanelsWanted 1 } 'NOT RUN(box went not ready after item c.drag: reboot pending: WU RebootRequired)'
Test-Case 'nightly: a refused item is RED naming the first failure' {
    Get-SbNightlyVerdict -Box 'READY' -Items @($cOk, $cNo) -ItemsWanted 2 -Panels @($pOk) -PanelsWanted 1 } 'RED(items=1/2 panels=1/1; first: item c.drag REFUSED: the selection moved 0 px)'
Test-Case 'nightly: a panel exit 1 is RED naming the panel' {
    Get-SbNightlyVerdict -Box 'READY' -Items @($cOk) -ItemsWanted 1 -Panels @($pOk, $pBad) -PanelsWanted 2 } 'RED(items=1/1 panels=1/2; first: panel color_panel_content exit=1)'
Test-Case 'nightly: an item with no cert line is RED, never skipped' {
    Get-SbNightlyVerdict -Box 'READY' -Items @($cOk, 'E2E-CERT (none) item=d.drag verdict=NO CERT LINE') -ItemsWanted 2 -Panels @($pOk) -PanelsWanted 1 } 'RED(items=1/2 panels=1/1; first: item d.drag NO CERT LINE)'
Test-Case 'nightly: fewer items than the corpus holds is NOT RUN (torn), never green' {
    Get-SbNightlyVerdict -Box 'READY' -Items @($cOk) -ItemsWanted 2 -Panels @($pOk) -PanelsWanted 1 } 'NOT RUN(torn: 1 of 2 items and 1 of 1 panels ran)'
Test-Case 'nightly: an empty corpus is NOT RUN, never a vacuous green' {
    Get-SbNightlyVerdict -Box 'READY' -Items @() -ItemsWanted 0 -Panels @() -PanelsWanted 0 } 'NOT RUN(empty: the corpus has 0 items and 0 panels)'
# The dashboard's reader takes RED( and NOT RUN( only with a BALANCED
# parenthesis, so text from outside the verdict (an item's own verdict, a
# window's class or process) has its parentheses turned to brackets.
Test-Case 'nightly: an item''s unbalanced parenthesis is bracketed, so RED(...) stays balanced' {
    Get-SbNightlyVerdict -Box 'READY' -Items @('E2E-CERT v1 item=e.drag verdict=NOT RUN -- no PROBE row (did the hand press? keys=') -ItemsWanted 1 -Panels @($pOk) -PanelsWanted 1 } 'RED(items=0/1 panels=1/1; first: item e.drag NOT RUN -- no PROBE row [did the hand press? keys=)'
Test-Case 'box: a window class with a parenthesis is bracketed, so NOT RUN(...) stays balanced' {
    Get-SbBoxReadiness (New-SbBoxSnap -Rows @($boxHead, $boxTray, 'TOPMOST process=odd) rect=0,0,10,10 class=Odd(Class')) } 'NOT RUN(box: a topmost window is up: class=Odd[Class process=odd] owner=unread rect=0,0,10,10)'
# Dialogs at level 2 (flask STATUS 749): each covered dialog's rendered tree,
# opened by its derived menubar opener. The field appears only when dialogs are
# wanted, so a run without them writes today's receipt byte for byte; systems'
# reader takes the extra field unchanged (measured 11-09 on its own code).
$dOk = @{ Panel = 'document_setup'; Exit = 0 }
$dBad = @{ Panel = 'print'; Exit = 1 }
Test-Case 'nightly: with dialogs wanted, GREEN carries dialogs=k/m after panels' {
    Get-SbNightlyVerdict -Box 'READY' -Items @($cOk) -ItemsWanted 1 -Panels @($pOk) -PanelsWanted 1 -Dialogs @($dOk) -DialogsWanted 1 } 'GREEN items=1/1 panels=1/1 dialogs=1/1'
Test-Case 'nightly: CONTROL -- with no dialogs wanted the receipt is today''s, byte for byte' {
    Get-SbNightlyVerdict -Box 'READY' -Items @($cOk) -ItemsWanted 1 -Panels @($pOk) -PanelsWanted 1 } 'GREEN items=1/1 panels=1/1'
Test-Case 'nightly: a dialog exit 1 is RED naming the dialog' {
    Get-SbNightlyVerdict -Box 'READY' -Items @($cOk) -ItemsWanted 1 -Panels @($pOk) -PanelsWanted 1 -Dialogs @($dOk, $dBad) -DialogsWanted 2 } 'RED(items=1/1 panels=1/1 dialogs=1/2; first: dialog print exit=1)'
Test-Case 'nightly: an item failure is still named first, before a dialog''s' {
    Get-SbNightlyVerdict -Box 'READY' -Items @($cNo) -ItemsWanted 1 -Panels @($pOk) -PanelsWanted 1 -Dialogs @($dBad) -DialogsWanted 1 } 'RED(items=0/1 panels=1/1 dialogs=0/1; first: item c.drag REFUSED: the selection moved 0 px)'
Test-Case 'nightly: fewer dialogs than wanted is NOT RUN (torn), and the torn line names them' {
    Get-SbNightlyVerdict -Box 'READY' -Items @($cOk) -ItemsWanted 1 -Panels @($pOk) -PanelsWanted 1 -Dialogs @() -DialogsWanted 2 } 'NOT RUN(torn: 1 of 1 items, 1 of 1 panels and 0 of 2 dialogs ran)'
# Found live 11-09 by `nightly.ps1 -Only document_setup`: a run with only dialogs
# read NOT RUN(empty), because the empty check counted items and panels alone.
Test-Case 'nightly: a run with only dialogs wanted is not empty -- live 11-09' {
    Get-SbNightlyVerdict -Box 'READY' -Items @() -ItemsWanted 0 -Panels @() -PanelsWanted 0 -Dialogs @($dOk) -DialogsWanted 1 } 'GREEN items=0/0 panels=0/0 dialogs=1/1'
Test-Case 'nightly: a build that failed is RED before any item' {
    Get-SbNightlyVerdict -Box 'READY' -Build 'cargo exit 101' -Items @() -ItemsWanted 2 -Panels @() -PanelsWanted 1 } 'RED(build: cargo exit 101)'

# The ENGINE-OPENED dialogs (flask 795, jas 796 (a)): every dialog no menubar
# item opens, opened by `rendered_tree.ps1 -EngineOpen` with {} params. ADVISORY
# unless promoted (the PROMOTION cases below, jas 826): a promoted one gates.
# The line prints all three states; a NOT RUN is never a FAIL and never leaves
# the denominator; a PASS carries its compared= count, and one at compared=0
# is refused (a NOT RUN that names why).
function New-SbEngRun($d, $exit, [string[]]$out) { @{ Dialog = $d; Exit = $exit; Out = $out } }
$ePass = New-SbEngRun 'boolean_options' 0 @('VERDICT: compared=5 mismatches=0', 'KINDS-VERDICT: PASS(pairs=2; known: none)')
$ePass2 = New-SbEngRun 'layer_options' 0 @('VERDICT: compared=12 mismatches=0', 'KINDS-VERDICT: PASS(pairs=6; known: none)')
$eFail = New-SbEngRun 'color_picker' 1 @('VERDICT: compared=22 mismatches=6', 'KINDS-VERDICT: FAIL(new: radio_group->ABSENT:6)')
$eNotRun = New-SbEngRun 'pen_alternates' 2 @('VERDICT: REFUSED: the plan has no addressable leaf', 'KINDS-VERDICT: NOT RUN(REFUSED: the plan has no addressable leaf)')
$eZero = New-SbEngRun 'swatch_library_save' 0 @('VERDICT: compared=0 mismatches=0', 'KINDS-VERDICT: PASS(pairs=0; known: none)')
Test-Case 'engine dialogs: the line prints pass, fail and not-run, each named' {
    Get-SbEngineDialogsLine -Runs @($ePass, $eFail, $eNotRun, $ePass2) -Wanted 4
} 'ENGINE-DIALOGS engine-dialogs=2/4 fail=1 notrun=1 promoted=0 pass=boolean_options(5),layer_options(12) fail=color_picker(compared=22 mismatches=6; KINDS-VERDICT: FAIL[new: radio_group->ABSENT:6]) notrun=pen_alternates(REFUSED: the plan has no addressable leaf) witness=default-render(params {}) (report: line 1 gates only a promoted dialog)'
Test-Case 'engine dialogs: a PASS at compared=0 is refused, a NOT RUN that says so' {
    Get-SbEngineDialogsLine -Runs @($eZero) -Wanted 1
} 'ENGINE-DIALOGS engine-dialogs=0/1 fail=0 notrun=1 promoted=0 pass=- fail=- notrun=swatch_library_save(a pass at compared=0 compares nothing) witness=default-render(params {}) (report: line 1 gates only a promoted dialog)'
Test-Case 'engine dialogs: a run short of the wanted count is torn, never a smaller denominator' {
    Get-SbEngineDialogsLine -Runs @($ePass) -Wanted 3
} 'ENGINE-DIALOGS NOT RUN(torn: 1 of 3 engine dialogs ran) (report: line 1 gates only a promoted dialog)'
# jas 799's notes 1 and 2: the shapes the first arms did not build. An engine
# refusal names the engine's reason, not rendered_tree's `plan=False`; a run with
# no VERDICT row is a NOT RUN that says so; a FAIL at mismatches=0 (exit 1 from
# KINDS or GAPS alone) names the verdict that failed it.
$eRefused = New-SbEngRun 'pen_alternates' 2 @("12:00:00`tRUSTFAIL DIALOG OPEN REFUSED dialog=pen_alternates status=4 params={} error={`"class`":`"MissingTarget`"} ui-tid=2", 'VERDICT: NOT RUN (plan=False uia=True)')
$eNoRow = New-SbEngRun 'boolean_options' 2 @('start: pid=0 waited=30 refusal=the app did not come up')
$eKinds = New-SbEngRun 'scale_options' 1 @('VERDICT: compared=10 mismatches=0', 'GAPS: PASS(known: none)', 'KINDS-VERDICT: FAIL(new: radio->RadioButton:2)')
Test-Case 'engine dialogs: an engine refusal names the engine''s reason, not plan=False' {
    Get-SbEngineDialogsLine -Runs @($eRefused) -Wanted 1
} 'ENGINE-DIALOGS engine-dialogs=0/1 fail=0 notrun=1 promoted=0 pass=- fail=- notrun=pen_alternates(engine refused: status=4 error={"class":"MissingTarget"}) witness=default-render(params {}) (report: line 1 gates only a promoted dialog)'
Test-Case 'engine dialogs: a run with no VERDICT row is a NOT RUN that says so' {
    Get-SbEngineDialogsLine -Runs @($eNoRow) -Wanted 1
} 'ENGINE-DIALOGS engine-dialogs=0/1 fail=0 notrun=1 promoted=0 pass=- fail=- notrun=boolean_options(no verdict row) witness=default-render(params {}) (report: line 1 gates only a promoted dialog)'
Test-Case 'engine dialogs: a FAIL at mismatches=0 names the verdict that failed it' {
    Get-SbEngineDialogsLine -Runs @($eKinds) -Wanted 1
} 'ENGINE-DIALOGS engine-dialogs=0/1 fail=1 notrun=0 promoted=0 pass=- fail=scale_options(compared=10 mismatches=0; KINDS-VERDICT: FAIL[new: radio->RadioButton:2]) notrun=- witness=default-render(params {}) (report: line 1 gates only a promoted dialog)'
# jas 802's notes: (A) the no-engine refusal carries no status= or error=, so its
# reason is the text after `--`; (B) a real engine error's detail has spaces, and
# the error is read whole up to the row's ui-tid=.
$eNoEngine = New-SbEngRun 'layer_options' 2 @("12:00:00`tRUSTFAIL DIALOG OPEN REFUSED dialog=layer_options -- no engine ui-tid=2 render-tid=4", 'VERDICT: NOT RUN (plan=False uia=True)')
$eSpaced = New-SbEngRun 'swatch_options' 2 @("12:00:00`tRUSTFAIL DIALOG OPEN REFUSED dialog=swatch_options status=4 params={} error={`"class`":`"MissingTarget`",`"detail`":`"no dialog named swatch_options in the workspace`"} ui-tid=2 render-tid=4", 'VERDICT: NOT RUN (plan=False uia=True)')
# jas 804's note: a refusal with no status= is the SHELL's (no engine, or a
# malformed knob), so it reads `shell refused:`; only one carrying status= is
# the engine's.
$eKnob = New-SbEngRun 'Bad Id' 2 @("12:00:00`tRUSTFAIL DIALOG OPEN REFUSED -- SB_DIALOG_OPEN='Bad Id' is not a dialog id ([a-z0-9_]+)", 'VERDICT: NOT RUN (plan=False uia=True)')
Test-Case 'engine dialogs: the no-engine refusal is the shell''s, and names its reason' {
    Get-SbEngineDialogsLine -Runs @($eNoEngine) -Wanted 1
} 'ENGINE-DIALOGS engine-dialogs=0/1 fail=0 notrun=1 promoted=0 pass=- fail=- notrun=layer_options(shell refused: no engine) witness=default-render(params {}) (report: line 1 gates only a promoted dialog)'
Test-Case 'engine dialogs: a malformed knob is the shell''s refusal, never the engine''s' {
    Get-SbEngineDialogsLine -Runs @($eKnob) -Wanted 1
} 'ENGINE-DIALOGS engine-dialogs=0/1 fail=0 notrun=1 promoted=0 pass=- fail=- notrun=Bad Id(shell refused: SB_DIALOG_OPEN=''Bad Id'' is not a dialog id [[a-z0-9_]+]) witness=default-render(params {}) (report: line 1 gates only a promoted dialog)'
Test-Case 'engine dialogs: an engine error with a spaced detail is read whole' {
    Get-SbEngineDialogsLine -Runs @($eSpaced) -Wanted 1
} 'ENGINE-DIALOGS engine-dialogs=0/1 fail=0 notrun=1 promoted=0 pass=- fail=- notrun=swatch_options(engine refused: status=4 error={"class":"MissingTarget","detail":"no dialog named swatch_options in the workspace"}) witness=default-render(params {}) (report: line 1 gates only a promoted dialog)'
Test-Case 'engine dialogs: none wanted prints nothing' {
    "[$(Get-SbEngineDialogsLine -Runs @() -Wanted 0)]"
} '[]'
# PROMOTION (jas 796, 826): after the first clean nightly (11-10 22:15), each
# promoted engine dialog GATES. One classifier (Get-SbEngineDialogState) serves
# the line and the verdict, so the two cannot disagree about a dialog. A
# promoted run joins the gating dialogs as exit 0 (PASS), 1 (FAIL) or 2 (NOT
# RUN); a NOT RUN of a promoted dialog is a regression, so it reds.
Test-Case 'engine dialogs: one classifier names each state' {
    (@($ePass, $eFail, $eNotRun, $eZero) | ForEach-Object { $st = Get-SbEngineDialogState $_; "$($st.State):$($st.Text)" }) -join ' | '
} 'PASS:boolean_options(5) | FAIL:color_picker(compared=22 mismatches=6; KINDS-VERDICT: FAIL[new: radio_group->ABSENT:6]) | NOTRUN:pen_alternates(REFUSED: the plan has no addressable leaf) | NOTRUN:swatch_library_save(a pass at compared=0 compares nothing)'
Test-Case 'engine dialogs: a promoted run gates as exit 0, 1 or 2 by its state' {
    (@($ePass, $eFail, $eNotRun) | ForEach-Object { $g = ConvertTo-SbGatingDialogRun $_; "$($g.Panel)=$($g.Exit)" }) -join ','
} 'boolean_options=0,color_picker=1,pen_alternates=2'
Test-Case 'nightly: promoted engine passes join dialogs=k/m and stay GREEN' {
    Get-SbNightlyVerdict -Box 'READY' -Items @($cOk) -ItemsWanted 1 -Panels @($pOk) -PanelsWanted 1 `
        -Dialogs @($dOk, (ConvertTo-SbGatingDialogRun $ePass), (ConvertTo-SbGatingDialogRun $ePass2)) -DialogsWanted 3
} 'GREEN items=1/1 panels=1/1 dialogs=3/3'
Test-Case 'nightly: a promoted engine dialog that regresses to FAIL reds the night' {
    Get-SbNightlyVerdict -Box 'READY' -Items @($cOk) -ItemsWanted 1 -Panels @($pOk) -PanelsWanted 1 `
        -Dialogs @($dOk, (ConvertTo-SbGatingDialogRun $eFail)) -DialogsWanted 2
} 'RED(items=1/1 panels=1/1 dialogs=1/2; first: dialog color_picker exit=1)'
Test-Case 'nightly: a promoted engine dialog that stops running reds the night' {
    Get-SbNightlyVerdict -Box 'READY' -Items @($cOk) -ItemsWanted 1 -Panels @($pOk) -PanelsWanted 1 `
        -Dialogs @($dOk, (ConvertTo-SbGatingDialogRun $eNotRun)) -DialogsWanted 2
} 'RED(items=1/1 panels=1/1 dialogs=1/2; first: dialog pen_alternates exit=2)'
Test-Case 'engine dialogs: the line counts the promoted among its runs' {
    Get-SbEngineDialogsLine -Runs @($ePass, $eFail) -Wanted 2 -Promoted @('boolean_options', 'not_run_tonight')
} 'ENGINE-DIALOGS engine-dialogs=1/2 fail=1 notrun=0 promoted=1 pass=boolean_options(5) fail=color_picker(compared=22 mismatches=6; KINDS-VERDICT: FAIL[new: radio_group->ABSENT:6]) notrun=- witness=default-render(params {}) (report: line 1 gates only a promoted dialog)'
# jas STATUS-flask 1050 item 1 (row 301's twin): no tool reds on the nightly's
# CORPUS or ENGINE-DIALOGS body lines (line 1 folds every gating line), so
# each says in its own text that it is a report.
Test-Case 'nightly CORPUS line: the counts, labelled a report' {
    Get-SbNightlyCorpusLine -Items 118 -Panels 30 -Dialogs 5 -Uncovered 3 -Promoted 1
} 'CORPUS items=118 panels=30 dialogs=5 dialogs-uncovered=3 promoted=1 (report: line 1 is checked against these counts)'
Test-Case 'promotion list: read from its JSON, every id an engine dialog' {
    (Get-SbPromotedEngineDialogs -Json '{"_source":"t","promoted":["a_options","b_options"]}' -Known @('a_options', 'b_options', 'c_options')) -join ','
} 'a_options,b_options'
Test-Case 'promotion list: an id that is not an engine dialog is refused by name, never dropped' {
    Get-SbPromotedEngineDialogs -Json '{"_source":"t","promoted":["a_options","gone_options"]}' -Known @('a_options')
} 'REFUSED: promoted engine dialog gone_options is not among the uncovered dialogs (moved to a menubar opener, or renamed?)'
Test-Case 'promotion list: a duplicate or a list with no promoted array is refused' {
    (Get-SbPromotedEngineDialogs -Json '{"promoted":["a_options","a_options"]}' -Known @('a_options')) + ' | ' + (Get-SbPromotedEngineDialogs -Json '{"_source":"t"}' -Known @('a_options'))
} 'REFUSED: promoted engine dialog a_options is listed twice | REFUSED: the promotion list has no promoted array'

# The nightly's panel list comes from the panel specs (workspace/panels/*.yaml,
# the top-level id), not a list typed here, so a new panel joins the run.
Test-Case 'nightly panels: each spec''s top-level id, in order' { (Get-SbPanelIdsFromSpecs @("id: a_panel_content`nsummary: x", "# c`nid: b_panel_content")) -join ',' } 'a_panel_content,b_panel_content'
Test-Case 'nightly panels: a nested id is not the panel''s' { Get-SbPanelIdsFromSpecs @("content:`n  id: inner`nid: top_panel_content") } 'top_panel_content'
Test-Case 'nightly panels: a spec with no top-level id is REFUSED, never dropped' { Get-SbPanelIdsFromSpecs @("id: a_panel_content", "summary: no id") } 'REFUSED: spec 2 of 2 has no top-level id'

# R1-4b S6 (flask STATUS 829): the edge docks as a person's screen holds them.
# UIA rects are physical pixels on a 150% box, the rows are DIPs; the cell's
# screen origin is taken from the first frame (it sits at the cell's edge), and
# the canvas strip, cut like the surface, must sit exactly beside the docks.
$edgeLeftRects = 'EDGE RECTS cell=1586.67x912.67 left=0,0,220,912.67 bottom=- canvas=220,0,1366.67,912.67 cause=draw'
$edgeLeftDrawn = 'EDGE DOCK DRAWN left=dock1:1@0,0,220,912.67 bottom=- cut=220,0,0,0 cause=draw'
$edgeLeftUia = @{ edgeL1 = @{ X = 108; Y = 60; W = 330; H = 1369 }; CanvasStripScroll = @{ X = 438; Y = 60; W = 2050; H = 36 } }
$edgeBotRects = 'EDGE RECTS cell=1586.67x912.67 left=- bottom=0,692.67,1586.67,220 canvas=0,0,1586.67,692.67 cause=draw'
$edgeBotDrawn = 'EDGE DOCK DRAWN left=- bottom=dock1:2@0,692.67,1586.67,220 cut=0,0,0,220 cause=draw'
$edgeBotUia = @{
    edgeB1g0 = @{ X = 108; Y = 1099; W = 1190; H = 330 }; edgeB1g1 = @{ X = 1298; Y = 1099; W = 1190; H = 330 }
    CanvasStripScroll = @{ X = 108; Y = 60; W = 2380; H = 36 }
}
Test-Case 'edge docks on screen: a left column at its rect, the canvas beside it' {
    Test-SbEdgeDockUia -RectsRow $edgeLeftRects -DrawnRow $edgeLeftDrawn -Uia $edgeLeftUia -Scale 1.5
} 'PASS(left=1 frame bottom=0 frames; canvas x/y/w beside them)'
Test-Case 'edge docks on screen: a bottom row in equal shares, the canvas above it' {
    Test-SbEdgeDockUia -RectsRow $edgeBotRects -DrawnRow $edgeBotDrawn -Uia $edgeBotUia -Scale 1.5
} 'PASS(left=0 frame bottom=2 frames; canvas x/y/w beside them; canvas HEIGHT NOT READ)'
# jas 842: the strip never takes the bottom cut, so an UNCUT canvas under a
# Bottom row reads exactly as a cut one. The verdict must not claim the height.
Test-Case 'edge docks on screen: a bottom PASS never claims the canvas height it cannot read' {
    $v = Test-SbEdgeDockUia -RectsRow $edgeBotRects -DrawnRow $edgeBotDrawn -Uia $edgeBotUia -Scale 1.5
    "$($v -like '*canvas HEIGHT NOT READ*') $($v -like '*the canvas beside them*')"
} 'True False'
# Q-flask-3 (jas 842): the canvas HEIGHT, read off the swap chain's own size
# (the last `surface=WxH` the shell reported, physical px) less the canvas
# strip: an uncut canvas under a Bottom row keeps the full height and FAILs.
Test-Case 'edge docks on screen: the surface''s own size reads the canvas height under a bottom row' {
    Test-SbEdgeDockUia -RectsRow $edgeBotRects -DrawnRow $edgeBotDrawn -Uia $edgeBotUia -Scale 1.5 -SurfacePx @{ W = 2379; H = 1003 } -StripH 24
} 'PASS(left=0 frame bottom=2 frames; canvas x/y/w beside them; canvas h=668.67 from the surface)'
Test-Case 'edge docks on screen: a canvas left uncut under the bottom row FAILs on the surface height' {
    Test-SbEdgeDockUia -RectsRow $edgeBotRects -DrawnRow $edgeBotDrawn -Uia $edgeBotUia -Scale 1.5 -SurfacePx @{ W = 2379; H = 1333 } -StripH 24
} 'FAIL(surface h=888.67 want 668.67)'
Test-Case 'edge docks on screen: a left column''s surface is read too, its width beside the column' {
    (Test-SbEdgeDockUia -RectsRow $edgeLeftRects -DrawnRow $edgeLeftDrawn -Uia $edgeLeftUia -Scale 1.5 -SurfacePx @{ W = 2049; H = 1333 } -StripH 24) + ' | ' +
    (Test-SbEdgeDockUia -RectsRow $edgeLeftRects -DrawnRow $edgeLeftDrawn -Uia $edgeLeftUia -Scale 1.5 -SurfacePx @{ W = 2379; H = 1333 } -StripH 24)
} 'PASS(left=1 frame bottom=0 frames; canvas x/y/w beside them; canvas h=888.67 from the surface) | FAIL(surface w=1586 want 1366.67)'
# jas 851: the height is read off ONE named row kind -- the render thread's
# `RUSTOK REPAINT ... cause=resize ... surface=WxH`, written after a drain that
# APPLIED a resize -- and only one written after the last EDGE DOCK DRAWN.
# Any other row carrying `surface=` (PROBE, POINTER, FIRST-PRESENT, ...) is not
# it; no such row after the draw, or a malformed one, reads NOT READ.
$surfRows = @(
    "t`tm`tRUSTOK REPAINT events_total=1 frames=1 cause=resize resizes-in-drain=1 surface=2379x1333 paint=1ms",
    "t`tm`tEDGE DOCK DRAWN left=- bottom=dock1:1@0,692.67,1586.67,220 cut=0,0,0,220 cause=draw",
    "t`tm`tRUSTOK REPAINT events_total=2 frames=1 cause=resize resizes-in-drain=1 surface=2379x1003 paint=1ms",
    "t`tm`tRUSTOK REPAINT events_total=2 frames=1 cause=pointer resizes-in-drain=0 surface=9x9 paint=1ms",
    "t`tm`tPROBE surface=1x1 hash=abc"
)
function Show-SbSurf($s) { if ($null -eq $s) { 'none' } else { "$($s.W)x$($s.H)" } }
Test-Case 'edge surface: the last resize REPAINT after the last draw, never a pointer repaint or a PROBE' {
    Show-SbSurf (Get-SbEdgeSurfacePx $surfRows)
} '2379x1003'
Test-Case 'edge surface: a resize row only BEFORE the draw is no reading (NOT READ)' {
    $only = @($surfRows[0], $surfRows[1], $surfRows[3], $surfRows[4])
    (Show-SbSurf (Get-SbEdgeSurfacePx $only)) + ' | ' + (Test-SbEdgeDockUia -RectsRow $edgeBotRects -DrawnRow $edgeBotDrawn -Uia $edgeBotUia -Scale 1.5 -SurfacePx (Get-SbEdgeSurfacePx $only) -StripH 24)
} 'none | PASS(left=0 frame bottom=2 frames; canvas x/y/w beside them; canvas HEIGHT NOT READ)'
Test-Case 'edge surface: a malformed surface value, or no draw at all, is no reading' {
    $bad = @($surfRows[1], "t`tm`tRUSTOK REPAINT cause=resize surface=2379xabc paint=1ms")
    (Show-SbSurf (Get-SbEdgeSurfacePx $bad)) + ' | ' + (Show-SbSurf (Get-SbEdgeSurfacePx @($surfRows[0], $surfRows[2])))
} 'none | none'
Test-Case 'edge docks on screen: a frame UIA reports offscreen is a FAIL' {
    $u = @{ edgeL1 = @{ X = 108; Y = 60; W = 330; H = 1369; Offscreen = $true }; CanvasStripScroll = $edgeLeftUia.CanvasStripScroll }
    Test-SbEdgeDockUia -RectsRow $edgeLeftRects -DrawnRow $edgeLeftDrawn -Uia $u -Scale 1.5
} 'FAIL(edgeL1 is offscreen)'
Test-Case 'edge docks on screen: a frame drawn at the Right dock''s width is a FAIL' {
    $u = @{ edgeL1 = @{ X = 108; Y = 60; W = 342; H = 1369 }; CanvasStripScroll = $edgeLeftUia.CanvasStripScroll }
    Test-SbEdgeDockUia -RectsRow $edgeLeftRects -DrawnRow $edgeLeftDrawn -Uia $u -Scale 1.5
} 'FAIL(edgeL1 w=228 want 220)'
Test-Case 'edge docks on screen: a canvas left uncut under the column is a FAIL' {
    $u = @{ edgeL1 = $edgeLeftUia.edgeL1; CanvasStripScroll = @{ X = 108; Y = 60; W = 2380; H = 36 } }
    Test-SbEdgeDockUia -RectsRow $edgeLeftRects -DrawnRow $edgeLeftDrawn -Uia $u -Scale 1.5
} 'FAIL(CanvasStripScroll x=0 want 220; CanvasStripScroll w=1586.67 want 1366.67)'
Test-Case 'edge docks on screen: a share drawn at the wrong place, or missing, is a FAIL' {
    $u1 = @{ edgeB1g0 = $edgeBotUia.edgeB1g0; edgeB1g1 = @{ X = 1190; Y = 1099; W = 1190; H = 330 }; CanvasStripScroll = $edgeBotUia.CanvasStripScroll }
    $u2 = @{ edgeB1g0 = $edgeBotUia.edgeB1g0; CanvasStripScroll = $edgeBotUia.CanvasStripScroll }
    (Test-SbEdgeDockUia -RectsRow $edgeBotRects -DrawnRow $edgeBotDrawn -Uia $u1 -Scale 1.5) + ' | ' +
    (Test-SbEdgeDockUia -RectsRow $edgeBotRects -DrawnRow $edgeBotDrawn -Uia $u2 -Scale 1.5)
} 'FAIL(edgeB1g1 x=721.33 want 793.34) | FAIL(edgeB1g1 is not in the UIA read)'
Test-Case 'edge docks on screen: rows it cannot read, or no edge dock, are REFUSED, never a PASS' {
    (Test-SbEdgeDockUia -RectsRow 'EDGE RECTS cell=? cause=draw' -DrawnRow $edgeLeftDrawn -Uia $edgeLeftUia -Scale 1.5) + ' | ' +
    (Test-SbEdgeDockUia -RectsRow $edgeLeftRects -DrawnRow 'EDGE DOCK DRAWN left=- bottom=- cut=0,0,0,0 cause=draw' -Uia $edgeLeftUia -Scale 1.5)
} 'REFUSED: the EDGE RECTS row has no cell and canvas | REFUSED: the EDGE DOCK DRAWN row names no edge dock'

# jas STATUS-flask 932 item 1: a proving run reads NO saved library. prove_e2e
# makes a fresh empty root, hands it to the shell as SB_LIBRARY_ROOT, requires the
# launch row to read 0/0/0 at that root, and removes the root afterwards. Remove
# refuses any directory New did not make, so a slip can never delete the real one.
Test-Case 'library root: New makes a fresh, empty directory under the temp folder' {
    $d = New-SbLibraryRoot
    try { "$((Test-Path $d -PathType Container)) $(@(Get-ChildItem $d -Force).Count) $((Split-Path $d -Leaf) -match '^sb-libroot-[0-9a-f]{32}$') $((Split-Path $d -Parent).TrimEnd('\') -eq ([IO.Path]::GetTempPath()).TrimEnd('\'))" }
    finally { Remove-Item $d -Recurse -Force -ErrorAction SilentlyContinue }
} 'True 0 True True'
Test-Case 'library root: two runs never share a root' {
    $a = New-SbLibraryRoot; $b = New-SbLibraryRoot
    try { $a -ne $b } finally { Remove-Item $a, $b -Recurse -Force -ErrorAction SilentlyContinue }
} 'True'
Test-Case 'library root: Remove deletes New''s root and what a run saved in it' {
    $d = New-SbLibraryRoot
    New-Item -ItemType Directory (Join-Path $d 'brushes\x') | Out-Null
    Set-Content (Join-Path $d 'brushes\x\library.json') '{}'
    $r = Remove-SbLibraryRoot $d
    "$r $(Test-Path $d)"
} 'removed False'
Test-Case 'library root: Remove REFUSES a directory New did not make, and leaves it' {
    $d = Join-Path ([IO.Path]::GetTempPath()) ('not-a-libroot-' + [guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory $d | Out-Null
    try { "$(Remove-SbLibraryRoot $d) $(Test-Path $d)" } finally { Remove-Item $d -Recurse -Force -ErrorAction SilentlyContinue }
} 'REFUSED(not a root New-SbLibraryRoot made) True'
Test-Case 'library root: Remove REFUSES the real data root by name' {
    Remove-SbLibraryRoot (Join-Path $env:LOCALAPPDATA 'Jas')
} 'REFUSED(not a root New-SbLibraryRoot made)'
Test-Case 'library row: 0/0/0 at the run''s root passes' {
    Test-SbLibraryRow 'USER LIBRARIES brush=0 swatch=0 gradient=0 root=C:\T\sb-libroot-ab' 'C:\T\sb-libroot-ab'
} 'PASS'
Test-Case 'library row: a saved library read in a proving run is a FAIL by count' {
    Test-SbLibraryRow 'USER LIBRARIES brush=1 swatch=0 gradient=2 root=C:\T\sb-libroot-ab' 'C:\T\sb-libroot-ab'
} 'FAIL(brush=1 gradient=2; a proving run reads no saved library)'
Test-Case 'library row: another root (the knob not forwarded) is a FAIL by name' {
    Test-SbLibraryRow 'USER LIBRARIES brush=0 swatch=0 gradient=0 root=C:\Users\u\AppData\Local\Jas' 'C:\T\sb-libroot-ab'
} 'FAIL(root=C:\Users\u\AppData\Local\Jas, want C:\T\sb-libroot-ab)'
Test-Case 'library row: no row, or a refusal, is NOT RUN, never a PASS' {
    (Test-SbLibraryRow $null 'C:\T\r') + ' | ' + (Test-SbLibraryRow 'RUSTFAIL USER LIBRARIES refused: not JSON: x' 'C:\T\r')
} 'NOT RUN(no USER LIBRARIES row) | NOT RUN(RUSTFAIL USER LIBRARIES refused: not JSON: x)'

Test-Case 'box: CONTROL -- the verdict is READY or NOT RUN only, so no box state can read as a FAIL' {
    @((New-SbBoxSnap), (New-SbBoxSnap -LogonUI $true), (New-SbBoxSnap -Rows $null)) | ForEach-Object { (Get-SbBoxReadiness $_) -match '^(READY|NOT RUN\(box: .+\))$' } | Sort-Object -Unique } 'True'

# ---------------------------------------------------------------------------
# Row 199 (flask STATUS-flask 976): EVERY session-1 task runs under a HEADLESS
# console. On the Windows box a scheduled task whose action is powershell.exe
# shows a Windows Terminal window for its whole run, -WindowStyle Hidden or not
# (the default terminal host ignores it), and a pointer act aimed under that
# window is eaten: measured, 33 of 90 desktop frames showed it, and the
# `conhost.exe --headless` form showed none (0 of 74 frames, args verbatim).
# One builder, Get-SbSession1Command; the census refuses a script that registers
# powershell.exe as a task action itself.
# ---------------------------------------------------------------------------
# jas STATUS-flask 980: the census reads EVERY prototype's scripts, not only
# sb_winui's -- sc_panel's run_c1/run_c2 registered plain powershell.exe and a
# sb_winui-scoped census could not see them. Names are relative to prototypes/.
function Get-SbSession1Hardcoders {
  $root = Split-Path -Parent $PSScriptRoot
  @(Get-ChildItem -Path $root -Filter '*.ps1' -Recurse | Where-Object { $_.Name -ne 'harness_selftest.ps1' } |
    Where-Object { (Get-Content $_.FullName -Raw) -match "New-ScheduledTaskAction\s+-Execute\s+['""]powershell\.exe['""]" } |
    ForEach-Object { $_.FullName.Substring($root.Length + 1).Replace('\', '/') } | Sort-Object)
}
Test-Case 'session-1: the command is powershell under a headless conhost, the argument verbatim' { $c = Get-SbSession1Command '-NoProfile -File "a b.ps1" -K "x,y"'; "$($c.Execute) | $($c.Argument)" } 'conhost.exe | --headless powershell.exe -NoProfile -File "a b.ps1" -K "x,y"'
Test-Case 'session-1: no script registers powershell.exe as a task action itself' { (Get-SbSession1Hardcoders) -join ',' } ''
Test-Case 'session-1: CONTROL -- the census pattern matches the old action line' { "New-ScheduledTaskAction -Execute 'powershell.exe' -Argument `$arg" -match "New-ScheduledTaskAction\s+-Execute\s+['""]powershell\.exe['""]" } $true

# ---------------------------------------------------------------------------
Write-Host ""
$cases | ForEach-Object { Write-Host $_ }
Write-Host ""
Write-Host ("--- $pass passed, $fail failed, of {0} case(s) ---" -f ($pass + $fail))
if ($fail -gt 0) { exit 1 }
exit 0
