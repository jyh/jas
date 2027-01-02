# harness_common.ps1 -- the pieces `verify_window.ps1` and `sitting.ps1` BOTH
# need, in one file, dot-sourced by both.
#
# WHY A SHARED FILE AND NOT A SECOND COPY.
#
# `sitting.ps1 -Stay` has to register a session-1 launch task, forward every
# `SB_*` variable, set DOTNET_ROOT and resolve the exe to an absolute path --
# which is, line for line, what `verify_window.ps1` already does. Copying it
# would put the environment forwarding in two places, and that forwarding is the
# one mechanism in this harness with a MEASURED history of silent failure:
# `verify_window.ps1`'s own header records SB_FRAMES being dropped (a run that
# asked for 120 frames quietly measured 60) and predicts, in as many words, that
# "the NEXT variable added needs it again". A copy is that prediction with a new
# way to come true -- one harness path forwarding a knob the other does not, so
# the same command means two different experiments depending on which entry
# point drove it.
#
# ⛔ NOTHING HERE DECIDES ANYTHING. It launches, it waits, it stops, it reads
# rows. Every assertion lives in `verify_window.ps1`, where its expected reading
# is written beside it.

# ---------------------------------------------------------------------------
# Identity and paths
# ---------------------------------------------------------------------------

# USE $env:COMPUTERNAME, NOT $env:USERDOMAIN. In an ssh session the latter reads
# "WORKGROUP" and Register-ScheduledTask dies with "No mapping between account
# names and security IDs was done" -- and the failure is NON-TERMINATING, so a
# script that prints its own success line will happily do so over nothing.
function Get-SbUid {
    return "$env:COMPUTERNAME\$env:USERNAME"
}

function Resolve-SbExe([string]$Exe) {
    # ⛔ A RELATIVE -Exe MAKES THE WHOLE HARNESS A SILENT NO-OP: the launcher and
    # the capture run as SCHEDULED TASKS in session 1, whose working directory is
    # NOT the caller's, so a relative path resolves against C:\Windows\system32,
    # the app never starts, and the run reads as THE ORACLE failing. Measured
    # 2026-08-27; the mechanism was fine the whole time.
    #
    # AND ONLY JOIN WHEN IT IS ACTUALLY RELATIVE -- joining unconditionally turns
    # an already-absolute path into a doubled one and GetFullPath throws.
    if (-not [System.IO.Path]::IsPathRooted($Exe)) {
        $Exe = Join-Path (Get-Location) $Exe
    }
    return [System.IO.Path]::GetFullPath($Exe)
}

function Get-SbLogPath([string]$Exe) {
    # The shell writes `sb-runs.log` next to itself (AppContext.BaseDirectory).
    return (Join-Path (Split-Path $Exe -Parent) 'sb-runs.log')
}

function Get-SbProcessName([string]$Exe) {
    return [System.IO.Path]::GetFileNameWithoutExtension($Exe)
}

# ---------------------------------------------------------------------------
# The log, read as a WINDOW and never as a whole file
# ---------------------------------------------------------------------------
#
# ⛔ `sb-runs.log` IS APPENDED ACROSS RUNS AND IS NEVER TRUNCATED. Reading the
# whole file would let a row from an EARLIER run satisfy a wait or an assertion
# for THIS one -- a green that is a true statement about a different experiment,
# which is the exact shape of mislabelling this harness exists to prevent. So
# every caller records a byte MARK before launching and reads only past it.

function Get-SbLogMark([string]$Log) {
    if (Test-Path $Log) { return (Get-Item $Log).Length }
    return [long]0
}

function Read-SbRows([string]$Log, [long]$Mark) {
    if (-not (Test-Path $Log)) { return @() }
    # FileShare::ReadWrite, because the app holds the file open and appends to it
    # while we read. A plain Get-Content would intermittently throw here, and an
    # intermittent throw inside a polling loop is a wait that ends for the wrong
    # reason.
    $text = ''
    $fs = $null
    try {
        $fs = [System.IO.File]::Open(
            $Log,
            [System.IO.FileMode]::Open,
            [System.IO.FileAccess]::Read,
            [System.IO.FileShare]::ReadWrite)
        $start = $Mark
        if ($start -gt $fs.Length) { $start = 0 }   # truncated under us
        [void]$fs.Seek($start, [System.IO.SeekOrigin]::Begin)
        $sr = New-Object System.IO.StreamReader($fs, [System.Text.Encoding]::UTF8)
        $text = $sr.ReadToEnd()
    } catch {
        return @()
    } finally {
        if ($null -ne $fs) { $fs.Dispose() }
    }
    return @($text -split "`n" | Where-Object { $_.Trim().Length -gt 0 })
}

# The rows written BEFORE the mark -- history, used only where an assertion says
# in as many words that it is reading an earlier run (O1's `document` control).
function Read-SbRowsBefore([string]$Log, [long]$Mark) {
    $all = Read-SbRows $Log 0
    $after = Read-SbRows $Log $Mark
    $keep = $all.Count - $after.Count
    # `0..-1` in PowerShell counts DOWN and yields @(0, -1), so an empty history
    # would come back as two bogus rows. Guarded rather than trusted.
    if ($keep -le 0) { return @() }
    return @($all[0..($keep - 1)])
}

# ⛔ AN EMPTY PATTERN IS A REFUSAL, NEVER A MATCH. `'' -match ''` is TRUE for
# every row, so a caller that built its pattern list from a TABLE -- and got
# `$null` back for a key that was not there -- would silently select the last
# unrelated row and end its wait at 0s with a confident answer. That is not
# hypothetical: `[string[]]` coercion turns a `$null` element into `''` before
# this function ever sees it, so the empty pattern arrives looking deliberate.
# Refusing by name is the only way an instrument's own bad input surfaces.
function Select-SbRow($Rows, [string]$Pattern) {
    if ([string]::IsNullOrWhiteSpace($Pattern)) {
        throw "Select-SbRow: the pattern is empty -- refusing to match every row."
    }
    $hit = @($Rows | Where-Object { $_ -match $Pattern })
    if ($hit.Count -eq 0) { return $null }
    return $hit[-1]
}

function Select-SbRows($Rows, [string]$Pattern) {
    return @($Rows | Where-Object { $_ -match $Pattern })
}

# The PAINT arm. A run the shell refused to paint did not draw its frame: on a
# `RUSTFAIL REPAINT-FAILED` row the host keeps the PREVIOUS frame (ffi_paint
# refuses the whole document before BeginDraw), so the frame hash a run reads
# is a picture of an earlier state. Measured 10-20 (flask STATUS 477, 483):
# every click logged doc-changed=true while 1,223 repaints were refused, and a
# hash cannot tell "painted" from "kept". So any refused repaint in the run's
# own rows FAILS, naming the shell's reason; and a run with NO drawn repaint
# fails too, because a run that drew nothing certifies nothing.
function Get-SbPaintVerdict($Rows) {
    $ok = @(Select-SbRows $Rows 'RUSTOK REPAINT ').Count
    $failed = @(Select-SbRows $Rows 'RUSTFAIL REPAINT-FAILED ')
    if ($failed.Count -gt 0) {
        $why = if ($failed[0] -match 'failure=([A-Z][A-Z ]*[A-Z])') { $Matches[1] } else { 'UNNAMED' }
        return "FAIL(repaint-failed=$($failed.Count) ok=$ok failure=$why)"
    }
    if ($ok -eq 0) { return 'FAIL(no RUSTOK REPAINT row after the mark)' }
    return "PASS(ok=$ok)"
}

# O97 RUNG A, THE SHELL'S OWN GAP COUNTS (council 2026-10-31). The shell
# already PRINTS three counts of what it could not build: `shortcuts-unparsed=`
# on every MENU row (a menu shortcut with no accelerator: sitting finding 2),
# `unmaterialized=` on every PANEL BUILT row (a leaf drawn as a placeholder:
# findings 5 and 13), and `text=` + `failed=` on every PANEL ICONS row (an icon
# drawn as its name: finding 4). Until this arm nothing asserted them, so the
# whole corpus certified 116/116 on the build he found them on (c31178b9).
#
# A RATCHET BOTH WAYS against a LEDGER of known gaps (e2e_baselines/
# shell_gaps.json): a gap the ledger does not name FAILS as new, and a ledgered
# gap that reads zero FAILS as fixed, so the ledger only ever shrinks by an
# edit someone reads. A panel this run did not build is not judged. With no
# ledger the verdict is NOT RUN carrying the reading, never a pass: a missing
# ledger must not switch the arm off.
#
# Per panel the LAST build decides (a rebuild after a click replaces the
# controls). A count that cannot be read is NOT RUN naming the row, never 0.
function Get-SbShellGaps($Rows) {
    $no = { param($why) [pscustomobject]@{ Refusal = $why } }
    $menus = @(Select-SbRows $Rows (Get-SbRowPattern 'MENU rebuilds=' '.*\sshortcuts-unparsed=\d'))
    if ($menus.Count -eq 0) { return (& $no 'no MENU row with shortcuts-unparsed=') }
    $unparsed = [int](Get-SbField $menus[-1] 'shortcuts-unparsed')
    $built = @(Select-SbRows $Rows (Get-SbRowPattern 'PANEL BUILT' ' panel='))
    if ($built.Count -eq 0) { return (& $no 'no PANEL BUILT row') }
    $unmat = @{}
    foreach ($r in $built) {
        $panel = Get-SbField $r 'panel'
        $n = Get-SbField $r 'unmaterialized'
        if ($null -eq $n -or $n -notmatch '^\d+$') { return (& $no "PANEL BUILT panel=$panel carries no readable unmaterialized=") }
        $unmat[$panel] = [int]$n
    }
    # O97 RUNG B, THE CLIP ARM (design 2026-10-31): every PANEL BUILT row carries
    # `clipped=` (its leaves whose content passes their plan rect) and
    # `clip-walked=` (the descendants the walk examined), and each clipped leaf
    # writes a `PANEL CLIPPED panel= build= id=` row. A clip is keyed `panel/id`,
    # never by panel, so a second clip cannot hide behind a ledgered first. A
    # build that walked nothing is NOT RUN (a walk before the templates applied
    # sees no descendant and would read as "nothing clipped"), and a count that
    # disagrees with its rows is NOT RUN: the producer's two witnesses disagree.
    $clipBuild = @{}
    $clipCount = @{}
    foreach ($r in $built) {
        $panel = Get-SbField $r 'panel'
        $c = Get-SbField $r 'clipped'; $w = Get-SbField $r 'clip-walked'
        if ($null -eq $c -or $c -notmatch '^\d+$' -or $null -eq $w -or $w -notmatch '^\d+$') { return (& $no "PANEL BUILT panel=$panel carries no readable clipped= and clip-walked=") }
        $lv = Get-SbField $r 'leaves'; $b = Get-SbField $r 'build'
        if ([int]$w -eq 0 -and "$lv" -match '^\d+$' -and [int]$lv -gt 0) { return (& $no "PANEL BUILT panel=$panel build=$b walked no descendant for its clip check (clip-walked=0, leaves=$lv)") }
        $clipBuild[$panel] = "$b"
        $clipCount[$panel] = [int]$c
    }
    $clipped = @{}
    $clipSeen = @{}
    foreach ($r in @(Select-SbRows $Rows (Get-SbRowPattern 'PANEL CLIPPED' ' panel='))) {
        $panel = Get-SbField $r 'panel'
        if (-not $clipBuild.ContainsKey($panel) -or "$(Get-SbField $r 'build')" -ne $clipBuild[$panel]) { continue }
        $id = Get-SbField $r 'id'
        if ([string]::IsNullOrEmpty($id)) { return (& $no "PANEL CLIPPED panel=$panel carries no id=") }
        $clipped["$panel/$id"] = 1
        $clipSeen[$panel] = 1 + [int]$clipSeen[$panel]
    }
    foreach ($panel in @($clipCount.Keys | Sort-Object)) {
        $m = [int]$clipSeen[$panel]
        if ($m -ne $clipCount[$panel]) { return (& $no "PANEL BUILT panel=$panel says clipped=$($clipCount[$panel]) but $m PANEL CLIPPED row(s) carry its build") }
    }
    # O97 RUNG C, THE STRUCTURAL READ (design 2026-10-31 §3; flask STATUS 737
    # priced the pixel route and refused it). Every draw writes one `PANEL
    # STACKED panel= seq=` row and one `PANEL MISDRAWN panel= seq= kind= id=` row
    # per miss: `zorder` (a leaf the plan puts on top is drawn under: finding 12)
    # or `border` (a planned surface border not drawn as planned: finding 6). Per
    # panel the LAST STACKED row decides, and only MISDRAWN rows carrying its seq
    # count. Keyed `panel/kind/id`. NOT RUN, naming the row: a built panel with no
    # STACKED row; a probe the compositor could not resolve (z-unresolved > 0); a
    # planned z the shell could not read (z-planned != z-read); a count that
    # disagrees with its rows.
    $stackSeq = @{}
    $stackCount = @{}
    foreach ($r in @(Select-SbRows $Rows (Get-SbRowPattern 'PANEL STACKED' ' panel='))) {
        $panel = Get-SbField $r 'panel'
        $vals = @{}
        foreach ($f in 'seq', 'z-planned', 'z-read', 'z-probes', 'z-unresolved', 'borders-judged', 'misdrawn') {
            $v = Get-SbField $r $f
            if ($null -eq $v -or $v -notmatch '^\d+$') { return (& $no "PANEL STACKED panel=$panel carries no readable $f=") }
            $vals[$f] = [int64]$v
        }
        $stackSeq[$panel] = "$($vals['seq'])"
        $stackCount[$panel] = $vals
    }
    foreach ($panel in @($clipBuild.Keys | Sort-Object)) {
        if (-not $stackCount.ContainsKey($panel)) { return (& $no "PANEL BUILT panel=$panel has no PANEL STACKED row (the structural read did not run)") }
        $v = $stackCount[$panel]
        if ($v['z-unresolved'] -gt 0) { return (& $no "PANEL STACKED panel=$panel seq=$($stackSeq[$panel]) has z-unresolved=$($v['z-unresolved']): a draw-order probe met neither leaf") }
        if ($v['z-planned'] -ne $v['z-read']) { return (& $no "PANEL STACKED panel=$panel seq=$($stackSeq[$panel]) read $($v['z-read']) of $($v['z-planned']) planned z_index value(s)") }
    }
    $misdrawn = @{}
    $misSeen = @{}
    foreach ($r in @(Select-SbRows $Rows (Get-SbRowPattern 'PANEL MISDRAWN' ' panel='))) {
        $panel = Get-SbField $r 'panel'
        if (-not $stackSeq.ContainsKey($panel) -or "$(Get-SbField $r 'seq')" -ne $stackSeq[$panel]) { continue }
        $kind = Get-SbField $r 'kind'; $id = Get-SbField $r 'id'
        if ($kind -notin @('zorder', 'border')) { return (& $no "PANEL MISDRAWN panel=$panel carries no known kind= (read '$kind')") }
        if ([string]::IsNullOrEmpty($id)) { return (& $no "PANEL MISDRAWN panel=$panel kind=$kind carries no id=") }
        $misdrawn["$panel/$kind/$id"] = 1
        $misSeen[$panel] = 1 + [int]$misSeen[$panel]
    }
    foreach ($panel in @($stackCount.Keys | Sort-Object)) {
        $m = [int]$misSeen[$panel]
        $n = $stackCount[$panel]['misdrawn']
        if ($m -ne $n) { return (& $no "PANEL STACKED panel=$panel says misdrawn=$n but $m PANEL MISDRAWN row(s) carry its seq") }
    }
    $iconText = @{}
    foreach ($r in @(Select-SbRows $Rows (Get-SbRowPattern 'PANEL ICONS' ' panel='))) {
        $panel = Get-SbField $r 'panel'
        $t = Get-SbField $r 'text'; $f = Get-SbField $r 'failed'
        if ($null -eq $t -or $t -notmatch '^\d+$' -or $null -eq $f -or $f -notmatch '^\d+$') { return (& $no "PANEL ICONS panel=$panel carries no readable text= and failed=") }
        $iconText[$panel] = [int]$t + [int]$f
    }
    return [pscustomobject]@{ Refusal = $null; Unparsed = $unparsed; Unmat = $unmat; IconText = $iconText; Clipped = $clipped; ClipPanels = @($clipBuild.Keys); Misdrawn = $misdrawn; StackPanels = @($stackCount.Keys) }
}

# The ledger a -FreezeGaps run writes: the OLD ledger's entries plus every gap
# this run read. It never drops an entry (a panel this run did not build keeps
# its line); striking a fixed gap is an edit by hand, which the verdict asks for.
function New-SbShellGapLedger($Gaps, $Old) {
    $um = New-Object System.Collections.Generic.List[string]
    $it = New-Object System.Collections.Generic.List[string]
    $cl = New-Object System.Collections.Generic.List[string]
    $md = New-Object System.Collections.Generic.List[string]
    if ($null -ne $Old) {
        foreach ($x in @($Old.unmaterialized)) { if ("$x" -ne '' -and -not $um.Contains("$x")) { $um.Add("$x") } }
        foreach ($x in @($Old.icon_text)) { if ("$x" -ne '' -and -not $it.Contains("$x")) { $it.Add("$x") } }
        foreach ($x in @($Old.clipped)) { if ("$x" -ne '' -and -not $cl.Contains("$x")) { $cl.Add("$x") } }
        foreach ($x in @($Old.misdrawn)) { if ("$x" -ne '' -and -not $md.Contains("$x")) { $md.Add("$x") } }
    }
    foreach ($k in @($Gaps.Misdrawn.Keys)) { if (-not $md.Contains($k)) { $md.Add($k) } }
    foreach ($k in @($Gaps.Clipped.Keys)) { if (-not $cl.Contains($k)) { $cl.Add($k) } }
    foreach ($k in @($Gaps.Unmat.Keys)) { if ($Gaps.Unmat[$k] -gt 0 -and -not $um.Contains($k)) { $um.Add($k) } }
    foreach ($k in @($Gaps.IconText.Keys)) { if ($Gaps.IconText[$k] -gt 0 -and -not $it.Contains($k)) { $it.Add($k) } }
    $oldUnparsed = ($null -ne $Old -and [bool]$Old.unparsed)
    return [pscustomobject]@{
        unparsed = ($oldUnparsed -or $Gaps.Unparsed -gt 0)
        unmaterialized = @($um | Sort-Object)
        icon_text = @($it | Sort-Object)
        clipped = @($cl | Sort-Object)
        misdrawn = @($md | Sort-Object)
    }
}

# A ledger's TEXT, as committed: LF line ends and one trailing LF. Windows
# PowerShell's ConvertTo-Json and Set-Content write CRLF, so a -FreezeGaps run on
# the box wrote a file whose bytes differed from the committed blob (flask STATUS 730).
function ConvertTo-SbLfText([string]$Text) {
    return (($Text -replace "`r`n", "`n").TrimEnd("`n") + "`n")
}

function Get-SbShellGapVerdict($Rows, $Ledger) {
    $g = Get-SbShellGaps $Rows
    if ($null -ne $g.Refusal) { return "NOT RUN($($g.Refusal))" }
    $unparsed = $g.Unparsed; $unmat = $g.Unmat; $iconText = $g.IconText
    $reading = New-Object System.Collections.Generic.List[string]
    if ($unparsed -gt 0) { $reading.Add("unparsed=$unparsed") }
    $um = @($unmat.Keys | Where-Object { $unmat[$_] -gt 0 } | Sort-Object | ForEach-Object { "${_}:$($unmat[$_])" })
    if ($um.Count -gt 0) { $reading.Add('unmaterialized=' + ($um -join ',')) }
    $it = @($iconText.Keys | Where-Object { $iconText[$_] -gt 0 } | Sort-Object | ForEach-Object { "${_}:$($iconText[$_])" })
    if ($it.Count -gt 0) { $reading.Add('icon-text=' + ($it -join ',')) }
    $cl = @($g.Clipped.Keys | Sort-Object)
    if ($cl.Count -gt 0) { $reading.Add('clipped=' + ($cl -join ',')) }
    $md = @($g.Misdrawn.Keys | Sort-Object)
    if ($md.Count -gt 0) { $reading.Add('misdrawn=' + ($md -join ',')) }
    if ($null -eq $Ledger) {
        $shown = if ($reading.Count -gt 0) { $reading -join ' ' } else { 'none' }
        return "NOT RUN(no ledger; reading: $shown)"
    }
    $knownUm = @($Ledger.unmaterialized | ForEach-Object { "$_" })
    $knownIt = @($Ledger.icon_text | ForEach-Object { "$_" })
    $new = New-Object System.Collections.Generic.List[string]
    $fixed = New-Object System.Collections.Generic.List[string]
    $known = New-Object System.Collections.Generic.List[string]
    if ($unparsed -gt 0 -and -not $Ledger.unparsed) { $new.Add("unparsed=$unparsed") }
    if ($unparsed -eq 0 -and $Ledger.unparsed) { $fixed.Add('unparsed') }
    if ($unparsed -gt 0 -and $Ledger.unparsed) { $known.Add('unparsed') }
    foreach ($cls in @(@{ Name = 'unmaterialized'; Map = $unmat; Known = $knownUm },
                       @{ Name = 'icon-text'; Map = $iconText; Known = $knownIt })) {
        $m = $cls.Map
        $n = @($m.Keys | Where-Object { $m[$_] -gt 0 -and $cls.Known -notcontains $_ } | Sort-Object | ForEach-Object { "${_}:$($m[$_])" })
        $f = @($m.Keys | Where-Object { $m[$_] -eq 0 -and $cls.Known -contains $_ } | Sort-Object)
        $k = @($m.Keys | Where-Object { $m[$_] -gt 0 -and $cls.Known -contains $_ } | Sort-Object)
        if ($n.Count -gt 0) { $new.Add("$($cls.Name)=" + ($n -join ',')) }
        if ($f.Count -gt 0) { $fixed.Add("$($cls.Name)=" + ($f -join ',')) }
        if ($k.Count -gt 0) { $known.Add("$($cls.Name)=" + ($k -join ',')) }
    }
    # Rung B: a ledgered clip is judged only when its panel was built this run.
    $knownCl = @($Ledger.clipped | Where-Object { "$_" -ne '' } | ForEach-Object { "$_" })
    $clN = @($cl | Where-Object { $knownCl -notcontains $_ })
    $clF = @($knownCl | Where-Object { $g.ClipPanels -contains ($_ -split '/', 2)[0] -and -not $g.Clipped.ContainsKey($_) } | Sort-Object)
    $clK = @($cl | Where-Object { $knownCl -contains $_ })
    if ($clN.Count -gt 0) { $new.Add('clipped=' + ($clN -join ',')) }
    if ($clF.Count -gt 0) { $fixed.Add('clipped=' + ($clF -join ',')) }
    if ($clK.Count -gt 0) { $known.Add('clipped=' + ($clK -join ',')) }
    # Rung C: a ledgered misdraw is judged only when its panel drew this run.
    $knownMd = @($Ledger.misdrawn | Where-Object { "$_" -ne '' } | ForEach-Object { "$_" })
    $mdN = @($md | Where-Object { $knownMd -notcontains $_ })
    $mdF = @($knownMd | Where-Object { $g.StackPanels -contains ($_ -split '/', 2)[0] -and -not $g.Misdrawn.ContainsKey($_) } | Sort-Object)
    $mdK = @($md | Where-Object { $knownMd -contains $_ })
    if ($mdN.Count -gt 0) { $new.Add('misdrawn=' + ($mdN -join ',')) }
    if ($mdF.Count -gt 0) { $fixed.Add('misdrawn=' + ($mdF -join ',')) }
    if ($mdK.Count -gt 0) { $known.Add('misdrawn=' + ($mdK -join ',')) }
    $parts = New-Object System.Collections.Generic.List[string]
    if ($new.Count -gt 0) { $parts.Add('new: ' + ($new -join ' ')) }
    if ($fixed.Count -gt 0) { $parts.Add('fixed, strike from the ledger: ' + ($fixed -join ' ')) }
    if ($parts.Count -gt 0) { return 'FAIL(' + ($parts -join '; ') + ')' }
    $shownKnown = if ($known.Count -gt 0) { $known -join ' ' } else { 'none' }
    return "PASS(known: $shownKnown; panels=$($unmat.Count))"
}

# ---------------------------------------------------------------------------
# Waiting on a row -- BOUNDED, with a NAMED refusal
# ---------------------------------------------------------------------------
#
# Returns a hashtable: Row (the matching line or $null), Waited (seconds),
# Rows (every row since the mark at the moment the wait ended).
#
# `Tick` is invoked once per poll with the elapsed whole seconds. O3's liveness
# sampler rides it, so `(Get-Process -Id n).Responding` is read AT t=2, 5 and 10
# of the scene's own wait rather than of some sleep beside it.
function Wait-SbRow {
    param(
        [string]$Log,
        [long]$Mark,
        [string[]]$Patterns,
        [int]$TimeoutSeconds,
        [scriptblock]$Tick = $null
    )
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    $rows = @()
    while ($sw.Elapsed.TotalSeconds -lt $TimeoutSeconds) {
        $rows = Read-SbRows $Log $Mark
        foreach ($p in $Patterns) {
            $hit = Select-SbRow $rows $p
            if ($null -ne $hit) {
                return @{ Row = $hit; Waited = [math]::Round($sw.Elapsed.TotalSeconds, 1); Rows = $rows }
            }
        }
        if ($null -ne $Tick) { & $Tick ([int][math]::Floor($sw.Elapsed.TotalSeconds)) }
        Start-Sleep -Milliseconds 250
    }
    $rows = Read-SbRows $Log $Mark
    return @{ Row = $null; Waited = [math]::Round($sw.Elapsed.TotalSeconds, 1); Rows = $rows }
}

# ---------------------------------------------------------------------------
# Launching, in session 1
# ---------------------------------------------------------------------------

function Get-SbForwardedEnv {
    # ⛔ FORWARD EVERY SB_* VARIABLE, GENERICALLY -- enumerate the environment
    # rather than naming members of it. An unforwarded setting is the worst
    # defect this harness can have: the app falls back to a default, every number
    # looks reasonable, and the run is LABELLED as one experiment while MEASURING
    # another.
    $prefix = ''
    $names = @()
    foreach ($v in (Get-ChildItem env: | Where-Object { $_.Name -like 'SB_*' } | Sort-Object Name)) {
        # Single quotes delimit the generated command, so a value containing one
        # would break out of the string. Refuse rather than mangle.
        if ($v.Value -match "'") {
            throw "harness: $($v.Name) contains a single quote; refusing to forward it."
        }
        $prefix += '$env:' + $v.Name + '=''' + $v.Value + '''; '
        $names += "$($v.Name)=$($v.Value)"
    }
    return @{ Prefix = $prefix; Names = $names }
}

# Row 199 (flask STATUS-flask 976): the ONE builder of a session-1 task's action.
# On the Windows box a task whose action is powershell.exe shows a Windows
# Terminal window for its whole run -- the default terminal host ignores
# -WindowStyle Hidden -- and a pointer act aimed under that window is eaten
# (measured: 33 of 90 desktop frames). Under `conhost.exe --headless` no window
# is drawn (0 of 74 frames) and the argument reaches powershell verbatim.
# harness_selftest.ps1's census refuses a script that builds its own.
function Get-SbSession1Command([string]$Argument) {
    return [pscustomobject]@{ Execute = 'conhost.exe'; Argument = '--headless powershell.exe ' + $Argument }
}
function New-SbSession1Action([string]$Argument) {
    $c = Get-SbSession1Command $Argument
    return New-ScheduledTaskAction -Execute $c.Execute -Argument $c.Argument
}
function New-SbLaunchTask {
    param(
        [string]$TaskName,
        [string]$Exe,
        [string]$EnvPrefix
    )
    $principal = New-ScheduledTaskPrincipal -UserId (Get-SbUid) -LogonType Interactive -RunLevel Limited
    # DOTNET_ROOT is not optional: the dotnet on PATH is a RUNTIME-ONLY install
    # that shadows the real SDK in LOCALAPPDATA, and a net10 app dies with "You
    # must install or update .NET" without it.
    #
    # -WindowStyle Hidden is not cosmetic either: this task starts the app
    # THROUGH powershell.exe (it has to -- DOTNET_ROOT and the SB_* variables are
    # set in that shell), and that console lands at the top-left of the
    # interactive desktop, exactly where a document's artwork is painted.
    $arg = '-WindowStyle Hidden -NoProfile -ExecutionPolicy Bypass -Command ' +
        '"$env:DOTNET_ROOT=''' + "$env:LOCALAPPDATA\Microsoft\dotnet" + '''; ' +
        $EnvPrefix + '& ''' + $Exe + '''"'
    $action = New-SbSession1Action $arg
    Register-ScheduledTask -TaskName $TaskName -Action $action -Principal $principal -Force -ErrorAction Stop | Out-Null
    if (-not (Get-ScheduledTask -TaskName $TaskName -ErrorAction SilentlyContinue)) {
        throw "task registration reported success but no task exists: $TaskName"
    }
}

function Remove-SbTask([string]$TaskName) {
    try { Unregister-ScheduledTask -TaskName $TaskName -Confirm:$false -ErrorAction Stop } catch { }
}

function Get-SbAppPids([string]$Exe) {
    $name = Get-SbProcessName $Exe
    return @(Get-Process -Name $name -ErrorAction SilentlyContinue | ForEach-Object { $_.Id })
}

# Start the task and IDENTIFY THE PROCESS IT STARTED, by difference.
#
# ⛔ THIS IS THE WHOLE POINT OF F-2's PID SCOPE. `Known` is the set of
# SbWinUi processes that were already running -- a `-Stay` instance, most often
# -- and they are excluded by construction, so nothing this function returns can
# name a process this call did not start. A name sweep here would kill a live
# `-Stay`, which is how O5 died under its own harness.
#
# More than one new process is a REFUSAL, not a pick: choosing between two would
# be guessing which one the run is about.
function Start-SbAppTask {
    param(
        [string]$TaskName,
        [string]$Exe,
        [int[]]$Known,
        [int]$TimeoutSeconds = 30
    )
    Start-ScheduledTask -TaskName $TaskName
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    while ($sw.Elapsed.TotalSeconds -lt $TimeoutSeconds) {
        $now = Get-SbAppPids $Exe
        $new = @($now | Where-Object { $Known -notcontains $_ })
        if ($new.Count -eq 1) {
            return @{ Pid = [int]$new[0]; Waited = [math]::Round($sw.Elapsed.TotalSeconds, 1); Refusal = $null }
        }
        if ($new.Count -gt 1) {
            return @{ Pid = 0; Waited = [math]::Round($sw.Elapsed.TotalSeconds, 1);
                      Refusal = "REFUSED: $($new.Count) new $(Get-SbProcessName $Exe) processes appeared ($($new -join ', ')) -- this harness is PID-scoped and will not guess which one the run is about" }
        }
        Start-Sleep -Milliseconds 250
    }
    return @{ Pid = 0; Waited = [math]::Round($sw.Elapsed.TotalSeconds, 1);
              Refusal = "NOT RUN: no new $(Get-SbProcessName $Exe) process appeared within $($TimeoutSeconds)s of starting task '$TaskName'" }
}

# ---------------------------------------------------------------------------
# Stopping, BY PID ONLY
# ---------------------------------------------------------------------------
#
# ⛔ THE TEARDOWN THIS REPLACES WAS `Get-Process -Name ... | Stop-Process -Force`
# and it killed every instance on the desktop, including a `-Stay` the operator
# had deliberately left up. Here the PID is the subject and the NAME is a GUARD:
# a pid that is not an SbWinUi is refused rather than killed, so a recycled pid
# cannot make this harness shoot a stranger.
#
# A pid that is ALREADY GONE is refused too, and that is the freeze's letter:
# "record the launched PID, kill only it, REFUSE if it is gone". A process that
# vanished before teardown is a fact about the run -- most likely a crash -- and
# reporting it as a successful cleanup would erase it.
# ⛔ VALIDATE, THEN ACT -- AND THE VALIDATION IS ITS OWN FUNCTION BECAUSE TWO
# CALLERS NEED IT AT TWO DIFFERENT MOMENTS.
#
# Measured on kenai 2026-09-03 (PR #110): a refused `-Stop <pid>` -- a pid that
# was not an SbWinUi, and a pid that was already gone -- still printed
# `ok  : scheduled task 'jas-sb-app-stay' dropped`. A refusal aimed at a STRANGER
# tore down the launcher of a LIVE stay it had just declined to touch. The
# refusal was correct and the side effect was not, which is the shape a caller
# cannot see: the verdict line says REFUSED and the machine state says otherwise.
#
# So the decision is separable from the act. `sitting.ps1` asks this FIRST and
# touches nothing when it says no; `Stop-SbAppByPid` asks it again immediately
# before killing, so there is exactly ONE spelling of each refusal and the two
# callers cannot drift into disagreeing about what a stranger is.
function Test-SbStopTarget {
    param(
        [int]$TargetPid,
        [string]$ExpectName
    )
    if ($TargetPid -le 0) {
        return @{ Ok = $false; Verdict = "REFUSED: no pid recorded -- this harness kills by PID only, never by name" }
    }
    $p = Get-Process -Id $TargetPid -ErrorAction SilentlyContinue
    if ($null -eq $p) {
        return @{ Ok = $false; Verdict = "REFUSED: pid $TargetPid is not running -- the process this harness launched is GONE before teardown, which is a fact about the run and not a clean exit" }
    }
    if ($p.ProcessName -ne $ExpectName) {
        return @{ Ok = $false; Verdict = "REFUSED: pid $TargetPid is '$($p.ProcessName)', not '$ExpectName' -- refusing to kill a stranger (a pid can be recycled; the name is the guard, never the target)" }
    }
    return @{ Ok = $true; Verdict = "ok  : pid $TargetPid is a live $ExpectName -- this call may act on it" }
}

function Stop-SbAppByPid {
    param(
        [int]$TargetPid,
        [string]$ExpectName,
        [int]$GraceSeconds = 5
    )
    $check = Test-SbStopTarget -TargetPid $TargetPid -ExpectName $ExpectName
    if (-not $check.Ok) {
        return @{ Ok = $false; Verdict = $check.Verdict }
    }
    Stop-Process -Id $TargetPid -Force -ErrorAction SilentlyContinue
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    while ($sw.Elapsed.TotalSeconds -lt $GraceSeconds) {
        if ($null -eq (Get-Process -Id $TargetPid -ErrorAction SilentlyContinue)) {
            return @{ Ok = $true; Verdict = "ok  : pid $TargetPid ($ExpectName) stopped in $([math]::Round($sw.Elapsed.TotalSeconds,1))s" }
        }
        Start-Sleep -Milliseconds 200
    }
    return @{ Ok = $false; Verdict = "FAIL: pid $TargetPid ($ExpectName) is still running $($GraceSeconds)s after Stop-Process" }
}

# ---------------------------------------------------------------------------
# Row field readers -- ONE parser, so two assertions cannot disagree
# ---------------------------------------------------------------------------
#
# ⛔ A FIELD NAME IS ONLY A FIELD NAME AT THE START OF A TOKEN.
#
# Measured on kenai 2026-09-04, the second harness run, on main f2da1654: the
# sitting died at run 2 of 8 with
#
#     Cannot convert value "1.5x1.5" to type "System.Double"
#
# because the shell wave (PR #113) added
#
#     STARTUP ... composition-scale=1.5x1.5 ...
#
# and this reader, asked for `scale`, matched INSIDE `composition-scale=` and
# returned `1.5x1.5`. The first run of the sitting WROTE that row; every run
# after it read the row back out of the log and threw before it launched
# anything. Six of eight runs were lost to it, and the two-arm control is in
# `harness_selftest.ps1`: the same reader on a row carrying a bare `scale=1.5`
# returns `1.5` correctly, so the reader is right and the ANCHOR was missing.
#
# The rows are whitespace-separated (`Report()` joins fields with a space and
# the log prefixes tab-separated columns), so requiring start-of-string or
# whitespace before the name is exactly the row format's own rule. This is the
# same class PR #115 already met at `) policy=` and solved in one caller; here
# it is solved once, in the reader, for every caller.
#
# ⚠️ IT DOES NOT DISAMBIGUATE TWO FIELDS OF THE SAME NAME on one row -- the
# `SQUEEZE delivered` row carries `min-height policy=<m>` and `policy=<decision>`
# and both are token-initial. That row needs its own anchored pattern and has
# one; see `verify_assertions.ps1`. The self-test pins that limitation as a case
# so the next reader does not reach for this function there.

# The anchor, written once. A caller that needs a bare `<name>=` SELECTOR (rather
# than a read) uses this so the selector and the reader cannot disagree about
# what counts as a field -- which is the second half of the same defect: an
# unanchored selector picks the STARTUP row, the anchored reader then finds
# nothing on it, and the run silently falls back to an ASSUMED scale of 1.0
# instead of throwing. A wrong number that reads as a measurement is worse than
# a crash.
$SbFieldAnchor = '(?:^|\s)'

function Get-SbFieldPattern([string]$Name, [string]$ValuePattern = '[^\s]+') {
    return ($SbFieldAnchor + [regex]::Escape($Name) + '=' + $ValuePattern)
}

# ---------------------------------------------------------------------------
# A LIST OF INTEGERS THAT SURVIVES `powershell -File`
# ---------------------------------------------------------------------------
#
# ⛔ `-File` PASSES EVERY ARGUMENT AS A LITERAL STRING. It does not parse
# PowerShell array syntax, so a script parameter typed `[int[]]` receiving
# `-At 2,5,10` gets handed the single string "2,5,10" and coerces it -- and in an
# en-US console the comma is the DIGIT GROUP SEPARATOR, so `[int[]]"2,5,10"` is
# the single integer 2510. Not an error. Not a warning. One number.
#
# Measured on kenai 2026-09-04: `sample_liveness.ps1` is dispatched exactly that
# way through a scheduled task, so O3's liveness sampler slept toward t=2510 s
# (41.8 minutes), wrote ZERO of its three samples inside a 20-second stall, and
# left an orphan process behind on every stall run. Its own receipt printed the
# evidence -- `at=2510s` -- and nothing read it. O3.3 and O3.C1 read NOT RUN.
#
# ⚠️ AND THE FAILURE IS CULTURE-DEPENDENT: under a culture whose group separator
# is not a comma the same string THROWS rather than becoming 2510. A harness that
# reads differently on two machines because of a number format is not an
# instrument. So the list crosses the boundary as a STRING and is split here,
# where the separator is this code's decision and not the console's.
function ConvertTo-SbIntList([string]$Text) {
    $out = New-Object System.Collections.Generic.List[int]
    foreach ($part in ($Text -split ',')) {
        $s = $part.Trim()
        if ($s -eq '') { continue }
        $n = 0
        # ⛔ InvariantCulture AND NumberStyles.None: no group separators, no
        # sign, no decimal point. "2,510" must not become 2510 here either --
        # that is the same defect wearing this function's name.
        if (-not [int]::TryParse($s, [System.Globalization.NumberStyles]::None,
                                 [System.Globalization.CultureInfo]::InvariantCulture, [ref]$n)) {
            throw "ConvertTo-SbIntList: '$s' (in '$Text') is not a plain integer -- refusing to guess"
        }
        $out.Add($n)
    }
    return $out.ToArray()
}

function Get-SbField([string]$Row, [string]$Name) {
    if ([string]::IsNullOrEmpty($Row)) { return $null }
    $m = [regex]::Match($Row, $SbFieldAnchor + [regex]::Escape($Name) + '=([^\s]+)')
    if (-not $m.Success) { return $null }
    return $m.Groups[1].Value
}

# ---------------------------------------------------------------------------
# WAVE 1's RECEIPT ROWS, AS READINGS (P1-P4)
# ---------------------------------------------------------------------------
#
# ⛔ THEY LIVE HERE, NOT IN `verify_assertions.ps1`, FOR THE REASON THAT FILE
# ALREADY STATES ABOUT THE CHOOSER: it cannot be dot-sourced without a Windows
# desktop, so anything inside it has no arm. These are PURE FUNCTIONS OVER
# STRINGS -- `harness_selftest.ps1` drives them in CI, on the row text the box
# actually printed, with no app and no session. P1-P4 are then thin: read, then
# compare.
#
# ⛔⛔ AND EVERY ONE OF THEM REFUSES BY NAME RATHER THAN RETURNING $null. A
# reader that answers `$null` for BOTH "the field is absent" and "the field is
# malformed" hands an assertion a value that reads as FALSE, and a malformed row
# then convicts the app of the defect the READER has. The refusal carries the
# reason so the verdict can be NOT RUN -- which is a first-class verdict here
# and is never a pass.

# `name=a/b` or `name=a/b/c`: the paired readings wave 1 puts on one field.
# `menu-enabled=43/44` (before/after a mutation), `can-undo=false/true/false`
# (before/after the edit/after the undo), `svg-bytes=505/616`.
function Get-SbSlashField([string]$Row, [string]$Name, [int]$Parts) {
    $raw = Get-SbField $Row $Name
    if ($null -eq $raw) {
        return @{ Ok = $false; Parts = @(); Raw = ''
                  Reason = "the row carries no '$Name=' field" }
    }
    $bits = @($raw -split '/')
    if ($bits.Count -ne $Parts) {
        # ⛔ REFUSING TO GUESS WHICH PART IS WHICH. A two-reading field that
        # arrived with three parts is a shell change, and silently taking the
        # first two would compare readings that are not the ones named.
        return @{ Ok = $false; Parts = @(); Raw = $raw
                  Reason = "'$Name=$raw' has $($bits.Count) slash-separated part(s), not $Parts" }
    }
    return @{ Ok = $true; Parts = $bits; Raw = $raw; Reason = '' }
}

# A count the shell asserts is STABLE across a pair of readings. The shell
# writes `55` when the two agreed and `55!=57` when they did not, so the
# disagreement is IN the field rather than inferable from its absence -- and a
# reader that accepted only digits would treat the anti-collapse signal as a
# malformed row.
function Get-SbStableCount([string]$Row, [string]$Name) {
    $raw = Get-SbField $Row $Name
    if ($null -eq $raw) {
        return @{ Ok = $false; Stable = $false; Value = -1; Raw = ''
                  Reason = "the row carries no '$Name=' field" }
    }
    $m = [regex]::Match($raw, '^([0-9]+)$')
    if ($m.Success) {
        return @{ Ok = $true; Stable = $true; Value = [int]$m.Groups[1].Value; Raw = $raw; Reason = '' }
    }
    $d = [regex]::Match($raw, '^([0-9]+)!=([0-9]+)$')
    if ($d.Success) {
        return @{ Ok = $true; Stable = $false; Value = [int]$d.Groups[1].Value
                  Other = [int]$d.Groups[2].Value; Raw = $raw; Reason = '' }
    }
    return @{ Ok = $false; Stable = $false; Value = -1; Raw = $raw
              Reason = "'$Name=$raw' is neither a count nor the shell's disagreement form 'n!=m'" }
}

# The MENU row's arithmetic. `items`, `enabled` and `disabled` are three
# independent readings of one menubar and the first must be the sum of the
# other two; a shell drawing a different menubar than it counted breaks it.
#
# ⚠️ `enabled` AND `disabled` COLLIDE BY SUFFIX, and the harness's field anchor
# `(?:^|\s)` is the only thing that keeps `Get-SbField <row> 'enabled'` off
# `disabled=12`. That is the `composition-scale` defect's exact shape, on a new
# row, so `harness_selftest.ps1` drives BOTH names against a real MENU row.
function Get-SbMenuRowReading([string]$Row) {
    $out = @{ Ok = $false; Items = -1; Enabled = -1; Disabled = -1; Seq = -1
              Missed = -1; StateAge = -1; ShortcutsUnparsed = -1
              ShortcutsApply = $false; Delivered = -1; Coalesced = -1
              DeliveryApplies = $false; Reason = '' }
    foreach ($name in @('items', 'enabled', 'disabled', 'seq', 'missed')) {
        $v = Get-SbField $Row $name
        if ($null -eq $v -or -not ($v -match '^[0-9]+$')) {
            $out.Reason = "the MENU row carries no readable '$name=' field"
            return $out
        }
    }
    $age = Get-SbField $Row 'state-age'
    if ($null -eq $age -or -not ($age -match '^[0-9]+$')) {
        $out.Reason = "the MENU row carries no readable 'state-age=' field"
        return $out
    }
    $out.Items = [int](Get-SbField $Row 'items')
    $out.Enabled = [int](Get-SbField $Row 'enabled')
    $out.Disabled = [int](Get-SbField $Row 'disabled')
    $out.Seq = [int](Get-SbField $Row 'seq')
    $out.Missed = [int](Get-SbField $Row 'missed')
    $out.StateAge = [int]$age
    # ⚠️ `shortcuts-unparsed` IS OPTIONAL AND `Applies` SAYS SO -- the same rule
    # `raised=` follows. The field is newer than the corpus of MENU rows on
    # record, and a bisected build's row must not be refused for lacking a field
    # it never carried. ABSENT is not zero: "no accelerator failed" and "this
    # build does not report accelerator failures" are different readings.
    $su = Get-SbField $Row 'shortcuts-unparsed'
    if ($null -ne $su -and ($su -match '^[0-9]+$')) {
        $out.ShortcutsUnparsed = [int]$su
        $out.ShortcutsApply = $true
    } else {
        $out.ShortcutsUnparsed = -1
        $out.ShortcutsApply = $false
    }
    # ⚠️ `delivered=` AND `coalesced=` ARE OPTIONAL BY THE SAME RULE, AND THEY
    # APPLY ONLY AS A PAIR. P4.2 compares `delivered` with the render thread's
    # publications; half a pair would hand it a count beside a default.
    $dv = Get-SbField $Row 'delivered'
    $co = Get-SbField $Row 'coalesced'
    if ($null -ne $dv -and ($dv -match '^[0-9]+$') -and $null -ne $co -and ($co -match '^[0-9]+$')) {
        $out.Delivered = [int]$dv
        $out.Coalesced = [int]$co
        $out.DeliveryApplies = $true
    }
    $out.Ok = $true
    return $out
}

# ===========================================================================
# P4.2 -- A LOST MENU NOTIFICATION, READ FROM BOTH ENDS
# ===========================================================================
#
# ⛔ `missed=` ALONE CANNOT TELL A LOSS FROM A COALESCE, AND W2-7 SHOWED IT.
# `Canvas.ApplyMenuRefresh` publishes by REPLACING the `Menu` reference and
# posts a notification that carries nothing. `MainWindow.OnMenuChanged` reads
# whichever reference is current when it runs. So a burst of four publications
# reads as ONE row with `missed=3` and THREE rows re-reading the same seq --
# every notification delivered, and the old clause red (kenai 2026-09-16, the
# q6 replay: seq 1, 2, 6, 6, 6, 6).
#
# ⛔ AND THE LOSS P4.2 EXISTS FOR IS INVISIBLE FROM THE UI SIDE. A LAST
# notification that never arrives leaves the menubar stale, and no later row
# would ever read the newer seq. Only the party that PUBLISHED can say a
# publication happened.
#
# ⇒ THE RENDER THREAD WRITES `MENU PUBLISHED seq=<n>` FOR EVERY PUBLICATION.
# The MENU row carries `delivered=` (notifications handled, this one included)
# and `coalesced=` (notifications whose snapshot an earlier one had already
# drawn). P4.2 compares the two ends; `missed=` is reported, never asserted.

$SbMenuDeliveryName = 'P4.2 every menu publication was delivered, and the menubar shows the newest'

# Every `MENU PUBLISHED` row's seq, in log order. A seq that is not a whole
# number is COUNTED as unreadable, never skipped: a skipped publication reads
# as one that never happened.
function Get-SbMenuPublished($Rows) {
    $seqs = New-Object System.Collections.Generic.List[int]
    $unreadable = 0
    foreach ($r in @(Select-SbRows $Rows (Get-SbRowPattern 'MENU PUBLISHED' ' seq='))) {
        $v = Get-SbField $r 'seq'
        if ($null -ne $v -and ($v -match '^[0-9]+$')) { $seqs.Add([int]$v) } else { $unreadable++ }
    }
    return @{ Seqs = @($seqs); Unreadable = $unreadable }
}

# P4.2 as ONE `New-SbVerdict`, on every path. `$Rows` is the run's slice.
#
# ⛔ THE SLICE MUST HOLD ONE WHOLE PROCESS: `seq` counts from 1 for the life of
# the app, so the publications read 1..N in order or the comparison is refused
# by name -- a stray process writing into the same log (flask 2026-09-16) makes
# `1,2,1,2`, and a count taken over that is about two apps at once.
function Get-SbMenuDeliveryVerdict($Rows) {
    $name = $SbMenuDeliveryName
    $pub = Get-SbMenuPublished $Rows
    $seqs = @($pub.Seqs)
    $n = $seqs.Count
    $menuRows = @(Select-SbRows $Rows (Get-SbRowPattern 'MENU' ' rebuilds='))
    if ($n -eq 0 -and $pub.Unreadable -eq 0) {
        if ($menuRows.Count -eq 0) {
            return New-SbVerdict $name 'NOT RUN' 'no MENU PUBLISHED row and no MENU row: this run published no menu'
        }
        return New-SbVerdict $name 'NOT RUN' ("this run's $($menuRows.Count) MENU row(s) have no MENU PUBLISHED row beside them: " +
            'the build predates the producer side, and missed= alone cannot tell a lost notification from a coalesced one') $menuRows[-1]
    }
    $inOrder = $true
    for ($i = 0; $i -lt $n; $i++) {
        if ($seqs[$i] -ne ($i + 1)) { $inOrder = $false; break }
    }
    if ($pub.Unreadable -gt 0 -or -not $inOrder) {
        return New-SbVerdict $name 'NOT RUN' ("the MENU PUBLISHED rows are not the series 1..N one process writes " +
            "(read: $($seqs -join ','); $($pub.Unreadable) unreadable), so this slice does not hold one whole app and no delivery count can be compared with it")
    }
    if ($menuRows.Count -eq 0) {
        return New-SbVerdict $name 'FAIL' ("$n menu publication(s) and NO MENU row: not one notification reached the UI thread, " +
            'and the menubar was never drawn')
    }
    $last = Get-SbMenuRowReading $menuRows[-1]
    if (-not $last.Ok) {
        return New-SbVerdict $name 'NOT RUN' "the last MENU row is unreadable: $($last.Reason)" $menuRows[-1]
    }
    if (-not $last.DeliveryApplies) {
        return New-SbVerdict $name 'NOT RUN' ('the last MENU row carries no readable delivered=/coalesced= pair, though this run writes ' +
            'MENU PUBLISHED rows: the two ends of the instrument come from different builds') $menuRows[-1]
    }
    $missedSum = 0
    foreach ($r in $menuRows) {
        $m = Get-SbMenuRowReading $r
        if ($m.Ok) { $missedSum += $m.Missed }
    }
    $facts = ("published=$n delivered=$($last.Delivered) drawn-seq=$($last.Seq) coalesced=$($last.Coalesced) " +
        "missed-sum=$missedSum over $($menuRows.Count) MENU row(s)")
    if ($last.Delivered -gt $n -or $last.Seq -gt $n) {
        return New-SbVerdict $name 'FAIL' ("the UI thread reports more than was published ($facts): the two ends of the " +
            "instrument disagree, so this is the instrument's own defect until shown otherwise") $menuRows[-1]
    }
    if ($last.Seq -lt $n) {
        return New-SbVerdict $name 'FAIL' ("STALE MENUBAR ($facts): the newest publication is seq $n and the menubar last drew " +
            "seq $($last.Seq). This is the failure P4.2 exists for -- an item enabled that should not be, with no other diagnostic") $menuRows[-1]
    }
    if ($last.Delivered -lt $n) {
        return New-SbVerdict $name 'FAIL' ("$($n - $last.Delivered) menu notification(s) never arrived ($facts). The menubar shows " +
            'the newest publication, so a later notification covered for the lost one: the end state is right and the post path is not') $menuRows[-1]
    }
    return New-SbVerdict $name 'PASS' ("every publication was delivered and the menubar shows the newest ($facts). coalesced= counts " +
        'notifications whose snapshot an earlier one had already drawn -- latest-wins, by design, and not a loss') $menuRows[-1]
}

# ⭐ THE WAIT P4.2 OWES. The render thread writes `MENU PUBLISHED` before the UI
# thread can draw it, so a read taken the moment a scene's own row lands can
# find the newest publication undelivered: a stale menubar that is only LATE.
# True when the last MENU row has delivered every publication in `$Rows`, or
# when there is nothing to wait for. `verify_window.ps1` polls it, bounded; a
# timeout leaves P4.2 to judge what arrived, which is then a real loss.
function Test-SbMenuSettled($Rows) {
    $n = @((Get-SbMenuPublished $Rows).Seqs).Count
    if ($n -eq 0) { return $true }
    $menuRows = @(Select-SbRows $Rows (Get-SbRowPattern 'MENU' ' rebuilds='))
    if ($menuRows.Count -eq 0) { return $false }
    $last = Get-SbMenuRowReading $menuRows[-1]
    if (-not ($last.Ok -and $last.DeliveryApplies)) { return $true }
    return ($last.Delivered -ge $n)
}

function Get-SbPoint([string]$Row, [string]$Name) {
    if ([string]::IsNullOrEmpty($Row)) { return $null }
    $m = [regex]::Match($Row, $SbFieldAnchor + [regex]::Escape($Name) + '=\(([-0-9.]+),([-0-9.]+)\)')
    if (-not $m.Success) { return $null }
    return @{ X = [double]$m.Groups[1].Value; Y = [double]$m.Groups[2].Value }
}

# `Stat()` (Canvas.cs) writes `<name> first=<a>ms steady-mean=<b>ms min=... max=...
# n=...` and a BENCHMARK row carries THREE of them: `paint`, `paint+copy` and
# `present`. The space before `first=` is load-bearing -- `paint first=` cannot
# match inside `paint+copy first=` -- and it is why this is one function rather
# than a regex written twice.
function Get-SbSteadyMean([string]$Row, [string]$Stat) {
    if ([string]::IsNullOrEmpty($Row)) { return $null }
    $m = [regex]::Match($Row, [regex]::Escape($Stat) + ' first=[0-9.]+ms steady-mean=([0-9.]+)ms')
    if (-not $m.Success) { return $null }
    return [double]$m.Groups[1].Value
}


# ---------------------------------------------------------------------------
# THE COMPLETION ROWS' VERDICT PREFIX
# ---------------------------------------------------------------------------
#
# ⛔ EVERY SCENE-COMPLETION ROW CARRIES `RUSTOK `/`RUSTFAIL ` SINCE THIS PR, AND
# EVERY PATTERN THAT MATCHES ONE MUST ACCEPT IT WITHOUT REQUIRING IT. `Report`
# writes the LAST row into the window title and the session-1 oracle requires
# `| RUSTOK` there -- so `retained`, `stall` and the o6 squeeze, whose last rows
# were `A'`, `STALL ...` and `SQUEEZE delivered ...`, FAILED three runs that had
# succeeded. The rule is right and the rows were missing the field it reads.
#
# ⚠️ OPTIONAL, NOT REQUIRED: a pattern that demanded the prefix would stop
# matching a bisected build, which is the mirror of the defect being repaired.
# And the TAB stays the anchor -- without it `A'` matches inside another row's
# prose, which is why it was there in the first place.
$SbRowVerdictPrefix = '(?:RUSTOK |RUSTFAIL )?'

# The completion-row pattern, built once so the waits (`verify_window.ps1`) and
# the readers (`verify_assertions.ps1`) cannot disagree about what a completion
# row looks like -- the same law the field anchor is under.
function Get-SbRowPattern([string]$Label, [string]$Tail = '') {
    return ("`t" + $SbRowVerdictPrefix + [regex]::Escape($Label) + $Tail)
}

# ---------------------------------------------------------------------------
# THE SCENES, AND THE ROW EACH ONE FINISHES WITH
# ---------------------------------------------------------------------------
#
# ⛔ THIS TABLE IS THE REPLACEMENT FOR THE FIXED SLEEPS, AND IT IS THE WHOLE
# REPAIR. A sleep asks "has enough time passed"; a row asks "has the thing I am
# measuring happened". The two differ exactly when the answer matters -- O3's
# 20 s stall against an 8 s sleep.
#
# `Done` entries are matched as regular expressions against rows written SINCE
# this run's mark. The leading tab is `Report`'s own separator, and it is there so
# `A'` cannot be matched inside some other row's prose.
#
# ⛔ IT LIVES IN THIS FILE BECAUSE BOTH HALVES OF THE HARNESS READ IT, AND THE
# ONE THAT DID NOT HAD ITS OWN COPY. `verify_window.ps1` waits on `Done` to
# decide a run is over; `sitting.ps1 -Stay` waits on it to learn the pid of a
# window it is about to hand to a person. `sitting.ps1` used to hardcode
# `RUSTOK STAY pid=` for EVERY scene, so `-Stay -Scene app` waited 90 s for a
# row the app scene is not written to produce and left the window alive
# (measured on kenai 2026-09-09 by the seat with hands on the box). Two
# lists, one harness.
# `scripts/check_scene_tables.py` joins this table to the shell's dispatch and
# REFUSES if a second `$sceneSpec` ever appears.
#
# ⭐ `Holds = $true` MARKS A SCENE THAT DOES NOT COMPLETE AND DOES NOT EXIT.
# `stay` and `app` are applications, not measurements: they write their row and
# keep the window up. The field is what `sitting.ps1` reads to know that
# `-Stay` is the ONLY legitimate way to launch them, and it is on the table
# rather than in a list somewhere so a new holding scene declares itself in the
# same place it declares its row.
$sceneSpec = @{
    # ⛔ THE VERDICT PREFIX IS OPTIONAL IN THE PATTERN, AND THAT IS NOT
    # LOOSENESS. The shell wave in this PR puts `RUSTOK `/`RUSTFAIL ` in front of
    # every scene-COMPLETION row, because `Report` writes the last row into the
    # window title and the session-1 oracle requires `| RUSTOK` there -- three
    # successful runs were FAILED by it on kenai 2026-09-04. A pattern that
    # REQUIRED the prefix would stop matching a bisected build's rows, which is
    # the mirror defect of the one being repaired: this harness must read both
    # shells. The tab is still the anchor, so `A'` cannot match inside prose.
    'retained' = @{
        Done    = @((Get-SbRowPattern "A'" " surface="))
        # ⛔ `Refused` IS NOT IN `Done` HERE, AND THAT IS DELIBERATE. Measured on
        # kenai 2026-09-09: this scene does NOT time out on a bad document -- the
        # `SB_RESIZE` walk writes `A'` independently of the scene's return value,
        # so `Done` already matches and the wait ends at 0s. Adding this pattern
        # to `Done` would change nothing.
        # ⭐ THIS SCENE IS WHY THE VERDICT IS CLASSIFIED AND NOT INFERRED FROM THE
        # WAIT. Because `A'` arrives after a refusal, the completion line read
        # `ok  : completed` over a hash of a blank white surface. The pattern
        # below is what `Get-SbSceneVerdict` reads to say REFUSED instead -- and
        # what ends the hand's dump wait, which has no terminal condition at all
        # when the scene refuses and burned 90 s each time.
        Refused = @("RUSTFAIL RETAINED ")
        Label   = "the A' hash row (the round trip's H2)"
        Timeout = 150
    }
    'benchmark' = @{
        Done    = @("RUSTOK BENCHMARK frames=", "RUSTFAIL BENCHMARK")
        Refused = @("RUSTFAIL BENCHMARK ")
        Label   = "the BENCHMARK row"
        Timeout = 150
    }
    'document' = @{
        Done    = @("RUSTOK DOCUMENT '", "RUSTFAIL DOCUMENT")
        Refused = @("RUSTFAIL DOCUMENT ")
        Label   = "the DOCUMENT control row"
        Timeout = 120
    }
    'goldens' = @{
        Done    = @("RUSTOK GOLDENS ", "GOLDENS FAILED")
        Refused = @("RUSTFAIL GOLDENS ")
        Label   = "the GOLDENS row"
        Timeout = 120
    }
    'selection-marquee' = @{
        Done    = @("RUSTOK SELECTION '", "RUSTFAIL SELECTION")
        Refused = @("RUSTFAIL SELECTION ")
        Label   = "the SELECTION row"
        Timeout = 120
    }
    'stall' = @{
        # ⛔ THE FAILURE PATTERN IS MEASURED, NOT ASSUMED. Driven on kenai
        # 2026-09-09 with a non-SVG document: `RenderStall` refuses in under a
        # second and labels its row (`RUSTFAIL STALL FAILED: LOAD FAILED
        # '<p>': BAD SVG`), and with only the success pattern here that named
        # refusal was waited out for the full 140 s (120 + the derived stall
        # budget) and reported `FAIL: NOT RUN: timed out waiting for the STALL
        # row` -- 237 s of wall-clock for a fault the shell had already named.
        # A labelled row nothing waits on is a label with no reader.
        Done    = @((Get-SbRowPattern 'STALL' ' render-stall='), "RUSTFAIL STALL ")
        Refused = @("RUSTFAIL STALL ")
        Label   = "the STALL row, or the scene's own named refusal"
        Timeout = 120
    }
    'pointer' = @{
        # ⛔ THE THIRD PATTERN IS THE SYNTHETIC ARM'S, AND WITHOUT IT THAT RUN
        # COULD NEVER COMPLETE. Measured 2026-09-06: the `SB_SYNTH_DRAG` run in
        # `sitting.ps1`'s pointer set burned its full 120 s and reported
        # `FAIL: NOT RUN: timed out`, on every sitting since `bf99ad62`, while
        # its ten assertions PASSED off a row that had been on disk for two
        # minutes. `Canvas.ApplyPointerReport` says why in its own comment --
        # `if (_handDeadlineMs < 0 || provenance != "REAL") { return; }`, so the
        # synthetic replay NEVER writes `HAND CLOSED` by design. The wait was
        # asking for a row the arm is constructed not to produce.
        #
        # ⛔ AND IT IS THE SYNTHETIC-SPECIFIC SPELLING, NOT A BARE `POINTER `.
        # A real hand writes its `POINTER REAL` row BEFORE `HAND CLOSED`, so a
        # generic pattern would complete a real run early and skip the
        # after-dump that O1.2 reads. `POINTER SYNTHETIC ` cannot appear in a
        # real run at all: `Canvas.cs` derives the provenance from the kind and
        # a row can never claim one its counters did not come from.
        #
        # ⛔ AND THE FOURTH IS THE SCENE'S OWN REFUSAL, MEASURED ON kenai
        # 2026-09-09. With a non-SVG document `RenderPointer` refuses at once
        # and labels the row (`RUSTFAIL POINTER FAILED: LOAD FAILED '<p>': BAD
        # SVG`) -- and the run still burned its full 120 s and reported
        # `FAIL: NOT RUN: timed out`, with that labelled row sitting in the log
        # and in the window title the whole time. Three pointer runs are
        # planned per sitting, so the class cost 560 s in one measurement.
        Done    = @("HAND CLOSED scene=", "NOT RUN: hand refused", "POINTER SYNTHETIC press=",
                    "RUSTFAIL POINTER ")
        Refused = @("RUSTFAIL POINTER ")
        Label   = "the HAND CLOSED row, its named refusal, the SYNTHETIC control's own POINTER row, or the scene's own named refusal"
        Timeout = 120
    }
    # ⛔ THE FAILURE PATTERN IS NOT DECORATION HERE. `RenderStay` refuses BY
    # NAME on an unreadable document (`STAY FAILED: cannot read '<p>'`), and
    # with only the success pattern in this list that fast, named refusal was
    # waited out for the full 120 s and then reported as a TIMEOUT -- which
    # reads as a hung app instead of a refused one. Every other scene in this
    # table already carries both verdicts; `stay` did not, and nothing looked
    # at it because `stay` is never in the default scene list.
    'stay' = @{
        Done    = @("RUSTOK STAY pid=", "RUSTFAIL STAY ")
        Refused = @("RUSTFAIL STAY ")
        Label   = "the STAY pid row, or the stay scene's named refusal"
        Timeout = 120
        Holds   = $true
    }
    # ⭐ W3's CONSUMER. One row, all five of wave 1's bindings driven against
    # the engine this shell is holding. It COMPLETES, so it is an ordinary
    # measurement scene and belongs in a sitting.
    'abi' = @{
        Done    = @("RUSTOK ABI menu-items=", "RUSTFAIL ABI ")
        Refused = @("RUSTFAIL ABI ")
        Label   = "the ABI probe row"
        Timeout = 120
    }
    # ⭐ W4's ENTRY -- the thing a person double-clicks -- and it is `stay`'s
    # shape, not `benchmark`'s. It writes `RUSTOK APP pid=` and then HOLDS.
    #
    # ⛔ IT IS IN THIS TABLE THOUGH IT NEVER COMPLETES, AND THAT IS THE POINT.
    # Its absence was not a decision anyone recorded; it was an omission that
    # made `-Scenes app` refuse by name and `-Stay -Scene app` time out. A
    # holding scene is kept out of the DEFAULT scene list (`sitting.ps1`'s
    # `-Scenes` default) -- never out of the table, which is where the harness
    # learns the row to wait for.
    'app' = @{
        Done    = @("RUSTOK APP pid=", "RUSTFAIL APP ")
        Refused = @("RUSTFAIL APP ")
        Label   = "the APP pid row, or the app entry's named refusal"
        Timeout = 120
        Holds   = $true
    }
}

# ⭐ THE SCENE'S OWN NAMED REFUSALS. IT HAS TWO CONSUMERS AND THEY ARE NOT ALIKE.
#
# ⛔ THIS HEADING USED TO READ "FOR WAITS THAT ARE NOT THE COMPLETION WAIT" AND
# THAT WENT FALSE ONE PR LATER. `Get-SbSceneVerdict` reads the same key to decide
# the completion VERDICT. Corrected here rather than left, because a heading that
# names one consumer reads as a statement that there is only one.
#
#   (a) THE WAITS INSIDE A RUN -- the hand's document dump, the stall's ARMED
#       row. They want only the REFUSAL half: a refusal means the row they are
#       waiting for is never coming, while a SUCCESS pattern would end them early
#       on a row that says nothing about their own subject.
#   (b) THE COMPLETION VERDICT -- `Get-SbSceneVerdict`, which reads REFUSED if
#       any of these appears ANYWHERE in the region, regardless of what ended the
#       wait.
#
# ⛔ WHY THIS IS A SEPARATE KEY RATHER THAN A SECOND READ OF `Done`. `Done` is
# the set that ENDS THE SCENE -- success or refusal, both are terminal and the
# completion wait wants both. Neither consumer above wants the success half.
#
# Measured on kenai 2026-09-10, one bad-document run per scene: the hand's dump
# wait burned 90.2 s and the stall's ARMED wait burned 90.2 s, in both cases
# with the scene's own labelled refusal already sitting in the log. A third wait
# of the same shape -- `retained`'s FIRST-PRESENT gate -- was censused and does
# NOT burn, because the shell presents even on a refusal; it is left alone
# rather than "fixed" on the strength of the other two.
#
# Returns an empty array for a scene with no declared refusals -- but see
# `Get-SbWaitPatterns` below: an empty return does NOT survive a parenthesised
# call, so no caller should splat this directly.
function Get-SbSceneRefusals([string]$Scene) {
    $spec = $sceneSpec[$Scene]
    if ($null -eq $spec) { return @() }
    if (-not $spec.ContainsKey('Refused')) { return @() }
    return @($spec.Refused)
}

# ⭐ THE LIST A WAIT INSIDE A RUN ACTUALLY WANTS: the caller's own patterns plus
# the scene's declared refusals, with any empty entry dropped.
#
# ⛔ IT EXISTS BECAUSE `+` IS NOT SAFE HERE AND THE UNSAFE CASE IS SILENT. A
# PowerShell function whose output stream is empty evaluates to `$null` in a
# parenthesised call, so `@('DUMP ...') + (Get-SbSceneRefusals $Scene)` is a
# TWO-element list for any scene with no `Refused` key, and `[string[]]` then
# turns the second element into `''` -- a pattern that matches every row. The
# concatenation looks right at the call site and reads right in review.
#
# Every scene in `$sceneSpec` declares `Refused` today, and
# `scripts/check_scene_refusal_labels.py` clause (d) keeps it that way, so the
# empty case is unreachable through the table. This is the belt to that
# braces: `verify_window.ps1 -Hand -Scene <anything>` is a legal invocation and
# a future scene is one edit away.
function Get-SbWaitPatterns([string[]]$Patterns, [string]$Scene) {
    $all = @($Patterns) + @(Get-SbSceneRefusals $Scene)
    return @($all | Where-Object { -not [string]::IsNullOrWhiteSpace($_) })
}

# ⛔⛔ THE COMPLETION ROW IS PRODUCED BY A KNOB, AND THE TABLE IS KEYED BY SCENE.
# `retained` IS ONE SCENE WITH THREE CONFIGURATIONS AND ONLY ONE OF THEM CAN
# WRITE THE ROW THE TABLE WAITS FOR.
#
#   SB_RESIZE=<list>      the walk runs          -> `A'`, the table's own row
#   SB_SQUEEZE=1          no walk, no hand       -> the SQUEEZE receipt
#   SB_SURFACE_PROBE=WxH  no walk, a REAL hand   -> `HAND CLOSED`
#
# `A'` is written only from `OnSurfaceSettled`, which labels a stop only when
# `_resizeStep` is non-zero, and `_resizeSteps` is populated ONLY by the
# `SB_RESIZE` parser (`MainWindow.xaml.cs`). Both `o6` runs deliberately carry no
# `SB_RESIZE` -- `sitting.ps1` says so in its own comment, because a driven resize
# would move the surface inside O6.4a's bracket -- so for those two runs the
# table was asking for a row the run is CONSTRUCTED not to produce. Measured
# 2026-09-19: both burned the full 150 s and reported `FAIL: NOT RUN: timed out
# waiting for the A' hash row` on every sitting since the scene was born.
#
# ⛔ THE CAUSE IS NOT THE SQUEEZE BEING REFUSED. `SQUEEZE delivered NONE` is true
# and is O6.1's business; `A'` would be absent even if the squeeze landed in full.
# A repair aimed at the window manager or at `SurfacePolicy` would fix nothing.
#
# ⭐ IT IS THE `pointer` DEFECT AGAIN (see that spec's comment, 2026-09-06) AND
# THE SAME REPAIR IS WRONG HERE. Those four patterns are mutually exclusive by
# construction; these three are ORDERED. `Canvas.ApplyPointerReport` hashes
# `A-MUT` and posts the scene's completion BEFORE the resize walk starts, so
# putting `HAND CLOSED` in the table would end the DEFAULT `retained` run early
# and skip the entire walk -- the exact hazard that comment names about a bare
# `POINTER ` pattern. So the row is chosen from the knobs, and `-Hand` is asked
# FIRST because a hand always closes later than a scene-start receipt: waiting
# too long is bounded by `Timeout`, and waiting for the unproducible is not.
#
# ⚠️ THE HAND PATTERNS ARE SPELLED HERE AND IN `$sceneSpec['pointer']`, WHICH IS
# TWO PLACES FOR ONE FACT. Hoisting them into a shared variable would edit a
# working table for a gain this repair does not need, so instead
# `harness_selftest.ps1` drives ONE fixture row against BOTH lists: if the two
# spellings ever diverge, an arm reds and names which one moved.
#
# Returns a COPY. A caller may assign to `.Done`, and `sitting.ps1` runs every
# scene of a sitting in ONE process, so handing back the table's own hashtable
# would let one run rewrite the next run's completion row.
function Resolve-SbSceneSpec {
    param(
        [string]$Scene,
        [string]$Resize  = '',
        [string]$Squeeze = '',
        [string]$Probe   = '',
        [bool]$Hand      = $false
    )
    $base = $sceneSpec[$Scene]
    if ($null -eq $base) { return $null }

    $spec = @{}
    foreach ($key in $base.Keys) { $spec[$key] = $base[$key] }

    # Every other scene's row is written by the scene itself, whatever the knobs
    # say. The knobs are read only where the table's row is knob-produced.
    if ($Scene -ne 'retained') { return $spec }

    # The walk runs: `A'` is coming and it is LAST. Unchanged, and this is the
    # only configuration in which the table's own row is reachable at all.
    if (-not [string]::IsNullOrWhiteSpace($Resize)) { return $spec }

    if ($Hand) {
        $spec.Done  = @('HAND CLOSED scene=', 'NOT RUN: hand refused')
        $spec.Label = "the HAND CLOSED row or its named refusal (this run drives no SB_RESIZE walk, so no A' row is coming)"
        return $spec
    }

    if ($Squeeze -eq '1') {
        # ⭐ THE RECEIPT IS WRITTEN IN EVERY OUTCOME -- delivered, `NONE` from the
        # bounded deadline, or `THREW` -- which is what makes it a terminal marker
        # rather than a success marker. `ReportSqueezeDelivered`'s own comment
        # already said it is "the LAST row of the run" on an o6 squeeze run; it
        # was filed under the window-title question, one file from the table that
        # needed it.
        # ⛔ AND THE PRESENTER REFUSAL IS THE OTHER TERMINAL: `MaybeSqueeze`
        # returns before arming anything, so no receipt can ever follow it.
        $spec.Done  = @((Get-SbRowPattern 'SQUEEZE delivered' ' '),
                        (Get-SbRowPattern 'SB_SQUEEZE needs an OverlappedPresenter'))
        $spec.Label = 'the SQUEEZE delivered receipt, or the presenter refusal after which no receipt can come'
        return $spec
    }

    # No knob we know how to read: keep the table's answer rather than invent
    # one. An empty `Done` would match every row, which is worse than waiting.
    return $spec
}

# ⛔⛔ THE COMPLETION WAIT AND THE COMPLETION VERDICT ARE TWO QUESTIONS, AND ONE
# MECHANISM WAS ANSWERING BOTH. That conflation IS the defect.
#
#   "May I stop waiting?"                 any `Done` row is a legitimate answer.
#   "Did the scene do what it was asked?" ONLY the scene may answer that.
#
# Measured on kenai 2026-09-09: on a bad document `retained` refuses in under a
# second, and the `SB_RESIZE` walk writes `A'` ANYWAY, because that walk runs
# independently of the scene's return value. `A'` is in `Done`. So the wait ended
# correctly and the verdict line read `ok  : scene 'retained' completed` over a
# hash taken on a BLANK WHITE SURFACE.
#
# ⛔ THE FIX IS NOT TO STOP WRITING `A'`. That row is TRUE -- the walk really did
# run and really did hash that surface -- and the blank window was only
# diagnosable BECAUSE the row exists. Deleting a true record to stop a reader
# misreading it is the wrong repair every time, and it would have made the
# finding unfindable.
#
# ⇒ RULED: if the scene wrote its OWN named refusal anywhere in the region, the
# verdict is REFUSED -- REGARDLESS of which pattern ended the wait. ⭐ That kills
# the race by not depending on ordering at all: both rows landing in the same
# second stops mattering, because arrival order stops being an input.
#
# ⛔ AND IT IS ONLY SOUND BECAUSE EVERY REFUSAL PATH NAMES ITS SCENE. "The scene
# wrote its own named refusal" is `RUSTFAIL <PREFIX> `, and before that labelling
# landed the pattern covered 26 of the shell's 44 refusal paths -- so this
# function would have read REFUSED for some refusals and DONE for the rest, which
# is WORSE than not classifying at all. `scripts/check_scene_refusal_labels.py`
# is what keeps the premise true, and it is why the labelling had to come first.
#
# Returns a hashtable: Verdict ('DONE' | 'REFUSED' | 'TIMEOUT'), Row, Pattern.
function Get-SbSceneVerdict($Rows, [string]$Scene, $DoneRow) {
    # `@(...)` for the same reason `Get-SbWaitPatterns` has it: a function whose
    # output stream is empty evaluates to `$null` here, and `foreach` over `$null`
    # is a version-dependent question this seat cannot run. `@()` settles it.
    foreach ($p in @(Get-SbSceneRefusals $Scene)) {
        $hit = Select-SbRow $Rows $p
        if ($null -ne $hit) {
            return @{ Verdict = 'REFUSED'; Row = $hit; Pattern = $p }
        }
    }
    if ($null -eq $DoneRow) {
        return @{ Verdict = 'TIMEOUT'; Row = $null; Pattern = $null }
    }
    return @{ Verdict = 'DONE'; Row = $DoneRow; Pattern = $null }
}


# ---------------------------------------------------------------------------
# THE ROWS THE RENDER THREAD WROTE (O3.1 / O3.2)
# ---------------------------------------------------------------------------
#
# ⛔ A ROW THAT CARRIES THE TID TAIL IS NOT NECESSARILY A ROW THE RENDER
# THREAD WROTE, AND THE DIFFERENCE COST 8 OF 11 FAILS. `STARTUP` is written at
# first layout ON THE UI THREAD, before the render thread has run: measured on
# kenai 2026-09-04 it carried `ui-tid=0 render-tid=0 paint-tid=0 present-tid=0
# render-has-dispatcher=true`, and O3.2 -- deliberately written over EVERY row
# carrying the tail, because that clause is about the THREAD and holds on a row
# that painted nothing -- convicted the render thread of a flag describing the
# XAML one. Every one of the sitting's eight runs read `VERIFY: FAIL` for it.
#
# The shell now prints `n/a` for the four render-side fields on such a row, and
# the subject of O3.1 and O3.2 is the rows whose `render-tid` is a NON-ZERO
# INTEGER. `n/a` fails that test, and so does `0` -- the pre-repair shell's row
# shape is excluded by the same predicate, so this harness reads a bisected
# build correctly instead of only the newest one.
function Test-SbRenderThreadRow([string]$Row) {
    $rt = Get-SbField $Row 'render-tid'
    if ($null -eq $rt) { return $false }
    $n = 0
    # NumberStyles.None, InvariantCulture: `n/a` is not a number, `0` is a
    # number that is zero, and neither is a row the render thread wrote.
    if (-not [int]::TryParse($rt, [System.Globalization.NumberStyles]::None,
                             [System.Globalization.CultureInfo]::InvariantCulture, [ref]$n)) {
        return $false
    }
    return ($n -ne 0)
}

# ---------------------------------------------------------------------------
# THE BENCHMARK ROW'S SURFACE -- O2.2's BAND SOURCE
# ---------------------------------------------------------------------------
#
# ⛔ THE OLD READER SCRAPED `([0-9]+x[0-9]+)px` OFF THE ROW AND GOT A SIZE
# THAT DOES NOT EXIST. Since the shell wave the surface is derived in PHYSICAL
# pixels, but the row's LABEL still applied the composition scale a second time:
# `2858x1429DIP buffer @scale 1.5x1.5 -> 4287x2144px on screen`, on a panel
# 3840 px wide. The reader keyed on the stale half, so O2.2 refused on a surface
# mismatch that was a LABEL and not a geometry.
#
# The repaired row names the surface ONCE, as a field: `surface=2858x1429
# physical @scale 1.5x1.5 (client 1905x953 DIP)`. This reader takes that field
# and REFUSES the old shape BY NAME -- it does not fall back to reading the DIP
# half, because a band silently priced off a row written by a different shell is
# exactly the wave-boundary defect this whole PR is repairing.
function Get-SbBenchmarkSurface([string]$Row) {
    if ([string]::IsNullOrEmpty($Row)) {
        return @{ Ok = $false; Surface = ''; Reason = 'no BENCHMARK row was given to read a surface from' }
    }
    if ($Row -match 'DIP buffer' -or $Row -match 'on screen') {
        return @{ Ok = $false; Surface = ''
                  Reason = 'the BENCHMARK row still carries the PRE-REPAIR surface label ("<W>x<H>DIP buffer @scale <s> -> <W>x<H>px on screen"), which applies the composition scale a SECOND time since the surface became physical. Refusing to read a band surface off it: the px half is a size the panel cannot display and the DIP half is not what the REPAINT rows report' }
    }
    $s = Get-SbField $Row 'surface'
    if ($null -eq $s -or $s -notmatch '^[0-9]+x[0-9]+$') {
        return @{ Ok = $false; Surface = ''
                  Reason = "the BENCHMARK row carries no readable surface=<W>x<H> field (read '$s')" }
    }
    return @{ Ok = $true; Surface = $s; Reason = '' }
}

# ---------------------------------------------------------------------------
# THE MOVE COUNT: `move == k`, UNCONDITIONALLY (O4.4), AND THE DUPLICATES
# THAT ARE STILL ARRIVING (O4.4x)
# ---------------------------------------------------------------------------
#
# ⭐ `move != k` IS IDENTIFIED (flask, 2026-09-06) AND FIXED AT THE SOURCE.
# The extras were never new input: XAML RE-DELIVERS a pointer frame the shell
# has already applied -- same FrameId AND Timestamp AND position -- while the
# contact sits still, and the repeats multiply with the idle gap after each move
# (settle 10 ms: none; 800 ms: five). `MainWindow.OnPointerMoved` suppresses a
# repeated frame, counts it, and reports the count as `dup-frames=`.
#
# Everything below the app was excluded FIRST, by measurement rather than by
# argument: `probe_hold.ps1` drives a BARE WIN32 WINDOW with this harness's own
# injector construction and reads arrivals == k EXACTLY at every configuration
# on record, in BOTH input stacks, with the button held and with the window
# repainting at 5 ms. So SendInput, the mouse stack, the pointer stack, the
# message queue and the redraw are innocent.
#
# ⛔ THE HISTORICAL RULING WAS `move >= k` WITH THE EXTRAS PRICED at one arrival
# per 160 ms of post-press drag (the boundary measured on kenai 2026-09-04
# between 160 ms and 180 ms), and O4.4x asserted equality only UNDER that
# boundary. The budget existed for exactly one reason, stated in the ruling
# itself: the source was an open finding and could not be charged to the app's
# counting. RE-CUT 2026-09-06 BY jas, THE RULING'S AUTHOR, BECAUSE THAT PREMISE
# IS REFUTED. A budget whose stated reason has been withdrawn is not a loose
# assertion, it is an assertion about nothing: it would absorb a NEW duplicate
# shape -- one the FrameId/Timestamp/position triple does not catch -- in
# perfect silence, which is the exact failure the suppression exists to prevent.
#
# ⇒ O4.4 IS `move == k` AT EVERY DURATION. Any extra is a finding; `move < k` is
# still a finding and still reports its own sign (coalescence, a UIPI discard,
# or two steps colliding on one normalized grid point -- the injector's
# `normalized-collisions=` says which). The measured post-repair readings are
# k=1@300, k=2@800, k=4@100, k=7@10 and k=7@40, all exact, dup-frames 1,5,1,0,1.
#
# ⚠️ `-PostPressMs` IS REPORTED AND NO LONGER GATES ANYTHING. It is kept because
# the drag's duration is the first thing a reader of a failing row wants, and it
# is said here so nobody assumes a parameter in the signature decides the
# verdict. The 160 ms boundary constant and its budget function are DELETED
# rather than left unread: a knob nothing reads still looks live to the next
# reader. The calibration survives as history, in this comment and the README.
function Test-SbMoveCount {
    param([int]$Move, [int]$K, [int]$PostPressMs)
    $extras = $Move - $K
    return @{
        Ok = ($extras -eq 0)
        Extras = $extras
        Text = "move=$Move k=$K extras=$extras post-press=$($PostPressMs)ms"
    }
}

# ⭐ O4.4x -- THE DUPLICATES ARE STILL ARRIVING, AND THIS IS THE ONLY SURFACE
# THAT SAYS SO. Before the repair, the evidence that the phenomenon existed WAS
# the extras count. After it, the extras are zero by construction and the sole
# remaining evidence is `dup-frames=` on the POINTER row. Nothing asserted that
# field's VALUE -- only a lexical case proving `frames=` cannot match inside it.
# `MainWindow.OnPointerMoved`'s own comment says a shell that quietly swallowed
# the repeats "would be indistinguishable from one where they had stopped
# happening, and the next wave would have to rediscover the whole finding";
# this arm is what holds the shell to that.
#
# ⛔ WHAT THIS ARM DOES NOT COVER, SAID ON ITS OWN PASS LINE RATHER THAN HERE
# ONLY: it asserts the count is REPORTED and well-formed, not that it is
# correct. A shell that kept suppressing but stopped INCREMENTING would read
# `dup-frames=0` with `move == k` and pass. That residual hole is diagnostic
# only -- a shell that stopped SUPPRESSING is caught by O4.4, because the
# repeats would reach the core and drive move past k.
function Test-SbDupFramesReported([string]$Row) {
    $raw = Get-SbField $Row 'dup-frames'
    $ok = ($null -ne $raw) -and ($raw -match '^[0-9]+$')
    # ⛔ `Dups`, NOT `Count`. A PowerShell hashtable already HAS a `Count` member
    # (its number of entries) and the .NET member wins over a key of the same
    # name, so `$r.Count` on this result would read 4 -- a small integer from a
    # field called Count, which reads exactly like a measurement. Censused the
    # harness for the class (Count/Keys/Values/Item/IsReadOnly/IsFixedSize/
    # SyncRoot/IsSynchronized as keys): this was the only hit.
    $dups = -1
    $text = 'dup-frames= is ABSENT from the row'
    if ($ok) {
        $dups = [int]$raw
        $text = "dup-frames=$raw"
    } elseif ($null -ne $raw) {
        $text = "dup-frames= is not a count (read '$raw')"
    }
    return @{ Ok = $ok; Dups = $dups; Raw = $raw; Text = $text }
}

# ⭐ O4.4z -- THE FIELD O4.4y READS MUST ITSELF BE REPORTED, AND ITS ABSENCE IS A
# REFUSAL RATHER THAN A SHRUG.
#
# ⛔ THIS IS O4.4x's HOLE ONE LEVEL UP, IN THE ARM THAT CLOSED IT. `raised=` is
# produced by `Canvas.cs` for exactly one consumer, `Test-SbMoveIdentity`, and
# that function answers `Applies = $false` -- NOT RUN -- for a row that does not
# carry the field, so that a build older than the identity is not failed for a
# field it never had. Right for the identity; but `NOT RUN` is tallied apart
# from FAIL and fails no run, so the same tolerance is a switch: delete
# `raised=` from the POINTER row and the arm built to make `dup-frames=`
# checkable stops running, green, in silence.
#
# `dup-frames=` is not exposed that way -- an absent field is a FAIL on O4.4x,
# and the §18 P3 field-removal mutant measured it going red. This function is
# that same guarantee for `raised=`, drawn on the same line O4.4/O4.4x drew: the
# REPORT and the VALUE are two questions, so the report gets an arm that cannot
# be silenced and the identity keeps its tolerance for the value.
#
# ⚠️ `n/a` IS A REPORT. The synthetic control declines the COUNT -- its replay
# is applied inline on the render thread and enters `MainWindow.OnPointerMoved`,
# where the three counters live, never -- and says so in the field. Declining a
# count is not dropping a field, and only the dropped field is a defect here.
function Test-SbRaisedReported([string]$Row) {
    $raw = Get-SbField $Row 'raised'
    $ok = ($null -ne $raw) -and (($raw -match '^[0-9]+$') -or ($raw -eq 'n/a'))
    # `Raw`/`Ok`/`Text`, and deliberately no key named for a hashtable member --
    # `Count`, `Keys`, `Values`, `Item`: the .NET member wins over a key of the
    # same name and returns a small integer that reads like a measurement. That
    # was a live defect in this file on 2026-09-06; the class is censused.
    $text = 'raised= is ABSENT from the row'
    if ($ok) {
        $text = "raised=$raw"
    } elseif ($null -ne $raw) {
        $text = "raised= is neither a count nor the declined marker n/a (read '$raw')"
    }
    return @{ Ok = $ok; Raw = $raw; Text = $text }
}

# ⭐ O4.4y -- THE IDENTITY THAT MAKES `dup-frames=` CHECKABLE
# ---------------------------------------------------------------------------
#
# ⛔ THE HOLE THIS CLOSES IS NAMED ON O4.4x's OWN PASS LINE. That arm asserts
# `dup-frames=` is REPORTED and well-formed, NOT that it is correct: a shell
# that kept suppressing but stopped INCREMENTING reads `dup-frames=0` with
# `move == k` and passes O4.4 and O4.4x both.
#
# ⛔ AND THE ROUTE §18 P4 PROPOSED DOES NOT CLOSE IT -- read, not assumed.
# Counting `SB_TRACE_POINTER`'s `MOVE-DUP` rows against `dup-frames=` is the
# same number twice: in `MainWindow.OnPointerMoved`, `_dupFrames++` and
# `TracePointer("MOVE-DUP", ...)` are ADJACENT STATEMENTS IN ONE BLOCK, so a
# shell that stopped incrementing stops tracing in the same breath. P4's own
# precondition -- "only if the two counts come from different code paths" -- is
# not met, so that arm was NOT built.
#
# What IS built is an identity over THREE counters at THREE sites:
#
#     raised == move + dup-frames
#
# `raised` before the branch, `move` in the applied branch, `dup-frames` in the
# suppressed branch. No single edit keeps the identity true while making a count
# wrong, which is exactly what `MOVE-DUP` could not give.
#
# ⚠️ A ROW WITHOUT `raised=` IS `Applies = $false`, NOT A PASS AND NOT A FAIL.
# The field is newer than the corpus of rows on record, and a bisected build's
# row must not red an arm about a field it never carried -- the same rule the
# completion-row pattern already follows.
function Test-SbMoveIdentity {
    param([string]$Row)
    $raised = Get-SbField $Row 'raised'
    $move   = Get-SbField $Row 'move'
    $dups   = Get-SbField $Row 'dup-frames'
    if ($null -eq $raised) {
        return @{ Applies = $false; Ok = $false
                  Text = 'raised= is absent from the row (a build older than the identity)' }
    }
    # ⛔ `n/a` IS A THIRD ANSWER AND IT IS THE SHELL SAYING SO DELIBERATELY. The
    # three counters live in `MainWindow.OnPointerMoved`; the SB_SYNTH_DRAG
    # control is applied inline on the render thread and enters that method
    # never, so there is no raised count to compare -- not a zero. `Canvas.cs`
    # prints `raised=n/a` on any row whose provenance is not REAL, and this arm
    # declines to judge it rather than reading the absence as a violation.
    # Measured 2026-09-06: printing `0` there made this arm FAIL on the
    # synthetic run, which is the unmeasured-slot-wearing-a-measurement class
    # this seat already repaired once as `STARTUP render-tid=0`.
    if ($raised -notmatch '^[0-9]+$') {
        return @{ Applies = $false; Ok = $false
                  Text = "raised=$raised -- the shell declines the count on this arm (the synthetic control never enters the WinUI handler where the three counters live)" }
    }
    if ($null -eq $move -or $move -notmatch '^[0-9]+$' -or
        $null -eq $dups -or $dups -notmatch '^[0-9]+$') {
        return @{ Applies = $true; Ok = $false
                  Text = "raised=$raised but move= or dup-frames= is missing or not a count" }
    }
    $r = [int]$raised; $m = [int]$move; $d = [int]$dups
    return @{
        Applies = $true
        Ok = ($r -eq ($m + $d))
        Text = "raised=$r move=$m dup-frames=$d -- $m + $d = $($m + $d)"
    }
}

# ---------------------------------------------------------------------------
# THE TITLE ORACLE
# ---------------------------------------------------------------------------
#
# ⛔ `| RUSTOK` IN THE TITLE IS THE RULE AND IT STAYS. A bare title passes a
# window that says RUSTFAIL, which is the whole reason the required substring
# carries the verdict. On kenai 2026-09-04 it FAILED three runs that had
# succeeded -- `retained`, `stall` and the o6 squeeze -- because each scene's
# LAST row (`A'`, `STALL ...`, `SQUEEZE delivered ...`) carried no verdict and
# `Report` puts the last row in the title.
#
# ⛔ AND THE REPAIR MOVED. PR #118 prefixed those three rows BY NAME; that left
# ~20 other verdict-less `Report` callers able to blank the title the moment one
# of them lands last, which is #115's failure mode a third time. The shell now
# folds: `TitleVerdict.Compose` writes `<name> | <verdict>[ fails=N] | <row>`,
# the verdict being the RUN's. So the title's shape changed and THIS FUNCTION
# DID NOT -- it is still the substring rule, in one place a self-test can drive,
# and `harness_selftest.ps1` now drives it against BOTH shapes.
# The desktop-pixels arm's rule (verify_window): an EMPTY STATION is a capture
# with nothing on it -- near-black (luma <= 5) or near-uniform in any colour
# (<= 16 distinct colours on the 17-px grid: one flat frame and a cursor
# sprite). It used to require > 100 colours, and a real desktop with a solid
# background beside the white canvas read 70-71 (2026-10-11, viewed): a
# colour COUNT measures the wallpaper, not whether a desktop is there.
function Test-SbDesktopPixels([double]$Luma, [int]$Colours) {
    if ($Luma -le 5 -or $Colours -le 16) { return 'FAIL' }
    return 'ok'
}

function Select-SbTitleMatch($Titles, [string]$Required) {
    if ($null -eq $Titles) { return @() }
    return @($Titles | Where-Object { $_ -like "*$Required*" })
}

# ---------------------------------------------------------------------------
# THE DOCUMENT, AS THE HARNESS READS IT
# ---------------------------------------------------------------------------
#
# ⭐ THE DISCRIMINATOR LIVES HERE. O4's claim is not that a pointer arrived;
# it is that a pointer arrived AT A POINT THE SHELL COULD NOT HAVE COMPUTED. The
# point comes from `sb-doc-before.json`, which the shell WROTE and never reads
# back, so an element chosen from it is chosen outside the app entirely.
#
# ⛔ THESE FUNCTIONS MOVED HERE FROM `verify_window.ps1` SO THE SELF-TEST CAN
# DRIVE THEM. They are pure over a parsed document -- no window, no session, no
# app -- and the one part of this harness that was measured wrong on the box
# (the chooser) had no arm that could see it. Every file reader below is a thin
# wrapper over a `...FromDoc` core, and the core is what the self-test calls.
function Get-SbFlatElements($node, [string]$path, $acc) {
    if ($null -eq $node) { return }
    # ⛔ SCALARS FIRST, AND `-isnot [psobject]` IS NOT THE TEST. Everything in
    # PowerShell is a PSObject, including a string and a double, so that spelling
    # excludes nothing and the walk would recurse into every leaf.
    if ($node -is [string] -or $node -is [bool] -or $node -is [valuetype]) { return }
    if ($node -is [System.Collections.IList]) {
        for ($i = 0; $i -lt $node.Count; $i++) {
            Get-SbFlatElements $node[$i] "$path[$i]" $acc
        }
        return
    }
    $props = @($node.PSObject.Properties | ForEach-Object { $_.Name })
    if ($props -contains 'type') {
        $acc.Add([pscustomobject]@{ Path = $path; Node = $node }) | Out-Null
    }
    foreach ($key in @('layers', 'children')) {
        if ($props -contains $key) {
            Get-SbFlatElements $node.$key "$path.$key" $acc
        }
    }
}

function Read-SbDoc([string]$JsonPath) {
    if (-not (Test-Path $JsonPath)) { return $null }
    return (Get-Content $JsonPath -Raw | ConvertFrom-Json)
}

# The bounding box of one element AND ITS DESCENDANTS, which is what a container
# has instead of coordinates. Returns $null when nothing under it carries
# readable geometry -- a node with no bounds cannot be hit-tested and is skipped
# rather than guessed at.
function Get-SbNodeBounds($Node) {
    if ($null -eq $Node) { return $null }
    $props = @($Node.PSObject.Properties | ForEach-Object { $_.Name })
    $minX = $null; $minY = $null; $maxX = $null; $maxY = $null
    $xs = @(); $ys = @()
    if (($props -contains 'x') -and ($props -contains 'width')) {
        $xs += [double]$Node.x; $xs += ([double]$Node.x + [double]$Node.width)
        $ys += [double]$Node.y; $ys += ([double]$Node.y + [double]$Node.height)
    }
    if ($props -contains 'cx') {
        $rx = if ($props -contains 'rx') { [double]$Node.rx } elseif ($props -contains 'r') { [double]$Node.r } else { 0.0 }
        $ry = if ($props -contains 'ry') { [double]$Node.ry } elseif ($props -contains 'r') { [double]$Node.r } else { $rx }
        $xs += ([double]$Node.cx - $rx); $xs += ([double]$Node.cx + $rx)
        $ys += ([double]$Node.cy - $ry); $ys += ([double]$Node.cy + $ry)
    }
    foreach ($pair in @(@('x1', 'y1'), @('x2', 'y2'))) {
        if (($props -contains $pair[0]) -and ($props -contains $pair[1])) {
            $xs += [double]$Node.($pair[0]); $ys += [double]$Node.($pair[1])
        }
    }
    foreach ($v in $xs) {
        if ($null -eq $minX -or $v -lt $minX) { $minX = $v }
        if ($null -eq $maxX -or $v -gt $maxX) { $maxX = $v }
    }
    foreach ($v in $ys) {
        if ($null -eq $minY -or $v -lt $minY) { $minY = $v }
        if ($null -eq $maxY -or $v -gt $maxY) { $maxY = $v }
    }
    if ($props -contains 'children') {
        foreach ($c in @($Node.children)) {
            $cb = Get-SbNodeBounds $c
            if ($null -eq $cb) { continue }
            if ($null -eq $minX -or $cb.MinX -lt $minX) { $minX = $cb.MinX }
            if ($null -eq $maxX -or $cb.MaxX -gt $maxX) { $maxX = $cb.MaxX }
            if ($null -eq $minY -or $cb.MinY -lt $minY) { $minY = $cb.MinY }
            if ($null -eq $maxY -or $cb.MaxY -gt $maxY) { $maxY = $cb.MaxY }
        }
    }
    if ($null -eq $minX -or $null -eq $minY) { return $null }
    return @{ MinX = $minX; MinY = $minY; MaxX = $maxX; MaxY = $maxY }
}

# ⛔ THE APP'S HIT TEST IS A TOP-LEVEL LAYER-CHILD SCAN IN REVERSE DOCUMENT
# ORDER over PAINTED GEOMETRY (#355; `transcripts/SELECTION_TOOL.md` § Hit test:
# painted geometry). The reference interpreter's `doc_primitives.hit_test(x, y)`
# walks `layers` from last to first and each layer's `children` from last to
# first, skipping what `hit_law.blocks_hit` blocks (locked, invisible), and
# returns the FIRST `[li, ci]` whose painted geometry is under the point: a fill
# inside its area, a stroke within width/2 + 3, a group when a child is, a text
# by its box. It returns the top-level child, NOT the deepest leaf --
# `hit_test_deep` is the other primitive and is not what a selection press uses.
#
# ⭐ THIS HARNESS DOES NOT PORT THAT LAW. `Get-SbHitTargetFromDoc` aims only
# where every LATER top-level child provably cannot paint (`Test-SbMayPaint`, an
# over-approximation), so the answer there is the aimed shape's own top-level
# child under the box rule and the painted rule alike.
# This is the F-B repair. The chooser aimed at the centre of the LARGEST FILLED
# shape and then asserted against THAT element; the app selected the TOPMOST one
# over the same point. Measured on kenai 2026-09-04: the aim landed on
# `$.layers[0].children[0]` (a 72x72 rect), the app selected
# `$.layers[0].children[2]` (its own answer, in the after-dump's `selection[0]`),
# and the element under that path had moved by exactly the asked delta. Two reds
# landed on a run in which everything worked.
function Get-SbLayerChildren($Doc) {
    $out = New-Object System.Collections.Generic.List[object]
    if ($null -eq $Doc) { return $out }
    $dp = @($Doc.PSObject.Properties | ForEach-Object { $_.Name })
    if ($dp -notcontains 'layers') { return $out }
    $layers = @($Doc.layers)
    for ($li = 0; $li -lt $layers.Count; $li++) {
        $layer = $layers[$li]
        if (Test-SbNodeSkipped $layer) { continue }
        $lp = @($layer.PSObject.Properties | ForEach-Object { $_.Name })
        if ($lp -notcontains 'children') { continue }
        $kids = @($layer.children)
        for ($ci = 0; $ci -lt $kids.Count; $ci++) {
            if (Test-SbNodeSkipped $kids[$ci]) { continue }
            $out.Add([pscustomobject]@{
                Path = "`$.layers[$li].children[$ci]"
                Li = $li; Ci = $ci; Node = $kids[$ci]
                Bounds = (Get-SbNodeBounds $kids[$ci])
            }) | Out-Null
        }
    }
    return $out
}

# Locked or invisible children are skipped BY THE REFERENCE (`hit_law.blocks_hit`,
# which replaced `_child_is_locked` / `_child_visibility_invisible` in #355), so
# they are skipped here.
#
# ⚠️ TODAY'S DOCUMENTS CARRY BOTH FIELDS AND NEITHER TRIGGERS A SKIP --
# `test_fixtures/expected/complex_document.json` reads `locked: false` and
# `visibility: "preview"` on the layer and on every child -- so this branch has
# never been taken and is written for the document that will take it. An ABSENT
# field is NOT a skip: inventing a default here would make the mirror disagree
# with the interpreter on exactly the documents the skips exist for.
function Test-SbNodeSkipped($Node) {
    if ($null -eq $Node) { return $true }
    $p = @($Node.PSObject.Properties | ForEach-Object { $_.Name })
    if (($p -contains 'locked') -and ([bool]$Node.locked)) { return $true }
    if (($p -contains 'visibility') -and ("$($Node.visibility)" -match '(?i)invisible')) { return $true }
    return $false
}

# Does `$Node` carry a transform? (This mirror reads no matrices.)
function Test-SbTransformed($Node) {
    if ($null -eq $Node) { return $false }
    $p = @($Node.PSObject.Properties | ForEach-Object { $_.Name })
    return (($p -contains 'transform') -and ($null -ne $Node.transform))
}

# Is `$Node` `outline`? The law caps it and everything under it to the outline
# (`hit_law.blocks_hit`), so a fill there is never hit.
function Test-SbOutlineCapped($Node) {
    if ($null -eq $Node) { return $false }
    $p = @($Node.PSObject.Properties | ForEach-Object { $_.Name })
    return (($p -contains 'visibility') -and ("$($Node.visibility)" -match '(?i)^outline$'))
}

# The law's HIT_TOLERANCE (`workspace_interpreter/hit_law.py`), in pixels of the
# screen: at a zoom of Z it is this many units over Z.
$SbHitTolerance = 3.0

function Get-SbSegmentDistance([double]$Px, [double]$Py, [double]$Ax, [double]$Ay, [double]$Bx, [double]$By) {
    $dx = $Bx - $Ax; $dy = $By - $Ay
    $len2 = $dx * $dx + $dy * $dy
    $t = if ($len2 -le 0) { 0.0 } else { [math]::Max(0.0, [math]::Min(1.0, (($Px - $Ax) * $dx + ($Py - $Ay) * $dy) / $len2)) }
    $cx = $Ax + $t * $dx; $cy = $Ay + $t * $dy
    return [math]::Sqrt(($Px - $cx) * ($Px - $cx) + ($Py - $cy) * ($Py - $cy))
}

# MAY `$Node` paint at (X, Y)? An OVER-APPROXIMATION of the painted-geometry law:
# True wherever the law could hit, and False only where it provably cannot.
# ⛔ It is never used to say what IS hit -- only to clear an aim point of later
# paint -- so every doubt answers True: a transform anywhere (this mirror reads
# no matrices), geometry it cannot read (a path's `d`, a polyline), a text with
# no font size. The stroke reach is the FULL width (an inside or outside stroke
# reaches that far; a centred one only half), plus the law's tolerance of three
# pixels at `$Zoom` (the chooser asks at 1).
# A text's dump box is 0x0 (the real one comes from font metrics), so a text
# may paint within two em per character of its x and two em of its y.
# `harness_selftest.ps1` replays the law's shared corpus through this and fails
# on any expected hit it would call False.
function Test-SbMayPaint($Node, [double]$X, [double]$Y, [double]$Zoom = 1.0) {
    if ($null -eq $Node) { return $false }
    if (Test-SbNodeSkipped $Node) { return $false }
    $p = @($Node.PSObject.Properties | ForEach-Object { $_.Name })
    if (($p -contains 'transform') -and ($null -ne $Node.transform)) { return $true }
    $reach = 0.0
    if (($p -contains 'stroke') -and ($null -ne $Node.stroke)) {
        $sp = @($Node.stroke.PSObject.Properties | ForEach-Object { $_.Name })
        $reach = if ($sp -contains 'width') { [double]$Node.stroke.width } else { 1.0 }
    }
    $m = $reach + $SbHitTolerance / $Zoom
    $t = [string]$Node.type
    if (($p -contains 'children') -and @($Node.children).Count -gt 0) {
        foreach ($c in @($Node.children)) { if (Test-SbMayPaint $c $X $Y $Zoom) { return $true } }
        return $false
    }
    if ($t -eq 'line' -and ($p -contains 'x1') -and ($p -contains 'y2')) {
        return ((Get-SbSegmentDistance $X $Y ([double]$Node.x1) ([double]$Node.y1) ([double]$Node.x2) ([double]$Node.y2)) -le $m)
    }
    if ($t -eq 'text' -or $t -eq 'text_path') {
        if (($p -notcontains 'font_size') -or ($null -eq $Node.font_size) -or ($p -notcontains 'x')) { return $true }
        $fs = [double]$Node.font_size
        $chars = 0; $lines = 1
        foreach ($ts in @($(if ($p -contains 'tspans') { $Node.tspans } else { @() }))) {
            $txt = [string]$ts.content
            $chars += $txt.Length
            $lines += ([regex]::Matches($txt, "`n")).Count
        }
        if (($p -contains 'content') -and $Node.content) { $chars += ([string]$Node.content).Length }
        $w = [math]::Max([double]$(if ($p -contains 'width') { $Node.width } else { 0 }), 2.0 * $fs * [math]::Max($chars, 1))
        $h = [math]::Max([double]$(if ($p -contains 'height') { $Node.height } else { 0 }), 2.0 * $fs * $lines)
        $x0 = [double]$Node.x; $y0 = [double]$Node.y
        return ($X -ge $x0 - $m -and $X -le $x0 + $w + $m -and $Y -ge $y0 - $h - $m -and $Y -le $y0 + $h + $m)
    }
    if ($t -eq 'path' -or $t -eq 'polyline' -or $t -eq 'polygon' -or $t -eq 'live') { return $true }
    $b = Get-SbNodeBounds $Node
    if ($null -eq $b) { return $true }
    return ($X -ge $b.MinX - $m -and $X -le $b.MaxX + $m -and $Y -ge $b.MinY - $m -and $Y -le $b.MaxY + $m)
}

# MAY `$Node`, a child of `$Layer`, paint at the DOCUMENT's (X, Y)? A child's
# geometry is in its layer's frame: under a layer transform this mirror cannot
# place it, so it may paint anywhere. The chooser and the shared corpus's arm of
# `harness_selftest.ps1` both ask here, so the corpus judges the chooser's rule.
function Test-SbTopMayPaint($Layer, $Node, [double]$X, [double]$Y, [double]$Zoom = 1.0) {
    if (Test-SbTransformed $Layer) { return $true }
    return (Test-SbMayPaint $Node $X $Y $Zoom)
}

function Get-SbHitTargetFromDoc($Doc) {
    if ($null -eq $Doc) { return $null }
    $flat = New-Object System.Collections.Generic.List[object]
    Get-SbFlatElements $Doc '$' $flat
    $cands = @()
    foreach ($e in $flat) {
        $n = $e.Node
        $props = @($n.PSObject.Properties | ForEach-Object { $_.Name })
        $t = [string]$n.type
        $hit = $null
        $area = 0.0
        if ($t -eq 'rect' -and ($props -contains 'x') -and ($props -contains 'width')) {
            $hit = @{ X = [double]$n.x + ([double]$n.width / 2.0); Y = [double]$n.y + ([double]$n.height / 2.0) }
            $area = [double]$n.width * [double]$n.height
        } elseif (($t -eq 'ellipse' -or $t -eq 'circle') -and ($props -contains 'cx')) {
            $rx = if ($props -contains 'rx') { [double]$n.rx } elseif ($props -contains 'r') { [double]$n.r } else { 0.0 }
            $ry = if ($props -contains 'ry') { [double]$n.ry } elseif ($props -contains 'r') { [double]$n.r } else { $rx }
            $hit = @{ X = [double]$n.cx; Y = [double]$n.cy }
            $area = 4.0 * $rx * $ry
        }
        if ($null -eq $hit) { continue }
        # FILLED FIRST. A stroke-only shape is a hairline at its centre: aiming
        # there would test the hit test rather than the pointer seam, and a miss
        # would be indistinguishable from an input failure.
        $filled = 0
        if (($props -contains 'fill') -and ($null -ne $n.fill)) { $filled = 1 }
        $id = if ($props -contains 'id') { [string]$n.id } else { '' }
        $cands += [pscustomobject]@{
            Path = $e.Path; Id = $id; Type = $t; Filled = $filled; Area = $area
            X = $hit.X; Y = $hit.Y; Node = $n
        }
    }
    if ($cands.Count -eq 0) { return $null }
    # THE AIM POINT: the centre of the largest FILLED shape (an unfilled
    # interior is not painted, so it is never aimed at) that nothing LATER in the
    # app's reverse scan may paint over. At such a point the painted law and the
    # box rule both answer with the shape's own top-level child. No shape
    # qualifies: $null, which every caller refuses by name.
    $tops = @(Get-SbLayerChildren $Doc)
    $ordered = @($cands | Where-Object { $_.Filled -eq 1 } |
                 Sort-Object -Property @{Expression = 'Area'; Descending = $true},
                                       @{Expression = 'Path'; Descending = $false})
    foreach ($aim in $ordered) {
        if (Test-SbNodeSkipped $aim.Node) { continue }
        if (Test-SbOutlineCapped $aim.Node) { continue }
        $k = -1
        for ($i = 0; $i -lt $tops.Count; $i++) {
            $tp = $tops[$i].Path
            if ($aim.Path -eq $tp -or $aim.Path.StartsWith($tp + '.')) { $k = $i; break }
        }
        if ($k -lt 0) { continue }
        # The law maps the press through the LAYER's transform before it scans
        # the layer's children, and caps every child by the layer's visibility
        # (`hit_law.blocks_hit`): a transformed or `outline` layer is never aimed
        # into (jas's #359 review, gap 1 and gap 2).
        $layer = @($Doc.layers)[$tops[$k].Li]
        if ((Test-SbTransformed $layer) -or (Test-SbOutlineCapped $layer)) { continue }
        # The centre is the shape's painted interior only in its OWN frame, so
        # a transform on it or on any container between it and its top-level
        # child disqualifies it (this mirror reads no matrices). An `outline`
        # container caps everything under it to the outline, where the fill at
        # the centre does not count, so it disqualifies too.
        $moved = $false
        $node = $tops[$k].Node
        $rest = $aim.Path.Substring($tops[$k].Path.Length)
        foreach ($seg in [regex]::Matches($rest, '\.children\[(\d+)\]')) {
            $np = @($node.PSObject.Properties | ForEach-Object { $_.Name })
            if (($np -contains 'transform') -and ($null -ne $node.transform)) { $moved = $true; break }
            if (Test-SbNodeSkipped $node) { $moved = $true; break }
            if (Test-SbOutlineCapped $node) { $moved = $true; break }
            $node = @($node.children)[[int]$seg.Groups[1].Value]
        }
        $ap = @($aim.Node.PSObject.Properties | ForEach-Object { $_.Name })
        if ($moved -or (($ap -contains 'transform') -and ($null -ne $aim.Node.transform))) { continue }
        $covered = $false
        for ($i = $k + 1; $i -lt $tops.Count; $i++) {
            if (Test-SbTopMayPaint (@($Doc.layers)[$tops[$i].Li]) $tops[$i].Node $aim.X $aim.Y) { $covered = $true; break }
        }
        if ($covered) { continue }
        $tn = $tops[$k].Node
        $tnp = @($tn.PSObject.Properties | ForEach-Object { $_.Name })
        return [pscustomobject]@{
            Path = $tops[$k].Path
            Id = $(if ($tnp -contains 'id') { [string]$tn.id } else { '' })
            Type = [string]$tn.type
            Filled = $aim.Filled; Area = $aim.Area
            X = $aim.X; Y = $aim.Y; Node = $tn
            AimPath = $aim.Path
            Rule = 'the centre of the largest filled shape that nothing later may paint over; there the painted-geometry law (#355) and the box rule both hit that shape''s own top-level layer child'
        }
    }
    return $null
}

function Get-SbHitTarget([string]$JsonPath) {
    return (Get-SbHitTargetFromDoc (Read-SbDoc $JsonPath))
}

# The furthest coordinate any element in the document reaches, so a point can be
# shown to be OUTSIDE the artwork rather than assumed to be. Returns $null when
# the document holds nothing with readable coordinates.
function Get-SbDocExtentFromDoc($Doc) {
    if ($null -eq $Doc) { return $null }
    $flat = New-Object System.Collections.Generic.List[object]
    Get-SbFlatElements $Doc '$' $flat
    $maxX = $null
    $maxY = $null
    foreach ($e in $flat) {
        $b = Get-SbNodeBounds $e.Node
        if ($null -eq $b) { continue }
        if ($null -eq $maxX -or $b.MaxX -gt $maxX) { $maxX = $b.MaxX }
        if ($null -eq $maxY -or $b.MaxY -gt $maxY) { $maxY = $b.MaxY }
    }
    if ($null -eq $maxX) { return $null }
    return @{ MaxX = $maxX; MaxY = $maxY }
}

function Get-SbDocExtent([string]$JsonPath) {
    return (Get-SbDocExtentFromDoc (Read-SbDoc $JsonPath))
}

function Get-SbElementByPathFromDoc($Doc, [string]$Path) {
    if ($null -eq $Doc -or [string]::IsNullOrEmpty($Path)) { return $null }
    $flat = New-Object System.Collections.Generic.List[object]
    Get-SbFlatElements $Doc '$' $flat
    foreach ($e in $flat) { if ($e.Path -eq $Path) { return $e.Node } }
    return $null
}

function Get-SbElementByPath([string]$JsonPath, [string]$Path) {
    return (Get-SbElementByPathFromDoc (Read-SbDoc $JsonPath) $Path)
}

# ⭐ THE APP'S OWN ANSWER TO "WHICH ELEMENT DID THE GESTURE TAKE". The
# after-dump carries `selection[0].path` as a list of indices, and reading O1.2
# against THAT instead of against the harness's guess is what turns two false
# reds into one true finding (F-B). The index list is rendered in this harness's
# own path spelling so the two can be compared as strings.
function ConvertTo-SbElementPath($Indices) {
    $ix = @($Indices)
    if ($ix.Count -lt 1) { return $null }
    $p = '$.layers[' + [int]$ix[0] + ']'
    for ($i = 1; $i -lt $ix.Count; $i++) { $p += '.children[' + [int]$ix[$i] + ']' }
    return $p
}

function Get-SbSelectionPathFromDoc($Doc) {
    if ($null -eq $Doc) { return $null }
    $dp = @($Doc.PSObject.Properties | ForEach-Object { $_.Name })
    if ($dp -notcontains 'selection') { return $null }
    $sel = @($Doc.selection)
    if ($sel.Count -lt 1 -or $null -eq $sel[0]) { return $null }
    $sp = @($sel[0].PSObject.Properties | ForEach-Object { $_.Name })
    if ($sp -notcontains 'path') { return $null }
    return (ConvertTo-SbElementPath $sel[0].path)
}

function Get-SbSelectionPath([string]$JsonPath) {
    return (Get-SbSelectionPathFromDoc (Read-SbDoc $JsonPath))
}

# WHERE AN ELEMENT IS, read the same way before and after so a difference is a
# MOVE and not a change of instrument. A rect answers with `x/y`, an ellipse
# with `cx/cy`, and anything else -- a line, a group, a layer child holding the
# moved shape -- with the origin of its subtree's bounding box. `How` is
# returned and PRINTED: two readings taken by different rules are not a delta.
function Get-SbElementOrigin($Node) {
    if ($null -eq $Node) { return $null }
    $p = @($Node.PSObject.Properties | ForEach-Object { $_.Name })
    if (($p -contains 'x') -and ($p -contains 'y')) {
        return @{ X = [double]$Node.x; Y = [double]$Node.y; How = 'the x/y pair' }
    }
    if (($p -contains 'cx') -and ($p -contains 'cy')) {
        return @{ X = [double]$Node.cx; Y = [double]$Node.cy; How = 'the cx/cy pair' }
    }
    $b = Get-SbNodeBounds $Node
    if ($null -eq $b) { return $null }
    return @{ X = $b.MinX; Y = $b.MinY
              How = 'the origin of its bounding box (min over this element and its descendants)' }
}

# ---------------------------------------------------------------------------
# CROSS-RUN RECEIPTS, SCOPED TO ONE SITTING
# ---------------------------------------------------------------------------
#
# ⛔ SOME ASSERTIONS NEED A FIGURE FROM A DIFFERENT RUN, AND `sb-runs.log` CANNOT
# CARRY IT. The log is read as a WINDOW past this run's mark, on purpose: a row
# from an earlier run must never satisfy this one. But O2's band is a multiple of
# the SAME SITTING's benchmark frame, and O6.4 reads a squeeze run together with a
# probe run -- two figures that are, by construction, outside the window.
#
# So they travel as FILES, and every file carries the sitting it belongs to.
# `JAS_SB_SITTING` is set once per sitting by `sitting.ps1` (a GUID) and is NOT an
# `SB_*` name, so `Get-SbForwardedEnv` never forwards it to the app: it labels the
# HARNESS's runs and is invisible to the shell, which is what stops it becoming a
# knob nobody documented.
#
# Two runs driven by hand carry no sitting, so they share the id 'no-sitting' --
# and a 'no-sitting' receipt EXPIRES after an hour, because otherwise a figure
# measured last week would silently price a run taken today. The expiry is
# reported by name; it is never a silent miss.
function Get-SbSittingId {
    $s = $env:JAS_SB_SITTING
    if ([string]::IsNullOrWhiteSpace($s)) { return 'no-sitting' }
    return $s
}

function Write-SbReceipt {
    param([string]$Path, [hashtable]$Data)
    $Data['sitting'] = Get-SbSittingId
    $Data['written'] = (Get-Date).ToString('o')
    ($Data | ConvertTo-Json -Depth 6) | Set-Content -Path $Path -Encoding utf8
}

# Returns @{ Ok; Data; Reason }. `Ok=$false` ALWAYS carries a Reason written to be
# printed as a `NOT RUN` detail -- a receipt that cannot be used has to say which
# of the three reasons applies (absent, another sitting, expired), because those
# are three different things for the reader to do next.
function Read-SbReceipt {
    param([string]$Path, [string]$Label)
    if (-not (Test-Path $Path)) {
        return @{ Ok = $false; Data = $null; Reason = "no $Label receipt at $([IO.Path]::GetFileName($Path)) -- that run has not happened in this sitting" }
    }
    $data = $null
    try { $data = Get-Content $Path -Raw | ConvertFrom-Json } catch {
        return @{ Ok = $false; Data = $null; Reason = "the $Label receipt $([IO.Path]::GetFileName($Path)) could not be read as JSON: $($_.Exception.Message)" }
    }
    $mine = Get-SbSittingId
    if ([string]$data.sitting -ne $mine) {
        return @{ Ok = $false; Data = $null; Reason = "the $Label receipt belongs to sitting '$($data.sitting)' and this run is sitting '$mine' -- a figure from another sitting is a figure from another box state" }
    }
    if ($mine -eq 'no-sitting') {
        # ⛔ PARSED DEFENSIVELY, AND WITH THE INVARIANT CULTURE. The callers run
        # under `$ErrorActionPreference = 'Stop'`, so a throw here would kill the
        # whole run over a stale receipt -- an unreadable timestamp must refuse the
        # FIGURE, never the RUN.
        $age = 0.0
        try {
            $written = [datetime]::Parse([string]$data.written, [Globalization.CultureInfo]::InvariantCulture)
            $age = ((Get-Date) - $written).TotalMinutes
        } catch {
            return @{ Ok = $false; Data = $null; Reason = "the $Label receipt carries no readable timestamp ('$($data.written)'), and with no sitting id there is nothing else to scope it by" }
        }
        if ($age -gt 60) {
            return @{ Ok = $false; Data = $null; Reason = ("the $Label receipt is {0:N0} minutes old and carries no sitting id (both runs were driven by hand) -- refusing to price this run with it" -f $age) }
        }
    }
    return @{ Ok = $true; Data = $data; Reason = '' }
}

# ---------------------------------------------------------------------------
# THE ARM SUMMARY LINE -- a PURE function over the assertion list
# ---------------------------------------------------------------------------
#
# Commissioned in STATUS-flask section 72 (jas), from desk row `FB`. The summary
# above it counts the WHOLE run; this line counts ONE ARM, so that a reader can
# tell "the arm ran whole" from "one key is missing" -- a READING, where section
# 66 had to leave an inference. It lives here, and not in `verify_window.ps1`,
# for the reason every reader in this file lives here: it is pure over strings,
# so CI can drive it on Windows with no app, no window and no session 1.
#
# ⛔⛔ OWNERSHIP IS BY THE **LONGEST DECLARED ARM**, NOT BY THE ANCHORED PREFIX.
# The commission specified `^<prefix>(\.| )`, which is right for `O4.C2` and
# WRONG for the bare `O4`. `verify_assertions.ps1`'s `:768` loop DECLARES the two
# unselected arms as NOT RUN in every single run, so `O4.C1 gesture` and
# `O4.C2 gesture` are always present -- and both anchor-match `^O4(\.| )`. A run
# whose arm is `O4` would have annexed its own scoped-OUT siblings, and every key
# hanging off them, as its own. Measured on the section-72 fixture: anchored-only
# reads 13 where the arm owns 1.
#
# ⇒ That is section 66's lesson (`O4.` hides inside `O4.C2.`) firing ONE LEVEL
#   further up than the commission spotted it -- not in the suffix, but in the
#   ARM. The longest-match rule gives the SAME answer as the anchored rule for
#   `O4.C2` (which is why the specified 11 is unchanged) and the CORRECT answer
#   for `O4`. Arms A7/A7b/A7c in `harness_selftest.ps1` pin it, with the
#   anchored-only count kept beside them as the mutation control.
#
# ⛔ THE LINE IS ALWAYS EMITTED, INCLUDING AT ZERO. An arm that selected nothing
# prints `0 key(s)`; it must never be omitted, because an absent line and a zero
# are exactly the two states this harness's three-verdict law exists to separate.
function Get-SbArmOwner {
    param([string]$Name, [string[]]$Arms)
    # The longest declared arm that anchor-matches this key. '' when none does.
    # ⛔ THE ARM IS ESCAPED: it is a NAME, not a pattern. Unescaped, `O4.C2`'s dot
    # is "any character" and would claim `O4xC2.1`.
    $best = ''
    foreach ($arm in $Arms) {
        if ([string]::IsNullOrEmpty($arm)) { continue }
        if ($Name -match ('^' + [regex]::Escape($arm) + '(\.| )')) {
            if ($arm.Length -gt $best.Length) { $best = $arm }
        }
    }
    $best
}
function Format-SbArmSummary {
    param(
        [object[]]$Assertions,
        [string]$Prefix,
        [string]$Arm = '',
        [string[]]$AllArms = @()
    )
    # The run's own arm is always part of the declared set, even if a caller
    # forgot it -- otherwise the arm could not own its own keys.
    $arms = @($AllArms | Where-Object { -not [string]::IsNullOrEmpty($_) })
    if ($arms -notcontains $Prefix) { $arms = @($arms) + @($Prefix) }

    $n = 0; $nPass = 0; $nFail = 0; $nNotRun = 0
    foreach ($a in $Assertions) {
        if ($null -eq $a) { continue }
        if ((Get-SbArmOwner -Name ([string]$a.Name) -Arms $arms) -ne $Prefix) { continue }
        $n++
        switch ([string]$a.Verdict) {
            'PASS' { $nPass++ }
            'FAIL' { $nFail++ }
            # SAME DEFAULT AS THE SUMMARY ABOVE: anything that is not PASS or
            # FAIL is NOT RUN. The two counters must agree or the line lies.
            default { $nNotRun++ }
        }
    }

    # The FAMILY is the head of the prefix: `O4.C2` and `O4.C1` are both arms of `O4`.
    $family = $Prefix.Split('.')[0]
    $unselected = @($arms | Where-Object { $_ -ne $Prefix })
    $unselectedText = if ($unselected.Count -gt 0) { $unselected -join ', ' } else { '(none)' }

    "  --- {0} arm '{1}'{2}: {3} key(s) verdicted under it ({4} PASS, {5} FAIL, {6} NOT RUN); unselected arms declared: {7} ---" -f `
        $family, $Prefix, $Arm, $n, $nPass, $nFail, $nNotRun, $unselectedText
}

# ===========================================================================
# Q6 -- THE ALIGN PANE, READ OFF ITS OWN ROWS (W2-6)
# ===========================================================================
#
# ⛔ PURE FUNCTIONS OVER ROWS, FOR THE REASON P1-P4's READERS ARE HERE: the
# assertions that use them live in `verify_assertions.ps1`, which cannot be
# dot-sourced without a desktop, so anything decided THERE has no arm.
# `harness_selftest.ps1` drives every branch below with no app and no session.
#
# ⛔ AND THE SHELL DECIDES NONE OF IT. `Canvas.ApplyPanelSynth` replays the
# clicks and writes what the core answered; whether the canvas SHOULD have
# moved is asked only here.

# The one scene that opens the pane. `MainWindow` compares SB_SCENE to it
# ignoring case, as `-eq` does.
$SbPaneScene = 'app'

# ⛔ THE SHELL'S PREDICATE, NOT A NEARBY ONE. `MainWindow.StartFirstLayout`
# reads a whitespace-only `SB_PANEL_SYNTH` as unset; a harness that read it as
# set would wait out a replay that was never queued.
function Test-SbSynthAsked([string]$Synth) {
    return -not [string]::IsNullOrWhiteSpace($Synth)
}

# ⭐ THE WAITS A RUN OWES AFTER ITS COMPLETION ROW. `app` writes its pid row
# from the scene and the pane opens on the NEXT queued command, so the rows
# snapshotted at `Done` hold no pane at all.
#
# ⛔ EACH WAIT ENDS ON ITS SUBJECT'S OWN TERMINAL ROW, OR ON A REFUSAL THAT MEANS
# THAT ROW IS NEVER COMING -- AND ON NOTHING ELSE. A click's delta-mismatch red
# says nothing about whether the pane was drawn, and ending there would read a
# drawn pane as absent. The replay is waited for first: it finishes later.
function Get-SbPaneWaits([string]$Scene, [string]$Synth, [string]$Dock = '') {
    $waits = @()
    if ($Scene -ne $SbPaneScene) { return $waits }
    if (Test-SbSynthAsked $Synth) {
        $waits += @{
            Label    = 'the PANEL SYNTH DONE row'
            Patterns = @((Get-SbRowPattern 'PANEL SYNTH DONE' ' panel='), 'RUSTFAIL PANEL SYNTH ')
            Timeout  = 60
        }
    }
    # Under SB_DOCK the dock replaces the one pane and no PANEL DRAWN is ever
    # written: wait on the dock's own last row, or its failure (Q6.D reads both).
    if (-not [string]::IsNullOrWhiteSpace($Dock)) {
        $waits += @{
            Label    = 'the DOCK DRAWN row'
            Patterns = @((Get-SbRowPattern 'DOCK DRAWN' ' name='), 'RUSTFAIL DOCK ', 'RUSTFAIL PANE ', 'RUSTFAIL render thread died')
            Timeout  = 60
        }
        return $waits
    }
    $waits += @{
        Label    = 'the PANEL DRAWN row'
        Patterns = @((Get-SbRowPattern 'PANEL DRAWN' ' panel='), 'RUSTFAIL PANEL REFUSED ', 'RUSTFAIL PANEL DRAW ')
        Timeout  = 60
    }
    return $waits
}

# ⛔ SEVEN CLAUSES, AND EVERY PATH NAMES ALL SEVEN EXACTLY ONCE. P4.3 vanished
# on one branch while its siblings said NOT RUN; the self-test runs the census.
$SbQ6Names = [ordered]@{
    Open    = 'Q6.1 the pane opened on a plan the core resolved'
    Cross   = 'Q6.2 the open cost two boundary crossings'
    Drawn   = 'Q6.3 the pane drew every leaf of that plan'
    Moves   = 'Q6.4 a click on a selection moves the canvas and the document'
    Undo    = 'Q6.5 one undo restores the canvas and the document'
    Refused = 'Q6.C1 a click with nothing selected is refused Disabled and moves nothing'
    Aligned = 'Q6.C2 the same click again is Unchanged and moves nothing'
}

# The replay's hash labels, in the order `Canvas.ApplyPanelSynth` takes them;
# `doc-sha=` carries one digest per label, in the same order.
$SbSynthHashLabels = @('SYNTH-H0', 'SYNTH-H0B', 'SYNTH-HS', 'SYNTH-H1', 'SYNTH-H1B', 'SYNTH-H2')

function New-SbVerdict([string]$Name, [string]$Verdict, [string]$Detail, $Row = '') {
    return [pscustomobject]@{ Name = $Name; Verdict = $Verdict; Detail = $Detail; Row = [string]$Row }
}

function Test-SbRowFailed([string]$Row) {
    return ($Row -match "`tRUSTFAIL ")
}

# One `SYNTH-*` hash row as a reading. A row the shell marked RUSTFAIL, or a
# hash that is not 64 hex digits, is UNREADABLE -- never a value to compare.
function Get-SbSynthHash($Rows, [string]$Label) {
    $row = Select-SbRow $Rows (Get-SbRowPattern $Label ' surface=')
    if ($null -eq $row) { return @{ Ok = $false; Row = ''; Reason = "no $Label row" } }
    $hash = Get-SbField $row 'hash'
    if ((Test-SbRowFailed $row) -or ($hash -cnotmatch '^[0-9a-f]{64}$')) {
        return @{ Ok = $false; Row = $row; Reason = "$Label was not taken (hash=$hash)" }
    }
    return @{ Ok = $true; Hash = $hash; Surface = (Get-SbField $row 'surface'); Row = $row; Reason = '' }
}

# 'SAME' | 'DIFFERENT' | 'UNREADABLE' | 'SURFACES'. ⛔ Two hashes taken at two
# surfaces are never compared: they differ for a reason that is not the click.
function Compare-SbSynthHash($A, $B) {
    if (-not $A.Ok -or -not $B.Ok) { return 'UNREADABLE' }
    if ($A.Surface -cne $B.Surface) { return 'SURFACES' }
    if ($A.Hash -ceq $B.Hash) { return 'SAME' }
    return 'DIFFERENT'
}

# The replay's click row for one step, in any of the four shapes the shell
# writes it. ⛔ KEYED ON `via=`: a person's click (`via=hand`) is never read
# as a replay step, and a replay step is never read as another step.
function Select-SbSynthClick($Rows, [string]$Via) {
    return Select-SbRow $Rows ('PANEL CLICK(?: REFUSED| SILENT| REPLY UNREADABLE)? panel=\S+ widget=\S+ via=' +
                               [regex]::Escape($Via) + '(?:\s|$)')
}

# The error channel's refusal class (`Disabled`, `Unchanged`, ...), or ''.
function Get-SbChannelClass([string]$Row) {
    $c = Get-SbField $Row 'channel'
    if ($null -eq $c) { return '' }
    $m = [regex]::Match($c, '"panel_event":"([^"]+)"')
    if ($m.Success) { return $m.Groups[1].Value }
    return ''
}

# Q6.1-Q6.3 and the four replay clauses, as `New-SbVerdict` objects in the
# order of `$SbQ6Names`. `$Scene` is the run's scene; `$Synth` the knob.
function Get-SbPaneVerdicts($Rows, [string]$Scene, [string]$Synth, [string]$Dock = '') {
    $n = $SbQ6Names
    $out = New-Object System.Collections.Generic.List[object]
    $asked = Test-SbSynthAsked $Synth
    # SB_DOCK replaces the ONE pane these clauses read with the dock's tab groups.
    $docked = ($Scene -eq $SbPaneScene) -and -not [string]::IsNullOrWhiteSpace($Dock)

    if ($Scene -ne $SbPaneScene -or $docked) {
        $why = if ($docked) { "SB_DOCK='$Dock': the dock's tab groups replace the one pane these clauses read" }
               else { "this run is scene '$Scene'; only '$SbPaneScene' opens the pane" }
        $out.Add((New-SbVerdict $n.Open 'NOT RUN' $why))
        $out.Add((New-SbVerdict $n.Cross 'NOT RUN' $why))
        $out.Add((New-SbVerdict $n.Drawn 'NOT RUN' $why))
        if ($asked) {
            # ⛔ A FAILURE, NEVER A QUIET NOT RUN: the run asked for a replay
            # that its scene cannot give.
            $ref = Select-SbRow $Rows 'RUSTFAIL PANEL SYNTH '
            $tail = if ($null -eq $ref) { 'and the shell wrote NO refusal saying so' } else { 'and the shell refused it by name' }
            $out.Add((New-SbVerdict $n.Moves 'FAIL' "SB_PANEL_SYNTH='$Synth' was set on scene '$Scene', which opens no pane, so no replay could run -- $tail" $ref))
        } else {
            $out.Add((New-SbVerdict $n.Moves 'NOT RUN' $why))
        }
        foreach ($k in @('Undo', 'Refused', 'Aligned')) { $out.Add((New-SbVerdict $n[$k] 'NOT RUN' $why)) }
        return $out.ToArray()
    }

    # ---- the open ----------------------------------------------------------
    $open = Select-SbRow $Rows (Get-SbRowPattern 'PANEL OPEN' ' panel=')
    $leaves = $null
    if ($null -eq $open) {
        $planRefusal = Select-SbRow $Rows 'RUSTFAIL PANEL REFUSED '
        $why = "no PANEL OPEN row: scene '$Scene' opened no pane"
        if ($null -ne $planRefusal) { $why = 'the core refused the plan, so no pane opened' }
        $out.Add((New-SbVerdict $n.Open 'FAIL' $why $planRefusal))
        $out.Add((New-SbVerdict $n.Cross 'NOT RUN' 'no PANEL OPEN row to read crossings= from'))
        $out.Add((New-SbVerdict $n.Drawn 'NOT RUN' 'no PANEL OPEN row: there is no plan to compare the pane with'))
    } else {
        $lv = Get-SbField $open 'leaves'
        $uj = Get-SbField $open 'unjoined'
        if ($lv -match '^[0-9]+$') { $leaves = [int]$lv }
        $reading = "leaves=$lv unjoined=$uj withheld=$(Get-SbField $open 'withheld') icons=$(Get-SbField $open 'icons') " +
                   "icons-missing=$(Get-SbField $open 'icons-missing') height=$(Get-SbField $open 'height') plan=$(Get-SbField $open 'plan')"
        if ($null -ne $leaves -and $leaves -gt 0 -and $uj -eq '0') {
            $out.Add((New-SbVerdict $n.Open 'PASS' "$reading. A plan with leaves and every bound row placed; withheld templates are reported here, not judged" $open))
        } else {
            $out.Add((New-SbVerdict $n.Open 'FAIL' "$reading. A healthy open carries at least one leaf and unjoined=0 (a bound row the layout never placed is a core defect)" $open))
        }

        $cx = Get-SbField $open 'crossings'
        if ($cx -eq '2') {
            $out.Add((New-SbVerdict $n.Cross 'PASS' "crossings=2 bytes=$(Get-SbField $open 'bytes'): the plan call and its release, with the counter dump's own release subtracted" $open))
        } elseif ($cx -match '^-?[0-9]+$') {
            $out.Add((New-SbVerdict $n.Cross 'FAIL' "crossings=$cx; a healthy open is the plan call and its release, 2" $open))
        } else {
            $out.Add((New-SbVerdict $n.Cross 'NOT RUN' "crossings=$($cx): the shell could not read the core's counters, so there is no count to compare" $open))
        }

        # ⛔ ONLY THE PANE THE OPEN NAMES. Under SB_TOOLBAR the toolbar is a
        # second pane writing its own PANEL BUILT / PANEL DRAWN rows to the same
        # log; read unscoped, the toolbar's build (22 leaves) became the "build"
        # a Magic Wand draw (13) was judged by, and a healthy pane FAILED
        # (2026-10-11, step 3's gate). A draw that THREW names no panel, so it
        # stays log-wide: a throw in any pane is still this clause's FAIL.
        $own = ' panel=' + [regex]::Escape((Get-SbField $open 'panel')) + '(?:\s|$)'
        $built = @(Select-SbRows $Rows (Get-SbRowPattern 'PANEL BUILT' $own))
        $drawn = @(Select-SbRows $Rows (Get-SbRowPattern 'PANEL DRAWN' $own))
        $drawFail = Select-SbRow $Rows 'RUSTFAIL PANEL DRAW '
        $icons = Select-SbRow $Rows (Get-SbRowPattern 'PANEL ICONS' $own)
        $iconText = 'no PANEL ICONS row'
        if ($null -ne $icons) {
            $iconText = "icons svg=$(Get-SbField $icons 'svg') text=$(Get-SbField $icons 'text') failed=$(Get-SbField $icons 'failed') icon=$(Get-SbField $icons 'icon')"
        }
        if ($null -eq $leaves) {
            $out.Add((New-SbVerdict $n.Drawn 'NOT RUN' "the open row carries no readable leaves= ($reading), so there is no count to draw against" $open))
        } elseif ($null -ne $drawFail) {
            $out.Add((New-SbVerdict $n.Drawn 'FAIL' 'drawing the pane threw' $drawFail))
        } elseif ($built.Count -eq 0) {
            $out.Add((New-SbVerdict $n.Drawn 'FAIL' 'no PANEL BUILT row: the pane never built its controls' $open))
        } elseif ($drawn.Count -eq 0) {
            $out.Add((New-SbVerdict $n.Drawn 'FAIL' "no PANEL DRAWN row: the pane never drew a plan ($($built.Count) build(s))" $built[-1]))
        } else {
            # ⛔ EACH DRAW IS JUDGED AGAINST THE PLAN ITS BUILD DREW FROM, not
            # against the open's. A click that grows a list (`ap_new`: 7 -> 8,
            # flask §110) rebuilds on a bigger plan, and judging that rebuild
            # against the open read every correct draw as a missing control.
            # The FIRST build is still held to the open's count, and a draw with
            # no build before it has nothing to be judged by (a FAIL).
            $firstBuild = Get-SbField $built[0] 'leaves'
            $bad = New-Object System.Collections.Generic.List[string]
            if ($firstBuild -ne [string]$leaves) { $bad.Add("build 1 placed $firstBuild of the open's $leaves") }
            $current = $null
            $paneRows = @(Select-SbRows $Rows ('(?:' + (Get-SbRowPattern 'PANEL BUILT' $own) + ')|(?:' +
                                               (Get-SbRowPattern 'PANEL DRAWN' $own) + ')'))
            foreach ($r in $paneRows) {
                if ($r -match (Get-SbRowPattern 'PANEL BUILT' $own)) {
                    $current = Get-SbField $r 'leaves'
                } elseif ($null -eq $current) {
                    $bad.Add("draw seq=$(Get-SbField $r 'seq') came before any build")
                } elseif ((Get-SbField $r 'controls') -ne $current) {
                    $bad.Add("draw seq=$(Get-SbField $r 'seq') shows $(Get-SbField $r 'controls') controls of its build's $current")
                }
            }
            if ($bad.Count -eq 0) {
                $out.Add((New-SbVerdict $n.Drawn 'PASS' "build 1 placed the open's $leaves leaves, and all $($drawn.Count) draw(s) show their own build's count ($($built.Count) build(s)); $iconText" $drawn[-1]))
            } else {
                $out.Add((New-SbVerdict $n.Drawn 'FAIL' "$($bad -join '; ') -- a control missing from the pane is the silent failure this clause exists for" $drawn[-1]))
            }
        }
    }

    Add-SbSynthVerdicts $out $Rows $Synth $asked
    return $out.ToArray()
}

# The four replay clauses, appended to `$Out` (always four).
function Add-SbSynthVerdicts($Out, $Rows, [string]$Synth, [bool]$Asked) {
    $n = $SbQ6Names
    $four = @('Moves', 'Undo', 'Refused', 'Aligned')
    if (-not $Asked) {
        foreach ($k in $four) {
            $Out.Add((New-SbVerdict $n[$k] 'NOT RUN' 'SB_PANEL_SYNTH is unset: this run replayed no click (sitting.ps1 -Scenes q6 does)'))
        }
        return
    }
    $refused = Select-SbRow $Rows 'RUSTFAIL PANEL SYNTH '
    if ($null -ne $refused) {
        $Out.Add((New-SbVerdict $n.Moves 'FAIL' "the shell did not run the replay it was asked for (SB_PANEL_SYNTH='$Synth')" $refused))
        foreach ($k in @('Undo', 'Refused', 'Aligned')) {
            $Out.Add((New-SbVerdict $n[$k] 'NOT RUN' 'the replay did not run; Q6.4 quotes why' $refused))
        }
        return
    }
    # ⛔ THE FOUR REPLAY CLAUSES ARE THE ALIGN PANEL'S CONTRACT: a click on a
    # selection moves, an empty click is Disabled, a repeat is Unchanged. A
    # replay on ANOTHER panel's widget (flask, 2026-09-25: `ap_new` needs no
    # selection, and a Boolean result disables its own button) reds them by
    # construction. So they are asked only of a replay on the Align panel, read
    # from the replay's own DONE row; any other panel's outcome is its rows.
    $done = Select-SbRow $Rows 'PANEL SYNTH DONE '
    if ($null -ne $done -and $done -match ' panel=(\S+)' -and $Matches[1] -ne 'align_panel_content') {
        $other = $Matches[1]
        foreach ($k in $four) {
            $Out.Add((New-SbVerdict $n[$k] 'NOT RUN' "the replay ran on panel $other (widget $Synth), and these clauses are the Align panel's contract; read its PANEL CLICK rows instead" $done))
        }
        return
    }
    $done = Select-SbRow $Rows (Get-SbRowPattern 'PANEL SYNTH DONE' ' panel=')
    if ($null -eq $done) {
        foreach ($k in $four) {
            $Out.Add((New-SbVerdict $n[$k] 'NOT RUN' "no PANEL SYNTH DONE row: the replay of '$Synth' did not finish inside the wait"))
        }
        return
    }

    # ---- the readings ------------------------------------------------------
    $h = @{}
    foreach ($l in $SbSynthHashLabels) { $h[$l] = Get-SbSynthHash $Rows $l }
    $docs = Get-SbSlashField $done 'doc-sha' $SbSynthHashLabels.Count
    $docOk = $docs.Ok -and (@($docs.Parts | Where-Object { $_ -cnotmatch '^[0-9a-f]{16}$' }).Count -eq 0)
    $d = @{}
    if ($docOk) { for ($i = 0; $i -lt $SbSynthHashLabels.Count; $i++) { $d[$SbSynthHashLabels[$i]] = $docs.Parts[$i] } }
    $docWhy = ''
    if (-not $docs.Ok) {
        $docWhy = $docs.Reason
    } elseif (-not $docOk) {
        $docWhy = "doc-sha=$($docs.Raw) holds a digest the core could not give"
    }
    $docCmp = {
        param([string]$A, [string]$B)
        if (-not $docOk) { return 'UNREADABLE' }
        if ($d[$A] -ceq $d[$B]) { return 'SAME' }
        return 'DIFFERENT'
    }
    # ⛔ THE ANTI-VACUITY READINGS. An "unchanged" clause is an EQUALITY, and an
    # instrument that returns a constant satisfies every equality there is, so
    # each instrument must have read two distinct values somewhere in this run.
    $hashes = @($SbSynthHashLabels | Where-Object { $h[$_].Ok } | ForEach-Object { $h[$_].Hash })
    $pixelLive = (@($hashes | Sort-Object -Unique).Count -ge 2)
    $docLive = $docOk -and (@($docs.Parts | Sort-Object -Unique).Count -ge 2)
    $liveWhy = ''
    if (-not $pixelLive) {
        $liveWhy = "the canvas hash read $(@($hashes | Sort-Object -Unique).Count) distinct value(s) across the replay's $($hashes.Count) readable hash(es), so an equality proves nothing"
    } elseif (-not $docOk) {
        $liveWhy = $docWhy
    } elseif (-not $docLive) {
        $liveWhy = 'the document digest read one value across the whole replay, so an equality proves nothing'
    }

    $selected = Get-SbField $done 'selected'
    $pxMove = Compare-SbSynthHash $h['SYNTH-HS'] $h['SYNTH-H1']
    $docMove = & $docCmp 'SYNTH-HS' 'SYNTH-H1'

    # ---- Q6.4: the click moves ---------------------------------------------
    $c1 = Select-SbSynthClick $Rows 'synth:click'
    if ($selected -notmatch '^[0-9]+$' -or [int]$selected -lt 2) {
        $Out.Add((New-SbVerdict $n.Moves 'NOT RUN' "select_all selected $selected; Align needs two, so the click had nothing to do" $done))
    } elseif ($null -eq $c1) {
        $Out.Add((New-SbVerdict $n.Moves 'FAIL' 'the replay finished and no row carries via=synth:click' $done))
    } elseif ((Test-SbRowFailed $c1) -or (Get-SbField $c1 'outcome') -ne 'changed' -or
              (Get-SbField $c1 'doc-changed') -ne 'true' -or (Get-SbField $c1 'delta-mismatch') -ne '0') {
        $Out.Add((New-SbVerdict $n.Moves 'FAIL' "the core did not report a clean change: outcome=$(Get-SbField $c1 'outcome') doc-changed=$(Get-SbField $c1 'doc-changed') delta-mismatch=$(Get-SbField $c1 'delta-mismatch') channel=$(Get-SbField $c1 'channel')" $c1))
    } elseif ($pxMove -eq 'UNREADABLE' -or $pxMove -eq 'SURFACES') {
        $Out.Add((New-SbVerdict $n.Moves 'NOT RUN' "the canvas hashes either side of the click are not comparable ($pxMove): $($h['SYNTH-HS'].Reason) $($h['SYNTH-H1'].Reason) surface=$($h['SYNTH-HS'].Surface)/$($h['SYNTH-H1'].Surface)" $h['SYNTH-H1'].Row))
    } elseif ($docMove -eq 'UNREADABLE') {
        $Out.Add((New-SbVerdict $n.Moves 'NOT RUN' "the document digests are unreadable: $docWhy" $done))
    } elseif ($pxMove -ne 'DIFFERENT' -or $docMove -ne 'DIFFERENT') {
        $Out.Add((New-SbVerdict $n.Moves 'FAIL' "the core reported a change, and across the click the canvas is $pxMove and the document is $docMove" $c1))
    } else {
        $Out.Add((New-SbVerdict $n.Moves 'PASS' "selected=$selected; the core reported a change with 0 delta mismatches, and the canvas hash AND the document digest both moved across the click" $c1))
    }

    # ---- Q6.5: one undo restores -------------------------------------------
    $undo = Select-SbRow $Rows (Get-SbRowPattern 'SYNTH-UNDO' ' ')
    if ($pxMove -ne 'DIFFERENT' -or $docMove -ne 'DIFFERENT') {
        $Out.Add((New-SbVerdict $n.Undo 'NOT RUN' "the click moved nothing measurable (canvas $pxMove, document $docMove), so there is nothing for an undo to restore" $done))
    } elseif ($null -eq $undo) {
        $Out.Add((New-SbVerdict $n.Undo 'FAIL' 'the replay finished and wrote no SYNTH-UNDO row' $done))
    } elseif ((Test-SbRowFailed $undo) -or (Get-SbField $undo 'applied') -ne '1') {
        $Out.Add((New-SbVerdict $n.Undo 'FAIL' "the undo was refused or applied nothing (applied=$(Get-SbField $undo 'applied'))" $undo))
    } else {
        $pxBack = Compare-SbSynthHash $h['SYNTH-HS'] $h['SYNTH-H2']
        $docBack = & $docCmp 'SYNTH-HS' 'SYNTH-H2'
        if ($pxBack -eq 'UNREADABLE' -or $pxBack -eq 'SURFACES') {
            $Out.Add((New-SbVerdict $n.Undo 'NOT RUN' "the canvas hashes before the click and after the undo are not comparable ($pxBack): $($h['SYNTH-H2'].Reason)" $h['SYNTH-H2'].Row))
        } elseif ($pxBack -eq 'SAME' -and $docBack -eq 'SAME') {
            $Out.Add((New-SbVerdict $n.Undo 'PASS' "applied=1 can-undo=$(Get-SbField $undo 'can-undo'); the canvas hash and the document digest after ONE undo equal the pre-click ones, byte for byte" $undo))
        } else {
            $Out.Add((New-SbVerdict $n.Undo 'FAIL' "after one undo the canvas is $pxBack and the document is $docBack against the pre-click reading" $h['SYNTH-H2'].Row))
        }
    }

    # ---- Q6.C1: nothing selected -------------------------------------------
    $c0 = Select-SbSynthClick $Rows 'synth:no-selection'
    if ($null -eq $c0) {
        $Out.Add((New-SbVerdict $n.Refused 'FAIL' 'the replay finished and no row carries via=synth:no-selection' $done))
    } elseif ($c0 -notmatch 'PANEL CLICK REFUSED ' -or (Get-SbChannelClass $c0) -cne 'Disabled') {
        # (A RUSTFAIL click row -- SILENT, REPLY UNREADABLE -- is never a
        # `PANEL CLICK REFUSED` row, so the shape test above already fails it.)
        $Out.Add((New-SbVerdict $n.Refused 'FAIL' "with nothing selected the core must refuse the click as Disabled; it answered channel=$(Get-SbField $c0 'channel') outcome=$(Get-SbField $c0 'outcome')" $c0))
    } elseif ($liveWhy -ne '') {
        $Out.Add((New-SbVerdict $n.Refused 'NOT RUN' $liveWhy $c0))
    } else {
        $px = Compare-SbSynthHash $h['SYNTH-H0'] $h['SYNTH-H0B']
        $dc = & $docCmp 'SYNTH-H0' 'SYNTH-H0B'
        if ($px -eq 'UNREADABLE' -or $px -eq 'SURFACES') {
            $Out.Add((New-SbVerdict $n.Refused 'NOT RUN' "the hashes either side of the refused click are not comparable ($px): $($h['SYNTH-H0'].Reason) $($h['SYNTH-H0B'].Reason)" $c0))
        } elseif ($px -eq 'SAME' -and $dc -eq 'SAME') {
            $Out.Add((New-SbVerdict $n.Refused 'PASS' 'refused Disabled, and the canvas hash and the document digest are unchanged across it' $c0))
        } else {
            $Out.Add((New-SbVerdict $n.Refused 'FAIL' "refused Disabled, and yet the canvas is $px and the document is $dc across it" $c0))
        }
    }

    # ---- Q6.C2: the same click again ---------------------------------------
    $c2 = Select-SbSynthClick $Rows 'synth:again'
    if ($null -eq $c2) {
        $Out.Add((New-SbVerdict $n.Aligned 'FAIL' 'the replay finished and no row carries via=synth:again' $done))
    } elseif ((Test-SbRowFailed $c2) -or (Get-SbField $c2 'outcome') -ne 'unchanged' -or
              (Get-SbField $c2 'doc-changed') -ne 'false' -or (Get-SbChannelClass $c2) -cne 'Unchanged') {
        $Out.Add((New-SbVerdict $n.Aligned 'FAIL' "an aligned selection must answer Unchanged and move nothing; it answered outcome=$(Get-SbField $c2 'outcome') doc-changed=$(Get-SbField $c2 'doc-changed') channel=$(Get-SbField $c2 'channel')" $c2))
    } elseif ($liveWhy -ne '') {
        $Out.Add((New-SbVerdict $n.Aligned 'NOT RUN' $liveWhy $c2))
    } else {
        $px = Compare-SbSynthHash $h['SYNTH-H1'] $h['SYNTH-H1B']
        $dc = & $docCmp 'SYNTH-H1' 'SYNTH-H1B'
        if ($px -eq 'UNREADABLE' -or $px -eq 'SURFACES') {
            $Out.Add((New-SbVerdict $n.Aligned 'NOT RUN' "the hashes either side of the second click are not comparable ($px): $($h['SYNTH-H1'].Reason) $($h['SYNTH-H1B'].Reason)" $c2))
        } elseif ($px -eq 'SAME' -and $dc -eq 'SAME') {
            $Out.Add((New-SbVerdict $n.Aligned 'PASS' 'Unchanged, and the canvas hash and the document digest are unchanged across it' $c2))
        } else {
            $Out.Add((New-SbVerdict $n.Aligned 'FAIL' "Unchanged, and yet the canvas is $px and the document is $dc across it" $c2))
        }
    }
}

# ===========================================================================
# Q6.S5 -- OPENING THE PANE RESIZED NOTHING (wave-2 freeze v1.7, stop 5)
# ===========================================================================
#
# ⛔ STOP 5 AS FIRST WRITTEN COULD NOT GO RED. It predicted ONE resize per pane
# open. W2-5 makes the pane visible BEFORE the first layout
# (`MainWindow`'s constructor), so the surface is born at its final size, no
# route resizes it, and kenai read 0 against 7 live REPAINT rows (flask,
# 2026-09-16). The stop is re-aimed at that zero.
#
# ⛔ IT READS `events_total`, NOT ONLY `cause=`. `Canvas.ApplyBatch` sets a
# drain's cause LAST-WRITER-WINS: a pointer or a panel click after a resize in
# the same drain overwrites `cause=resize`. `events_total` counts every resize
# ARRIVAL, latched or applied, for the life of the app, and nothing overwrites
# it -- so the LAST REPAINT row carries the whole run.
#
# ⚠️ SCOPED TO THE q6 REPLAY: the one `app` run no hand touches. On a plain
# `app` run a person may resize the window, and that is not the pane.
# ⚠️ IT CAN FAIL ON `app` BY CONSTRUCTION (`SizeChanged` enqueues a resize on
# any scene once the first layout has run) and has not yet been SEEN failing
# there: `SB_RESIZE` never drives `app`, which posts no `SceneCompleted`.

$SbPaneResizeName = 'Q6.S5 opening the pane resized nothing (events_total=0)'

function Get-SbPaneResizeVerdict($Rows, [string]$Scene, [string]$Synth) {
    $name = $SbPaneResizeName
    if ($Scene -ne $SbPaneScene) {
        return New-SbVerdict $name 'NOT RUN' "this run is scene '$Scene', which opens no pane"
    }
    if (-not (Test-SbSynthAsked $Synth)) {
        return New-SbVerdict $name 'NOT RUN' ('SB_PANEL_SYNTH is unset: only the q6 replay is an app run no hand touches, ' +
            'and a person resizing the window is not the pane (sitting.ps1 -Scenes q6 drives it)')
    }
    $open = Select-SbRow $Rows (Get-SbRowPattern 'PANEL OPEN' ' panel=')
    if ($null -eq $open) {
        return New-SbVerdict $name 'NOT RUN' 'no PANEL OPEN row: the pane did not open, so no open could resize anything (Q6.1 says why)'
    }
    $repaints = @(Select-SbRows $Rows (Get-SbRowPattern 'REPAINT' '(?:-FAILED)? events_total='))
    if ($repaints.Count -eq 0) {
        return New-SbVerdict $name 'NOT RUN' 'no REPAINT row in this run: the instrument did not run, and a zero from it would not be a measurement' $open
    }
    $total = Get-SbField $repaints[-1] 'events_total'
    if ($null -eq $total -or $total -notmatch '^[0-9]+$') {
        return New-SbVerdict $name 'NOT RUN' "the last REPAINT row carries no readable events_total= (read: '$total')" $repaints[-1]
    }
    $resized = @($repaints | Where-Object { (Get-SbField $_ 'cause') -eq 'resize' }).Count
    $facts = "events_total=$total on the last of $($repaints.Count) REPAINT row(s); cause=resize on $resized of them"
    if ([int]$total -eq 0 -and $resized -eq 0) {
        return New-SbVerdict $name 'PASS' ("$facts. The pane is in the first layout, so the canvas was never resized; " +
            'events_total counts every resize ARRIVAL, which a later pointer or click in the same drain cannot overwrite as it overwrites cause=') $repaints[-1]
    }
    return New-SbVerdict $name 'FAIL' ("$facts. A resize arrived on a run no hand touched: the pane now opens into an " +
        "already-laid-out canvas, which is W2-5's regression and not the canvas's (freeze stop 5). " +
        'A display-scale change writes SCALE CHANGED; rule that out first') $repaints[-1]
}

# ---------------------------------------------------------------------------
# Q6.D -- THE DOCK OPENED AND DREW EVERY TAB GROUP (#316's review, item 1)
# ---------------------------------------------------------------------------
#
# Under SB_DOCK the seven Q6 clauses are NOT RUN: the dock's tab groups replace
# the one pane they read. Until this clause NOTHING read the dock's own rows, so
# a refused dock -- `RUSTFAIL DOCK REFUSED`, a render thread that died on a
# missing entry point -- read 0 FAIL. This is the precondition for SB_DOCK
# becoming the default.
#
# PASS needs all of: a DOCK OPEN row (groups=N), one `PANE OPEN key=dock<i>`
# for every i < N, a DOCK DRAWN row with the same groups=N, and no failure row
# of the dock's own: `RUSTFAIL DOCK `, `RUSTFAIL PANE ` (a dock group's pane;
# the toolbar's say TOOLBAR) or the render thread dying. SB_DOCK is read as the
# shell reads it (whitespace is unset), and the shell reads it only on the pane
# scene, so a dock asked for anywhere else is a FAIL, never a quiet NOT RUN.

$SbDockName = 'Q6.D the dock opened and drew every tab group'

# The dock's rows have no single last one: DOCK DRAWN is written when the group
# FRAMES exist, and each group's PANE OPEN key=dock<i> follows it (measured live,
# 2026-10-11). Polled after the DOCK DRAWN wait, as `Test-SbMenuSettled` is.
function Test-SbDockSettled($Rows) {
    if ($null -ne (Select-SbRow $Rows "`tRUSTFAIL (?:DOCK (?!COLLAPSE )|PANE |render thread died)")) { return $true }
    $open = Select-SbRow $Rows (Get-SbRowPattern 'DOCK OPEN' ' name=')
    if ($null -eq $open) { return $true }
    $groups = Get-SbField $open 'groups'
    if ($groups -notmatch '^[0-9]+$' -or [int]$groups -lt 1) { return $true }
    foreach ($i in 0..([int]$groups - 1)) {
        if ($null -eq (Select-SbRow $Rows (Get-SbRowPattern 'PANE OPEN' " key=dock$i "))) { return $false }
    }
    return $true
}

function Get-SbDockVerdict($Rows, [string]$Scene, [string]$Dock) {
    $name = $SbDockName
    if ([string]::IsNullOrWhiteSpace($Dock)) {
        return New-SbVerdict $name 'NOT RUN' 'SB_DOCK is unset: no dock was asked for, and the one pane is Q6.1-Q6.3''s'
    }
    $Dock = $Dock.Trim()
    if ($Scene -ne $SbPaneScene) {
        return New-SbVerdict $name 'FAIL' "SB_DOCK='$Dock' was set on scene '$Scene', which opens no pane; the shell reads the knob only on '$SbPaneScene', so no dock could open"
    }
    # A refused SB_DOCK_COLLAPSE is Q6.DC's (the knob's), not a broken dock.
    $bad = Select-SbRow $Rows "`tRUSTFAIL (?:DOCK (?!COLLAPSE )|PANE |render thread died)"
    if ($null -ne $bad) {
        return New-SbVerdict $name 'FAIL' "SB_DOCK='$Dock': the shell reported a dock failure (the row)" $bad
    }
    $open = Select-SbRow $Rows (Get-SbRowPattern 'DOCK OPEN' ' name=')
    if ($null -eq $open) {
        return New-SbVerdict $name 'FAIL' "SB_DOCK='$Dock' and no DOCK OPEN row: the dock never opened, and the shell wrote no refusal saying why"
    }
    $groups = Get-SbField $open 'groups'
    if ($groups -notmatch '^[0-9]+$' -or [int]$groups -lt 1) {
        return New-SbVerdict $name 'FAIL' "DOCK OPEN carries groups=$groups; a dock is at least one group" $open
    }
    $n = [int]$groups
    $missing = @(0..($n - 1) | Where-Object { $null -eq (Select-SbRow $Rows (Get-SbRowPattern 'PANE OPEN' " key=dock$_ ")) } | ForEach-Object { "dock$_" })
    if ($missing.Count -gt 0) {
        return New-SbVerdict $name 'FAIL' "DOCK OPEN groups=$n, and no PANE OPEN row for $($missing -join ', '): a group with no pane" $open
    }
    $drawn = Select-SbRow $Rows (Get-SbRowPattern 'DOCK DRAWN' ' name=')
    if ($null -eq $drawn) {
        return New-SbVerdict $name 'FAIL' "DOCK OPEN groups=$n and every group's pane opened, but no DOCK DRAWN row: the UI never drew the dock" $open
    }
    $dg = Get-SbField $drawn 'groups'
    if ($dg -ne $groups) {
        return New-SbVerdict $name 'FAIL' "DOCK DRAWN groups=$dg against DOCK OPEN groups=$($n): the UI drew a partial dock" $drawn
    }
    return New-SbVerdict $name 'PASS' ("SB_DOCK='$Dock': DOCK OPEN groups=$n panels=$(Get-SbField $open 'panels'), a PANE OPEN for dock0-dock$($n - 1), " +
        "DOCK DRAWN groups=$dg tabs=$(Get-SbField $drawn 'tabs'), and no dock failure row") $drawn
}

# Q6.DC -- A DOCK GROUP COLLAPSES AND EXPANDS (the owner's note 3, 2026-10-11).
# SB_DOCK_COLLAPSE=<group key> makes the shell replay the group's chevron, through
# the method a click reaches: collapse, then expand. Each `DOCK GROUP` row READS
# the body's visibility after the toggle, so a chevron that hides nothing, or a
# group that will not come back, is a FAIL. Only the replay's rows (`via=synth`)
# are read; a person's chevron is not this run's evidence.
$SbDockCollapseName = 'Q6.DC a dock group collapsed and expanded, its body hidden then shown'

function Get-SbDockCollapseVerdict($Rows, [string]$Scene, [string]$Dock, [string]$Collapse) {
    $name = $SbDockCollapseName
    if ([string]::IsNullOrWhiteSpace($Collapse)) {
        return New-SbVerdict $name 'NOT RUN' 'SB_DOCK_COLLAPSE is unset: no group collapse was asked for'
    }
    $key = $Collapse.Trim()
    if ($Scene -ne $SbPaneScene -or [string]::IsNullOrWhiteSpace($Dock)) {
        return New-SbVerdict $name 'FAIL' "SB_DOCK_COLLAPSE='$key' needs a dock (SB_DOCK) under '$SbPaneScene'; this run is scene '$Scene' with SB_DOCK='$Dock', so there is no group to collapse"
    }
    $refused = Select-SbRow $Rows "`tRUSTFAIL DOCK COLLAPSE "
    if ($null -ne $refused) {
        return New-SbVerdict $name 'FAIL' "SB_DOCK_COLLAPSE='$key': the shell refused it (the row)" $refused
    }
    $down = Select-SbRow $Rows (Get-SbRowPattern 'DOCK GROUP' " key=$([regex]::Escape($key)) collapsed=true body=[a-z]+ via=synth")
    $up = Select-SbRow $Rows (Get-SbRowPattern 'DOCK GROUP' " key=$([regex]::Escape($key)) collapsed=false body=[a-z]+ via=synth")
    if ($null -eq $down) {
        return New-SbVerdict $name 'FAIL' "SB_DOCK_COLLAPSE='$key' and no replayed collapse row for $($key): the chevron was never driven"
    }
    if ((Get-SbField $down 'body') -ne 'hidden') {
        return New-SbVerdict $name 'FAIL' "the collapse of $key left its body $(Get-SbField $down 'body'): a chevron that hides nothing" $down
    }
    if ($null -eq $up) {
        return New-SbVerdict $name 'FAIL' "$key collapsed and no replayed expand row followed" $down
    }
    if ((Get-SbField $up 'body') -ne 'visible') {
        return New-SbVerdict $name 'FAIL' "the expand of $key left its body $(Get-SbField $up 'body'): a group that will not come back" $up
    }
    return New-SbVerdict $name 'PASS' "$($key): collapsed with its body hidden, then expanded with it visible, both read off the body after the toggle" $up
}

# R1-4b S6 (flask STATUS 829) -- THE EDGE DOCKS AS A PERSON'S SCREEN HOLDS THEM.
# The shell's EDGE RECTS row (the cell and the engine's canvas rect) and its
# EDGE DOCK DRAWN row (each edge's dock, group count and rect) are DIPs in the
# cell; -Uia maps an AutomationId to its UIA BoundingRectangle in PHYSICAL
# pixels (@{X;Y;W;H}), so every pixel is divided by -Scale (1.5 on this box).
# The cell's screen origin is taken from the first frame read (a Left column
# sits at the cell's left and top; a Bottom row's first share at its left), and
# CanvasStripScroll -- cut exactly as the surface is -- must then sit at the
# engine's canvas rect's x, y and width: the canvas is beside the docks, not
# under them. A frame is a Left dock's `edgeL<d>` or a Bottom group's
# `edgeB<d>g<i>`. Tolerance 1.5 DIP: a frame's one-DIP border, and rounding.
# A frame UIA reports offscreen is a FAIL (jas 842 Low 2).
#
# WHAT THIS CANNOT SEE (jas 842), named so a PASS never claims it:
#   * THE CANVAS'S HEIGHT, FROM UIA. The strip takes the cut's left, top and
#     right, never its bottom (ApplySurfaceMargins), and the surface has no UIA
#     peer (Q-flask-3, measured). So the height is read off the swap chain's
#     own size instead: -SurfacePx is Get-SbEdgeSurfacePx's reading (the last
#     resize REPAINT after the last draw, physical px) and -StripH the canvas
#     strip's height in DIPs (no CANVAS STRIP row means no strip was placed,
#     so 0); the surface must be canvas.W wide and canvas.H less the strip
#     tall, within the same 1.5 DIP. Without -SurfacePx a PASS with a Bottom dock says
#     `canvas HEIGHT NOT READ`.
#   * THE FIRST FRAME'S OWN X AND Y. They set the origin, so a frame drawn at a
#     wrong offset with the canvas shifted by the same amount still passes;
#     every OTHER position is read relative to it.
# Returns PASS(...), FAIL(<each mismatch>) or REFUSED: <why>; never a PASS on
# rows it cannot read or a run with no edge dock.
# jas 851: the surface size the canvas height is read off is ONE named row
# kind, taken only after the LAST `EDGE DOCK DRAWN`: the render thread's
# `RUSTOK REPAINT ... cause=resize ... surface=WxH`, which Canvas.cs writes after
# a drain that APPLIED a resize (cause=resize is set only when ApplyResize
# succeeds), with the swap chain's new size. Some twenty other row kinds carry
# `surface=` (PROBE's is a different quantity); none of them is read. Returns
# @{W;H} in physical px, or $null -- no draw, no such row after it, or a value
# that is not <int>x<int> -- which the judge reads as `canvas HEIGHT NOT READ`.
function Get-SbEdgeSurfacePx([string[]]$Rows) {
    $drawn = -1
    for ($i = 0; $i -lt $Rows.Count; $i++) { if ($Rows[$i] -cmatch "`tEDGE DOCK DRAWN ") { $drawn = $i } }
    if ($drawn -lt 0) { return $null }
    $hit = $null
    for ($i = $drawn + 1; $i -lt $Rows.Count; $i++) {
        if ($Rows[$i] -cmatch "`tRUSTOK REPAINT " -and $Rows[$i] -cmatch ' cause=resize ') { $hit = $Rows[$i] }
    }
    if ($null -eq $hit) { return $null }
    $v = Get-SbField $hit 'surface'
    if ($null -eq $v -or $v -notmatch '^(\d+)x(\d+)$') { return $null }
    return @{ W = [double]$Matches[1]; H = [double]$Matches[2] }
}

function Test-SbEdgeDockUia([string]$RectsRow, [string]$DrawnRow, [hashtable]$Uia, [double]$Scale,
                            [hashtable]$SurfacePx = $null, [double]$StripH = 0) {
    $inv = [System.Globalization.CultureInfo]::InvariantCulture
    function ConvertTo-SbRect4([string]$Text) {
        $p = $Text.Split(',')
        if ($p.Count -ne 4) { return $null }
        $v = @()
        foreach ($x in $p) { $d = 0.0; if (-not [double]::TryParse($x, [System.Globalization.NumberStyles]::Float, $inv, [ref]$d)) { return $null }; $v += $d }
        return @{ X = $v[0]; Y = $v[1]; W = $v[2]; H = $v[3] }
    }
    function Format-SbDip([double]$V) { return $V.ToString('0.##', $inv) }
    $cm = [regex]::Match($RectsRow, ' canvas=([^ ]+)')
    if (-not $RectsRow.Contains(' cell=') -or -not $cm.Success -or $null -eq (ConvertTo-SbRect4 $cm.Groups[1].Value)) {
        return 'REFUSED: the EDGE RECTS row has no cell and canvas'
    }
    $canvas = ConvertTo-SbRect4 $cm.Groups[1].Value
    $frames = New-Object System.Collections.Generic.List[object]
    $lm = [regex]::Match($DrawnRow, ' left=dock(\d+):(\d+)@([^ ]+)')
    $bm = [regex]::Match($DrawnRow, ' bottom=dock(\d+):(\d+)@([^ ]+)')
    $nLeft = 0; $nBottom = 0
    if ($lm.Success) {
        $r = ConvertTo-SbRect4 $lm.Groups[3].Value
        if ($null -eq $r) { return 'REFUSED: the EDGE DOCK DRAWN row''s left rect is unreadable' }
        $frames.Add(@{ Id = "edgeL$($lm.Groups[1].Value)"; Want = $r })
        $nLeft = 1
    }
    if ($bm.Success) {
        $r = ConvertTo-SbRect4 $bm.Groups[3].Value
        $n = [int]$bm.Groups[2].Value
        if ($null -eq $r -or $n -le 0) { return 'REFUSED: the EDGE DOCK DRAWN row''s bottom rect is unreadable' }
        for ($i = 0; $i -lt $n; $i++) {
            $frames.Add(@{ Id = "edgeB$($bm.Groups[1].Value)g$i"; Want = @{ X = $r.X + $i * $r.W / $n; Y = $r.Y; W = $r.W / $n; H = $r.H } })
        }
        $nBottom = $n
    }
    if ($frames.Count -eq 0) { return 'REFUSED: the EDGE DOCK DRAWN row names no edge dock' }
    $bad = New-Object System.Collections.Generic.List[string]
    $origin = $null
    $tol = 1.5
    foreach ($f in $frames) {
        if (-not $Uia.ContainsKey($f.Id)) { $bad.Add("$($f.Id) is not in the UIA read"); continue }
        $px = $Uia[$f.Id]
        if ($px.ContainsKey('Offscreen') -and $px.Offscreen) { $bad.Add("$($f.Id) is offscreen"); continue }
        if ($null -eq $origin) { $origin = @{ X = $px.X - $f.Want.X * $Scale; Y = $px.Y - $f.Want.Y * $Scale } }
        $got = @{ X = ($px.X - $origin.X) / $Scale; Y = ($px.Y - $origin.Y) / $Scale; W = $px.W / $Scale; H = $px.H / $Scale }
        foreach ($k in 'X', 'Y', 'W', 'H') {
            if ([math]::Abs($got[$k] - $f.Want[$k]) -gt $tol) {
                $bad.Add("$($f.Id) $($k.ToLowerInvariant())=$(Format-SbDip $got[$k]) want $(Format-SbDip $f.Want[$k])")
            }
        }
    }
    if ($null -ne $origin) {
        if (-not $Uia.ContainsKey('CanvasStripScroll')) { $bad.Add('CanvasStripScroll is not in the UIA read') }
        else {
            $s = $Uia['CanvasStripScroll']
            $got = @{ X = ($s.X - $origin.X) / $Scale; Y = ($s.Y - $origin.Y) / $Scale; W = $s.W / $Scale }
            foreach ($k in 'X', 'Y', 'W') {
                if ([math]::Abs($got[$k] - $canvas[$k]) -gt $tol) {
                    $bad.Add("CanvasStripScroll $($k.ToLowerInvariant())=$(Format-SbDip $got[$k]) want $(Format-SbDip $canvas[$k])")
                }
            }
        }
    }
    $height = if ($nBottom -gt 0) { '; canvas HEIGHT NOT READ' } else { '' }
    if ($null -ne $SurfacePx) {
        $sw = $SurfacePx.W / $Scale; $sh = $SurfacePx.H / $Scale; $wantH = $canvas.H - $StripH
        if ([math]::Abs($sw - $canvas.W) -gt $tol) { $bad.Add("surface w=$(Format-SbDip $sw) want $(Format-SbDip $canvas.W)") }
        if ([math]::Abs($sh - $wantH) -gt $tol) { $bad.Add("surface h=$(Format-SbDip $sh) want $(Format-SbDip $wantH)") }
        $height = "; canvas h=$(Format-SbDip $sh) from the surface"
    }
    if ($bad.Count -gt 0) { return "FAIL($($bad -join '; '))" }
    return "PASS(left=$nLeft frame bottom=$nBottom frames; canvas x/y/w beside them$height)"
}

# Q6.FL -- TWO GROUPS FLOAT, ONE MOVES AND IS RAISED, BOTH REDOCK (FP-6's
# scene; the floating-panels freeze, 2026-10-21 section 2). The shell replays
# SB_DOCK_FLOAT_TOUR=<key>,<key> through each gesture's own method and writes a
# STEP row before each op and a READ row of the engine's floating docks once
# that op's answer is placed. Each READ is judged against what its step must
# have done, so a verb the engine skipped, or applied to the other dock, FAILS.
$SbDockFloatTourName = 'Q6.FL two dock groups floated, one moved and was raised, and both redocked'
$SbDockFloatTourSteps = 6

# `at=[1@300,40z0;2@520,40z1]` as {id -> @{X; Y; Z}}; null when any entry is unreadable.
function ConvertFrom-SbFloatAt([string]$At) {
    if ($At -notmatch '^\[(.*)\]$') { return $null }
    $docks = @{}
    $body = $Matches[1]
    if ($body -eq '') { return $docks }
    foreach ($e in $body -split ';') {
        if ($e -notmatch '^(\d+)@(-?[0-9.]+),(-?[0-9.]+)z(-?\d+)$') { return $null }
        $docks[[int]$Matches[1]] = @{ X = [double]$Matches[2]; Y = [double]$Matches[3]; Z = [int]$Matches[4] }
    }
    return $docks
}

function Get-SbDockFloatTourVerdict($Rows, [string]$Scene, [string]$Dock, [string]$Tour) {
    $name = $SbDockFloatTourName
    if ([string]::IsNullOrWhiteSpace($Tour)) {
        return New-SbVerdict $name 'NOT RUN' 'SB_DOCK_FLOAT_TOUR is unset: no floating tour was asked for'
    }
    $knob = $Tour.Trim()
    if ($Scene -ne $SbPaneScene -or [string]::IsNullOrWhiteSpace($Dock)) {
        return New-SbVerdict $name 'FAIL' "SB_DOCK_FLOAT_TOUR='$knob' needs a dock (SB_DOCK) under '$SbPaneScene'; this run is scene '$Scene' with SB_DOCK='$Dock', so there is nothing to float"
    }
    $bad = Select-SbRow $Rows "`tRUSTFAIL (?:FLOAT TOUR |DOCK OP |FLOAT DOCK DRAW )"
    if ($null -ne $bad) {
        return New-SbVerdict $name 'FAIL' "SB_DOCK_FLOAT_TOUR='$knob': the shell or the engine refused a step (the row)" $bad
    }
    $reads = @{}
    foreach ($n in 1..$SbDockFloatTourSteps) {
        $step = Select-SbRow $Rows (Get-SbRowPattern 'FLOAT TOUR STEP' " n=$n .*via=synth")
        $read = Select-SbRow $Rows (Get-SbRowPattern 'FLOAT TOUR READ' " n=$n ")
        if ($null -eq $step -or $null -eq $read) {
            $why = if ($null -eq $step) { 'was never issued' } else { 'was issued and its answer was never placed' }
            return New-SbVerdict $name 'FAIL' "the tour stopped: step $n of $SbDockFloatTourSteps $why" $step
        }
        $at = ConvertFrom-SbFloatAt (Get-SbField $read 'at')
        if ($null -eq $at) {
            return New-SbVerdict $name 'FAIL' "step $n's READ carries an unreadable at= list" $read
        }
        if ((Get-SbField $read 'docks') -ne "$($at.Count)") {
            return New-SbVerdict $name 'FAIL' "step $n's READ says docks=$(Get-SbField $read 'docks') and lists $($at.Count)" $read
        }
        $reads[$n] = @{ Row = $read; At = $at }
    }
    # A move and a raise keep every key's panels, so they are drawn IN PLACE: a
    # whole-dock republish between their STEP and READ is the zip-in-list-order
    # defect (jas STATUS-flask 750; its mutant, run live, wrote one at step 4).
    $all = @($Rows)
    foreach ($n in 3, 4) {
        $s = -1; $r = -1
        for ($i = 0; $i -lt $all.Count; $i++) {
            if ($s -lt 0 -and $all[$i] -match (Get-SbRowPattern 'FLOAT TOUR STEP' " n=$n ")) { $s = $i }
            if ($s -ge 0 -and $all[$i] -match (Get-SbRowPattern 'FLOAT TOUR READ' " n=$n ")) { $r = $i; break }
        }
        if ($s -ge 0 -and $r -gt $s) {
            $re = @($all[($s + 1)..($r - 1)] | Where-Object { $_ -match (Get-SbRowPattern 'DOCK LAYOUT' ' name=') })
            if ($r -gt $s + 1 -and $re.Count -gt 0) {
                return New-SbVerdict $name 'FAIL' "step $n kept every key's panels and the shell republished the whole dock for it (a DOCK LAYOUT row between its STEP and READ): it should be drawn in place" $re[0]
            }
        }
    }
    # Step 1 floats one dock (A), step 2 a second (B).
    if ($reads[1].At.Count -ne 1) { return New-SbVerdict $name 'FAIL' "step 1's detach left $($reads[1].At.Count) floating dock(s), not 1" $reads[1].Row }
    $a = @($reads[1].At.Keys)[0]
    if ($reads[2].At.Count -ne 2 -or -not $reads[2].At.ContainsKey($a)) { return New-SbVerdict $name 'FAIL' "step 2's detach did not leave dock $a and one more floating" $reads[2].Row }
    $b = @($reads[2].At.Keys | Where-Object { $_ -ne $a })[0]
    # Step 3 moves A to (300, 260) and leaves B where step 2 put it.
    $r3 = $reads[3].At
    if ($r3.Count -ne 2 -or -not $r3.ContainsKey($a) -or $r3[$a].X -ne 300 -or $r3[$a].Y -ne 260) {
        return New-SbVerdict $name 'FAIL' "step 3 asked dock $a at (300, 260) and the engine placed it elsewhere" $reads[3].Row
    }
    if ($r3[$b].X -ne $reads[2].At[$b].X -or $r3[$b].Y -ne $reads[2].At[$b].Y) {
        return New-SbVerdict $name 'FAIL' "step 3 moved dock $b, which it did not name" $reads[3].Row
    }
    # Step 4 raises A over B.
    $r4 = $reads[4].At
    if ($r4.Count -ne 2 -or $r4[$a].Z -le $r4[$b].Z) {
        return New-SbVerdict $name 'FAIL' "step 4 raised dock $a and it is not above dock $($b)" $reads[4].Row
    }
    # Steps 5 and 6 redock A, then B.
    if ($reads[5].At.Count -ne 1 -or -not $reads[5].At.ContainsKey($b)) {
        return New-SbVerdict $name 'FAIL' "step 5 redocked dock $a and dock $b is not the one left floating" $reads[5].Row
    }
    if ($reads[6].At.Count -ne 0) {
        return New-SbVerdict $name 'FAIL' "step 6 redocked dock $b and $($reads[6].At.Count) dock(s) still float" $reads[6].Row
    }
    # Every group and tab the dock opened with is anchored again.
    $done = Select-SbRow $Rows (Get-SbRowPattern 'FLOAT TOUR DONE' ' steps=')
    $open = Select-SbRow $Rows (Get-SbRowPattern 'DOCK OPEN' ' name=')
    $drawn = Select-SbRow $Rows (Get-SbRowPattern 'DOCK DRAWN' ' name=')
    if ($null -eq $done) { return New-SbVerdict $name 'FAIL' 'every step read as asked, and no FLOAT TOUR DONE row followed' $reads[6].Row }
    $g0 = Get-SbField $open 'groups'; $t0 = Get-SbField $drawn 'tabs'
    $g1 = Get-SbField $done 'groups'; $t1 = Get-SbField $done 'tabs'
    if ($g1 -ne $g0 -or $t1 -ne $t0) {
        return New-SbVerdict $name 'FAIL' "redocked, the dock has groups=$g1 tabs=$t1 against the open's groups=$g0 tabs=$($t0): the tour lost part of the dock" $done
    }
    return New-SbVerdict $name 'PASS' ("SB_DOCK_FLOAT_TOUR='$knob': dock $a and dock $b floated, dock $a moved to (300, 260) and was raised " +
        "(z$($r4[$a].Z) over z$($r4[$b].Z)), both redocked, and the dock is whole again (groups=$g1 tabs=$t1)") $done
}

$SbPanelMenuName = 'Q6.PM a dock group''s panel menu was read and its item ran in the engine'

# Q6.PM: `SB_PANEL_MENU_SYNTH=<group>:<index>` reads the group's menu and runs
# that item through the same commands the button and the flyout send. PASS needs
# the synth READ for the group with items in it, then the synth RAN for that
# index with outcome=changed: an item the engine answered `Unchanged` moved
# nothing, and a menu that changes nothing is the owner's complaint, not a pass.
function Get-SbPanelMenuVerdict($Rows, [string]$Scene, [string]$Dock, [string]$Knob) {
    $name = $SbPanelMenuName
    if ([string]::IsNullOrWhiteSpace($Knob)) {
        return New-SbVerdict $name 'NOT RUN' 'SB_PANEL_MENU_SYNTH is unset: no panel menu was asked for'
    }
    $k = $Knob.Trim()
    if ($Scene -ne $SbPaneScene -or [string]::IsNullOrWhiteSpace($Dock)) {
        return New-SbVerdict $name 'FAIL' "SB_PANEL_MENU_SYNTH='$k' needs a dock (SB_DOCK) under '$SbPaneScene'; this run is scene '$Scene' with SB_DOCK='$Dock', so there is no group"
    }
    $refused = Select-SbRow $Rows "`tRUSTFAIL PANEL MENU "
    if ($null -ne $refused) {
        return New-SbVerdict $name 'FAIL' "SB_PANEL_MENU_SYNTH='$k': the shell refused it or the run failed (the row)" $refused
    }
    $at = $k.IndexOf(':')
    $group = if ($at -gt 0) { $k.Substring(0, $at).Trim() } else { $k }
    $index = if ($at -gt 0) { $k.Substring($at + 1).Trim() } else { '' }
    $g = [regex]::Escape($group)
    $read = Select-SbRow $Rows (Get-SbRowPattern 'PANEL MENU READ' " group=$g panel=[a-z_]+ via=synth ")
    if ($null -eq $read) {
        return New-SbVerdict $name 'FAIL' "SB_PANEL_MENU_SYNTH='$k' and no replayed menu read for $($group): the menu was never read"
    }
    $items = Get-SbField $read 'items'
    if ($items -notmatch '^[1-9][0-9]*$') {
        return New-SbVerdict $name 'FAIL' "the menu read for $group drew items=$($items): an empty menu" $read
    }
    $panel = Get-SbField $read 'panel'
    $tail = " group=$g panel=[a-z_]+ index=$([regex]::Escape($index)) via=synth "
    $ran = Select-SbRow $Rows (Get-SbRowPattern 'PANEL MENU RAN' $tail)
    $no = Select-SbRow $Rows (Get-SbRowPattern 'PANEL MENU REFUSED' $tail)
    if ($null -ne $no) {
        return New-SbVerdict $name 'FAIL' "the engine refused $panel's menu item $index (the row)" $no
    }
    if ($null -eq $ran) {
        return New-SbVerdict $name 'FAIL' "$group's menu was read ($items item(s)) and item $index never ran" $read
    }
    if ((Get-SbField $ran 'outcome') -ne 'changed') {
        # An item the core had ALREADY CHECKED (the current mode of a radio set)
        # moves nothing by design, so the run cannot test what Q6.PM asserts.
        # Measured live 2026-10-12: Color > HSB, the panel's default mode.
        $was = [regex]::Match($read, '\bchecked=\[([0-9,]*)\]').Groups[1].Value -split ','
        if ($was -contains $index) {
            return New-SbVerdict $name 'NOT RUN' "$panel's menu item $index was already checked (the READ row's checked=[$($was -join ',')]); choosing it moves nothing by design, so this run cannot test a switch. Name an unchecked item" $ran
        }
        return New-SbVerdict $name 'FAIL' "$panel's menu item $index ran and the engine answered $(Get-SbField $ran 'channel'): it moved nothing" $ran
    }
    return New-SbVerdict $name 'PASS' "$($group): $panel's menu read with $items item(s), and item index $index ran in the engine and moved state ($(Get-SbField $ran 'changed-rows') panel row(s) changed)" $ran
}

# ===========================================================================
# V1-V6 -- THE VALUE REPLAY, READ OFF ITS OWN ROWS (W2b-3)
# ===========================================================================
#
# ⛔ PURE FUNCTIONS OVER ROWS, FOR Q6's REASON: `verify_assertions.ps1` cannot
# be dot-sourced without a desktop, so a decision made there has no arm.
# `harness_selftest.ps1` drives every branch below with no app and no session.
#
# ⛔ AND THE SHELL DECIDES NONE OF IT. `Canvas.ApplyPanelValueSynth` commits,
# presses, and reads the plan after each step. Whether `abc` should be refused,
# whether the value should read the text and whether the press should flip
# anything are asked only here -- and every expectation is DERIVED from the
# knobs and the rows. None is typed.
#
# ⚠️ WHAT THE CLAUSES ASSUME ABOUT THE WIDGETS, stated because the knobs can
# name any: V2 assumes the commit widget refuses `abc` (a number or length
# input does; a text input does not), and V4/V5 assume the pressed toggle
# governs the commit widget's `disabled` (as `mwp_fill_color` governs
# `mwp_fill_tolerance`). The route (`sitting.ps1 -Scenes mw`) satisfies both,
# and the Rust arm `panel_behavior_the_value_replay_on_the_sittings_panel`
# proves it on every CI run. V3 does not know the widget's `min`/`max`, so a
# text the core clamps reads FAIL.

# ⛔ THE SHELL'S SPLIT, NOT A NEARBY ONE (`PanelWire.SplitCommitKnob`): the
# FIRST ':', ordinal; no ':' or a whitespace widget is $null; the text is kept
# verbatim. A harness that split at the LAST ':' would expect a text the shell
# never sent.
function Split-SbCommitKnob([string]$Knob) {
    if ([string]::IsNullOrEmpty($Knob)) { return $null }
    $colon = $Knob.IndexOf([char]':')
    if ($colon -lt 0) { return $null }
    $widget = $Knob.Substring(0, $colon)
    if ([string]::IsNullOrWhiteSpace($widget)) { return $null }
    return @{ Widget = $widget; Text = $Knob.Substring($colon + 1) }
}

# Either value knob set. Whitespace is unset: the shell's predicate.
function Test-SbValueAsked([string]$Commit, [string]$Press) {
    return (-not [string]::IsNullOrWhiteSpace($Commit)) -or (-not [string]::IsNullOrWhiteSpace($Press))
}

# Why these knobs cannot drive the replay, or '' when they can --
# `MainWindow.QueueValueSynth`'s rules, in its order (the scene is asked
# separately, by the caller).
function Get-SbValueKnobRefusal([string]$Commit, [string]$Press) {
    $commitAsked = -not [string]::IsNullOrWhiteSpace($Commit)
    $pressAsked = -not [string]::IsNullOrWhiteSpace($Press)
    if (-not $commitAsked -and -not $pressAsked) { return 'neither SB_PANEL_COMMIT nor SB_PANEL_PRESS is set' }
    if (-not $commitAsked) { return 'SB_PANEL_PRESS is set and SB_PANEL_COMMIT is not; the replay needs both' }
    if (-not $pressAsked) { return 'SB_PANEL_COMMIT is set and SB_PANEL_PRESS is not; the replay needs both' }
    if ($null -eq (Split-SbCommitKnob $Commit)) {
        return "SB_PANEL_COMMIT='$Commit' is not <widget>:<text> (no ':', or no widget before it)"
    }
    return ''
}

# ⭐ DOES A PANE REPLAY RUN ON THIS RUN, AND SO MOVE THE CORE'S MENU ANSWER?
# Q6's knob, or BOTH value knobs (one alone is refused, and nothing runs). Every
# replayed click that the core answers republishes the menu, so P4.4's rebuild
# count has no derivation on such a run and reads NOT RUN.
function Test-SbPaneReplayAsked([string]$Synth, [string]$Commit, [string]$Press, [string]$Toolbar = '', [string]$PanelMenu = '') {
    if (Test-SbSynthAsked $Synth) { return $true }
    # The toolbar pane's one-click knob (SB_TOOLBAR_SYNTH): its click republishes the menu too.
    if (-not [string]::IsNullOrWhiteSpace($Toolbar)) { return $true }
    # The panel-menu knob (SB_PANEL_MENU_SYNTH): its run republishes the menu too
    # (measured 2026-10-12: seq reached 3 where a plain dock run predicts 2).
    if (-not [string]::IsNullOrWhiteSpace($PanelMenu)) { return $true }
    return (-not [string]::IsNullOrWhiteSpace($Commit)) -and (-not [string]::IsNullOrWhiteSpace($Press))
}

# ⛔ WHICH TEXTS V3 CAN COMPARE BYTE FOR BYTE. The core parses a number input's
# text by the number grammar (WIDGET_EVENTS.md: `-?[0-9]+(\.[0-9]+)?`, the whole
# string, ASCII digits) and shows the NUMBER back in canonical form -- measured:
# the panel's `5.0` default reads `5`. So `040`, `5.0`, `1.50` and `-0` cannot
# read back as typed, and comparing them would test the harness, not the core.
# `\z`, never `$`: .NET's `$` also matches before a final newline.
function Test-SbCanonicalNumber([string]$Text) {
    $m = [regex]::Match($Text, '^(-?)([0-9]+)(?:\.([0-9]+))?\z')
    if (-not $m.Success) { return $false }
    $whole = $m.Groups[2].Value
    if ($whole.Length -gt 1 -and $whole[0] -eq [char]'0') { return $false }
    if ($m.Groups[3].Success) {
        $frac = $m.Groups[3].Value
        if ($frac[$frac.Length - 1] -eq [char]'0') { return $false }
    } elseif ($m.Groups[1].Value -eq '-' -and $whole -eq '0') {
        return $false
    }
    return $true
}

# How many DIFFERENT readings, ordinally. (`Sort-Object -Unique` ignores case.)
function Get-SbDistinctCount($Parts) {
    $set = New-Object 'System.Collections.Generic.HashSet[string]' ([System.StringComparer]::Ordinal)
    foreach ($p in @($Parts)) { [void]$set.Add([string]$p) }
    return $set.Count
}

# '' when a replay step's click row is a clean change on `$Widget`, else why not.
# A row the shell marked RUSTFAIL, a refusal (no outcome=), an Unchanged, and a
# delta that is not `0` are each not clean.
function Get-SbCleanChangeWhy([string]$Row, [string]$Widget) {
    $w = Get-SbField $Row 'widget'
    $facts = "widget=$w outcome=$(Get-SbField $Row 'outcome') delta-mismatch=$(Get-SbField $Row 'delta-mismatch') channel=$(Get-SbField $Row 'channel')"
    if ($w -cne $Widget) { return "$facts; the step was sent to '$Widget'" }
    if ((Test-SbRowFailed $Row) -or (Get-SbField $Row 'outcome') -cne 'changed' -or (Get-SbField $Row 'delta-mismatch') -cne '0') {
        return "$facts; a clean change is outcome=changed with delta-mismatch=0 on a row the shell did not mark RUSTFAIL"
    }
    return ''
}

# ⭐ THE WAIT A VALUE RUN OWES AFTER ITS COMPLETION ROW, for Q6's reason: the
# replay runs after the pane opens, which is after `app` reports.
# ⛔ IT ENDS ON THE DONE ROW OR ON THE REPLAY'S OWN REFUSAL OR THROW, AND ON
# NOTHING ELSE. A plan refusal or a click's red can arrive mid-replay, and a
# wait that ended there would snapshot the rows before the done row.
function Get-SbValueWaits([string]$Scene, [string]$Commit, [string]$Press) {
    $waits = @()
    if ($Scene -ne $SbPaneScene) { return $waits }
    if (-not (Test-SbValueAsked $Commit $Press)) { return $waits }
    $waits += @{
        Label    = 'the PANEL VALUE SYNTH DONE row'
        Patterns = @((Get-SbRowPattern 'PANEL VALUE SYNTH DONE' ' panel='), 'RUSTFAIL PANEL VALUE SYNTH ')
        Timeout  = 60
    }
    return $waits
}

# ⛔ SIX CLAUSES, AND EVERY PATH NAMES ALL SIX EXACTLY ONCE (the self-test's
# census). No key is `Count`: that would shadow the dictionary's own.
$SbValueNames = [ordered]@{
    Open    = 'V1 the pane opened on the panel SB_PANEL names, with every bound row placed'
    Bad     = 'V2 a commit of abc is refused BadValue and moves no reading'
    Commit  = 'V3 a commit of the knob''s text is a clean change and the value reads that text'
    Press   = 'V4 a press flips checked and the disabled it governs, and holds the value'
    Restore = 'V5 the same press again restores checked and disabled, and still holds the value'
    Done    = 'V6 the replay wrote one done row, naming its widgets, with every reading a value'
}

# V1-V6 as `New-SbVerdict` objects, in the order of `$SbValueNames`. `$Scene`
# is the run's scene; `$Commit`, `$Press` and `$Panel` are the knobs
# SB_PANEL_COMMIT, SB_PANEL_PRESS and SB_PANEL.
function Get-SbValueVerdicts($Rows, [string]$Scene, [string]$Commit, [string]$Press, [string]$Panel = '') {
    $n = $SbValueNames
    $out = New-Object System.Collections.Generic.List[object]
    $panelAsked = -not [string]::IsNullOrWhiteSpace($Panel)
    $valueAsked = Test-SbValueAsked $Commit $Press
    $rest = @('Commit', 'Press', 'Restore', 'Done')

    if ($Scene -ne $SbPaneScene) {
        $why = "this run is scene '$Scene'; only '$SbPaneScene' opens the pane"
        if ($panelAsked) {
            # ⛔ A FAILURE, NEVER A QUIET NOT RUN: the run chose a panel that
            # its scene cannot open.
            $ref = Select-SbRow $Rows 'RUSTFAIL PANEL FIRST REFUSED '
            $tail = if ($null -eq $ref) { 'and the shell wrote NO refusal saying so' } else { 'and the shell refused it by name' }
            $out.Add((New-SbVerdict $n.Open 'FAIL' "SB_PANEL='$Panel' was set on scene '$Scene', which opens no pane -- $tail" $ref))
        } else {
            $out.Add((New-SbVerdict $n.Open 'NOT RUN' $why))
        }
        if ($valueAsked) {
            $ref = Select-SbRow $Rows 'RUSTFAIL PANEL VALUE SYNTH '
            $tail = if ($null -eq $ref) { 'and the shell wrote NO refusal saying so' } else { 'and the shell refused it by name' }
            $out.Add((New-SbVerdict $n.Bad 'FAIL' "SB_PANEL_COMMIT='$Commit' SB_PANEL_PRESS='$Press' were set on scene '$Scene', which opens no pane, so no replay could run -- $tail" $ref))
            foreach ($k in $rest) { $out.Add((New-SbVerdict $n[$k] 'NOT RUN' 'no replay can run on this scene; V2 quotes why' $ref)) }
        } else {
            $out.Add((New-SbVerdict $n.Bad 'NOT RUN' $why))
            foreach ($k in $rest) { $out.Add((New-SbVerdict $n[$k] 'NOT RUN' $why)) }
        }
        return $out.ToArray()
    }

    # ---- V1: the open ------------------------------------------------------
    # ⛔ THE APP'S OPEN, BY `via=`: a person's choice in the selector is not it.
    $open = Select-SbRow $Rows ((Get-SbRowPattern 'PANEL OPEN' ' panel=') + '\S+ via=app(?:\s|$)')
    $openPanel = $null
    if ($null -ne $open) { $openPanel = Get-SbField $open 'panel' }
    if (-not $panelAsked -and -not $valueAsked) {
        $out.Add((New-SbVerdict $n.Open 'NOT RUN' 'SB_PANEL, SB_PANEL_COMMIT and SB_PANEL_PRESS are unset: this run chose no panel and replayed no value (sitting.ps1 -Scenes mw does)' $open))
    } elseif ($null -eq $open) {
        $planRefusal = Select-SbRow $Rows 'RUSTFAIL PANEL REFUSED '
        $why = 'no PANEL OPEN via=app row: the pane never opened'
        if ($null -ne $planRefusal) { $why = "the core refused the plan for panel=$(Get-SbField $planRefusal 'panel'), so no pane opened" }
        $out.Add((New-SbVerdict $n.Open 'FAIL' $why $planRefusal))
    } else {
        $lv = Get-SbField $open 'leaves'
        $uj = Get-SbField $open 'unjoined'
        $reading = "panel=$openPanel via=app leaves=$lv unjoined=$uj plan=$(Get-SbField $open 'plan')"
        $want = "SB_PANEL='$Panel'"
        if (-not $panelAsked) { $want = 'SB_PANEL is unset, so the panel the shell opens by default' }
        if ($panelAsked -and $openPanel -cne $Panel) {
            $out.Add((New-SbVerdict $n.Open 'FAIL' "$reading; the app opened another panel than $want (ids compare ordinally)" $open))
        } elseif ($lv -notmatch '^[0-9]+\z' -or [long]$lv -lt 1 -or $uj -cne '0') {
            $out.Add((New-SbVerdict $n.Open 'FAIL' "$reading; a healthy open carries at least one leaf and unjoined=0 (a bound row the layout never placed is a core defect)" $open))
        } else {
            $out.Add((New-SbVerdict $n.Open 'PASS' "$reading; $want" $open))
        }
    }

    # ---- the replay --------------------------------------------------------
    if (-not $valueAsked) {
        $why = 'SB_PANEL_COMMIT and SB_PANEL_PRESS are unset: this run replayed no value (sitting.ps1 -Scenes mw does)'
        $out.Add((New-SbVerdict $n.Bad 'NOT RUN' $why))
        foreach ($k in $rest) { $out.Add((New-SbVerdict $n[$k] 'NOT RUN' $why)) }
        return $out.ToArray()
    }
    Add-SbValueReplayVerdicts $out $Rows $Commit $Press $Panel $panelAsked $openPanel
    return $out.ToArray()
}

# V2-V6, appended to `$Out` (always five).
function Add-SbValueReplayVerdicts($Out, $Rows, [string]$Commit, [string]$Press, [string]$Panel,
                                   [bool]$PanelAsked, $OpenPanel) {
    $n = $SbValueNames
    $rest = @('Commit', 'Press', 'Restore', 'Done')

    # ⛔ THE KNOBS ARE JUDGED BY THE SHELL'S RULES, NOT BY WHAT THE SHELL WROTE:
    # a pair it must refuse is a FAIL even beside a done row.
    $knobWhy = Get-SbValueKnobRefusal $Commit $Press
    $refused = Select-SbRow $Rows 'RUSTFAIL PANEL VALUE SYNTH '
    if ($knobWhy -ne '') {
        $tail = if ($null -eq $refused) { 'and the shell wrote NO refusal saying so' } else { 'and the shell refused it by name' }
        $Out.Add((New-SbVerdict $n.Bad 'FAIL' "the value knobs cannot drive a replay ($knobWhy) -- $tail" $refused))
        foreach ($k in $rest) { $Out.Add((New-SbVerdict $n[$k] 'NOT RUN' 'the replay could not run; V2 quotes why' $refused)) }
        return
    }
    if ($null -ne $refused) {
        $Out.Add((New-SbVerdict $n.Bad 'FAIL' "the shell refused or abandoned the replay it was asked for (SB_PANEL_COMMIT='$Commit' SB_PANEL_PRESS='$Press')" $refused))
        foreach ($k in $rest) { $Out.Add((New-SbVerdict $n[$k] 'NOT RUN' 'the replay did not finish; V2 quotes why' $refused)) }
        return
    }
    $split = Split-SbCommitKnob $Commit
    $commitWidget = $split.Widget
    $text = $split.Text
    $four = @('Bad', 'Commit', 'Press', 'Restore')

    # ---- V6 first, because V2-V5 read what it certifies --------------------
    $doneRows = @(Select-SbRows $Rows (Get-SbRowPattern 'PANEL VALUE SYNTH DONE' ' panel='))
    if ($doneRows.Count -ne 1) {
        $why = "$($doneRows.Count) PANEL VALUE SYNTH DONE rows; one replay writes one, so its readings cannot be told apart"
        $last = $null
        if ($doneRows.Count -eq 0) {
            $why = "no PANEL VALUE SYNTH DONE row: the replay of SB_PANEL_COMMIT='$Commit' SB_PANEL_PRESS='$Press' did not finish inside the wait"
        } else {
            $last = $doneRows[$doneRows.Count - 1]
        }
        foreach ($k in $four) { $Out.Add((New-SbVerdict $n[$k] 'NOT RUN' 'there is no single done row to read; V6 quotes why' $last)) }
        $Out.Add((New-SbVerdict $n.Done 'FAIL' $why $last))
        return
    }
    $done = $doneRows[0]
    $fields = [ordered]@{}
    foreach ($name in @('value', 'disabled', 'checked')) { $fields[$name] = Get-SbSlashField $done $name 5 }
    $problems = @()
    foreach ($name in $fields.Keys) {
        $f = $fields[$name]
        if (-not $f.Ok) { $problems += $f.Reason; continue }
        $sentinels = @($f.Parts | Where-Object { $_ -ceq 'ABSENT' -or $_ -ceq 'UNREADABLE' })
        if ($sentinels.Count -gt 0) { $problems += "$name=$($f.Raw) holds $($sentinels.Count) reading(s) that are not values" }
    }
    $doneCommit = Get-SbField $done 'commit'
    $donePress = Get-SbField $done 'press'
    $donePanel = Get-SbField $done 'panel'
    if ($doneCommit -cne $commitWidget) { $problems += "commit=$doneCommit, and SB_PANEL_COMMIT names '$commitWidget'" }
    if ($donePress -cne $Press) { $problems += "press=$donePress, and SB_PANEL_PRESS is '$Press'" }
    # The panel: SB_PANEL when it is set, else the one the app opened.
    $wantPanel = $null
    $wantWhat = ''
    if ($PanelAsked) {
        $wantPanel = $Panel
        $wantWhat = 'SB_PANEL is'
    } elseif ($null -ne $OpenPanel) {
        $wantPanel = $OpenPanel
        $wantWhat = 'the app opened'
    }
    if ($null -ne $wantPanel -and $donePanel -cne $wantPanel) { $problems += "panel=$donePanel, and $wantWhat '$wantPanel'" }
    if ($problems.Count -gt 0) {
        foreach ($k in $four) { $Out.Add((New-SbVerdict $n[$k] 'NOT RUN' 'the done row cannot be read as this replay''s readings; V6 quotes why' $done)) }
        $Out.Add((New-SbVerdict $n.Done 'FAIL' ($problems -join '; ') $done))
        return
    }

    # r[0..4] = the readings at open, after abc, after the commit, after the
    # press, after the press again.
    $v = @($fields['value'].Parts)
    $d = @($fields['disabled'].Parts)
    $c = @($fields['checked'].Parts)
    $values = "value=$($fields['value'].Raw) disabled=$($fields['disabled'].Raw) checked=$($fields['checked'].Raw)"

    # ⛔ THE ANTI-VACUITY READINGS. An "unchanged" clause is an EQUALITY, and an
    # instrument that returns a constant satisfies every equality there is, so
    # each instrument must have read two distinct values somewhere in the run.
    $dead = @()
    foreach ($name in $fields.Keys) {
        $count = Get-SbDistinctCount $fields[$name].Parts
        if ($count -lt 2) { $dead += "$name read $count distinct value(s) across the five readings" }
    }
    $liveWhy = ''
    if ($dead.Count -gt 0) { $liveWhy = ($dead -join '; ') + ', so an equality over it proves nothing' }

    # ---- V2: abc is refused, and nothing moves ------------------------------
    $bad = Select-SbSynthClick $Rows 'synth:bad'
    if ($null -eq $bad) {
        $Out.Add((New-SbVerdict $n.Bad 'FAIL' 'the replay finished and no row carries via=synth:bad' $done))
    } elseif ((Get-SbField $bad 'widget') -cne $commitWidget) {
        $Out.Add((New-SbVerdict $n.Bad 'FAIL' "the synth:bad row names widget=$(Get-SbField $bad 'widget'), and the commit was sent to '$commitWidget'" $bad))
    } elseif ($bad -notmatch 'PANEL CLICK REFUSED ' -or (Get-SbChannelClass $bad) -cne 'BadValue') {
        $Out.Add((New-SbVerdict $n.Bad 'FAIL' "abc is outside the number grammar, so the core must refuse it as BadValue; it answered outcome=$(Get-SbField $bad 'outcome') channel=$(Get-SbField $bad 'channel')" $bad))
    } elseif ($liveWhy -ne '') {
        $Out.Add((New-SbVerdict $n.Bad 'NOT RUN' $liveWhy $bad))
    } elseif ($v[1] -ceq $v[0] -and $d[1] -ceq $d[0] -and $c[1] -ceq $c[0]) {
        $Out.Add((New-SbVerdict $n.Bad 'PASS' "refused BadValue, and value=$($v[0])/$($v[1]) disabled=$($d[0])/$($d[1]) checked=$($c[0])/$($c[1]) are unchanged across it" $bad))
    } else {
        $Out.Add((New-SbVerdict $n.Bad 'FAIL' "refused BadValue, and yet value=$($v[0])/$($v[1]) disabled=$($d[0])/$($d[1]) checked=$($c[0])/$($c[1]) moved across it" $bad))
    }

    # ---- V3: the commit reads back as the text ------------------------------
    $cm = Select-SbSynthClick $Rows 'synth:commit'
    $cmWhy = ''
    if ($null -ne $cm) { $cmWhy = Get-SbCleanChangeWhy $cm $commitWidget }
    if ($v[0] -ceq $text) {
        $Out.Add((New-SbVerdict $n.Commit 'NOT RUN' "value=$($v[0]) at open already equals the knob's text '$text', so the commit could not be seen" $cm))
    } elseif (-not (Test-SbCanonicalNumber $text)) {
        $Out.Add((New-SbVerdict $n.Commit 'NOT RUN' "the knob's text '$text' is not a canonical number (the grammar -?[0-9]+(.[0-9]+)? with no leading zero, no trailing zero after the point, and not -0), so the core cannot read it back byte for byte" $cm))
    } elseif ($null -eq $cm) {
        $Out.Add((New-SbVerdict $n.Commit 'FAIL' 'the replay finished and no row carries via=synth:commit' $done))
    } elseif ($cmWhy -ne '') {
        $Out.Add((New-SbVerdict $n.Commit 'FAIL' "the commit was not a clean change: $cmWhy" $cm))
    } elseif ($v[2] -ceq $text) {
        $Out.Add((New-SbVerdict $n.Commit 'PASS' "value=$($v[0]) -> $($v[2]), the knob's text byte for byte; a clean change with delta-mismatch=0" $cm))
    } else {
        $Out.Add((New-SbVerdict $n.Commit 'FAIL' "value=$($v[0]) -> $($v[2]), and the knob's text is '$text'" $cm))
    }

    # ---- V4: the press flips checked and disabled, and holds the value -----
    $pr = Select-SbSynthClick $Rows 'synth:press'
    $prWhy = ''
    if ($null -ne $pr) { $prWhy = Get-SbCleanChangeWhy $pr $Press }
    if ($null -eq $pr) {
        $Out.Add((New-SbVerdict $n.Press 'FAIL' 'the replay finished and no row carries via=synth:press' $done))
    } elseif ($prWhy -ne '') {
        $Out.Add((New-SbVerdict $n.Press 'FAIL' "the press was not a clean change: $prWhy" $pr))
    } elseif ($c[3] -ceq $c[2]) {
        $Out.Add((New-SbVerdict $n.Press 'FAIL' "checked=$($c[2]) -> $($c[3]): the press did not flip the toggle" $pr))
    } elseif ($d[3] -ceq $d[2]) {
        $Out.Add((New-SbVerdict $n.Press 'FAIL' "checked=$($c[2]) -> $($c[3]) and disabled=$($d[2]) -> $($d[3]): the press flipped the toggle and not the disabled it governs" $pr))
    } elseif ($liveWhy -ne '') {
        $Out.Add((New-SbVerdict $n.Press 'NOT RUN' "checked and disabled flipped; the value half is an equality, and $liveWhy" $pr))
    } elseif ($v[3] -cne $v[2]) {
        $Out.Add((New-SbVerdict $n.Press 'FAIL' "checked=$($c[2]) -> $($c[3]) disabled=$($d[2]) -> $($d[3]), and value=$($v[2]) -> $($v[3]): the press moved the value" $pr))
    } else {
        $Out.Add((New-SbVerdict $n.Press 'PASS' "checked=$($c[2]) -> $($c[3]) and disabled=$($d[2]) -> $($d[3]) flipped, and value held at $($v[3])" $pr))
    }

    # ---- V5: the second press restores both, and still holds the value -----
    $pa = Select-SbSynthClick $Rows 'synth:press-again'
    $paWhy = ''
    if ($null -ne $pa) { $paWhy = Get-SbCleanChangeWhy $pa $Press }
    $three = "checked=$($c[2])/$($c[3])/$($c[4]) disabled=$($d[2])/$($d[3])/$($d[4]) value=$($v[2])/$($v[3])/$($v[4])"
    if ($null -eq $pa) {
        $Out.Add((New-SbVerdict $n.Restore 'FAIL' 'the replay finished and no row carries via=synth:press-again' $done))
    } elseif ($paWhy -ne '') {
        $Out.Add((New-SbVerdict $n.Restore 'FAIL' "the second press was not a clean change: $paWhy" $pa))
    } elseif ($liveWhy -ne '') {
        $Out.Add((New-SbVerdict $n.Restore 'NOT RUN' $liveWhy $pa))
    } elseif ($c[4] -ceq $c[2] -and $d[4] -ceq $d[2] -and $v[4] -ceq $v[2]) {
        $Out.Add((New-SbVerdict $n.Restore 'PASS' "$three (after the commit / the press / the press again): checked and disabled are back and the value held" $pa))
    } else {
        $Out.Add((New-SbVerdict $n.Restore 'FAIL' "$three (after the commit / the press / the press again): the second press must restore checked and disabled and hold the value" $pa))
    }

    # ---- V6 ------------------------------------------------------------------
    $Out.Add((New-SbVerdict $n.Done 'PASS' "one done row for commit=$doneCommit press=$donePress panel=$donePanel; $values, every reading a value" $done))
}

# ---------------------------------------------------------------------------
# #323's open half: the RENDERED tree's STATE against the plan's, read from
# the SAME selection. -Plan is the core's plan bytes as the shell drew them
# (SB_PLAN_OUT); -Uia is uia_tree.ps1's dump of the live window. The rule is
# the shell's own, stated once here so the comparison does not ask the shell:
#
#   visible  = (bind.visible ?? visible) != "false"   -> the id is on the tree
#   hidden                                             -> absent, or offscreen
#   enabled  = bind.disabled != "true"                 -> UIA IsEnabled
#
# A visible leaf may be OFFSCREEN (scrolled out of the pane), so on-screen is
# not asserted for it. Returns { Compared; Mismatches; Verdict }.
#
# ⛔ A FAILED READ OR AN EMPTY PLAN IS A REFUSAL, never `mismatches=0`: an
# empty side agrees with everything, which is a vacuous green.
# ---------------------------------------------------------------------------
# Whose plan is in the SB_PLAN_OUT file? It is the LAST `PLAN OUT` row's panel
# ('' when none wrote). Without SB_PANEL every pane overwrites the one file and the
# newest wins; with it, only that panel's pane writes (flask STATUS 727).
# Anchored at the row's start so `RUSTFAIL PLAN OUT` (a failed write) never counts.
function Get-SbPlanOutOwner($Rows) {
    $owner = ''
    foreach ($r in @($Rows)) {
        $m = [regex]::Match("$r", '(?:^|\t)PLAN OUT panel=(\S+)')
        if ($m.Success) { $owner = $m.Groups[1].Value }
    }
    return $owner
}

# O97 read=tree, step 1: a CENSUS of what each plan kind renders as -- the
# plan leaf's `type` (the widget kind) joined by id, copy by copy, to the UIA
# row's `type` (the ControlType). A visible leaf with no rendered copy reads
# ABSENT; a hidden leaf is left out (its absence is correct). Returns
# "kind->Type:n ..." sorted, or "REFUSED: <why>". No expected map lives here:
# the map is measured on the box over every panel, then frozen from that.
function Get-SbRenderedKinds([string]$Plan, [string]$Uia) {
    try { $p = $Plan | ConvertFrom-Json } catch { return 'REFUSED: the plan does not parse' }
    try { $u = $Uia | ConvertFrom-Json } catch { return 'REFUSED: the uia dump does not parse' }
    if ($null -ne $u.error -and "$($u.error)" -ne '') { return "REFUSED: uia error: $($u.error)" }
    $leaves = @($p.leaves | Where-Object { $null -ne $_ -and "$($_.id)" -ne '' })
    if ($leaves.Count -eq 0) { return 'REFUSED: the plan has no addressable leaf' }
    $rendered = @{}
    foreach ($r in @($u.rows)) {
        if ($null -eq $r) { continue }
        if (-not $rendered.ContainsKey("$($r.id)")) { $rendered["$($r.id)"] = New-Object System.Collections.ArrayList }
        [void]$rendered["$($r.id)"].Add($r)
    }
    $seen = @{}
    $count = @{}
    foreach ($leaf in $leaves) {
        $id = "$($leaf.id)"
        $vis = $leaf.values.'bind.visible'
        if ($null -eq $vis) { $vis = $leaf.values.visible }
        $i = if ($seen.ContainsKey($id)) { $seen[$id] } else { 0 }
        $seen[$id] = $i + 1
        if ("$vis" -eq 'false') { continue }
        $rows = $rendered[$id]
        $type = if ($null -ne $rows -and $i -lt $rows.Count) { "$($rows[$i].type)" } else { 'ABSENT' }
        $key = "$($leaf.type)->$type"
        $count[$key] = 1 + $(if ($count.ContainsKey($key)) { $count[$key] } else { 0 })
    }
    return (@($count.Keys | Sort-Object | ForEach-Object { "${_}:$($count[$_])" }) -join ' ')
}

# O97 read=tree, step 2: a KINDS census judged against the measured map
# (e2e_baselines/uia_kinds.json: `allowed` kind -> ControlTypes, `known` the
# ledgered bad pairs). Returns PASS(...), FAIL(new: ...) or NOT RUN(...).
# One-way by design: one panel's census cannot show a known pair is fixed.
function Test-SbRenderedKinds([string]$Census, $Map) {
    if ($Census -like 'REFUSED*') { return "NOT RUN($Census)" }
    if ([string]::IsNullOrWhiteSpace($Census)) { return 'NOT RUN(empty census)' }
    if ($null -eq $Map) { return "NOT RUN(no map; census: $Census)" }
    $known = @($Map.known | ForEach-Object { "$_" })
    $new = New-Object System.Collections.Generic.List[string]
    $seenKnown = New-Object System.Collections.Generic.List[string]
    $pairs = 0
    foreach ($tok in ($Census -split '\s+')) {
        if ($tok -eq '') { continue }
        if ($tok -notmatch '^([a-z_]+)->([A-Za-z]+):(\d+)$') { return "NOT RUN(unreadable census token '$tok')" }
        $kind = $Matches[1]; $type = $Matches[2]
        $pairs++
        $ok = @($Map.allowed.$kind | ForEach-Object { "$_" })
        if ($ok -ccontains $type) { continue }
        if ($known -ccontains "$kind->$type") { $seenKnown.Add("$kind->$type"); continue }
        $new.Add($tok)
    }
    if ($new.Count -gt 0) { return 'FAIL(new: ' + ($new -join ' ') + ')' }
    $k = if ($seenKnown.Count -gt 0) { $seenKnown -join ' ' } else { 'none' }
    return "PASS(pairs=$pairs; known: $k)"
}

function Compare-SbRenderedTree([string]$Plan, [string]$Uia) {
    $refuse = { param($why) [pscustomobject]@{ Compared = 0; Mismatches = @(); Verdict = "REFUSED: $why" } }
    try { $p = $Plan | ConvertFrom-Json } catch { return (& $refuse 'the plan does not parse') }
    try { $u = $Uia | ConvertFrom-Json } catch { return (& $refuse 'the uia dump does not parse') }
    if ($null -ne $u.error -and "$($u.error)" -ne '') { return (& $refuse "uia error: $($u.error)") }

    $leaves = @($p.leaves | Where-Object { $null -ne $_ -and "$($_.id)" -ne '' })
    if ($leaves.Count -eq 0) { return (& $refuse 'the plan has no addressable leaf') }
    # A hit surface is a rendered element the plan names too: the shell draws one,
    # carrying the entry's id, for every `chrome` or `containers` entry whose
    # `events` is non-empty, unless it lies under a `hidden` path
    # (PanelWire.HitBoxes, jas section 612; Layers' select square, flask STATUS 728).
    $hiddenPaths = @($p.hidden | Where-Object { $null -ne $_ } | ForEach-Object { ,@($_ | ForEach-Object { [long]$_ }) })
    $underHidden = { param($path)
        $pp = @($path | ForEach-Object { [long]$_ })
        foreach ($h in $hiddenPaths) {
            if ($h.Count -le $pp.Count -and (@(0..($h.Count - 1) | Where-Object { $h[$_] -ne $pp[$_] }).Count -eq 0)) { return $true }
        }
        return $false
    }
    $surfaces = @(@($p.chrome) + @($p.containers) | Where-Object {
        $null -ne $_ -and "$($_.id)" -ne '' -and @($_.events | Where-Object { "$_" -ne '' }).Count -gt 0 -and -not (& $underHidden $_.path) })
    $leaves = @($leaves + $surfaces)
    # A number or length field with `options` has the button of its list beside it
    # (PaneView.BuildOptionList, id `<field>_list`), seen and enabled as the field is.
    $lists = @($leaves | Where-Object { @('number_input', 'length_input') -ccontains "$($_.type)" -and @($_.options | Where-Object { $null -ne $_ }).Count -gt 0 } |
        ForEach-Object { [pscustomobject]@{ id = "$($_.id)_list"; values = $_.values } })
    $leaves = @($leaves + $lists)

    $rendered = @{}
    foreach ($r in @($u.rows)) {
        if ($null -eq $r) { continue }
        if (-not $rendered.ContainsKey($r.id)) { $rendered[$r.id] = New-Object System.Collections.ArrayList }
        [void]$rendered[$r.id].Add($r)
    }

    # An id may repeat IN THE PLAN (a repeater's rows: concepts_panel_content
    # carries `concept_name` four times), so the unit is the id's LIST of
    # leaves. Equal counts pair in order (plan leaf order == tree order); a
    # count that differs is named once and not paired, since pairing would guess.
    $miss = New-Object System.Collections.Generic.List[string]
    $planIds = [ordered]@{}
    foreach ($leaf in $leaves) {
        $id = "$($leaf.id)"
        if (-not $planIds.Contains($id)) { $planIds[$id] = New-Object System.Collections.ArrayList }
        [void]$planIds[$id].Add($leaf)
    }
    foreach ($id in $planIds.Keys) {
        $planned = $planIds[$id]
        $rows = $rendered[$id]
        $n = if ($null -eq $rows) { 0 } else { $rows.Count }
        if ($n -gt 0 -and $n -ne $planned.Count) {
            $miss.Add("$id count: plan=$($planned.Count) rendered=$n")
            continue
        }
        for ($i = 0; $i -lt $planned.Count; $i++) {
            $v = $planned[$i].values
            $vis = $v.'bind.visible'
            if ($null -eq $vis) { $vis = $v.visible }
            $visible = "$vis" -ne 'false'
            $enabled = "$($v.'bind.disabled')" -ne 'true'
            $name = if ($planned.Count -gt 1) { "$id[$i]" } else { $id }
            if ($n -eq 0) {
                if ($visible) { $miss.Add("$name visible: plan=true rendered=ABSENT") }
                continue
            }
            $row = $rows[$i]
            if (-not $visible) {
                if (-not [bool]$row.offscreen) { $miss.Add("$name visible: plan=false rendered=true") }
                continue
            }
            if ([bool]$row.enabled -ne $enabled) {
                $miss.Add(("$name enabled: plan={0} rendered={1}" -f "$enabled".ToLower(), "$([bool]$row.enabled)".ToLower()))
            }
        }
    }
    foreach ($id in ($rendered.Keys | Sort-Object)) {
        if (-not $planIds.Contains($id)) { $miss.Add("$id extra: plan=ABSENT rendered=present") }
    }
    [pscustomobject]@{
        Compared   = $leaves.Count
        Mismatches = @($miss)
        Verdict    = "compared=$($leaves.Count) mismatches=$($miss.Count)"
    }
}

# uia_tree.ps1's walk stops at the first element carrying an AutomationId (a plan
# widget is a leaf). Since e347004b (10-17) the panel's HOST carries the panel
# content id, so the hand finds a widget inside its panel; the walk read that host
# as the panel's only leaf and every planned widget as ABSENT (flask STATUS 727).
# So the walk passes THROUGH an element with no AutomationId and through exactly
# the one id the caller names (-Through), never through an id by its shape.
function Test-SbUiaWalkThrough([string]$AutomationId, [string]$Through) {
    return ([string]::IsNullOrEmpty($AutomationId) -or ($Through -ne '' -and $AutomationId -ceq $Through))
}

# ---------------------------------------------------------------------------
# THE KEY TABLE (§333 node 6; the arrows for jas #627's nudge): a key step's
# name -> { Vk; Extended }, or $null for a name with no virtual key. ONE table,
# read by Read-SbInputScript (which refuses a $null name) and by send_hand.ps1
# (which injects by it), so the reader never admits a key the injector cannot
# send. Names are CASE-EXACT, as the key corpus writes them. The arrows are
# EXTENDED keys: sent without KEYEVENTF_EXTENDEDKEY, Shift+arrow arrives as
# the numeric keypad's arrow and the shift is released under it.
# ---------------------------------------------------------------------------
function Get-SbKeyVk([string]$Name) {
    $named = @{
        'Delete' = 0x2E; 'Backspace' = 0x08; 'Enter' = 0x0D; 'Escape' = 0x1B; 'Tab' = 0x09
        'ArrowLeft' = 0x25; 'ArrowUp' = 0x26; 'ArrowRight' = 0x27; 'ArrowDown' = 0x28
    }
    foreach ($k in $named.Keys) {
        if ($Name -ceq $k) { return [pscustomobject]@{ Vk = [byte]$named[$k]; Extended = $k.StartsWith('Arrow') } }
    }
    if ($Name -cmatch '^[A-Za-z0-9]$') { return [pscustomobject]@{ Vk = [byte][char]$Name.ToUpperInvariant(); Extended = $false } }
    return $null
}

# ---------------------------------------------------------------------------
# docs/TESTING.md section 6: an INPUT SCRIPT, mapped onto what send_hand.ps1
# can deliver EXACTLY -- one press, k post-press moves at i/k of the
# press->release line, one release; then keys; then the LATE LIST, in script
# order (panel, menu and dialog steps, and from row 518 any later gesture and
# any key after one) -- or REFUSED BY NAME. A gesture this
# driver cannot deliver is never approximated: its read-back would be compared
# against an expected one it did not earn. Returns { Refusal; Item; Svg; Tool;
# DocX; DocY; Dx; Dy; Moves; Read; Expected }.
# ---------------------------------------------------------------------------
# ROW 275 C3 (jas's #1125 review): the steps the shell may DEFER for the
# clipboard -- the spec's paste actions (their effects read `param.clipboard`),
# by menubar item and by shortcut chord in this reader's chord form. A deferred
# act probes when its resend lands, so a dialog read after one is refused: the
# reads pair with probes by count. harness_selftest re-derives both lists from
# workspace/actions.yaml, menubar.yaml and shortcuts.yaml.
$SbClipboardMenus = @('menu_paste', 'menu_paste_in_place', 'menu_paste_preserving_layers')
$SbClipboardKeyChords = @('ctrl+V', 'ctrl+shift+V')

# What no pointer step may carry, in the first gesture or a later one: an
# unknown kind, a `mods` list, a modifier that is not a boolean, ctrl or meta.
# Returns the refusal, or $null. The script form names each modifier as a
# boolean on the step (`"shift": true`, TESTING.md section 6), so a reader that
# looked only at `mods` DROPPED it and the gesture ran unmodified.
function Get-SbPointerStepRefusal($Step, [int]$At) {
    $names = @($Step.PSObject.Properties | ForEach-Object { $_.Name })
    if (@('press', 'move', 'release', 'double_click') -notcontains "$($Step.kind)") {
        return "step $At kind '$($Step.kind)': this driver delivers only press, move, release, double_click"
    }
    if ($names -contains 'mods' -and @($Step.mods).Count -gt 0) {
        return "step $At carries modifiers ($(@($Step.mods) -join ',')): send_hand.ps1 injects none"
    }
    foreach ($mod in @('shift', 'alt', 'ctrl', 'meta')) {
        if ($names -contains $mod -and $Step.$mod -isnot [bool]) { return "step $At $mod is not a boolean" }
    }
    $named = @(@('ctrl', 'meta') | Where-Object { $names -contains $_ -and $Step.$_ })
    if ($named.Count -gt 0) { return "step $At carries modifiers ($($named -join ',')): send_hand.ps1 injects none" }
    return $null
}

# ROW 518: A LATER GESTURE, the one that starts at step $At after the first has
# ended: one press, its moves, one release. It carries its own POINTS, so the
# hand delivers the path the script states, bent or uneven; the first gesture's
# even-spacing law is its parameters' (a start, a delta, a count), not the
# pointer's. A press and a release at one point with no move is the late CLICK
# (flask section 443, node 29). No modifier is held in one, and no double_click
# is one. Returns { Refusal; Last; Step }.
function Read-SbLateGesture([object[]]$Steps, [int]$At) {
    $no = { param($why) [pscustomobject]@{ Refusal = $why } }
    $form = "the gesture that starts at step $At is not one press, its moves, one release"
    if ("$($Steps[$At].kind)" -ne 'press') { return (& $no "${form}: step $At is not a press") }
    $x = [double]$Steps[$At].x; $y = [double]$Steps[$At].y
    $xs = New-Object System.Collections.Generic.List[double]
    $ys = New-Object System.Collections.Generic.List[double]
    $atX = $x; $atY = $y
    for ($j = $At; $j -lt $Steps.Count; $j++) {
        $e = $Steps[$j]
        if ($j -gt $At -and @('move', 'release') -notcontains "$($e.kind)") { return (& $no "${form}: step $j is not a move or a release") }
        $why = Get-SbPointerStepRefusal $e $j
        if ($null -ne $why) { return (& $no $why) }
        foreach ($mod in @('shift', 'alt')) {
            if ($e.$mod) { return (& $no "step $j holds $mod in a later gesture: send_hand.ps1 holds shift and alt only in the first one") }
        }
        if ("$($e.kind)" -eq 'move') {
            if ([double]$e.x -eq $atX -and [double]$e.y -eq $atY) {
                return (& $no "step $j moves to ($($e.x),$($e.y)), where the pointer already is: send_hand.ps1 cannot deliver a move that does not move")
            }
            $atX = [double]$e.x; $atY = [double]$e.y
            $xs.Add($atX); $ys.Add($atY)
        }
        if ("$($e.kind)" -eq 'release') {
            if ([double]$e.x -ne $atX -or [double]$e.y -ne $atY) {
                if ($xs.Count -eq 0) { return (& $no "a press at ($($Steps[$At].x),$($Steps[$At].y)) and a release at ($($e.x),$($e.y)) with no move is a drag, not a click: a drag needs at least one move") }
                return (& $no "release at ($($e.x),$($e.y)) is not where the last move ended ($atX,$atY)")
            }
            $step = if ($xs.Count -eq 0) { [ordered]@{ click = $true; x = $x; y = $y } }
                    else { [ordered]@{ drag = $true; x = $x; y = $y; xs = $xs.ToArray(); ys = $ys.ToArray() } }
            return [pscustomobject]@{ Refusal = $null; Last = $j; Step = $step }
        }
    }
    return (& $no "${form}: the script ends before its release")
}

# How long the hand waits before a later gesture's press: what is left of the
# system double-click time, and a margin, since the button last came up. Without
# it a later press near the last one is the SECOND TAP of a double, which
# is a gesture the script did not write.
function Get-SbTapGapMs([int]$SinceUpMs, [int]$DoubleClickMs) {
    return [math]::Max(0, $DoubleClickMs + 150 - $SinceUpMs)
}

# One later gesture (a late list step, `click` or `drag`) against the shell's
# own POINTER REAL row for it: its move count, its press's offset from the
# first gesture's press (which the script put at DocX,DocY), its travel, and
# that the shell took no double from it. Each distance within one device pixel.
# Returns $null, or what was read and what was wanted.
function Test-SbLateGestureRow([string]$First, [string]$Row, $Step, [double]$DocX, [double]$DocY) {
    $n = @(foreach ($f in @(@($First, 'press@'), @($Row, 'press@'), @($Row, 'release@'))) {
        if ("$(Get-SbField $f[0] $f[1])" -match '^\(([-0-9.]+),([-0-9.]+)\)$') { [double]$Matches[1]; [double]$Matches[2] }
    })
    $scale = "$(Get-SbField $Row 'scale')" -as [double]
    if ($n.Count -ne 6 -or -not $scale) { return 'the POINTER row carries no readable press@, release@ or scale' }
    $ox = ($n[2] - $n[0]) / $scale; $oy = ($n[3] - $n[1]) / $scale
    $bx = ($n[4] - $n[2]) / $scale; $by = ($n[5] - $n[3]) / $scale
    $wm = 0; $wx = 0.0; $wy = 0.0
    if ($Step.drag) {
        $xs = @($Step.xs); $ys = @($Step.ys)
        $wm = $xs.Count; $wx = [double]$xs[$wm - 1] - [double]$Step.x; $wy = [double]$ys[$wm - 1] - [double]$Step.y
    }
    $wox = [double]$Step.x - $DocX; $woy = [double]$Step.y - $DocY
    $show = { param($m, $a, $b, $c, $d, $dbl) "move=$m offset=($([math]::Round($a, 2)),$([math]::Round($b, 2))) by=($([math]::Round($c, 2)),$([math]::Round($d, 2))) double=$dbl" }
    $got = & $show (Get-SbField $Row 'move') $ox $oy $bx $by (Get-SbField $Row 'double')
    $want = & $show $wm $wox $woy $wx $wy 0
    $tol = 1.0 / $scale + 1e-6
    $off = [math]::Max([math]::Max([math]::Abs($ox - $wox), [math]::Abs($oy - $woy)), [math]::Max([math]::Abs($bx - $wx), [math]::Abs($by - $wy)))
    if ("$(Get-SbField $Row 'move')" -eq "$wm" -and "$(Get-SbField $Row 'double')" -eq '0' -and $off -le $tol) { return $null }
    return "$got want $want"
}

function Read-SbInputScript([string]$Json) {
    $no = { param($why) [pscustomobject]@{ Refusal = $why } }
    try { $s = $Json | ConvertFrom-Json } catch { return (& $no 'the script does not parse') }
    if ($null -eq $s) { return (& $no 'the script does not parse') }
    # ROW 275 C1 (STATUS-flask 1006/1007): EVERY KEY IS READ OR REFUSED BY
    # NAME, before anything else, so a form this driver does not deliver can
    # never be dropped (accepted with its key ignored) nor refused under another
    # form's name, nor hidden behind a later refusal (a missing expected_json
    # hid every form of the proposed scripts). `delivered` is what the code
    # below reads; `later` is what docs/TESTING.md section 6 defines and this
    # driver does not deliver yet.
    $topDelivered = @('item', 'spec', 'setup_svg', 'tool', 'app_state', 'steps', 'expected_json', 'proposed', 'expected_dialog')
    $topLater = @('expected_state_json')
    foreach ($k in @($s.PSObject.Properties | ForEach-Object { $_.Name })) {
        if ($topDelivered -ccontains $k) { continue }
        if ($topLater -ccontains $k) { return (& $no "top-level key '$k': this driver does not deliver it yet") }
        return (& $no "top-level key '$k' is not a script key (docs/TESTING.md section 6)")
    }
    $stepKeys = @{
        pointer = @{ delivered = @('kind', 'x', 'y', 'dragging', 'shift', 'alt', 'ctrl', 'meta', 'mods'); later = @('hold_ms') }
        key     = @{ delivered = @('key', 'ctrl', 'shift', 'alt', 'meta'); later = @() }
        panel   = @{ delivered = @('panel', 'widget', 'event', 'value', 'row', 'at'); later = @('shift', 'alt', 'ctrl', 'meta', 'to', 'hover_ms', 'hold_ms') }
        menu    = @{ delivered = @('menu'); later = @() }
        dialog  = @{ delivered = @('dialog', 'widget', 'event', 'value'); later = @() }
        panel_menu = @{ delivered = @('panel_menu', 'action'); later = @('params') }
        read    = @{ delivered = @('read'); later = @('keys') }
    }
    $formSteps = @($s.steps)
    # ROW 284 (ruled 1029): a script with NO pointer step is a no-gesture
    # script: no drag is sent, and its late steps run from probe 0.
    $noGesture = $true
    for ($fi = 0; $fi -lt $formSteps.Count; $fi++) {
        $fnames = @($formSteps[$fi].PSObject.Properties | ForEach-Object { $_.Name })
        # A step's form is named by its discriminating key, a dialog step first:
        # one that also names a panel is still a dialog step.
        $form = if ($fnames -ccontains 'dialog') { 'dialog' }
                elseif ($fnames -ccontains 'panel_menu') { 'panel_menu' }
                elseif ($fnames -ccontains 'read') { 'read' }
                elseif ($fnames -ccontains 'menu') { 'menu' }
                elseif ($fnames -ccontains 'panel' -or $fnames -ccontains 'widget') { 'panel' }
                elseif ($fnames -ccontains 'key') { 'key' }
                else { 'pointer' }
        if ($form -eq 'pointer') { $noGesture = $false }
        if (-not $stepKeys.ContainsKey($form)) {
            return (& $no "step $fi is a $form step: this driver does not deliver $form steps yet")
        }
        # A pointer step of an unknown `kind` is named by its kind below.
        if ($form -eq 'pointer' -and @('press', 'move', 'release', 'double_click') -cnotcontains "$($formSteps[$fi].kind)") { continue }
        foreach ($k in $fnames) {
            if ($stepKeys[$form].delivered -ccontains $k) { continue }
            if ($stepKeys[$form].later -ccontains $k) { return (& $no "step $fi $form step key '$k': this driver does not deliver it yet") }
            return (& $no "step $fi $form step key '$k' is not a $form-step key")
        }
    }
    # Any NAMED tool: the shell resolves it against the core's own list
    # (SB_TOOL by name, `ToolKnob.Resolve`) and refuses an unknown one by name.
    if ([string]::IsNullOrWhiteSpace("$($s.tool)")) {
        return (& $no 'the script names no tool')
    }
    # The read-back's oracle. Without one, prove_e2e's `Join-Path <dir> ''` is
    # the script's own DIRECTORY, which its existence check finds, so the run
    # drove the app and only then threw reading a directory as a document.
    if ([string]::IsNullOrWhiteSpace("$($s.expected_json)")) {
        return (& $no 'the script names no expected_json')
    }
    # ROW 284 (jas 1027 item 2, ruled 1029): app_state in its RULED form only,
    # `panels.<content id>.<key>` (what Rust's replay and the Mac's
    # ScriptPanelSeeds apply), carried WHOLE to the shell as SB_PANEL_SEED,
    # which seeds it through jas_script_seed_panel right after the open. Whether
    # a key is declared is the engine's to refuse there, by name.
    $appState = ''
    if ($null -ne $s.app_state) {
        foreach ($ak in @($s.app_state.PSObject.Properties | ForEach-Object { $_.Name })) {
            if ($ak -cne 'panels') { return (& $no "app_state.$ak is not a ruled form: seed a panel's declared state as app_state.panels.<content id>.<key>") }
            if ($s.app_state.panels -isnot [System.Management.Automation.PSCustomObject]) { return (& $no 'app_state.panels is not an object') }
            foreach ($pp in @($s.app_state.panels.PSObject.Properties)) {
                if ($pp.Value -isnot [System.Management.Automation.PSCustomObject]) { return (& $no "app_state.panels.$($pp.Name) is not an object") }
            }
        }
        if (@($s.app_state.PSObject.Properties).Count -gt 0) { $appState = ConvertTo-Json -InputObject $s.app_state -Compress -Depth 12 }
    }
    $steps = @($s.steps)
    $acts = New-Object System.Collections.Generic.List[object]
    $reads = New-Object System.Collections.Generic.List[string]
    $keys = New-Object System.Collections.Generic.List[string]
    $panels = New-Object System.Collections.Generic.List[object]
    # ROW 275 C2: per dialog read, how many probing acts after the release come
    # before it (keys, then late steps); prove_e2e adds the release's probe.
    $dialogReads = New-Object System.Collections.Generic.List[int]
    # ROW 284: panel_menu steps make a DOCK script; a row or at step there is
    # refused (its plan is the single pane's), named by its own step.
    $panelMenus = 0; $rowAtStep = $null
    # The first step the shell may defer for the clipboard, if any (C3).
    $deferrable = $null
    # The first gesture ends at its release (row 518), but a double's two
    # clicks are ONE gesture, and so is the click there right after it (row 534):
    # `$firstSteps` is how many pointer steps it has. Asked of the pointer steps
    # before the first act of any other kind. A double_click anywhere else among
    # them keeps them all in the first gesture, whose form is refused below.
    $lead = New-Object System.Collections.Generic.List[object]
    foreach ($ls in $steps) {
        $ln = @($ls.PSObject.Properties | ForEach-Object { $_.Name })
        if ($ln -contains 'read') { continue }
        if ($ln -notcontains 'kind') { break }
        $lead.Add($ls)
    }
    $leadKinds = @($lead | ForEach-Object { "$($_.kind)" })
    $firstSteps = 0
    if ((@($leadKinds | Select-Object -First 5) -join ',') -ceq 'press,release,press,release,double_click') {
        $there = @(@($lead | Select-Object -Skip 5 -First 2) | Where-Object { "$($_.x),$($_.y)" -ceq "$($lead[4].x),$($lead[4].y)" })
        $firstSteps = if ((@($leadKinds | Select-Object -Skip 5 -First 2) -join ',') -ceq 'press,release' -and $there.Count -eq 2) { 7 } else { 5 }
    }
    elseif ($leadKinds -ccontains 'double_click') { $firstSteps = $lead.Count }
    for ($i = 0; $i -lt $steps.Count; $i++) {
        $st = $steps[$i]
        $names = @($st.PSObject.Properties | ForEach-Object { $_.Name })
        if ($names -contains 'read') {
            if ("$($st.read)" -eq 'dialog') {
                if (-not $noGesture -and ($acts.Count -eq 0 -or "$($acts[$acts.Count - 1].kind)" -ne 'release')) {
                    return (& $no "step $i read dialog comes before the gesture ends: a dialog read is the probe an act after the release writes")
                }
                if ($null -ne $deferrable) {
                    return (& $no "step $i read dialog comes after $deferrable, which the shell may defer for the clipboard: this driver pairs dialog reads with probes by count, so it refuses that shape")
                }
                $dialogReads.Add($keys.Count + $panels.Count)
            }
            $reads.Add("$($st.read)"); continue
        }
        # ROW 275 C2: A DIALOG STEP (docs/TESTING.md section 6), `dialog` +
        # `widget` + `event` (+ `value` for a commit): a widget of the OPEN
        # dialog, by its id. send_hand.ps1 delivers it in script order with the
        # panel steps, after checking that the open dialog IS `dialog`.
        if ($names -contains 'dialog') {
            $dn = "$($st.dialog)"; $wn = "$($st.widget)"
            if ($dn.Length -eq 0 -or $wn.Length -eq 0) { return (& $no "step $i dialog step names no dialog or no widget") }
            $tag = "$dn/$wn"
            if (-not $noGesture -and ($acts.Count -eq 0 -or "$($acts[$acts.Count - 1].kind)" -ne 'release')) {
                return (& $no "step $i dialog $tag comes before the gesture ends: send_hand.ps1 delivers dialog steps only after the release")
            }
            $ev = "$($st.event)"
            if (@('click', 'commit') -cnotcontains $ev) {
                return (& $no "step $i dialog $tag event '$ev': this driver delivers click and commit")
            }
            $value = $null
            if ($ev -eq 'commit') {
                if ($names -notcontains 'value' -or $st.value -isnot [string]) {
                    return (& $no "step $i dialog $tag commit carries no string value")
                }
                $value = $st.value
            }
            elseif ($names -contains 'value' -and $null -ne $st.value) {
                return (& $no "step $i dialog $tag click carries a value: only a commit has one")
            }
            $panels.Add([ordered]@{ dialog = $dn; widget = $wn; event = $ev; value = $value })
            continue
        }
        # PANEL STEPS (jas section 373), `panel` + `widget` + `event` (+ `value`
        # for a commit). send_hand.ps1 delivers them LAST, through UI Automation,
        # after the gesture and the keys (docs/TESTING.md section 6's order), so
        # a panel step before the release, or anything but a read after one, is
        # refused by name.
        # MENU STEPS (jas sections 389/392), `{"menu": <node id>}`: after the
        # gesture and the keys, in script order with the panel steps, so they
        # share the panel steps' list and its crossing.
        # ROW 284 (jas STATUS-flask 1027): A PANEL_MENU STEP, `panel_menu` (the
        # panel content id) + `action` (the command its item dispatches). The
        # hand delivers it in the dock: the panel's tab, its group's menu, the
        # one item with that action. It probes as a panel-menu run does.
        if ($names -contains 'panel_menu') {
            $pm = "$($st.panel_menu)"; $pa = "$($st.action)"
            if ($pm.Length -eq 0 -or $pa.Length -eq 0) { return (& $no "step $i panel_menu step names no panel or no action") }
            if (-not $noGesture -and ($acts.Count -eq 0 -or "$($acts[$acts.Count - 1].kind)" -ne 'release')) {
                return (& $no "step $i panel_menu $pm/$pa comes before the gesture ends: send_hand.ps1 delivers panel_menu steps only after the release")
            }
            $panels.Add([ordered]@{ panel_menu = $pm; action = $pa })
            $panelMenus++
            continue
        }
        if ($names -contains 'menu') {
            $mn = "$($st.menu)"
            if ($mn.Length -eq 0) { return (& $no "step $i menu step names no item") }
            if (-not $noGesture -and ($acts.Count -eq 0 -or "$($acts[$acts.Count - 1].kind)" -ne 'release')) {
                return (& $no "step $i menu $mn comes before the gesture ends: send_hand.ps1 delivers menu steps only after the release")
            }
            $panels.Add([ordered]@{ menu = $mn })
            if ($null -eq $deferrable -and $SbClipboardMenus -ccontains $mn) { $deferrable = "step $i (menu $mn)" }
            continue
        }
        if ($names -contains 'panel' -or $names -contains 'widget') {
            $pn = "$($st.panel)"; $wn = "$($st.widget)"
            if ($pn.Length -eq 0 -or $wn.Length -eq 0) { return (& $no "step $i panel step names no panel or no widget") }
            $tag = "$pn/$wn"
            if (-not $noGesture -and ($acts.Count -eq 0 -or "$($acts[$acts.Count - 1].kind)" -ne 'release')) {
                return (& $no "step $i panel $tag comes before the gesture ends: send_hand.ps1 delivers panel steps only after the release")
            }
            $ev = "$($st.event)"
            if (@('click', 'commit') -cnotcontains $ev) {
                return (& $no "step $i panel $tag event '$ev': this driver delivers click and commit")
            }
            $value = $null
            if ($ev -eq 'commit') {
                if ($names -notcontains 'value' -or $st.value -isnot [string]) {
                    return (& $no "step $i panel $tag commit carries no string value")
                }
                $value = $st.value
            }
            elseif ($names -contains 'value' -and $null -ne $st.value) {
                return (& $no "step $i panel $tag click carries a value: only a commit has one")
            }
            # The pane shows ONE panel, which the hand opens through the pane's
            # selector before the first panel step (jas section 383), so every
            # step must name that panel.
            $firstPanel = @($panels | Where-Object { $_.panel }) | Select-Object -First 1
            if ($null -ne $firstPanel -and $firstPanel.panel -cne $pn) {
                return (& $no "step $i panel $tag names a second panel (step $firstPanelStep named $($firstPanel.panel)): the hand opens one panel, through the pane's selector")
            }
            if ($null -eq $firstPanel) { $firstPanelStep = $i }
            # ROW E: a row is the element's document path, a non-empty list of
            # non-negative integers; the hand resolves it (Resolve-SbPlanRow).
            $row = $null
            if ($names -contains 'row') {
                $rv = $st.row
                $ok = $rv -is [array] -and @($rv).Count -gt 0
                if ($ok) { foreach ($x in @($rv)) { if (-not ($x -is [int] -or $x -is [long]) -or $x -lt 0) { $ok = $false } } }
                if (-not $ok) { return (& $no "step $i panel $tag row must be a non-empty list of non-negative integers (an element's document path)") }
                $row = @($rv | ForEach-Object { [int]$_ })
            }
            # ROW F: `at` names a widget in a generic foreach repeat by its
            # iteration index per enclosing repeat, outermost first. One address
            # per widget, and on a click only, as the level-1 runners deliver it.
            $at = $null
            if ($names -contains 'at') {
                if ($null -ne $row) { return (& $no "step $i panel $tag names both row and at: a widget has one address") }
                if ($ev -ne 'click') { return (& $no "step $i panel $tag at is delivered on a click only, as the level-1 runners deliver it") }
                $av = $st.at
                $ok = $av -is [array] -and @($av).Count -gt 0
                if ($ok) { foreach ($x in @($av)) { if (-not ($x -is [int] -or $x -is [long]) -or $x -lt 0) { $ok = $false } } }
                if (-not $ok) { return (& $no "step $i panel $tag at must be a non-empty list of non-negative integers (an iteration index per enclosing repeat)") }
                $at = @($av | ForEach-Object { [int]$_ })
            }
            if ($null -eq $rowAtStep -and ($null -ne $row -or $null -ne $at)) { $rowAtStep = "step $i panel $tag" }
            $panels.Add([ordered]@{ panel = $pn; widget = $wn; event = $ev; value = $value; row = $row; at = $at })
            continue
        }
        # KEY STEPS (§333), the key corpus's chord form: `key` plus ctrl/shift/alt
        # booleans. send_hand.ps1 delivers them as real key events AFTER the
        # release, so a key inside the gesture cannot be delivered and is refused
        # by name; meta is refused as level 1 refuses it. ROW 518: a key after a
        # later gesture rides the late list. A key right after a panel, menu or
        # dialog step is refused: real keys go where the focus is, and that step
        # may have left it off the canvas (a committed field keeps it).
        if ($names -contains 'key') {
            $kn = "$($st.key)"
            $prev = if ($panels.Count -gt 0) { $panels[$panels.Count - 1] } else { $null }
            if ($null -ne $prev -and -not ($prev.click -or $prev.drag -or $prev.key)) {
                return (& $no "step $i key $kn comes right after a panel, menu or dialog step, which may leave the keyboard focus off the canvas: send_hand.ps1 sends a key only after a gesture or another key")
            }
            if (-not $noGesture -and ($acts.Count -eq 0 -or "$($acts[$acts.Count - 1].kind)" -ne 'release')) {
                return (& $no "step $i key $kn comes before the gesture ends: send_hand.ps1 delivers keys only after the release")
            }
            foreach ($mod in @('ctrl', 'shift', 'alt', 'meta')) {
                if ($names -contains $mod -and $st.$mod -isnot [bool]) { return (& $no "step $i key $kn $mod is not a boolean") }
            }
            if ($names -contains 'meta' -and $st.meta) {
                return (& $no "step $i key $kn carries meta: level 1 refuses meta, and so does this driver")
            }
            if ($null -eq (Get-SbKeyVk $kn)) {
                return (& $no "step $i key ${kn}: the key injector has no virtual key for it")
            }
            $chord = @(@('ctrl', 'shift', 'alt') | Where-Object { $names -contains $_ -and $st.$_ }) + @($kn)
            if ($null -eq $prev) { $keys.Add($chord -join '+') } else { $panels.Add([ordered]@{ key = ($chord -join '+') }) }
            if ($null -eq $deferrable -and $SbClipboardKeyChords -contains ($chord -join '+')) { $deferrable = "step $i (key $($chord -join '+'))" }
            continue
        }
        # A POINTER STEP. The first gesture ends at its release (a double's run
        # aside); one that starts after it, after a key or after a panel, menu
        # or dialog step is a LATER GESTURE and rides the late list in script
        # order (row 518; the late click since flask section 443, node 29).
        $why = Get-SbPointerStepRefusal $st $i
        if ($null -ne $why) { return (& $no $why) }
        $ended = if ($firstSteps -gt 0) { $acts.Count -ge $firstSteps }
                 else { $acts.Count -gt 0 -and "$($acts[$acts.Count - 1].kind)" -eq 'release' }
        if ($panels.Count -gt 0 -or $keys.Count -gt 0 -or $ended) {
            $late = Read-SbLateGesture $steps $i
            if ($null -ne $late.Refusal) { return (& $no $late.Refusal) }
            $panels.Add($late.Step)
            $i = $late.Last
            continue
        }
        $acts.Add($st)
    }
    # SHIFT AND ALT ARE HELD, NOT PRESSED PER STEP: send_hand.ps1 puts each
    # down before the press or before the first move and lifts it after the
    # release. So the only scripts it can deliver faithfully carry the modifier
    # on every step, or on every step after the press (the corpus form,
    # draw_rect_shift.json). Any other shape is refused by name, never
    # delivered as something it is not.
    $held = @{}
    foreach ($mod in @('shift', 'alt')) {
        $at = @(for ($j = 0; $j -lt $acts.Count; $j++) {
            if (@($acts[$j].PSObject.Properties | ForEach-Object { $_.Name }) -contains $mod -and $acts[$j].$mod) { $j }
        })
        $held[$mod] = 'none'
        if ($at.Count -gt 0) {
            if ($at.Count -eq $acts.Count) { $held[$mod] = 'press' }
            elseif ($at.Count -eq $acts.Count - 1 -and $at[0] -eq 1) { $held[$mod] = 'move' }
            else {
                return (& $no "$mod on step(s) $($at -join ',') is not held to the release: send_hand.ps1 holds $mod from the press or from the first move, through the release")
            }
        }
    }
    $shift = $held['shift']
    if ($reads.Count -eq 0) { return (& $no 'no read step: a script that reads nothing proves nothing') }
    if ($panelMenus -gt 0 -and $null -ne $rowAtStep) {
        return (& $no "$rowAtStep names a row or at in a script with a panel_menu step: this driver reads a row from the single pane's plan, and a panel_menu step launches the dock")
    }
    foreach ($r in $reads) {
        if (@('document', 'dialog') -cnotcontains $r) { return (& $no "read '$r': this driver compares only read=document and read=dialog") }
    }
    # ROW 275 C2 (jas 1009 (3)): `expected_dialog`, one value for one dialog
    # read, or a list with one entry per read in step order; null is none open.
    $expDialog = New-Object System.Collections.Generic.List[string]
    $hasExpDialog = @($s.PSObject.Properties | ForEach-Object { $_.Name }) -ccontains 'expected_dialog'
    if ($dialogReads.Count -eq 0) {
        if ($hasExpDialog) { return (& $no 'expected_dialog is given and the script has no read=dialog step') }
    }
    else {
        if (-not $hasExpDialog) { return (& $no "the script reads dialog $($dialogReads.Count) time(s) and names no expected_dialog") }
        $ed = $s.expected_dialog
        if ($ed -is [array]) {
            $edList = $ed
            if ($edList.Count -ne $dialogReads.Count) {
                return (& $no "expected_dialog lists $($edList.Count) entr$(if ($edList.Count -eq 1) { 'y' } else { 'ies' }) and the script reads dialog $($dialogReads.Count) times")
            }
        }
        else {
            if ($dialogReads.Count -ne 1) {
                return (& $no "expected_dialog is one value and the script reads dialog $($dialogReads.Count) times: name one entry per read, as a list")
            }
            $edList = New-Object object[] 1
            $edList[0] = $ed
        }
        for ($e = 0; $e -lt $edList.Count; $e++) {
            $entry = $edList[$e]
            if ($null -eq $entry) { $expDialog.Add('none'); continue }
            if ($entry -isnot [string] -or $entry -cnotmatch '^[a-z0-9_]+$') {
                return (& $no "expected_dialog entry $($e + 1) ('$entry') is neither a dialog id nor null")
            }
            $expDialog.Add($entry)
        }
    }
    if ($noGesture) {
        if ($panels.Count -eq 0 -and $keys.Count -eq 0) { return (& $no 'the script has no pointer step and no act: it would read the setup only') }
        return [pscustomobject]@{
            Refusal = $null; Item = "$($s.item)"; Svg = "$($s.setup_svg)"; Tool = "$($s.tool)"
            DocX = 0.0; DocY = 0.0; Dx = 0.0; Dy = 0.0; Moves = 0; Read = 'document'; Expected = "$($s.expected_json)"
            Shift = 'none'; Alt = 'none'; Double = 'none'; NoGesture = $true; AppState = $appState
            Keys = $keys.Count; KeyText = ($keys -join ';')
            Panels = @($panels | Where-Object { $_.panel }).Count; Menus = @($panels | Where-Object { $_.menu }).Count
            Clicks = @($panels | Where-Object { $_.click }).Count
            PanelText = (ConvertTo-SbPanelText $panels); PanelShow = (Format-SbPanelSteps $panels)
            Panel = "$(@($panels | Where-Object { $_.panel } | ForEach-Object { $_.panel }) | Select-Object -First 1)"
            Dialogs = @($panels | Where-Object { $_.dialog }).Count; DialogReads = @($dialogReads); ExpectedDialog = @($expDialog)
            PanelMenus = $panelMenus; Mode = $(if ($panelMenus -gt 0) { 'dock' } else { 'single' })
        }
    }
    # G11 STEP 3 (jas sections 756, 758): A DOUBLE-CLICK, in the browser's order
    # at ONE point -- press, release, press, release, double_click -- and
    # optionally ONE click there after it. send_hand.ps1 sends the two clicks
    # inside the system double-click time, so WinUI raises DoubleTapped on the
    # second press and the shell sends the double after the second release
    # (the order the corpus states). Any other placement is refused by name: a
    # double_click is never delivered as something it is not.
    if (@($acts | Where-Object { "$($_.kind)" -eq 'double_click' }).Count -gt 0) {
        $form = 'a double_click is delivered only as press, release, press, release, double_click at one point, optionally followed by one click there'
        $want = @('press', 'release', 'press', 'release', 'double_click')
        if ($acts.Count -eq 7) { $want += @('press', 'release') }
        if ($acts.Count -ne $want.Count) { return (& $no $form) }
        for ($j = 0; $j -lt $acts.Count; $j++) {
            if ("$($acts[$j].kind)" -ne $want[$j]) { return (& $no $form) }
        }
        $cx = [double]$acts[0].x; $cy = [double]$acts[0].y
        $dbl = $acts[4]
        if ([double]$dbl.x -ne $cx -or [double]$dbl.y -ne $cy) {
            return (& $no "the double_click at ($($dbl.x),$($dbl.y)) is not where its two clicks were ($($acts[0].x),$($acts[0].y)): send_hand.ps1 delivers a double-click at one point")
        }
        foreach ($a in $acts) {
            if ([double]$a.x -ne $cx -or [double]$a.y -ne $cy) { return (& $no $form) }
        }
        foreach ($mod in @('shift', 'alt')) {
            if (@($acts | Where-Object { @($_.PSObject.Properties | ForEach-Object { $_.Name }) -contains $mod -and $_.$mod }).Count -gt 0) {
                return (& $no "$mod on a double_click gesture: send_hand.ps1 delivers a double-click with no modifier held")
            }
        }
        return [pscustomobject]@{
            Refusal = $null; Item = "$($s.item)"; Svg = "$($s.setup_svg)"; Tool = "$($s.tool)"
            DocX = $cx; DocY = $cy; Dx = 0.0; Dy = 0.0; Moves = 0; Read = 'document'; Expected = "$($s.expected_json)"
            Shift = 'none'; Alt = 'none'
            Double = $(if ($acts.Count -eq 7) { 'then-click' } else { 'double' })
            Keys = $keys.Count; KeyText = ($keys -join ';')
            Panels = @($panels | Where-Object { $_.panel }).Count; Menus = @($panels | Where-Object { $_.menu }).Count
            Clicks = @($panels | Where-Object { $_.click }).Count
            PanelText = (ConvertTo-SbPanelText $panels); PanelShow = (Format-SbPanelSteps $panels)
            Panel = "$(@($panels | Where-Object { $_.panel } | ForEach-Object { $_.panel }) | Select-Object -First 1)"
            Dialogs = @($panels | Where-Object { $_.dialog }).Count; DialogReads = @($dialogReads); ExpectedDialog = @($expDialog)
            PanelMenus = $panelMenus; Mode = $(if ($panelMenus -gt 0) { 'dock' } else { 'single' })
            NoGesture = $false; AppState = $appState
        }
    }
    # A CLICK (flask section 348): press + release at ONE point, no move, k=0.
    # SendInput delivers no motion for a zero-length move, so a click is sent
    # as the user makes it. A press and release at DIFFERENT points with no
    # move is a drag, and is refused here by name: the click form must never
    # let a drag certify with the moves it never sent.
    if ($acts.Count -eq 2 -and "$($acts[0].kind)" -eq 'press' -and "$($acts[1].kind)" -eq 'release') {
        $cx = [double]$acts[0].x; $cy = [double]$acts[0].y
        if ([double]$acts[1].x -ne $cx -or [double]$acts[1].y -ne $cy) {
            return (& $no "a press at ($($acts[0].x),$($acts[0].y)) and a release at ($($acts[1].x),$($acts[1].y)) with no move is a drag, not a click: a drag needs at least one move")
        }
        $acts = @($acts[0]) + @($acts[1])
        $clickHeld = @{}
        foreach ($mod in @('shift', 'alt')) {
            $on = @($acts | Where-Object { @($_.PSObject.Properties | ForEach-Object { $_.Name }) -contains $mod -and $_.$mod })
            $clickHeld[$mod] = if ($on.Count -eq 0) { 'none' } elseif ($on.Count -eq 2) { 'press' } else { return (& $no "$mod on one step of a click is not held to the release") }
        }
        return [pscustomobject]@{
            Refusal = $null; Item = "$($s.item)"; Svg = "$($s.setup_svg)"; Tool = "$($s.tool)"
            DocX = $cx; DocY = $cy; Dx = 0.0; Dy = 0.0; Moves = 0; Read = 'document'; Expected = "$($s.expected_json)"
            Shift = $clickHeld['shift']; Alt = $clickHeld['alt']
            Keys = $keys.Count; KeyText = ($keys -join ';')
            Panels = @($panels | Where-Object { $_.panel }).Count; Menus = @($panels | Where-Object { $_.menu }).Count
            Clicks = @($panels | Where-Object { $_.click }).Count
            PanelText = (ConvertTo-SbPanelText $panels); PanelShow = (Format-SbPanelSteps $panels)
            Panel = "$(@($panels | Where-Object { $_.panel } | ForEach-Object { $_.panel }) | Select-Object -First 1)"
            Dialogs = @($panels | Where-Object { $_.dialog }).Count; DialogReads = @($dialogReads); ExpectedDialog = @($expDialog)
            PanelMenus = $panelMenus; Mode = $(if ($panelMenus -gt 0) { 'dock' } else { 'single' })
            NoGesture = $false; AppState = $appState
        }
    }
    if ($acts.Count -lt 3 -or "$($acts[0].kind)" -ne 'press' -or "$($acts[$acts.Count - 1].kind)" -ne 'release') {
        return (& $no 'the gesture is not one press, at least one move, one release')
    }
    $moves = @($acts | Select-Object -Skip 1 -First ($acts.Count - 2))
    if (@($moves | Where-Object { "$($_.kind)" -ne 'move' }).Count -gt 0) {
        return (& $no 'the gesture is not one press, at least one move, one release')
    }
    $px = [double]$acts[0].x; $py = [double]$acts[0].y
    $rel = $acts[$acts.Count - 1]; $last = $moves[$moves.Count - 1]
    if ([double]$rel.x -ne [double]$last.x -or [double]$rel.y -ne [double]$last.y) {
        return (& $no "release at ($($rel.x),$($rel.y)) is not where the last move ended ($($last.x),$($last.y))")
    }
    $dx = [double]$rel.x - $px; $dy = [double]$rel.y - $py
    $k = $moves.Count
    for ($i = 1; $i -le $k; $i++) {
        $wx = $px + $dx * $i / $k; $wy = $py + $dy * $i / $k
        $m = $moves[$i - 1]
        if ([math]::Abs([double]$m.x - $wx) -gt 1e-9 -or [math]::Abs([double]$m.y - $wy) -gt 1e-9) {
            return (& $no "move $i of $k at ($($m.x),$($m.y)) is not at $i/$k of the press->release line ($wx,$wy); send_hand.ps1 delivers only evenly spaced moves")
        }
    }
    [pscustomobject]@{
        Refusal = $null; Item = "$($s.item)"; Svg = "$($s.setup_svg)"; Tool = "$($s.tool)"
        DocX = $px; DocY = $py; Dx = $dx; Dy = $dy; Moves = $k; Read = 'document'; Expected = "$($s.expected_json)"
        Shift = $shift; Alt = $held['alt']
        Keys = $keys.Count; KeyText = ($keys -join ';')
        Panels = @($panels | Where-Object { $_.panel }).Count; Menus = @($panels | Where-Object { $_.menu }).Count
        Clicks = @($panels | Where-Object { $_.click }).Count
            PanelText = (ConvertTo-SbPanelText $panels); PanelShow = (Format-SbPanelSteps $panels)
        Panel = "$(@($panels | Where-Object { $_.panel } | ForEach-Object { $_.panel }) | Select-Object -First 1)"
        Dialogs = @($panels | Where-Object { $_.dialog }).Count; DialogReads = @($dialogReads); ExpectedDialog = @($expDialog)
        PanelMenus = $panelMenus; Mode = $(if ($panelMenus -gt 0) { 'dock' } else { 'single' })
        NoGesture = $false; AppState = $appState
    }
}

# A script's panel steps cross `-File` as ONE base64 string of their JSON: a
# commit's value is text a person typed, so any separator could be inside it
# (`-File` already eats a comma list). Empty when there are none.
function ConvertTo-SbPanelText($Panels) {
    # Enumerated through the pipeline: `@()` around a generic List throws
    # 'Argument types do not match' in Windows PowerShell 5.1.
    $steps = [object[]]@($Panels | ForEach-Object { $_ })
    if ($steps.Count -eq 0) { return '' }
    $json = ConvertTo-Json -InputObject $steps -Compress -Depth 4
    [Convert]::ToBase64String([System.Text.Encoding]::UTF8.GetBytes($json))
}

function ConvertFrom-SbPanelText([string]$Text) {
    if ([string]::IsNullOrEmpty($Text)) { return }
    $a = [System.Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($Text)) | ConvertFrom-Json
    foreach ($e in $a) { $e }
}

# What a certificate line and a receipt show: `panel/widget:event`, a commit's
# value after `=`, steps joined by `;`.
# ROW 275 C2: each `{"read": "dialog"}` against its `expected_dialog` entry.
# Read k is the `dialog=` field of PROBE seq BaseSeq + Reads[k] (the probe the
# act before it wrote; `none` when no dialog is open). A probe that never came,
# or a PROBE row with no `dialog=` field, FAILS by name: neither is `none`.
function Get-SbDialogReadVerdict([string[]]$Rows, [int]$BaseSeq, [int[]]$Reads, [string[]]$Expected) {
    if (@($Reads).Count -eq 0) { return 'none' }
    if (@($Expected).Count -ne @($Reads).Count) { return "FAIL($(@($Reads).Count) dialog read(s) and $(@($Expected).Count) expected entr$(if (@($Expected).Count -eq 1) { 'y' } else { 'ies' }): the reader pairs them one to one)" }
    $fails = New-Object System.Collections.Generic.List[string]
    for ($i = 0; $i -lt $Reads.Count; $i++) {
        $seq = $BaseSeq + $Reads[$i]
        $row = @($Rows | Where-Object { $_ -cmatch "(^|\s)PROBE seq=$seq " }) | Select-Object -Last 1
        if ($null -eq $row) { $fails.Add("read $($i + 1): no PROBE seq=$seq row"); continue }
        $got = Get-SbField $row 'dialog'
        if ([string]::IsNullOrEmpty($got)) { $fails.Add("read $($i + 1) at probe ${seq}: the PROBE row carries no dialog= field"); continue }
        if ($got -cne $Expected[$i]) { $fails.Add("read $($i + 1) at probe ${seq}: dialog=$got want=$($Expected[$i])") }
    }
    if ($fails.Count -gt 0) { return "FAIL($($fails -join '; '))" }
    "PASS(reads=$($Reads.Count))"
}

# ROW E (jas STATUS-flask 1013/1014): a panel step's `"row": [i, j, ...]`.
# UIA gives a Layers row's widgets no row identity, so the row is resolved in
# two joins, each REFUSED BY NAME when it is not unique (jas 11-26 02:5x).
#
# Join 1, the row PATH -> its drawn row, in the plan the shell drew: the one
# node whose `bind.source` (a foreach's items) has an item whose `path` is the
# row. Its drawn row is `surface [<node path>,k]`. lp_preview's
# `bind.element_path` on that row, when the row has one, must agree. A row the
# plan does not draw (collapsed under its parent, filtered) has no item.
function Format-SbPath($p) { '[' + (@($p) -join ',') + ']' }
function Resolve-SbPlanRow([string]$PlanJson, [int[]]$Row) {
    $no = { param($why) [pscustomobject]@{ Refusal = $why } }
    try { $plan = $PlanJson | ConvertFrom-Json } catch { return (& $no 'the plan does not parse') }
    if ($null -eq $plan) { return (& $no 'the plan does not parse') }
    $want = Format-SbPath $Row
    $nodes = @(@($plan.containers) + @($plan.leaves) | Where-Object { $null -ne $_ })
    $hits = New-Object System.Collections.Generic.List[object]
    foreach ($n in $nodes) {
        $src = $null
        if ($null -ne $n.values) { $src = $n.values.'bind.source' }
        if ([string]::IsNullOrEmpty($src)) { continue }
        # 5.1: ConvertFrom-Json emits a JSON array as ONE pipeline object, so it is unrolled.
        try { $parsed = ConvertFrom-Json $src } catch { continue }
        $items = @(foreach ($x in $parsed) { $x })
        for ($k = 0; $k -lt $items.Count; $k++) {
            $it = $items[$k]
            if ($null -eq $it -or $null -eq $it.PSObject.Properties['path']) { continue }
            if ((Format-SbPath $it.path) -ceq $want) { $hits.Add([pscustomobject]@{ Node = $n; K = $k; Item = $it; Rows = $items.Count }) }
        }
    }
    if ($hits.Count -eq 0) {
        return (& $no "row $want is not a drawn row in the plan (collapsed under its parent, filtered out, or no such element): a row the panel does not draw cannot be pressed")
    }
    if ($hits.Count -gt 1) {
        $where = @($hits | ForEach-Object { "$(Format-SbPath $_.Node.path) row $($_.K)" }) -join ', '
        return (& $no "row $want is drawn $($hits.Count) times in the plan ($where): this driver will not guess which one")
    }
    $h = $hits[0]
    $base = @($h.Node.path) + @($h.K)
    $prefix = Format-SbPath $base
    # The second witness: a leaf on that row naming its element path.
    foreach ($leaf in @($plan.leaves)) {
        if ($null -eq $leaf.values) { continue }
        $ep = $leaf.values.'bind.element_path'
        if ([string]::IsNullOrEmpty($ep)) { continue }
        $lp = @($leaf.path)
        if ($lp.Count -le $base.Count) { continue }
        if ((Format-SbPath $lp[0..($base.Count - 1)]) -cne $prefix) { continue }
        $epText = Format-SbPath @(foreach ($x in (ConvertFrom-Json $ep)) { $x })
        if ($epText -cne $want) {
            return (& $no "row $want is drawn row $($h.K) of $(Format-SbPath $h.Node.path), but that row's bind.element_path reads ${epText}: the plan's two witnesses disagree")
        }
    }
    $label = $null
    if ($null -ne $h.Item.PSObject.Properties['name'] -and "$($h.Item.name)".Length -gt 0) { $label = "$($h.Item.name)" }
    elseif ($null -ne $h.Item.PSObject.Properties['type_label'] -and "$($h.Item.type_label)".Length -gt 0) { $label = "<$($h.Item.type_label)>" }
    [pscustomobject]@{ Refusal = $null; K = $h.K; Surface = "surface $prefix"; Foreach = (Format-SbPath $h.Node.path); Label = $label; Rows = $h.Rows }
}

# Join 2, the drawn row -> the widget, over UIA rects (physical px): the row's
# hit surface must be in the UI, on screen, and overlap no other row of any
# foreach; then exactly one widget of the step's id lies wholly inside it.
# Containment is unique on its own: the label guard cannot tell two rows of
# one label apart.
function Test-SbRectInside($In, $Out, [double]$Slack = 1) {
    $In.X -ge $Out.X - $Slack -and $In.Y -ge $Out.Y - $Slack -and
    $In.X + $In.W -le $Out.X + $Out.W + $Slack -and $In.Y + $In.H -le $Out.Y + $Out.H + $Slack
}
function Select-SbRowWidget($Surfaces, $Widgets, [string]$Want, [string]$Widget) {
    $no = { param($why) [pscustomobject]@{ Refusal = $why; Index = -1 } }
    $mine = @($Surfaces | Where-Object { $_.Name -ceq $Want })
    if ($mine.Count -eq 0) { return (& $no "the row's surface '$Want' is not in the UI: a row the panel does not draw cannot be pressed") }
    if ($mine.Count -gt 1) { return (& $no "the row's surface '$Want' is in the UI $($mine.Count) times: this driver will not guess which one") }
    $t = $mine[0]
    if ($t.Offscreen -or $t.W -le 0 -or $t.H -le 0) { return (& $no "the row's surface '$Want' has no rect on screen (scrolled out of the panel): it cannot be pressed") }
    # Any other row surface (a name of the same shape: `surface [p...,k]` with
    # one index past a foreach) that overlaps this one by any area.
    $over = @($Surfaces | Where-Object {
        $_.Name -cne $Want -and $_.Name -cmatch '^surface \[\d+(,\d+)*\]$' -and -not $_.Offscreen -and $_.W -gt 0 -and $_.H -gt 0 -and
        [Math]::Min($_.X + $_.W, $t.X + $t.W) - [Math]::Max($_.X, $t.X) -gt 1 -and
        [Math]::Min($_.Y + $_.H, $t.Y + $t.H) - [Math]::Max($_.Y, $t.Y) -gt 1 -and
        -not (Test-SbRectInside $_ $t 0) -and -not (Test-SbRectInside $t $_ 0)
    } | ForEach-Object { "'$($_.Name)'" })
    # A surface wholly inside or around the row (a widget's own hit surface,
    # `lp_select`'s `surface [3,k,8]`) is not another row; only a partial
    # overlap, or another row drawn at the same rect, makes containment
    # ambiguous.
    $same = @($Surfaces | Where-Object { $_.Name -cne $Want -and $_.Name -cmatch '^surface \[\d+(,\d+)*\]$' -and
        ($_.Name -split ',').Count -eq ($Want -split ',').Count -and
        [Math]::Abs($_.X - $t.X) -le 1 -and [Math]::Abs($_.Y - $t.Y) -le 1 -and [Math]::Abs($_.W - $t.W) -le 1 -and [Math]::Abs($_.H - $t.H) -le 1 } |
        ForEach-Object { "'$($_.Name)'" })
    $all = @($over + $same | Select-Object -Unique)
    if ($all.Count -gt 0) { return (& $no "the row's surface '$Want' overlaps $($all -join ', '): a widget's row cannot be told by its rect") }
    $inside = @(for ($i = 0; $i -lt @($Widgets).Count; $i++) { if (Test-SbRectInside $Widgets[$i] $t) { $i } })
    if ($inside.Count -eq 0) { return (& $no "no '$Widget' lies inside '$Want' ($(@($Widgets).Count) found in the panel, none in that row)") }
    if ($inside.Count -gt 1) { return (& $no "$($inside.Count) '$Widget' lie inside '$Want': this driver will not guess which one a person meant") }
    [pscustomobject]@{ Refusal = $null; Index = $inside[0] }
}

# ROW F (jas STATUS-flask 1016/1018): a panel step's `"at": [i, ...]`, in the
# plan's `repeats` (#1131). A widget's enclosing repeats are those whose path
# is a proper prefix of its leaf path, outermost first; its iteration index at
# each is the path component just past the repeat's path. A nested repeat is
# listed once per outer iteration, so the inner instance is found from the
# outer one plus the template's suffix, never guessed. The result has the
# shape Resolve-SbPlanRow returns, so the hand's join is the same.
function Resolve-SbPlanAt([string]$PlanJson, [int[]]$At, [string]$Widget) {
    $no = { param($why) [pscustomobject]@{ Refusal = $why } }
    try { $plan = $PlanJson | ConvertFrom-Json } catch { return (& $no 'the plan does not parse') }
    if ($null -eq $plan) { return (& $no 'the plan does not parse') }
    $want = Format-SbPath $At
    $cands = @(@($plan.leaves) + @($plan.containers) | Where-Object { $null -ne $_ -and "$($_.id)" -ceq $Widget })
    if ($cands.Count -eq 0) { return (& $no "no '$Widget' in the plan") }
    $reps = @()
    if ($null -ne $plan.PSObject.Properties['repeats']) { $reps = @(foreach ($x in $plan.repeats) { $x }) }
    # The prefix test, on path arrays as text.
    # N2 (jas 1020): a repeat at the root `[]` is a prefix of every path; never
    # index `0..-1`, which in PowerShell counts DOWN and takes the last element.
    $isUnder = { param($inner, $outer) $o = @($outer); $i = @($inner)
        if ($i.Count -le $o.Count) { return $false }
        if ($o.Count -eq 0) { return $true }
        (Format-SbPath $i[0..($o.Count - 1)]) -ceq (Format-SbPath $o) }
    $first = $cands[0]
    $enc = @($reps | Where-Object { & $isUnder $first.path $_.path } | Sort-Object { @($_.path).Count })
    if ($enc.Count -eq 0) { return (& $no "'$Widget' sits in no repeat the plan expands: at names an iteration of one") }
    foreach ($r in $enc) {
        if ($r.elements) { return (& $no "repeat $(Format-SbPath $r.path) ($($r.id)) is a repeat of document elements: name the row by 'row', not 'at'") }
    }
    if ($At.Count -ne $enc.Count) {
        $list = @($enc | ForEach-Object { "$(Format-SbPath $_.path) $($_.id)" }) -join ', '
        return (& $no "at $want names $($At.Count) indices and '$Widget' sits in $($enc.Count) repeat$(if ($enc.Count -ne 1) { 's' }) (${list}): name one per enclosing repeat, outermost first")
    }
    # Level by level: the outermost repeat as listed, then each inner instance
    # at <outer path> + [k] + <the template's suffix between the two repeats>.
    $cur = $enc[0]
    for ($j = 0; $j -lt $At.Count; $j++) {
        if ($At[$j] -ge [int]$cur.rows) { return (& $no "at $want is past the rows: repeat $(Format-SbPath $cur.path) ($($cur.id)) draws $($cur.rows)") }
        if ($j -eq $At.Count - 1) { break }
        $outerLen = @($enc[$j].path).Count
        # N2 (jas 1020): an inner repeat at exactly <outer> + [k] has an EMPTY
        # suffix; a range from $outerLen + 1 down to $outerLen would count down.
        $innerPath = @($enc[$j + 1].path)
        # jas 1022: `@(if ...)`, so an empty suffix is an empty ARRAY, never the
        # AutomationNull an `if` expression returns for an empty branch.
        $suffix = @(if ($innerPath.Count -gt $outerLen + 1) { $innerPath[($outerLen + 1)..($innerPath.Count - 1)] })
        $nextPath = Format-SbPath (@($cur.path) + @($At[$j]) + $suffix)
        $next = @($reps | Where-Object { (Format-SbPath $_.path) -ceq $nextPath })
        if ($next.Count -ne 1) { return (& $no "at $want names no drawn iteration: the plan lists no repeat at $nextPath") }
        $cur = $next[0]
    }
    $surfacePath = @($cur.path) + @($At[$At.Count - 1])
    # N1 (jas 1020, measured): after `&` the rest of a pipeline element is
    # parsed in ARGUMENT mode, so the invocation is parenthesised or the
    # equality arm becomes an argument and never runs.
    $hits = @($cands | Where-Object { (& $isUnder $_.path $surfacePath) -or ((Format-SbPath $_.path) -ceq (Format-SbPath $surfacePath)) })
    if ($hits.Count -eq 0) { return (& $no "at $want names no drawn '$Widget': iteration $(Format-SbPath $surfacePath) holds none") }
    if ($hits.Count -gt 1) { return (& $no "at $want names $($hits.Count) '$Widget' in iteration $(Format-SbPath $surfacePath): this driver will not guess which one") }
    [pscustomobject]@{ Refusal = $null; K = $At[$At.Count - 1]; Surface = "surface $(Format-SbPath $surfacePath)"; Foreach = (Format-SbPath $cur.path); Label = $null; Rows = [int]$cur.rows }
}

# ROW 284: the hand's two choices for a panel_menu step, pure. The tab (whose
# AutomationId `<group>_tab_<panel>` names its group, DockWire.TabAutomationId),
# then the one menu item whose AutomationId is the step's action
# (PanelMenuWire.ItemAutomationId). Each is refused by name unless unique.
function Select-SbDockTab([string[]]$TabIds, [string]$Panel) {
    $no = { param($why) [pscustomobject]@{ Refusal = $why; Group = $null } }
    $suffix = "_tab_$Panel"
    $mine = @($TabIds | Where-Object { $_ -and $_.EndsWith($suffix, [System.StringComparison]::Ordinal) -and $_.Length -gt $suffix.Length })
    if ($mine.Count -eq 0) { return (& $no "no dock tab shows '$Panel': a panel_menu step needs the dock, and the single pane has no group menu") }
    $groups = @($mine | ForEach-Object { $_.Substring(0, $_.Length - $suffix.Length) })
    if ($mine.Count -gt 1) { return (& $no "'$Panel' is tabbed in $($mine.Count) dock groups ($($groups -join ', ')): this driver will not guess which menu a person meant") }
    [pscustomobject]@{ Refusal = $null; Group = $groups[0] }
}
function Select-SbMenuItemByAction([string[]]$ItemIds, [string]$Action, [string]$Panel) {
    $no = { param($why) [pscustomobject]@{ Refusal = $why; Index = -1 } }
    $hits = @(for ($i = 0; $i -lt @($ItemIds).Count; $i++) { if ($ItemIds[$i] -ceq $Action) { $i } })
    if ($hits.Count -eq 0) { return (& $no "no item of '$Panel''s menu dispatches '$Action' ($(@($ItemIds).Count) item(s) shown)") }
    if ($hits.Count -gt 1) { return (& $no "$($hits.Count) items of '$Panel''s menu dispatch '$Action': they differ only by params, which the engine does not report") }
    [pscustomobject]@{ Refusal = $null; Index = $hits[0] }
}

function Format-SbPanelSteps($Panels) {
    @($Panels | ForEach-Object {
        if ($_.menu) { "menu:$($_.menu)" }
        elseif ($_.click) { "click@($($_.x),$($_.y))" }
        elseif ($_.drag) {
            $sx = @($_.xs); $sy = @($_.ys)
            "drag@($($_.x),$($_.y))" + (@(for ($q = 0; $q -lt $sx.Count; $q++) { "($($sx[$q]),$($sy[$q]))" }) -join '')
        }
        elseif ($_.key) { "key:$($_.key)" }
        elseif ($_.panel_menu) { "panel_menu:$($_.panel_menu)/$($_.action)" }
        elseif ($_.dialog) { "dialog:$($_.dialog)/$($_.widget):$($_.event)" + $(if ($_.event -eq 'commit') { "=$($_.value)" } else { '' }) }
        else { "$($_.panel)/$($_.widget)$(if ($null -ne $_.row) { '@[' + (@($_.row) -join ',') + ']' })$(if ($null -ne $_.at) { '#[' + (@($_.at) -join ',') + ']' }):$($_.event)" + $(if ($_.event -eq 'commit') { "=$($_.value)" } else { '' }) }
    }) -join ';'
}

# What send_hand.ps1 does with what UI Automation found for one panel step:
# the panel element by AutomationId (the panel content id), the widget by
# AutomationId inside it, and the patterns the widget's control exposes, by
# their programmatic names (`InvokePatternIdentifiers.Pattern`). Returns the
# action (`Invoke`, `Toggle`, `SelectionItem` for a click; `Value` for a
# commit) or a refusal by name. Pure, so every refusal has a self-test arm.
function Select-SbPanelAction {
    param(
        [string]$Panel, [string]$Widget, [string]$Event,
        [int]$PanelCount, [int]$WidgetCount, [bool]$Enabled,
        [string]$ControlType, [string[]]$Patterns
    )
    $no = { param($why) [pscustomobject]@{ Action = $null; Refusal = $why } }
    if ($PanelCount -eq 0) { return (& $no "panel '$Panel' is not found: no element has that AutomationId (is it the panel the window shows?)") }
    if ($PanelCount -gt 1) { return (& $no "panel '$Panel' is found $PanelCount times: this driver will not guess which one a person meant") }
    if ($WidgetCount -eq 0) { return (& $no "widget '$Widget' is not found in panel '$Panel': no element there has that AutomationId") }
    if ($WidgetCount -gt 1) { return (& $no "widget '$Widget' is found $WidgetCount times in panel '$Panel': this driver will not guess which one a person meant") }
    if (-not $Enabled) { return (& $no "widget '$Widget' ($ControlType) is disabled: a person cannot $Event it") }
    $short = @($Patterns | ForEach-Object { $_ -replace 'PatternIdentifiers\.Pattern$', '' })
    $has = "[$($short -join ', ')]"
    if ($Event -eq 'commit') {
        # AN EDITABLE COMBO (node 31, flask section 445) exposes Value AND a
        # list. SetValue on a text that names an item selects nothing, so the
        # shell's SelectionChanged never runs and the commit is lost (measured:
        # grad_angle_combo, PANEL SENT and no commit row). Its items are plain
        # text (PaneView keeps text items for an editable box), so a person's
        # choice is made by the item's NAME.
        if ($ControlType -eq 'ControlType.ComboBox' -and $short -contains 'Value' -and
            $short -contains 'ExpandCollapse' -and $short -contains 'Selection') {
            return [pscustomobject]@{ Action = 'ChooseByName'; Refusal = $null }
        }
        if ($short -contains 'Value') { return [pscustomobject]@{ Action = 'Value'; Refusal = $null } }
        # A select (jas section 381): a WinUI ComboBox has no Value pattern, and
        # a person commits it by opening the list and choosing an item, which
        # `Select-SbChoiceItem` finds by the option's VALUE.
        if ($short -contains 'ExpandCollapse' -and $short -contains 'Selection') {
            return [pscustomobject]@{ Action = 'Choose'; Refusal = $null }
        }
        return (& $no "widget '$Widget' ($ControlType) has no Value pattern for a commit: it has $has")
    }
    foreach ($a in @('Invoke', 'Toggle', 'SelectionItem')) {
        if ($short -contains $a) { return [pscustomobject]@{ Action = $a; Refusal = $null } }
    }
    & $no "widget '$Widget' ($ControlType) has no Invoke, Toggle or SelectionItem pattern for a click: it has $has"
}

# THE ELEMENTS a UI Automation search found, each once, in the order found (row
# 585). While a pane is being replaced, a search lists the same element twice, by
# the same runtime id (measured on the Windows box 2026-12-18: one Stroke panel
# read as two for 9 to 71 ms in half the runs). An element that has gone by the
# time it is asked is not there. Two elements of one AutomationId are still two.
function Select-SbDistinctElement($Elements) {
    $seen = New-Object 'System.Collections.Generic.HashSet[string]'
    foreach ($e in $Elements) {
        $id = $null
        try { $id = $e.GetRuntimeId() -join '.' } catch { continue }
        if ($seen.Add($id)) { $e }
    }
}

# Before a script's panel steps the hand OPENS their panel as a person does
# (jas section 383): nothing when the panel (AutomationId = its content id)
# is already shown, else a Choose in the pane's selector, `PanePicker`, whose
# items carry the panel content ids. Pure, so each refusal has an arm.
function Select-SbPanelOpen {
    param([string]$Panel, [int]$PanelCount, [int]$PickerCount, [string[]]$PickerPatterns)
    $no = { param($why) [pscustomobject]@{ Action = $null; Refusal = $why } }
    if ($PanelCount -eq 1) { return [pscustomobject]@{ Action = 'Shown'; Refusal = $null } }
    if ($PanelCount -gt 1) { return (& $no "panel '$Panel' is found $PanelCount times: this driver will not guess which one a person meant") }
    if ($PickerCount -eq 0) { return (& $no "panel '$Panel' is not shown, and no PanePicker is found to open it") }
    if ($PickerCount -gt 1) { return (& $no "panel '$Panel' is not shown, and PanePicker is found $PickerCount times: this driver will not guess which one a person meant") }
    $short = @($PickerPatterns | ForEach-Object { $_ -replace 'PatternIdentifiers[.]Pattern$', '' })
    if ($short -contains 'ExpandCollapse' -and $short -contains 'Selection') { return [pscustomobject]@{ Action = 'Choose'; Refusal = $null } }
    & $no "panel '$Panel' is not shown, and PanePicker has no ExpandCollapse and Selection patterns to choose it: it has [$($short -join ', ')]"
}

# What the hand does with what UI Automation found for one MENU step (jas
# sections 389/392), after opening each top menu in turn: the flyout items
# whose AutomationId is the step's node id, whether the one found is enabled,
# and its patterns. Pure, so each refusal has a self-test arm.
function Select-SbMenuItem {
    param([string]$Item, [int]$Found, [bool]$Enabled, [string[]]$Patterns)
    $no = { param($why) [pscustomobject]@{ Action = $null; Refusal = $why } }
    if ($Found -eq 0) { return (& $no "menu item '$Item' is not found in any menu of the menubar: no item has that AutomationId") }
    if ($Found -gt 1) { return (& $no "menu item '$Item' is found $Found times: this driver will not guess which one a person meant") }
    if (-not $Enabled) { return (& $no "menu item '$Item' is disabled: a person cannot choose it") }
    $short = @($Patterns | ForEach-Object { $_ -replace 'PatternIdentifiers[.]Pattern$', '' })
    if ($short -contains 'Invoke') { return [pscustomobject]@{ Action = 'Invoke'; Refusal = $null } }
    & $no "menu item '$Item' has no Invoke pattern: it has [$($short -join ', ')]"
}

# A Choose's second step: the items of the opened list whose AutomationId is
# the commit's value (the shell sets each item's AutomationId to its option's
# VALUE, never its label), and the patterns of the one found. Pure, so each
# refusal has a self-test arm.
function Select-SbChoiceItem {
    # -By 'name' (node 31): an editable combo's items carry no AutomationId,
    # so its item is found by its NAME. A value no item names is TYPED (node
    # 32): into the combo's own text box, committed by Enter, the combo's
    # TextSubmitted path (send_hand.ps1, Invoke-SbChoose).
    param([string]$Widget, [string]$Value, [int]$ItemCount, [string[]]$Patterns, [string]$By = 'id')
    $no = { param($why) [pscustomobject]@{ Action = $null; Refusal = $why } }
    if ($ItemCount -eq 0 -and $By -eq 'name') { return [pscustomobject]@{ Action = 'Type'; Refusal = $null } }
    if ($ItemCount -eq 0) { return (& $no "value '$Value' is not an option of widget '$Widget': no item in its list has that AutomationId") }
    if ($ItemCount -gt 1) { return (& $no "value '$Value' is carried by $ItemCount items of widget '$Widget': this driver will not guess which one a person meant") }
    $short = @($Patterns | ForEach-Object { $_ -replace 'PatternIdentifiers\.Pattern$', '' })
    if ($short -contains 'SelectionItem') { return [pscustomobject]@{ Action = 'Select'; Refusal = $null } }
    & $no "the item '$Value' of widget '$Widget' has no SelectionItem pattern: it has [$($short -join ', ')]"
}

# jas STATUS-flask 1047 item 1: since #1160 a probe read with no document
# open carries doc_state "none" (its doc and selection are null). prove_e2e
# refuses it by name before it takes a selection or a read-back; a probe
# from a shell before #1160 has no doc_state and is read as before.
function Get-SbProbeDocRefusal($Probe) {
    if ($null -ne $Probe -and $null -ne $Probe.PSObject.Properties['doc_state'] -and $Probe.doc_state -eq 'none') {
        return 'doc=none: no document was open at the read'
    }
    return $null
}

# The probe's selection count, counted only from an array: a null selection
# (no document) is 0, never @($null)'s one element.
function Get-SbProbeSelectionCount($Probe) {
    if ($null -eq $Probe -or $Probe.selection -isnot [array]) { return 0 }
    return $Probe.selection.Count
}

# The level-2 oracle: the core's document BYTES against the expected BYTES.
# Never a parsed comparison: `1` against `1.0` is a different read-back, and a
# numeric equality would certify it. The first differing byte is named.
function Compare-SbReadBack([string]$Got, [string]$Want) {
    if ([string]::IsNullOrEmpty($Got)) { return 'NOT RUN(empty read-back)' }
    # THE OPEN'S ARTBOARD (flask STATUS 319). Every reference runner builds a
    # script's setup with the codec, which adds no artboard, so no expected
    # names one; the shell opens the setup as a person does (#461), which adds
    # the at-least-one artboard with a FRESH id, random per run (ARTBOARDS.md).
    # Set aside exactly that one -- named 'Artboard 1', an 8-character base36
    # id -- and only when the expected names no artboards; refuse by name
    # anything else in its place. The receipt says it was set aside.
    $note = ''
    if (-not $Want.Contains('"artboards":') -and $Got.StartsWith('{"artboards":[')) {
        $m = [regex]::Match($Got, '^\{"artboards":\[(\{[^{}\[\]]*\}(?:,\{[^{}\[\]]*\})*)\],')
        if (-not $m.Success) { return 'FAIL(the read-back opens with an artboards member this reader cannot delimit)' }
        $abs = @([regex]::Matches($m.Groups[1].Value, '\{[^{}\[\]]*\}'))
        if ($abs.Count -ne 1) {
            return ('FAIL(the read-back carries {0} artboards where the expected names none; the open adds exactly one)' -f $abs.Count)
        }
        $abId = [regex]::Match($abs[0].Value, '"id":"([^"]*)"').Groups[1].Value
        $abName = [regex]::Match($abs[0].Value, '"name":"([^"]*)"').Groups[1].Value
        if ($abId -cnotmatch '^[0-9a-z]{8}$' -or $abName -cne 'Artboard 1') {
            return ('FAIL(an artboard the expected does not name, and not the one the open adds: id "{0}" name "{1}")' -f $abId, $abName)
        }
        $Got = '{' + $Got.Substring($m.Length)
        $note = '; the open''s artboard set aside'
    }
    # THE MINTED ID (jas, sweep 7). boolean.divide gives each fragment of a split
    # source a FRESH id, so its expected writes "id":"<minted>" there. At each
    # token the read-back must carry an 8-character base36 id, pairwise
    # distinct; every other id stays in the byte comparison, and the counts of
    # ids must agree. Rust's accept_minted_ids and Swift's acceptMintedIds are
    # the same law. The receipt says the ids were accepted.
    if ($Want.Contains('"id":"<minted>"')) {
        $gIds = @([regex]::Matches($Got, '"id":"([^"]*)"'))
        $wIds = @([regex]::Matches($Want, '"id":"([^"]*)"'))
        if ($gIds.Count -ne $wIds.Count) {
            return ('FAIL(the read-back carries {0} ids where the expected names {1})' -f $gIds.Count, $wIds.Count)
        }
        $seen = @{}
        $out = ''
        $at = 0
        for ($k = 0; $k -lt $gIds.Count; $k++) {
            if ($wIds[$k].Groups[1].Value -cne '<minted>') { continue }
            $grp = $gIds[$k].Groups[1]
            if ($grp.Value -cnotmatch '^[0-9a-z]{8}$') {
                return ('FAIL(a minted id is not an 8-character base-36 id: "{0}")' -f $grp.Value)
            }
            if ($seen.ContainsKey($grp.Value)) {
                return ('FAIL(the minted id "{0}" is carried twice; a mint is fresh)' -f $grp.Value)
            }
            $seen[$grp.Value] = $true
            $out += $Got.Substring($at, $grp.Index - $at) + '<minted>'
            $at = $grp.Index + $grp.Length
        }
        $Got = $out + $Got.Substring($at)
        $note += '; minted ids accepted'
    }
    if ($Got -ceq $Want) { return "PASS(bytes=$($Got.Length)$note)" }
    $n = [math]::Min($Got.Length, $Want.Length)
    $i = 0
    while ($i -lt $n -and $Got[$i] -ceq $Want[$i]) { $i++ }
    $g = $Got.Substring($i, [math]::Min(24, $Got.Length - $i))
    $w = $Want.Substring($i, [math]::Min(24, $Want.Length - $i))
    return "FAIL(at byte $i of got=$($Got.Length) want=$($Want.Length): got `"$g`" want `"$w`"$note)"
}

# ---------------------------------------------------------------------------
# The cdylib lane: the ONE cargo invocation that builds the jas_dioxus.dll the
# shell loads. sitting.ps1 and prove_e2e.ps1 both read it, because the last lane
# to touch target/ decides what the shell loads, and a second spelling that
# drifts builds a dll neither certificate names (#335).
# ---------------------------------------------------------------------------
$SbCdylibLane = @('build', '--no-default-features', '--features', 'd2d,ffi', '--lib')

# The path of a build log in $Dir, creating $Dir first: on a fresh clone the
# shell's output directory does not exist until dotnet builds it, and cmd's
# redirect into a missing directory fails before cargo runs.
function New-SbBuildLog([string]$Dir, [string]$Name) {
  New-Item -ItemType Directory -Force -Path $Dir | Out-Null
  Join-Path $Dir $Name
}

# ---------------------------------------------------------------------------
# The box preflight (O97's nightly run; flask STATUS 739 and the helm's ruling)
# ---------------------------------------------------------------------------
# An unattended run can meet a box that cannot take it:
# * the console is locked;
# * a reboot is pending. Windows Update restarted the box once with a user logged
#   on, and a topmost post-update dim then swallowed every press until a hand
#   cleared it;
# * a topmost window sits over the desktop.
# Each of those turns every script into a failure that says nothing about the
# app. So the run asks first, and a box that is not ready reads NOT RUN. Never
# red, and never READY by default: a read that did not happen is NOT RUN too.
#
# The verdict is a PURE function over a snapshot, so every refusal has a
# self-test arm. Read-SbBoxSnapshot gathers the snapshot. Only the window half
# needs session 1 (session 0 sees no desktop), and box_windows.ps1 writes it.

# The topmost windows the shell keeps up on a healthy desktop. Measured in
# session 1 on the Windows box, 2026-11-01: the taskbar was the only one.
$SbShellTopmostClasses = @('Shell_TrayWnd', 'Shell_SecondaryTrayWnd')

# The reboot-pending markers the snapshot reads, as label -> registry key. The
# key's existence is the signal; servicing writes both, and this harness never
# writes either.
$SbRebootKeys = [ordered]@{
    'WU RebootRequired' = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\WindowsUpdate\Auto Update\RebootRequired'
    'CBS RebootPending' = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Component Based Servicing\RebootPending'
}

# Text from outside a verdict (a window's class or process, an unreadable row,
# an item's own verdict) goes inside RED(...) or NOT RUN(...), and the
# dashboard's reader takes those only with a BALANCED parenthesis. So its
# parentheses become brackets.
function ConvertTo-SbParenSafe([string]$Text) { return $Text.Replace('(', '[').Replace(')', ']') }

# 'READY', or 'NOT RUN(box: <reason>; ...)' naming every reason in a fixed
# order: no user, locked, the screen saver, a UAC prompt, reboot pending, the window read's
# findings, then the quiet gate. -MinIdleSeconds is the nightly's: the run drives the console's
# real mouse, so input within that many seconds means someone is at the box.
# 0 (an on-demand run, started by someone who knows) never asks.
# -IgnoreProcess is the nightly's stop re-read (jas's LOW on #826): the shell
# launches topmost, so a shell that outlived a failed item is that item's RED,
# never the box's NOT RUN. The start's read passes nothing and stays strict.
# -IgnoreExplorerPopup is Test-SbBoxNudge's question alone ("would the box be
# READY without it?"); no verdict a run acts on passes it.
. (Join-Path $PSScriptRoot 'screen_saver.ps1')
function Get-SbBoxReadiness {
    param($Snapshot, [int]$MinIdleSeconds = 0, [string[]]$IgnoreProcess = @(), [switch]$IgnoreExplorerPopup)
    $why = New-Object System.Collections.Generic.List[string]
    $console = [int]$Snapshot.ConsoleSession
    if (@($Snapshot.ExplorerSessions) -notcontains $console) {
        $why.Add("no interactive user: explorer is not running in console session $console")
    }
    # By session (jas's LOW 1 on #825): a LogonUI in another session, an RDP
    # login screen, is not the console's lock.
    if (@($Snapshot.LogonUISessions) -contains $console) { $why.Add('locked: LogonUI is running') }
    # A screen saver that asks for a password is a lock too. One that does not is
    # no reason: the hand ends it before it presses (screen_saver.ps1).
    $saver = Get-SbSaverReason $Snapshot.WindowRows
    if ($saver) { $why.Add($saver) }
    # A UAC prompt is drawn on the secure desktop, which the session-1 window
    # read cannot see (jas's LOW 2), but consent.exe runs in the session it
    # prompts, so it is read there.
    if (@($Snapshot.ConsentSessions) -contains $console) { $why.Add('a UAC prompt is up: consent.exe') }
    $reboot = @($Snapshot.RebootPending | Where-Object { $_ })
    if ($reboot.Count -gt 0) { $why.Add("reboot pending: $($reboot -join ', ')") }
    foreach ($r in @(Get-SbBoxWindowReasons $Snapshot.WindowRows $console $IgnoreProcess -IgnoreExplorerPopup:$IgnoreExplorerPopup)) { $why.Add($r) }
    if ($MinIdleSeconds -gt 0) {
        $idle = @(@($Snapshot.WindowRows) | Where-Object { $null -ne $_ } | ForEach-Object { "$_".TrimEnd() } | Where-Object { $_ -cmatch '^BOX IDLE ' })
        if ($idle.Count -eq 0) { $why.Add('the window read wrote no BOX IDLE row') }
        elseif ($idle[0] -cnotmatch '^BOX IDLE seconds=(\d+)$') { $why.Add("unreadable window row: '$(ConvertTo-SbParenSafe $idle[0])'") }
        elseif ([long]$Matches[1] -lt $MinIdleSeconds) { $why.Add("in use: the last input was $($Matches[1]) s ago, under $MinIdleSeconds") }
    }
    if ($why.Count -eq 0) { return 'READY' }
    return "NOT RUN(box: $($why -join '; '))"
}

# Whether ONE pointer move is worth making before the box is read again. An
# explorer popup stays up until the next input (flask STATUS-flask 978), and an
# unattended box gets none: on 2026-12-11, 12-12 and 12-13 one ended the night
# at its first read. The taskbar's own tooltips do it: over the clock and the
# tray they are 105 to 200 wide (measured 12-16), past the 96 the gate excuses,
# and a pointer left there keeps one up. True only when such a popup is
# the SOLE reason the box is not READY, so the move can change the answer, and
# the quiet gate was asked and passed, so nobody's pointer is moved under them.
function Test-SbBoxNudge {
    param($Snapshot, [int]$MinIdleSeconds = 0)
    if ($MinIdleSeconds -le 0) { return $false }
    if ((Get-SbBoxReadiness $Snapshot -MinIdleSeconds $MinIdleSeconds) -eq 'READY') { return $false }
    return ((Get-SbBoxReadiness $Snapshot -MinIdleSeconds $MinIdleSeconds -IgnoreExplorerPopup) -eq 'READY')
}

# The nightly's start: read the box until it is READY or the limit is reached.
# Returns @{Verdict; Reads; Nudged; First}; Nudged is '' or what the moving read
# wrote about its own move. The box, the sleep and the clock are passed in, so
# the self-test drives every path with no desktop:
#   -Read    { param([bool]$Move) <a snapshot> }   $true moves the pointer first
#   -Sleep   { param([int]$Pause) }                minutes
#   -Minutes { <minutes since the run started> }
# * The move is made at most ONCE a night. The read right after it does not ask
#   the quiet gate, because the last input is then the move itself. If the popup
#   outlives it, the next reads can also say "in use" for the length of the
#   floor: that input is this harness's own, and nudged=1[...] on the receipt
#   says so.
# * With no quiet floor (0, an attended run) the first read is the answer.
# * The last read falls on the limit, never past it.
function Wait-SbBoxReady {
    param([scriptblock]$Read, [scriptblock]$Sleep, [scriptblock]$Minutes,
          [int]$MinIdleSeconds = 0, [int]$RecheckMinutes = 0, [int]$EveryMinutes = 5)
    $first = ''
    $count = 0
    $nudged = ''
    while ($true) {
        $snap = & $Read $false
        $count++
        $verdict = Get-SbBoxReadiness $snap -MinIdleSeconds $MinIdleSeconds
        if (-not $first) { $first = $verdict }
        if (-not $nudged -and (Test-SbBoxNudge $snap $MinIdleSeconds)) {
            $snap = & $Read $true
            $row = @(@($snap.WindowRows) | Where-Object { "$_" -cmatch '^BOX NUDGE ' } | Select-Object -First 1)
            $nudged = if ($row.Count -gt 0) { "$($row[0])".Substring(10).Trim() } else { 'no BOX NUDGE row' }
            $count++
            $verdict = Get-SbBoxReadiness $snap
        }
        if ($verdict -eq 'READY' -or $MinIdleSeconds -le 0) { break }
        if (([double](& $Minutes) + $EveryMinutes) -gt $RecheckMinutes) { break }
        $null = & $Sleep $EveryMinutes
    }
    return @{ Verdict = $verdict; Reads = $count; Nudged = $nudged; First = $first }
}

# The receipt's record of a start that took more than one read: what the box
# said FIRST, which line 1 no longer carries. Empty for a single read, so a
# night that was ready at once writes today's receipt, byte for byte.
function Get-SbBoxRecheckLine($Wait, [double]$Minutes) {
    if ($Wait.Reads -le 1) { return '' }
    "BOX-RECHECK reads=$($Wait.Reads) minutes=$([math]::Round($Minutes, 1)) nudged=$(if ($Wait.Nudged) { "1[$($Wait.Nudged)]" } else { '0' }) first=$($Wait.First) (report: line 1 carries the last read)"
}

# ---------------------------------------------------------------------------
# The nightly run's verdict (O97; nightly.ps1)
# ---------------------------------------------------------------------------
# One run reads GREEN, RED or NOT RUN, and the three are kept apart because
# they go to different places: RED to jas's queue, NOT RUN reported and paged
# to no one. NOT RUN when:
# * the box was not ready at the start (-Box);
# * the box went not ready mid-run (-Stop: the runner re-reads the box after
#   any failure and stops there);
# * the run is torn (fewer results than the corpus holds), or the corpus is empty.
# A build failure is RED: main that does not build on Windows is jas's to know.
function Get-SbNightlyVerdict {
    param(
        [string]$Box,
        [string]$Stop = '',
        [string]$Build = '',
        [string[]]$Items = @(),
        [int]$ItemsWanted,
        $Panels = @(),
        [int]$PanelsWanted,
        # Dialogs at level 2 (flask STATUS 749), as panels are: @{Panel; Exit}.
        # With none wanted the receipt is today's, byte for byte.
        $Dialogs = @(),
        [int]$DialogsWanted = 0
    )
    if ($Box -ne 'READY') { return $Box }
    if ($Stop) { return $Stop }
    if ($Build) { return "RED(build: $Build)" }
    if ($ItemsWanted + $PanelsWanted + $DialogsWanted -eq 0) { return 'NOT RUN(empty: the corpus has 0 items and 0 panels)' }
    $items = @($Items | Where-Object { $_ })
    $panels = @($Panels | Where-Object { $null -ne $_ })
    $dialogs = @($Dialogs | Where-Object { $null -ne $_ })
    if ($items.Count -lt $ItemsWanted -or $panels.Count -lt $PanelsWanted -or $dialogs.Count -lt $DialogsWanted) {
        if ($DialogsWanted -gt 0) {
            return "NOT RUN(torn: $($items.Count) of $ItemsWanted items, $($panels.Count) of $PanelsWanted panels and $($dialogs.Count) of $DialogsWanted dialogs ran)"
        }
        return "NOT RUN(torn: $($items.Count) of $ItemsWanted items and $($panels.Count) of $PanelsWanted panels ran)"
    }
    $certified = 0
    $first = ''
    foreach ($line in $items) {
        if ($line -cmatch ' verdict=CERTIFIED( |$)') { $certified++; continue }
        if (-not $first) {
            $name = if ($line -cmatch ' item=(\S+)') { $Matches[1] } else { '(unnamed)' }
            $v = if ($line -cmatch ' verdict=(.+?)(?= gaps=| screenshot=| date=|$)') { $Matches[1] } else { '(no verdict)' }
            $first = "item $(ConvertTo-SbParenSafe $name) $(ConvertTo-SbParenSafe $v)"
        }
    }
    $ok = 0
    foreach ($p in $panels) {
        if ([int]$p.Exit -eq 0) { $ok++; continue }
        if (-not $first) { $first = "panel $($p.Panel) exit=$($p.Exit)" }
    }
    $dok = 0
    foreach ($d in $dialogs) {
        if ([int]$d.Exit -eq 0) { $dok++; continue }
        if (-not $first) { $first = "dialog $($d.Panel) exit=$($d.Exit)" }
    }
    $counts = "items=$certified/$($items.Count) panels=$ok/$($panels.Count)"
    if ($DialogsWanted -gt 0) { $counts += " dialogs=$dok/$($dialogs.Count)" }
    # GREEN takes no parenthesis: the word, a space, the counts (the dashboard's
    # reader takes a parenthesis only after RED or NOT RUN).
    if (-not $first) { return "GREEN $counts" }
    return "RED($counts; first: $first)"
}

# The ENGINE-OPENED dialogs (flask 795, jas 796 (a)): each dialog no menubar
# item opens, run by `rendered_tree.ps1 -EngineOpen` with {} params, as
# @{Dialog; Exit; Out} (Out = rendered_tree's lines). Three states, all printed:
# PASS is exit 0 with compared>0 (and carries the count); a PASS at compared=0
# compares nothing and is a NOT RUN that says so; a VERDICT of REFUSED or NOT
# RUN is NOT RUN, never a FAIL; anything else is FAIL. One classifier serves
# the advisory line AND the gating verdict (promotion, jas 796 and 826), so
# the two can never disagree about a dialog.
function Get-SbEngineDialogState {
    param($Run)
    $outLines = @($Run.Out | ForEach-Object { "$_".TrimEnd() })
    # jas 799 note 1: an engine refusal is the shell's own row, carried in the
    # launch's output; its status and error are the reason, not plan=False.
    $refusal = @($outLines | Where-Object { $_ -cmatch 'RUSTFAIL DIALOG OPEN REFUSED ' } | Select-Object -First 1)
    if ($refusal.Count -gt 0) {
        # jas 802 (A), 804: a refusal with no status= is the SHELL's (no engine,
        # or a malformed knob); its reason is the text after `--`.
        if ($refusal[0] -cnotmatch ' status=' -and $refusal[0] -cmatch ' -- (.*?)(?= ui-tid=|$)') {
            return @{ State = 'NOTRUN'; Text = "$($Run.Dialog)(shell refused: $(ConvertTo-SbParenSafe $Matches[1]))" }
        }
        $st = if ($refusal[0] -cmatch ' status=(\S+)') { $Matches[1] } else { '?' }
        $er = if ($refusal[0] -cmatch ' error=(.*?)(?= ui-tid=|$)') { $Matches[1] } else { '?' }
        return @{ State = 'NOTRUN'; Text = "$($Run.Dialog)(engine refused: status=$st error=$(ConvertTo-SbParenSafe $er))" }
    }
    $v = @($outLines | Where-Object { $_ -cmatch '^VERDICT: ' } | Select-Object -First 1)
    $vt = if ($v.Count -gt 0) { $v[0].Substring(9) } else { '' }
    if ($vt -cmatch '^(REFUSED|NOT RUN)') { return @{ State = 'NOTRUN'; Text = "$($Run.Dialog)($(ConvertTo-SbParenSafe $vt))" } }
    if ($vt -cnotmatch '^compared=(\d+) mismatches=(\d+)') { return @{ State = 'NOTRUN'; Text = "$($Run.Dialog)(no verdict row)" } }
    $compared = [int]$Matches[1]
    if ([int]$Run.Exit -eq 0) {
        if ($compared -eq 0) { return @{ State = 'NOTRUN'; Text = "$($Run.Dialog)(a pass at compared=0 compares nothing)" } }
        return @{ State = 'PASS'; Text = "$($Run.Dialog)($compared)" }
    }
    # jas 799 note 2: a FAIL at mismatches=0 is exit 1 from KINDS or GAPS
    # alone, so the verdict that failed it is named beside the counts.
    $because = @($outLines | Where-Object { $_ -cmatch '^(KINDS-VERDICT|GAPS): ' -and $_ -cnotmatch ': PASS' })
    $tail = if ($because.Count -gt 0) { '; ' + (($because | ForEach-Object { ConvertTo-SbParenSafe $_ }) -join '; ') } else { '' }
    return @{ State = 'FAIL'; Text = "$($Run.Dialog)($(ConvertTo-SbParenSafe $vt)$tail)" }
}

# A PROMOTED engine dialog's run as a gating dialog run (jas 796, 826): exit 0
# for PASS, 1 for FAIL, 2 for NOT RUN. A promoted dialog that stops running is
# a regression, so its NOT RUN is never 0.
function ConvertTo-SbGatingDialogRun {
    param($Run)
    $exit = switch ((Get-SbEngineDialogState $Run).State) { 'PASS' { 0 } 'FAIL' { 1 } default { 2 } }
    @{ Panel = "$($Run.Dialog)"; Exit = $exit }
}

# The promotion list (`e2e_baselines/engine_dialogs_promoted.json`, jas 796,
# 826): the engine dialogs that GATE. Every id must be among the uncovered
# dialogs tonight (Known); one that is not, a duplicate, or a list with no
# `promoted` array is REFUSED by name, never dropped.
function Get-SbPromotedEngineDialogs {
    param([string]$Json, [string[]]$Known = @())
    $doc = $Json | ConvertFrom-Json
    if ($null -eq $doc.PSObject.Properties['promoted']) { return 'REFUSED: the promotion list has no promoted array' }
    $seen = @{}
    $ids = @()
    foreach ($id in @($doc.promoted)) {
        $id = "$id"
        if ($seen.ContainsKey($id)) { return "REFUSED: promoted engine dialog $id is listed twice" }
        $seen[$id] = $true
        if ($Known -cnotcontains $id) { return "REFUSED: promoted engine dialog $id is not among the uncovered dialogs (moved to a menubar opener, or renamed?)" }
        $ids += $id
    }
    return ,$ids
}

# The ENGINE-DIALOGS receipt line: every engine dialog's state, gating or not.
# `promoted=<p>` counts the runs whose dialog gates (Promoted); the rest are
# advisory. A short run is torn, never a smaller denominator. Empty when none
# are wanted.
# jas STATUS-flask 1050 item 1: line 1 folds every gating body line, and no
# tool reds on these two, so each says in its own text that it is a report.
$SbEngineDialogsReport = '(report: line 1 gates only a promoted dialog)'
function Get-SbNightlyCorpusLine([int]$Items, [int]$Panels, [int]$Dialogs, [int]$Uncovered, [int]$Promoted) {
    "CORPUS items=$Items panels=$Panels dialogs=$Dialogs dialogs-uncovered=$Uncovered promoted=$Promoted (report: line 1 is checked against these counts)"
}

function Get-SbEngineDialogsLine {
    param($Runs = @(), [int]$Wanted = 0, [string[]]$Promoted = @())
    if ($Wanted -eq 0) { return '' }
    $runs = @($Runs | Where-Object { $null -ne $_ })
    if ($runs.Count -lt $Wanted) { return "ENGINE-DIALOGS NOT RUN(torn: $($runs.Count) of $Wanted engine dialogs ran) $SbEngineDialogsReport" }
    $pass = @(); $fail = @(); $notrun = @(); $gating = 0
    foreach ($r in $runs) {
        if ($Promoted -ccontains "$($r.Dialog)") { $gating++ }
        $st = Get-SbEngineDialogState $r
        switch ($st.State) { 'PASS' { $pass += $st.Text } 'FAIL' { $fail += $st.Text } default { $notrun += $st.Text } }
    }
    $show = { param($xs) if ($xs.Count -eq 0) { '-' } else { $xs -join ',' } }
    "ENGINE-DIALOGS engine-dialogs=$($pass.Count)/$($runs.Count) fail=$($fail.Count) notrun=$($notrun.Count) promoted=$gating " +
        "pass=$(& $show $pass) fail=$(& $show $fail) notrun=$(& $show $notrun) witness=default-render(params {}) $SbEngineDialogsReport"
}

# The panel ids the nightly walks, from the panel specs' texts (in file order):
# each spec's top-level `id:`. A spec without one is REFUSED, never dropped,
# so a panel can never leave the run silently.
function Get-SbPanelIdsFromSpecs([string[]]$Texts) {
    $ids = @()
    for ($i = 0; $i -lt $Texts.Count; $i++) {
        $hit = @(($Texts[$i] -split "`r?`n") | Where-Object { $_ -cmatch '^id:\s*(\S+)\s*$' } | Select-Object -First 1)
        if ($hit.Count -eq 0) { return "REFUSED: spec $($i + 1) of $($Texts.Count) has no top-level id" }
        $null = $hit[0] -cmatch '^id:\s*(\S+)\s*$'
        $ids += $Matches[1]
    }
    return $ids
}

# The window half of the verdict, over the rows box_windows.ps1 writes:
#   BOX WINDOWS session=<n> screen=<l>,<t>,<r>,<b> topmost=<count>
#   TOPMOST process=<name> rect=<l>,<t>,<r>,<b> class=<class, to end of line>
# The header is the artifact only a real read emits, so its absence is NOT RUN.
# The read must come from the console session and must carry exactly the
# TOPMOST rows it counts. An unreadable row is named, never skipped. A topmost
# window that is not the shell's and overlaps the screen is an intruder; one
# wholly off it (a minimized window sits at -32000) cannot take a press.
# The refusal carries the window's owner and rect: three nights of receipts
# (2026-12-11 to 12-13) named only a class and a process, and nobody could say
# which popup had been up. A row with no owner field reads owner=unread.
function Get-SbBoxWindowReasons {
    param($Rows, [int]$Console, [string[]]$IgnoreProcess = @(), [switch]$IgnoreExplorerPopup)
    $rows = @($Rows | Where-Object { $null -ne $_ } | ForEach-Object { "$_".TrimEnd() } | Where-Object { $_ -ne '' })
    $head = @($rows | Where-Object { $_ -cmatch '^BOX WINDOWS ' })
    if ($head.Count -eq 0) { return @('the session-1 window read wrote no BOX WINDOWS row') }
    if ($head.Count -gt 1) { return @("the window read is torn: $($head.Count) BOX WINDOWS rows") }
    if ($head[0] -cnotmatch '^BOX WINDOWS session=(\d+) screen=(-?\d+),(-?\d+),(-?\d+),(-?\d+) topmost=(\d+)$') {
        return @("unreadable window row: '$(ConvertTo-SbParenSafe $head[0])'")
    }
    $session = [int]$Matches[1]
    $sL = [int]$Matches[2]; $sT = [int]$Matches[3]; $sR = [int]$Matches[4]; $sB = [int]$Matches[5]
    $want = [int]$Matches[6]
    if ($session -ne $Console) { return @("the window read ran in session $session, not console session $Console") }
    $tops = @($rows | Where-Object { $_ -cmatch '^TOPMOST ' })
    if ($tops.Count -ne $want) { return @("the window read is torn: topmost=$want but $($tops.Count) TOPMOST row(s)") }
    $out = @()
    foreach ($row in $tops) {
        if ($row -cnotmatch '^TOPMOST process=(\S+) rect=(-?\d+),(-?\d+),(-?\d+),(-?\d+) (?:owner=(\S+) )?class=(.+)$') {
            $out += "unreadable window row: '$(ConvertTo-SbParenSafe $row)'"
            continue
        }
        $proc = $Matches[1]; $owner = "$($Matches[6])"; $cls = $Matches[7]
        $wL = [int]$Matches[2]; $wT = [int]$Matches[3]; $wR = [int]$Matches[4]; $wB = [int]$Matches[5]
        if ($SbShellTopmostClasses -ccontains $cls) { continue }
        # Row 199 (flask STATUS-flask 978): the taskbar's hover popup, which every
        # app stop leaves up until the next input. Only its shape is excused: the
        # taskbar's own window owns it and it is no larger than 96x96.
        # The rect is box_windows.ps1's own unit: it runs DPI-UNAWARE (2560x1440 on a
        # 3840x2160 panel), so the popup reads 54x42 at any display scale. Making that
        # reader DPI-aware would scale it past 96 at 200% (jas STATUS-flask 980).
        if ($proc -eq 'explorer' -and $cls -ceq 'Xaml_WindowedPopupClass' -and $owner -ceq 'Shell_TrayWnd' `
            -and ($wR - $wL) -le 96 -and ($wB - $wT) -le 96) { continue }
        if ($IgnoreExplorerPopup -and $proc -eq 'explorer' -and $cls -ceq 'Xaml_WindowedPopupClass') { continue }
        if (@($IgnoreProcess) -contains $proc) { continue }
        if ($wR -le $sL -or $wL -ge $sR -or $wB -le $sT -or $wT -ge $sB) { continue }
        $ownerText = if ($owner) { ConvertTo-SbParenSafe $owner } else { 'unread' }
        $out += "a topmost window is up: class=$(ConvertTo-SbParenSafe $cls) process=$(ConvertTo-SbParenSafe $proc) owner=$ownerText rect=$wL,$wT,$wR,$wB"
    }
    return $out
}

# Gather the snapshot Get-SbBoxReadiness judges. Session 0's half is read here;
# the window rows come from box_windows.ps1, run in the console session through
# an Interactive scheduled task, the same route the app is launched by. No
# interactive user means the task never runs and no header is written, which
# the verdict reads as NOT RUN. -RebootKeys exists for the live arm: the real
# keys cannot be set without telling Windows a reboot is owed. -Nudge has
# box_windows.ps1 move the pointer before it reads (Test-SbBoxNudge decides).
function Read-SbBoxSnapshot {
    param(
        [string]$WindowsOut = (Join-Path $env:TEMP "jas-sb-box-windows-$PID.txt"),
        [int]$TimeoutSeconds = 20,
        $RebootKeys = $SbRebootKeys,
        [switch]$Nudge
    )
    if (-not ('SbBoxNative' -as [type])) {
        Add-Type -TypeDefinition @'
using System.Runtime.InteropServices;
public static class SbBoxNative {
    [DllImport("kernel32.dll")] public static extern uint WTSGetActiveConsoleSessionId();
}
'@
    }
    $console = [int][SbBoxNative]::WTSGetActiveConsoleSessionId()
    $explorer = @(Get-Process explorer -ErrorAction SilentlyContinue | ForEach-Object { $_.SessionId })
    $logonUi = @(Get-Process LogonUI -ErrorAction SilentlyContinue | ForEach-Object { $_.SessionId })
    $consent = @(Get-Process consent -ErrorAction SilentlyContinue | ForEach-Object { $_.SessionId })
    $reboot = @($RebootKeys.Keys | Where-Object { Test-Path -LiteralPath $RebootKeys[$_] })

    Remove-Item -LiteralPath $WindowsOut -ErrorAction SilentlyContinue
    $task = 'jas-sb-box-windows'
    $arg = '-WindowStyle Hidden -NoProfile -ExecutionPolicy Bypass -File "' +
        (Join-Path $PSScriptRoot 'box_windows.ps1') + '" -Out "' + $WindowsOut + '"' + $(if ($Nudge) { ' -Nudge' } else { '' })
    $rows = $null
    try {
        $principal = New-ScheduledTaskPrincipal -UserId (Get-SbUid) -LogonType Interactive -RunLevel Limited
        Register-ScheduledTask -TaskName $task -Principal $principal -Force -ErrorAction Stop `
            -Action (New-SbSession1Action $arg) | Out-Null
        Start-ScheduledTask -TaskName $task -ErrorAction Stop
        $sw = [System.Diagnostics.Stopwatch]::StartNew()
        while (-not (Test-Path -LiteralPath $WindowsOut) -and $sw.Elapsed.TotalSeconds -lt $TimeoutSeconds) {
            Start-Sleep -Milliseconds 250
        }
        if (Test-Path -LiteralPath $WindowsOut) { $rows = @(Get-Content -LiteralPath $WindowsOut) }
    } catch {
        $rows = $null
    } finally {
        Remove-SbTask $task
    }
    return @{ ConsoleSession = $console; ExplorerSessions = $explorer; LogonUISessions = $logonUi;
              ConsentSessions = $consent; RebootPending = $reboot; WindowRows = $rows }
}

# ---------------------------------------------------------------------------
# jas STATUS-flask 932 item 1: A PROVING RUN READS NO SAVED LIBRARY.
# Since row 149 the shell merges the libraries saved under its data root
# (`%LOCALAPPDATA%\Jas`) into the bundle's at launch, so a person's saves were an
# input to every certificate on that box. prove_e2e makes a fresh empty root per
# run (New-SbLibraryRoot), hands it to the shell as SB_LIBRARY_ROOT (forwarded,
# like every SB_* knob), requires the launch row to read 0/0/0 at that root
# (Test-SbLibraryRow), and removes it afterwards (Remove-SbLibraryRoot).
# ---------------------------------------------------------------------------

# A fresh, empty directory `sb-libroot-<32 hex>` directly under the temp folder.
function New-SbLibraryRoot {
    $d = Join-Path ([IO.Path]::GetTempPath()) ('sb-libroot-' + [guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Path $d | Out-Null
    return $d
}

# Deletes a root New-SbLibraryRoot made, with whatever a run saved in it. ANY OTHER
# PATH IS REFUSED BY NAME and left in place: the shape (leaf name and parent) is
# the whole test, so a slip can never reach the person's own data root.
function Remove-SbLibraryRoot([string]$Root) {
    $ok = $Root -and ((Split-Path $Root -Leaf) -match '^sb-libroot-[0-9a-f]{32}$') -and
          ((Split-Path $Root -Parent).TrimEnd('\') -eq ([IO.Path]::GetTempPath()).TrimEnd('\'))
    if (-not $ok) { return 'REFUSED(not a root New-SbLibraryRoot made)' }
    if (Test-Path $Root) { Remove-Item -Path $Root -Recurse -Force }
    return 'removed'
}

# The shell's launch row against the run's root: PASS only for 0/0/0 AT that root.
# No row or a refusal is NOT RUN (the isolation was not shown), never a PASS.
function Test-SbLibraryRow([string]$Row, [string]$Root) {
    if (-not $Row) { return 'NOT RUN(no USER LIBRARIES row)' }
    if ($Row -match 'RUSTFAIL') { return "NOT RUN($($Row.Trim()))" }
    if ($Row -notmatch 'USER LIBRARIES brush=(\d+) swatch=(\d+) gradient=(\d+) root=(.+)$') { return "NOT RUN(unreadable row: $($Row.Trim()))" }
    $counts = [ordered]@{ brush = [int]$Matches[1]; swatch = [int]$Matches[2]; gradient = [int]$Matches[3] }
    $at = $Matches[4].Trim()
    if ($at -ne $Root) { return "FAIL(root=$at, want $Root)" }
    $nonzero = @($counts.Keys | Where-Object { $counts[$_] -ne 0 } | ForEach-Object { "$_=$($counts[$_])" })
    if ($nonzero.Count) { return "FAIL($($nonzero -join ' '); a proving run reads no saved library)" }
    return 'PASS'
}
