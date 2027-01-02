using SbWinUi;

// ===========================================================================
// THE TITLE ORACLE'S RULE, DRIVEN
// ===========================================================================
//
// ⛔ WHAT THIS FILE IS ABOUT. On kenai 2026-09-04 the session-1 title oracle
// read FAIL on THREE RUNS THAT SUCCEEDED -- `retained`, `stall` and the o6
// squeeze. `Report` wrote the LAST row into the window title, and each of those
// scenes ended on a row that carried no verdict, so the title the oracle read
// said nothing and the rule `| RUSTOK` correctly refused it.
//
// PR #118 repaired that by putting `RUSTOK `/`RUSTFAIL ` in front of the three
// completion rows BY NAME. That is the same repair shape as #115's, one row on,
// and #117 already recorded what it costs: a later wave adds a row, the row is
// last, and the oracle goes dark again. `Report` still has 20-odd callers with
// no verdict on them (`SCALE CHANGED`, `DUMP`, `FIRST-PRESENT`, `RESIZE STEP`,
// `UI-STALL DONE`, `NOT RUN: no gesture`, `POINTER CAPTURE-LOST`, ...), and any
// of them landing last blanks the verdict again.
//
// ⇒ THE DEFECT IS NOT WHICH ROWS CARRY A VERDICT. IT IS THAT THE TITLE CARRIES
//   THE LAST ROW'S VERDICT AT ALL. The title's verdict is a property of the RUN.
//   `TitleVerdict.Fold` makes it one: a verdict-bearing row SETS it, and a
//   verdict-less row leaves it exactly as it was while still updating the text.
//
// ⛔ AND THE FOLD IS DELIBERATELY NOT STICKY-ON-FAIL. O5's refusals are CORRECT
// behaviour reported as `RUSTFAIL` (`SB_TOOL` refused, `SB_SIZE` pinned): a
// sticky fail would turn every O5 run red by design. Masking is answered by
// COUNTING instead -- the composed title carries `fails=N` whenever any fail row
// has been seen, so an OK that follows a failure cannot hide it.

static class Program
{
    static int _passed;
    static int _failed;

    // The oracle's required substring, BYTE-IDENTICAL to `sitting.ps1:96`
    // (`$title = 'JAS S-B MATERIALIZER CHECKPOINT 3 | RUSTOK'`). Written out
    // rather than composed from `TitleVerdict`'s own pieces: a constant built
    // from the subject cannot disagree with the subject, which is the whole
    // thing this constant exists to check.
    const string OracleRequires = "JAS S-B MATERIALIZER CHECKPOINT 3 | RUSTOK";
    const string VerifyTitle = "JAS S-B MATERIALIZER CHECKPOINT 3";

    static void Check(string name, bool ok, string detail)
    {
        if (ok) { _passed++; Console.WriteLine($"  pass  {name}"); }
        else { _failed++; Console.WriteLine($"  FAIL  {name}  --  {detail}"); }
    }

    /// <summary>A nullable reading as a printable token, so "(null)" is a CASE
    /// and not an empty string that an absent value would also produce.</summary>
    static string Show(string? v) => v ?? "(null)";

    static string ShowPreview((string Viewbox, string Svg)? p) =>
        p is { } v ? v.Viewbox + "|" + v.Svg : "(null)";

    static string ShowRgb((byte R, byte G, byte B)? c) => c is { } v ? $"{v.R},{v.G},{v.B}" : "(null)";

    static void Eq(string name, string expected, string actual) =>
        Check(name, expected == actual, $"expected '{expected}', got '{actual}'");

    // W2b-2's readers. Each returns a value that FAILS the case it feeds on
    // bytes that do not parse, rather than throwing: a throw would end the run
    // and hide every case after it.
    static System.Text.Json.JsonDocument? Parse(byte[] bytes)
    {
        try { return System.Text.Json.JsonDocument.Parse(bytes); }
        catch (System.Text.Json.JsonException) { return null; }
    }

    static string? Str(System.Text.Json.JsonDocument doc, string key) =>
        doc.RootElement.ValueKind == System.Text.Json.JsonValueKind.Object
        && doc.RootElement.TryGetProperty(key, out var v)
        && v.ValueKind == System.Text.Json.JsonValueKind.String
            ? v.GetString()
            : null;

    static bool? Bool(System.Text.Json.JsonDocument doc, string key) =>
        doc.RootElement.ValueKind == System.Text.Json.JsonValueKind.Object
        && doc.RootElement.TryGetProperty(key, out var v)
        && (v.ValueKind == System.Text.Json.JsonValueKind.True
            || v.ValueKind == System.Text.Json.JsonValueKind.False)
            ? v.GetBoolean()
            : null;

    static string Show(System.Text.Json.JsonDocument? doc) =>
        doc is null ? "(unparseable)" : doc.RootElement.GetRawText();

    static string Decode(string token)
    {
        try { return System.Text.Json.JsonSerializer.Deserialize<string>(token) ?? "(null)"; }
        catch (System.Text.Json.JsonException) { return $"(not a JSON string: {token})"; }
    }

    // W2b-3: a split knob as one comparable string; a refusal is `(null)`.
    static string ShowSplit((string Widget, string Text)? split) =>
        split is { } s ? $"{s.Widget}|{s.Text}" : "(null)";

    // Fold a whole run's rows, which is what `Report` does one call at a time.
    static TitleVerdict Run(params string[] rows)
    {
        var v = TitleVerdict.Empty;
        foreach (var r in rows) { v = TitleVerdict.Fold(v, r); }
        return v;
    }

    static int Main()
    {
        // -- the three kenai rows, by name --------------------------------
        //
        // These are the runs that FAILED while succeeding. Each is the real
        // shape: a verdict-bearing row, then the scene's own last row with no
        // verdict on it. Under the old rule the title ended verdict-less.

        Eq("retained: a verdict-less A' row does not blank the RUSTOK before it",
            "RUSTOK",
            Run("RUSTOK REPAINT events_total=3 frames=1 surface=2858x1429",
                "A' scene=retained surface=2858x1429 ui-tid=1 render-tid=2").Verdict);

        Eq("stall: UI-STALL DONE does not blank the verdict before it",
            "RUSTOK",
            Run("RUSTOK STALL render-stall=20000ms stall-tid=2",
                "UI-STALL DONE ui-stall=20000ms stall-tid=1").Verdict);

        Eq("o6: the squeeze's request row does not blank the verdict before it",
            "RUSTOK",
            Run("RUSTOK SQUEEZE delivered NONE (requested height 35)",
                "SQUEEZE requesting window height 35 (status row) from 953").Verdict);

        // -- the class, not the three instances ---------------------------
        //
        // Every verdict-less caller `Report` has. If the rule is right these
        // cannot matter, and that is the assertion: the NEXT wave's new row is
        // covered before it is written.

        foreach (var row in new[] {
            "SCALE CHANGED composition-scale=1.5x1.5 dpi-for-window=144",
            "DUMP sb-doc-after.json bytes=8123 ui-tid=1",
            "FIRST-PRESENT surface=2858x1429 present-tid=2",
            "RESIZE STEP 2/3 '1000x600' -> window 1000x600",
            "RESIZE DEFERRED 1000x600 — no surface yet policy=DEFER",
            "RESIZE REFUSED 0x600 — surface stays 2858x1429",
            "STALL ARMED render-stall=20000ms ui-stall=0ms",
            "SYNTH-DRAG scene=pointer spec='7' k=7 press@=(37.0,23.0)",
            "POINTER CAPTURE-LOST reason=Canceled id=1 device=Mouse",
            "NOT RUN: no gesture (no -Hand) scene=retained mutation=NONE",
            "STARTUP dpi-awareness=PER_MONITOR_AWARE dpi-for-window=144",
        })
        {
            Eq($"verdict-less row carries the verdict: '{row.Split(' ')[0]}'",
                "RUSTOK", Run("RUSTOK BENCHMARK frames=60", row).Verdict);
        }

        // -- the other half of the rule: no false OK ----------------------

        Eq("a run with no verdict-bearing row at all is PENDING, never OK",
            "RUSTPENDING",
            Run("STARTUP dpi-for-window=144", "FIRST-PRESENT surface=2858x1429").Verdict);

        Eq("the empty fold is PENDING",
            "RUSTPENDING", TitleVerdict.Empty.Verdict);

        Eq("a fail row sets the verdict to RUSTFAIL",
            "RUSTFAIL",
            Run("RUSTOK BENCHMARK frames=60", "RUSTFAIL SetSwapChain threw").Verdict);

        Eq("RECEIPT-LOST is a failure of the measurement, so it reads RUSTFAIL",
            "RUSTFAIL",
            Run("RUSTOK BENCHMARK frames=60",
                "RECEIPT-LOST IOException | RUSTOK GOLDENS 21/21").Verdict);

        Eq("SBFAIL is a fail spelling too (MainWindow's bad SB_SIZE refusal)",
            "RUSTFAIL", Run("SBFAIL bad SB_SIZE '4k' (want WxH)").Verdict);

        // A near-miss must not be read as a verdict. The prefix is a WORD.
        Eq("'RUSTOKAY' is not RUSTOK -- the prefix ends at a space",
            "RUSTPENDING", Run("RUSTOKAY whatever=1").Verdict);
        Eq("'RUSTFAILURE' is not RUSTFAIL",
            "RUSTPENDING", Run("RUSTFAILURE whatever=1").Verdict);
        Eq("a bare 'RUSTOK' with nothing after it still counts",
            "RUSTOK", Run("RUSTOK").Verdict);

        // -- O5: a refusal must not poison the rest of the run ------------

        Eq("O5: a refusal followed by a real OK reads RUSTOK (NOT sticky)",
            "RUSTOK",
            Run("RUSTFAIL SB_TOOL='pen' is refused: not an index below the core's 27 tool(s)",
                "RUSTOK STAY pid=4812").Verdict);

        Check("O5: ...and the refusal is still COUNTED, so it cannot hide",
            Run("RUSTFAIL SB_TOOL='pen' is refused", "RUSTOK STAY pid=4812").Fails == 1,
            "fails should be 1");

        Check("the ok rows are counted too",
            Run("RUSTOK A", "RUSTOK B", "RUSTFAIL C").Oks == 2, "oks should be 2");

        // -- the text half: the last row is still the last row -------------

        Eq("the last row's TEXT is always the last row, verdict or not",
            "UI-STALL DONE ui-stall=20000ms",
            Run("RUSTOK STALL render-stall=20000ms", "UI-STALL DONE ui-stall=20000ms").LastRow);

        // -- composition, against the LIVE oracle string -------------------

        var okTitle = TitleVerdict.Compose(VerifyTitle,
            Run("RUSTOK REPAINT frames=1", "A' scene=retained surface=2858x1429"));
        Check("the composed title matches the oracle's required substring",
            okTitle.Contains(OracleRequires),
            $"'{okTitle}' does not contain '{OracleRequires}'");
        Check("...and it still carries the last row's text for a human",
            okTitle.Contains("A' scene=retained"), okTitle);

        var maskedTitle = TitleVerdict.Compose(VerifyTitle,
            Run("RUSTFAIL SB_TOOL='pen' is refused", "RUSTOK STAY pid=4812"));
        Check("a run with an earlier failure still matches (O5 must not go red)",
            maskedTitle.Contains(OracleRequires), maskedTitle);
        Check("...and the title SAYS there was a failure -- masking made visible",
            maskedTitle.Contains("fails=1"), maskedTitle);

        // ⭐ THE POSITIVE CONTROL FOR THE ORACLE ITSELF. If this passes while
        // the rule is dead, every assertion above is measuring nothing.
        var failTitle = TitleVerdict.Compose(VerifyTitle,
            Run("RUSTOK BENCHMARK frames=60", "RUSTFAIL render thread died"));
        Check("CONTROL: a failed run's title does NOT match the oracle",
            !failTitle.Contains(OracleRequires), failTitle);

        var pendingTitle = TitleVerdict.Compose(VerifyTitle, TitleVerdict.Empty);
        Check("CONTROL: a run that reported nothing does NOT match the oracle",
            !pendingTitle.Contains(OracleRequires), pendingTitle);
        Check("...and the pending title has no dangling separator",
            !pendingTitle.EndsWith("| "), $"'{pendingTitle}'");

        // ===================================================================
        // W4 — THE DOCUMENT'S DIRTY MARK, AND WHY IT IS IN THIS TYPE AT ALL
        // ===================================================================
        //
        // ⛔ THE DESIGN BLOCK SAYS "the title loses its dirty mark" ON SAVE, AND
        // THE OBVIOUS IMPLEMENTATION IS A SILENT NO-OP. `Report` recomposes the
        // whole title from `TitleVerdict` under a lock on EVERY row, and it is
        // called constantly. A mark written straight to `Title` would be erased
        // by the next row — appearing, flickering, and vanishing, which reads as
        // "implemented" to anyone who does not watch for seconds.
        //
        // ⛔ AND THE ORACLE IS THE HARDER CONSTRAINT. `Compose`'s own doc: "the
        // verdict sits immediately after the name because the oracle's required
        // substring is `<name> | RUSTOK` and NOTHING MAY COME BETWEEN THEM." A
        // dirty mark placed there would blank the title oracle exactly as the
        // 2026-09-04 kenai regression did — three runs that succeeded, read as
        // failures. So the mark goes at the END, and these arms are what say so.

        var dirty = TitleVerdict.WithDirty(
            Run("RUSTOK APP menu-items=55"), true);

        Check("W4: a dirty title STILL matches the session-1 oracle",
            TitleVerdict.Compose(VerifyTitle, dirty).Contains(OracleRequires),
            TitleVerdict.Compose(VerifyTitle, dirty));

        Check("W4: ...and the mark is actually there (or the arm above is vacuous)",
            TitleVerdict.Compose(VerifyTitle, dirty).EndsWith(TitleVerdict.DirtyMark),
            TitleVerdict.Compose(VerifyTitle, dirty));

        Check("W4: a clean document carries NO mark",
            !TitleVerdict.Compose(VerifyTitle, Run("RUSTOK APP menu-items=55"))
                .Contains(TitleVerdict.DirtyMark),
            TitleVerdict.Compose(VerifyTitle, Run("RUSTOK APP menu-items=55")));

        // ⭐ THE ARM THAT MATTERS MOST, because it is the one the obvious
        // implementation fails: the mark must SURVIVE the rows that keep
        // arriving after the edit. `Fold` carries it exactly as it carries the
        // verdict — a report is not a save.
        var stillDirty = TitleVerdict.Fold(
            TitleVerdict.Fold(dirty, "DUMP sb-doc-after.json bytes=812"),
            "RUSTOK REPAINT frames=1");
        Check("W4: an ordinary row does not clear the dirty mark",
            stillDirty.Dirty, TitleVerdict.Compose(VerifyTitle, stillDirty));

        Check("W4: ...and saving DOES clear it",
            !TitleVerdict.WithDirty(stillDirty, false).Dirty, "still dirty after a save");

        // A pending run can be dirty too (an edit before any verdict-bearing
        // row), and that must not manufacture a dangling separator.
        var pendingDirty = TitleVerdict.Compose(
            VerifyTitle, TitleVerdict.WithDirty(TitleVerdict.Empty, true));
        Check("W4: CONTROL — a pending dirty title still does not match the oracle",
            !pendingDirty.Contains(OracleRequires), pendingDirty);
        Check("W4: ...and has no dangling separator",
            !pendingDirty.Contains("|  "), $"'{pendingDirty}'");

        // ===================================================================
        // W2b-2 — WHAT A PANEL CONTROL SENDS, AND THE PANEL LIST
        // ===================================================================
        //
        // ⛔ THE SHELL CANNOT BE COMPILED WHERE IT IS WRITTEN, AND IT RUNS ONLY ON
        // kenai. These are the parts of a person's panel input that a desktop-less
        // runner CAN drive: the bytes that cross, the token a row prints, and
        // the one decision the shell makes about when a focus loss commits.

        var press = Parse(PanelWire.EventJson("mwp_fill_color", "click", null, false, false, false, false));
        Check("W2b-2: a press carries NO value key",
            press is not null && !press.RootElement.TryGetProperty("value", out _), Show(press));
        Check("W2b-2: a press names its widget and its event",
            press is not null
            && Str(press, "widget") == "mwp_fill_color" && Str(press, "event") == "click", Show(press));

        // W2b-19: a leaf's plan path crosses as an int array, and a path that is
        // not one is left out rather than sent.
        var rowed = Parse(PanelWire.EventJson("ap_number", "click", null, false, false, false, false, "[0,1,0]"));
        Check("W2b-19: a press carries its plan path as integers",
            rowed is not null && rowed.RootElement.TryGetProperty("path", out var rp)
            && rp.ValueKind == System.Text.Json.JsonValueKind.Array
            && string.Join(",", rp.EnumerateArray().Select(x => x.GetInt32())) == "0,1,0", Show(rowed));
        // One literal case per shape: check_title_oracle_ran reads case names
        // from the source, and a name built inside a loop is one it cannot size.
        bool NoPath(string bad)
        {
            var ev = Parse(PanelWire.EventJson("w", "click", null, false, false, false, false, bad));
            return ev is not null && !ev.RootElement.TryGetProperty("path", out _);
        }
        Check("W2b-19: an empty path is left out", NoPath(""), "");
        Check("W2b-19: an empty array is left out", NoPath("[]"), "[]");
        Check("W2b-19: a negative index is left out", NoPath("[0,-1]"), "[0,-1]");
        Check("W2b-19: an object is left out", NoPath("{\"a\":1}"), "{\"a\":1}");
        Check("W2b-19: unparseable text is left out", NoPath("[0,1"), "[0,1");
        Check("W2b-19: a bare number is left out", NoPath("0"), "0");
        // STATUS-jas item 23 (flask §563 finding I): a field a `foreach` stamps
        // out has NO id, so its commit crosses with an EMPTY widget, its typed
        // text and its plan path -- the shape the engine's
        // `a_template_param_field_commits_by_its_plan_path` arm sends.
        var templated = Parse(PanelWire.EventJson("", "commit", "8", false, false, false, false, "[0,1,2,0,1]"));
        Check("item 23: an id-less field's commit carries its value and its plan path",
            templated is not null && Str(templated, "widget") == "" && Str(templated, "event") == "commit"
            && Str(templated, "value") == "8"
            && templated.RootElement.TryGetProperty("path", out var tp)
            && string.Join(",", tp.EnumerateArray().Select(x => x.GetInt32())) == "0,1,2,0,1", Show(templated));
        Check("item 23: an id-less field is addressable by its plan path",
            PanelWire.Addressable("", "[0,1,2,0,1]"), "");
        Check("W2b-19: no path given means no path key",
            press is not null && !press.RootElement.TryGetProperty("path", out _), Show(press));

        var commit = Parse(PanelWire.EventJson("mwp_fill_tolerance", "commit", "40", false, false, false, false));
        Check("W2b-2: a commit carries its text as a JSON STRING, never a number",
            commit is not null
            && commit.RootElement.TryGetProperty("value", out var cv)
            && cv.ValueKind == System.Text.Json.JsonValueKind.String
            && cv.GetString() == "40", Show(commit));

        var spaced = Parse(PanelWire.EventJson("w", "commit", " 4 0 ", false, false, false, false));
        Eq("W2b-2: a commit sends the text verbatim, spaces and all",
            " 4 0 ", spaced is null ? "(unparseable)" : Str(spaced, "value") ?? "(absent)");
        var blank = Parse(PanelWire.EventJson("w", "commit", "", false, false, false, false));
        Eq("W2b-2: an empty commit sends the empty STRING, and the core decides",
            "", blank is null ? "(unparseable)" : Str(blank, "value") ?? "(absent)");

        var mods = Parse(PanelWire.EventJson("w", "click", null, true, false, true, false));
        Check("W2b-2: the modifiers cross as booleans, each its own",
            mods is not null
            && Bool(mods, "alt") == true && Bool(mods, "shift") == false
            && Bool(mods, "ctrl") == true && Bool(mods, "meta") == false, Show(mods));

        // jas item 40 (#715): a text field whose node answers `keydown` sends the
        // key's W3C name and the text BEFORE the key acts, at its plan path; one
        // that answers `blur` sends its text on losing focus. The plan's `events`
        // channel says which; the shell does not decide by kind.
        var keyed = Parse(PanelWire.EventJson("lp_name_edit", "keydown", "Bob", false, false, false, false, "[3,0,6]", "Enter"));
        Check("item 40: a keydown carries its key name, its text and its plan path",
            keyed is not null && Str(keyed, "event") == "keydown" && Str(keyed, "key") == "Enter"
            && Str(keyed, "value") == "Bob" && keyed.RootElement.TryGetProperty("path", out _), Show(keyed));
        Check("item 40: an event with no key sends no key field",
            press is not null && !press.RootElement.TryGetProperty("key", out _), Show(press));
        Eq("item 40: Enter crosses as Enter", "Enter", PanelWire.KeyName("Enter") ?? "(none)");
        Eq("item 40: Escape crosses as Escape", "Escape", PanelWire.KeyName("Escape") ?? "(none)");
        Eq("item 40: a letter is the box's own, not sent", "(none)", PanelWire.KeyName("A") ?? "(none)");
        Eq("item 40: Tab is not sent", "(none)", PanelWire.KeyName("Tab") ?? "(none)");
        Check("item 40: a node that answers keydown takes its keys",
            PanelWire.Answers(new[] { "keydown", "blur" }, "keydown"), "");
        Check("item 40: a node that answers only commit does not",
            !PanelWire.Answers(new[] { "commit" }, "keydown"), "");
        Check("item 40: no events channel answers nothing",
            !PanelWire.Answers(null, "blur"), "");

        // jas §612: every layout container the plan lists (`chrome` or
        // `containers`) whose `events` is non-empty gets a hit surface beneath
        // its children, addressed by its plan path. One with `events: []`, no
        // `events`, or under a `hidden` path gets none.
        const string HitPlan = """
            {"height": 60,
             "chrome": [
               {"path": [3, 0], "rect": {"x": 0, "y": 0, "w": 200, "h": 24}, "type": "container", "id": "", "values": {"bind.background": "#cde3f7"}, "static": {"summary": "Window B1"}, "events": ["click", "double_click"]},
               {"path": [3, 1], "rect": {"x": 0, "y": 24, "w": 200, "h": 24}, "type": "container", "id": "", "values": {}, "events": []}],
             "leaves": [
               {"path": [3, 0, 2], "rect": {"x": 40, "y": 0, "w": 60, "h": 24}, "type": "text", "id": "lp_name", "values": {}, "events": ["double_click"]}],
             "containers": [
               {"path": [3, 0, 5], "rect": {"x": 180, "y": 0, "w": 20, "h": 24}, "type": "container", "id": "lp_select", "values": {"bind.visible": "true"}, "events": ["click"]},
               {"path": [4, 0], "rect": {"x": 0, "y": 48, "w": 200, "h": 12}, "type": "container", "id": "", "values": {"bind.visible": "false"}, "events": ["click"]},
               {"path": [5], "rect": {"x": 0, "y": 0, "w": 1, "h": 1}, "type": "container", "id": "", "values": {"bind.x": "1"}}],
             "hidden": [[4]]}
            """;
        var hits = PanelWire.HitBoxes(HitPlan);
        Eq("§612: the containers with events get surfaces, in plan order",
            "[3,0]|[3,0,5]", hits is null ? "(null)" : string.Join("|", hits.Select(h => h.Path.Replace(" ", ""))));
        Eq("§612: a surface keeps its rect",
            "180,0,20x24", hits is { Count: 2 } ? $"{hits[1].X},{hits[1].Y},{hits[1].W}x{hits[1].H}" : "(none)");
        Eq("§612: a surface keeps its id and events",
            "lp_select:click", hits is { Count: 2 } ? $"{hits[1].Id}:{string.Join(",", hits[1].Events)}" : "(none)");
        // jas §630/(B): a surface carries the plan's `bind.background` (a
        // panel-selected row's highlight), and only a `#rrggbb` paints;
        // `transparent`, a missing key, or anything else paints nothing.
        Eq("§630: a surface carries its bind.background",
            "#cde3f7", hits is { Count: 2 } ? hits[0].Background ?? "(null)" : "(none)");
        Eq("§630: a surface with no bind.background carries none",
            "(null)", hits is { Count: 2 } ? hits[1].Background ?? "(null)" : "(none)");
        Check("§630: a selected row's colour paints",
            PanelWire.SurfaceFill("#cde3f7") is (0xCD, 0xE3, 0xF7), "");
        Check("§630: 'transparent' paints nothing",
            PanelWire.SurfaceFill("transparent") is null, "");
        Check("§630: an unresolved template paints nothing, never a guess",
            PanelWire.SurfaceFill("{{theme.colors.selection}}") is null, "");
        Check("§612: a leaf is never a surface (it is its own control)",
            hits is not null && hits.All(h => h.Id != "lp_name"), "");
        Check("§612: an unparseable plan reads null, never 'no surfaces'",
            PanelWire.HitBoxes("{not json") is null, "");
        // Row 662: a section is the bar the plan calls `parts.header`, so blank
        // space in its body takes no press; it carries its name and its fold.
        const string SectionPlan = """
            {"height": 90, "chrome": [], "leaves": [], "hidden": [],
             "containers": [
               {"path": [0, 0], "rect": {"x": 4, "y": 4, "w": 220, "h": 60}, "type": "disclosure", "id": "", "values": {"label": "Web Colors", "bind.collapsed": "false"}, "static": {}, "events": ["click"], "parts": {"header": {"x": 4, "y": 4, "w": 220, "h": 24}}},
               {"path": [0, 1], "rect": {"x": 4, "y": 64, "w": 220, "h": 24}, "type": "disclosure", "id": "", "values": {"label": "Greys", "bind.collapsed": "true"}, "static": {}, "events": ["click"], "parts": {"header": {"x": 4, "y": 64, "w": 220, "h": 24}}}]}
            """;
        var sections = PanelWire.HitBoxes(SectionPlan);
        Eq("662: a section's surface is its header, with its name and its fold",
            "[0,0]:4,4,220x24:Web Colors:open|[0,1]:4,64,220x24:Greys:folded",
            sections is null ? "(null)" : string.Join("|", sections.Select(h =>
                $"{h.Path.Replace(" ", "")}:{h.X},{h.Y},{h.W}x{h.H}:{h.Section}:{(h.Folded ? "folded" : "open")}")));
        Eq("662: a screen reader hears the section's name", "Web Colors",
            sections is { Count: 2 } ? PanelWire.SurfaceName(sections[0]) : "(none)");
        Check("662: a row is no section", hits is { Count: 2 } && hits.All(h => h.Section is null && !h.Folded), "");
        // Row 309b (jas STATUS-flask 1077; flask 1075's census): a surface's
        // accessible Name is its plan summary (row 309a resolves `{{brush.name}}`
        // in the row's scope), or EMPTY with none, never its plan path; the path
        // moves to HelpText, where the harness's row collector reads it.
        // A box that answers nothing is drawn when it has an edge or a ground.
        const string FramePlan = """
            {"height": 60, "leaves": [], "containers": [], "hidden": [[2]],
             "chrome": [
               {"path": [0], "rect": {"x": 4, "y": 4, "w": 90, "h": 30}, "values": {}, "events": [], "display": {"border": "1px solid #555555"}},
               {"path": [1], "rect": {"x": 0, "y": 34, "w": 90, "h": 24}, "values": {"bind.background": "#4a6a9a"}, "events": [], "display": {}},
               {"path": [2], "rect": {"x": 0, "y": 34, "w": 90, "h": 24}, "values": {}, "events": [], "display": {"border": "1px solid #555555"}},
               {"path": [3], "rect": {"x": 0, "y": 34, "w": 90, "h": 24}, "values": {}, "events": [], "display": {}},
               {"path": [4], "rect": {"x": 0, "y": 58, "w": 48, "h": 16}, "values": {}, "events": ["click"], "display": {"border": "1px solid #555555"}}]}
            """;
        Eq("frames: the edge and the ground of boxes that take no press", "[0]:1px solid #555555:|[1]::#4a6a9a",
            string.Join("|", (PanelWire.Frames(FramePlan) ?? new()).Select(f => $"{f.Path}:{f.Border}:{f.Background}")));
        Eq("frames: a surface has the edge that its box declares", "[4]:1px solid #555555",
            string.Join("|", (PanelWire.HitBoxes(FramePlan) ?? new()).Select(f => $"{f.Path}:{f.Border}")));
        // An arrow key in a number's field goes to the engine with the text.
        Eq("arrow keys: Up and Down step a number's field", "ArrowUp ArrowDown",
            FieldWire.StepKey("number_input", false, "Up") + " " + FieldWire.StepKey("number_input", false, "Down"));
        Check("arrow keys: no other key, and no other field",
            FieldWire.StepKey("number_input", false, "Left") is null && FieldWire.StepKey("length_input", false, "Up") is null
            && FieldWire.StepKey("number_input", true, "Up") is null, "");
        // The colour picker's marks: `u,v` in the square, `v` on the strip.
        Eq("picker mark: in the square", "(45, 135)", FieldWire.MarkAt("0.25,0.75", 180, 180)?.ToString() ?? "(null)");
        Eq("picker mark: on the strip", "(0, 90)", FieldWire.MarkAt("0.5", 20, 180)?.ToString() ?? "(null)");
        Check("picker mark: nothing said, or nonsense, is no mark",
            FieldWire.MarkAt(null, 20, 180) is null && FieldWire.MarkAt("", 20, 180) is null && FieldWire.MarkAt("a,b", 20, 180) is null
            && FieldWire.MarkAt("NaN", 20, 180) is null && FieldWire.MarkAt("1,2,3", 20, 180) is null, "");
        Eq("309b: a surface carries its plan's resolved summary; one with none reads null", "Window B1|(null)",
            hits is { Count: 2 } ? (hits[0].Summary ?? "(null)") + "|" + (hits[1].Summary ?? "(null)") : "(none)");
        Eq("309b: a surface's Name is its summary, or empty with none (never its path)", "Window B1|",
            hits is { Count: 2 } ? PanelWire.SurfaceName(hits[0]) + "|" + PanelWire.SurfaceName(hits[1]) : "(none)");
        Eq("309b: the plan path is the surface's HelpText, as the collector reads it", "surface [3,0]",
            PanelWire.SurfaceHelpText("[3,0]"));
        // A text that answers `double_click` (the Layers name starts a rename).
        Check("§612: a text answering double_click routes it",
            PanelWire.RoutesEvent(new[] { "double_click" }, "lp_name", null, "double_click"), "");
        Check("§612: ...an id-less one by its plan path",
            PanelWire.RoutesEvent(new[] { "double_click" }, "", "[3,0,2]", "double_click"), "");
        Check("§612: a text that answers only click does not route a double_click",
            !PanelWire.RoutesEvent(new[] { "click" }, "ap_name", null, "double_click"), "");
        // The 10-30 sitting, finding 6 ("there is no select dot"): the Layers
        // select square is a chrome surface; #769 binds its fill AND its border.
        // A surface carries `bind.border`, and `SurfaceBorder` draws exactly
        // "<w>px solid #rrggbb"; anything else is refused by name, never guessed.
        const string BorderPlan = """
            {"chrome": [{"path": [3, 0, 8], "rect": {"x": 212, "y": 35, "w": 12, "h": 12}, "type": "container", "id": "lp_select",
                         "events": ["click"], "values": {"bind.background": "transparent", "bind.border": "1px solid #555555"}}],
             "containers": [], "leaves": []}
            """;
        var bhits = PanelWire.HitBoxes(BorderPlan);
        Eq("finding 6: a surface carries its bind.border",
            "1px solid #555555", bhits is { Count: 1 } ? bhits[0].Border ?? "(null)" : "(none)");
        static string SB(string? s) => PanelWire.SurfaceBorder(s) is { } b
            ? FormattableString.Invariant($"{b.Width}/{b.R:X2}{b.G:X2}{b.B:X2}") : "(null)";
        Eq("finding 6: '1px solid #555555' is a 1-DIP grey border", "1/555555", SB("1px solid #555555"));
        Eq("finding 6: the light appearance's border", "1/D1D1D1", SB("1px solid #d1d1d1"));
        Eq("finding 6: a fractional width", "1.5/6A6A6A", SB("1.5px solid #6a6a6a"));
        Eq("finding 6: a colourless border (the corpus context, no theme) is refused", "(null)", SB("1px solid "));
        Eq("finding 6: a style other than solid is refused by name", "(null)", SB("1px dashed #555555"));
        Eq("finding 6: an unresolved template is refused", "(null)", SB("1px solid {{theme.colors.border}}"));
        Eq("finding 6: a zero width draws nothing and is refused", "(null)", SB("0px solid #555555"));
        // jas row 149: at launch the shell hands the engine its saved-library
        // root (`jas_engine_load_user_libraries`) and writes what the engine took
        // as one row; an empty or malformed reply is a RUSTFAIL by name.
        Eq("row 149: the counts, as the launch row",
            "USER LIBRARIES brush=1 swatch=0 gradient=2",
            UserLibrariesWire.Row("""{"brush_libraries":1,"swatch_libraries":0,"gradient_libraries":2}"""));
        Eq("row 149: an empty span (a NULL engine or bad UTF-8) is refused by name",
            "RUSTFAIL USER LIBRARIES refused: the core answered nothing (a NULL engine or a root that is not UTF-8)",
            UserLibrariesWire.Row(""));
        Eq("row 149: a missing count is refused by name, never read as 0",
            "RUSTFAIL USER LIBRARIES refused: no gradient_libraries count in {\"brush_libraries\":1,\"swatch_libraries\":0}",
            UserLibrariesWire.Row("""{"brush_libraries":1,"swatch_libraries":0}"""));
        Eq("row 149: a reply that is not JSON is refused by name",
            "RUSTFAIL USER LIBRARIES refused: not JSON: nope",
            UserLibrariesWire.Row("nope"));
        // jas §932 item 1: SB_LIBRARY_ROOT moves the data root for the launch
        // read AND the writes (a proving run's fresh, empty root); unset or
        // blank keeps `%LOCALAPPDATA%\Jas`.
        Eq("§932: the knob, when set, is the root",
            @"C:\T\sb-libroot-ab", UserLibrariesWire.RootFor(@"C:\T\sb-libroot-ab", @"C:\Users\u\AppData\Local"));
        Eq("§932: unset keeps the app's data root",
            @"C:\Users\u\AppData\Local\Jas", UserLibrariesWire.RootFor(null, @"C:\Users\u\AppData\Local"));
        Eq("§932: a blank knob is unset, never a root of nothing",
            @"C:\Users\u\AppData\Local\Jas", UserLibrariesWire.RootFor("  ", @"C:\Users\u\AppData\Local"));
        Eq("row 149: the root's bytes are its UTF-8, no terminator",
            "4A,61,73,C3,A9", string.Join(",", UserLibrariesWire.RootBytes("Jasé").Select(b => b.ToString("X2"))));
        // jas §927 item 1: a tile's selection is the plan row's resolved
        // `selected` (the engine tests `bind.selected_in` membership; the shell
        // tests nothing). A swatch tile is a leaf, a brush tile a surface
        // (UIA reads it as a Group, so it carries its own ItemStatus).
        const string TilePlan = """
            {"chrome": [],
             "containers": [
               {"path": [1, 0, 2], "rect": {"x": 0, "y": 0, "w": 40, "h": 40}, "type": "container", "id": "", "events": ["click"], "values": {"bind.selected_in": "[]"}, "selected": true},
               {"path": [1, 0, 3], "rect": {"x": 42, "y": 0, "w": 40, "h": 40}, "type": "container", "id": "", "events": ["click"], "values": {"bind.selected_in": "[]"}, "selected": false},
               {"path": [1, 1], "rect": {"x": 0, "y": 50, "w": 40, "h": 40}, "type": "container", "id": "", "events": ["click"], "values": {}}],
             "leaves": []}
            """;
        var thits = PanelWire.HitBoxes(TilePlan);
        Eq("§927: a surface carries its row's selected (true, false, absent)",
            "True|False|(null)", thits is { Count: 3 } ? string.Join("|", thits.Select(h => h.Selected?.ToString() ?? "(null)")) : "(none)");
        static string TO(bool? sel) => PanelWire.TileOutline(sel) is { } o
            ? FormattableString.Invariant($"{o.Width}/{o.R:X2}{o.G:X2}{o.B:X2}") : "(null)";
        Eq("§927: a selected tile's outline is the web's 2px #007aff", "2/007AFF", TO(true));
        Eq("§927: an unselected tile keeps its own edge", "(null)", TO(false));
        Eq("§927: a row with no selected_in keeps its own edge", "(null)", TO(null));
        Eq("§927: UIA ItemStatus of a selected tile", "selected", PanelWire.TileStatus(true));
        Eq("§927: UIA ItemStatus of an unselected tile", "", PanelWire.TileStatus(false));
        Eq("§927: UIA ItemStatus of a row with no selected_in", "", PanelWire.TileStatus(null));
        Check("§927: a selected-tile row reads from the plan entry",
            PanelWire.ReadSelected(System.Text.Json.JsonDocument.Parse("""{"selected": true}""").RootElement) == true
            && PanelWire.ReadSelected(System.Text.Json.JsonDocument.Parse("""{"selected": false}""").RootElement) == false
            && PanelWire.ReadSelected(System.Text.Json.JsonDocument.Parse("""{"selected": "true"}""").RootElement) is null
            && PanelWire.ReadSelected(System.Text.Json.JsonDocument.Parse("""{}""").RootElement) is null, "");
        // jas §941 (row 169 slice 3): a `placeholder` leaf is drawn as the web's
        // `render_placeholder` draws it: `[summary]` (else `[type]`), a 2px #4a90d9
        // inset outline while `bind.checked` reads "true", dimmed and sending no
        // click while `bind.disabled` reads "true", and a click only when the plan
        // says it answers one and it has an address. No widget id is read.
        static string PO(string? on) => PanelWire.PlaceholderOutline(on) is { } o
            ? FormattableString.Invariant($"{o.Width}/{o.R:X2}{o.G:X2}{o.B:X2}") : "(null)";
        Eq("§941: a checked placeholder's outline is the web's 2px #4a90d9", "2/4A90D9", PO("true"));
        Eq("§941: an unchecked placeholder has no outline", "(null)", PO("false"));
        Eq("§941: a placeholder with no bind.checked has no outline", "(null)", PO(null));
        Eq("§941: CONTROL: only the canonical \"true\" checks it", "(null)", PO("True"));
        Eq("§941: a disabled placeholder is dimmed to the web's 0.5", "0.5", PanelWire.PlaceholderOpacity("true").ToString(System.Globalization.CultureInfo.InvariantCulture));
        Eq("§941: an enabled placeholder is not dimmed", "1", PanelWire.PlaceholderOpacity(null).ToString(System.Globalization.CultureInfo.InvariantCulture));
        Check("§941: a placeholder that answers click, with an id, sends it",
            PanelWire.PlaceholderSendsClick(new[] { "click" }, "op_mask_preview", "[1,2]", null), "");
        Check("§941: a disabled one sends nothing",
            !PanelWire.PlaceholderSendsClick(new[] { "click" }, "op_mask_preview", "[1,2]", "true"), "");
        Check("§941: one whose plan declares no click sends nothing",
            !PanelWire.PlaceholderSendsClick(null, "op_mask_preview", "[1,2]", null)
            && !PanelWire.PlaceholderSendsClick(new[] { "double_click" }, "op_mask_preview", "[1,2]", null), "");
        Check("§941: a template's placeholder (no id) is addressed by its path",
            PanelWire.PlaceholderSendsClick(new[] { "click" }, "", "[1,2]", null), "");
        Eq("§941: the face is [summary]", "[Mask preview]", PanelWire.PlaceholderText("Mask preview", "placeholder"));
        // Row 752: a swatch with a click of its own is a button (test_fixtures/algorithms/swatch_press.json).
        Check("row 752: a swatch that answers a click is a button",
            PanelWire.SwatchIsButton(new[] { "click", "double_click" }, "cp_fill_swatch", "[1]", null), "");
        Check("row 752: one with no click, or a double click alone, is a picture",
            !PanelWire.SwatchIsButton(null, "cp_preview", "[1]", null)
            && !PanelWire.SwatchIsButton(new[] { "double_click" }, "cp_preview", "[1]", null), "");
        Check("row 752: an item of a list is none, with nothing chosen too",
            !PanelWire.SwatchIsButton(new[] { "click" }, "", "[1]", "[]"), "");
        Check("row 752: the plan's bind.disabled makes it dead, and only its true",
            PanelWire.SwatchIsDead("true") && !PanelWire.SwatchIsDead("false") && !PanelWire.SwatchIsDead(null), "");
        Eq("§941: with no summary, the face is [type]", "[placeholder]", PanelWire.PlaceholderText(null, "placeholder"));
        Eq("§941: UIA ItemStatus, checked", "checked", PanelWire.PlaceholderStatus("true", null));
        Eq("§941: UIA ItemStatus, disabled", "disabled", PanelWire.PlaceholderStatus(null, "true"));
        Eq("§941: UIA ItemStatus, both", "checked disabled", PanelWire.PlaceholderStatus("true", "true"));
        Eq("§941: UIA ItemStatus, neither", "", PanelWire.PlaceholderStatus("false", "false"));
        // O97 (jas §967): the tile's UIA IsEnabled is the plan's, so the rendered
        // tree stops reading `op_mask_preview enabled: plan=false rendered=true`.
        Eq("§967: a disabled placeholder reports not enabled", "False", PanelWire.PlaceholderEnabled("true").ToString());
        Eq("§967: an unbound placeholder reports enabled", "True", PanelWire.PlaceholderEnabled(null).ToString());
        Eq("§967: bind.disabled=false reports enabled", "True", PanelWire.PlaceholderEnabled("false").ToString());
        // Row 185: a panel event repaints the canvas when the engine answered
        // CHANGED, not only when the document moved. An Alt-click on the mask
        // preview toggles mask isolation, which is model state the frame draws
        // and the document does not hold; doc_changed is false for it.
        Check("row 185: a changed answer with no document change repaints", PanelWire.PanelEventRepaints(false, ""), "isolation left the canvas stale");
        Check("row 185: a document change repaints", PanelWire.PanelEventRepaints(true, ""), "");
        Check("row 185: Unchanged does not repaint", !PanelWire.PanelEventRepaints(false, "{\"panel_event\":\"Unchanged\"}"), "");
        Check("row 185: a document change repaints even with a channel", PanelWire.PanelEventRepaints(true, "{\"panel_event\":\"Unchanged\"}"), "");
        Eq("finding 6: no border is no border", "(null)", SB(null));

        var token = PanelWire.RowValue("a b\tc");
        Check("W2b-2: a row value is one whitespace-free token",
            token.Length > 0 && !token.Any(char.IsWhiteSpace), $"'{token}'");
        Eq("W2b-2: ...and it decodes back to the text",
            "a b\tc", Decode(token));
        Eq("W2b-2: a press prints the no-value marker",
            PanelWire.NoValue, PanelWire.RowValue(null));
        Check("W2b-2: CONTROL: the text '-' does not print as the no-value marker",
            PanelWire.RowValue("-") != PanelWire.NoValue, PanelWire.RowValue("-"));

        Check("W2b-2: focus loss commits a changed text",
            PanelWire.CommitOnBlur("41", "40"), "41 over 40 did not commit");
        Check("W2b-2: CONTROL: focus loss does not commit the text the core showed",
            !PanelWire.CommitOnBlur("40", "40"), "40 over 40 committed");
        Check("W2b-2: the comparison is ordinal, so a case change commits",
            PanelWire.CommitOnBlur("Abc", "abc"), "Abc over abc did not commit");

        // flask § 451 / § 457: an editable combo's typed text commits when a
        // person LEAVES it, as a text box's does; Enter was the only commit.
        var comboItems = new[] { "0°", "45°", "90°" };
        Eq("combo blur: typed text no item names commits as typed",
            "13", PanelWire.ComboBlurCommit("13", "0", "0°", comboItems, false) ?? "(null)");
        Eq("combo blur: CONTROL: the text the core showed does not commit",
            "(null)", PanelWire.ComboBlurCommit("0°", "0", "0°", comboItems, false) ?? "(null)");
        Eq("combo blur: CONTROL: the core's value typed back does not commit",
            "(null)", PanelWire.ComboBlurCommit("0", "0", "0°", comboItems, false) ?? "(null)");
        // flask § 499 / § 500: a selection the platform moved by COMPLETING typed
        // text (13 to 135) is not a pick. Only the list picks, open or closed by
        // the pick itself; a completion writes the item's text into the box, so
        // the box text cannot tell them apart.
        Check("editable pick: a pick in the open dropdown is real",
            PanelWire.EditablePickIsReal(true, false), "an open-list pick was refused");
        Check("editable pick: a pick that has just closed the list is real",
            PanelWire.EditablePickIsReal(false, true), "a closing pick was refused");
        Check("editable pick: a selection moved with the list shut is NOT a pick",
            !PanelWire.EditablePickIsReal(false, false), "a completion read as a pick");
        // flask § 503: the shell takes Enter, from the EDITOR's text.
        var angleItems = new List<PaneOption> {
            new(false, "0", "0", null, true), new(false, "45", "45", null, false), new(false, "135", "135", null, false) };
        Eq("enter: typed text that names no item sends as typed (31, not the completed 135)",
            "31", PanelWire.EnterCommit("31", "13", "13", angleItems) ?? "(null)");
        Eq("enter: an item's text sends that item's VALUE",
            "45", PanelWire.EnterCommit("45", "13", "13", angleItems) ?? "(null)");
        Eq("enter: CONTROL: the core's own value sends nothing",
            "(null)", PanelWire.EnterCommit("13", "13", "13", angleItems) ?? "(null)");
        Eq("enter: CONTROL: the item the core shows sends nothing",
            "(null)", PanelWire.EnterCommit("0", "0", "0", angleItems) ?? "(null)");
        Eq("enter: a blank editor sends nothing",
            "(null)", PanelWire.EnterCommit(" ", "13", "13", angleItems) ?? "(null)");
        // flask § 505: Up/Down with the list shut step from the CORE's item.
        Eq("arrow: Down from 90 (index 5 of 8) picks 135 (6)", "6", PanelWire.ArrowPick(5, 8, true).ToString());
        Eq("arrow: Up from 90 picks 45 (4)", "4", PanelWire.ArrowPick(5, 8, false).ToString());
        Eq("arrow: Down at the last item stays there", "7", PanelWire.ArrowPick(7, 8, true).ToString());
        Eq("arrow: Up at the first item stays there", "0", PanelWire.ArrowPick(0, 8, false).ToString());
        Eq("arrow: Down from a free value picks the first", "0", PanelWire.ArrowPick(-1, 8, true).ToString());
        Eq("arrow: Up from a free value picks the last", "7", PanelWire.ArrowPick(-1, 8, false).ToString());
        Eq("arrow: an empty list picks nothing", "-1", PanelWire.ArrowPick(-1, 0, true).ToString());
        // flask § 504: the platform blanks the editor after the undo restored it.
        Eq("blur text: a blanked editor gives back what was typed",
            "13", PanelWire.BlurText("", "13") ?? "(null)");
        Eq("blur text: CONTROL: an editor with text is read as it is",
            "31", PanelWire.BlurText("31", "13") ?? "(null)");
        Eq("blur text: a box the person emptied stays empty",
            "", PanelWire.BlurText("", "") ?? "(null)");
        Eq("blur text: nothing typed and a blank box is nothing",
            "(null)", PanelWire.BlurText(null, null) ?? "(null)");
        Eq("combo blur: an item's text is a pick, left to the selection path",
            "(null)", PanelWire.ComboBlurCommit("45°", "0", "0°", comboItems, false) ?? "(null)");
        Eq("combo blur: focus moving into the combo's own dropdown is not leaving",
            "(null)", PanelWire.ComboBlurCommit("13", "0", "0°", comboItems, true) ?? "(null)");
        Eq("combo blur: no readable text (the template part missing) sends nothing",
            "(null)", PanelWire.ComboBlurCommit(null, "0", "0°", comboItems, false) ?? "(null)");
        // flask § 459, measured on the box: putting the box back after a
        // commit can leave it EMPTY, and the next blur sent "" (BadValue).
        Eq("combo blur: an empty box is not a value and sends nothing",
            "(null)", PanelWire.ComboBlurCommit("", "0", "0°", comboItems, false) ?? "(null)");
        Eq("combo blur: nor does a whitespace-only box",
            "(null)", PanelWire.ComboBlurCommit("  ", "0", "0°", comboItems, false) ?? "(null)");
        Eq("combo blur: CONTROL: an empty SHOWN text does not stop a typed value",
            "27", PanelWire.ComboBlurCommit("27", "", "", comboItems, false) ?? "(null)");

        var list = PanelWire.ReadPanelList(
            "[{\"id\":\"align_panel_content\",\"summary\":\"Align\"},"
            + "{\"id\":\"magic_wand_panel_content\",\"summary\":null},"
            + "{\"summary\":\"No id\"},{\"id\":7,\"summary\":\"Number id\"}]");
        Eq("W2b-2: the panel list keeps the core's rows in the core's order",
            "align_panel_content=Align|magic_wand_panel_content=magic_wand_panel_content",
            list is null ? "(null)" : string.Join("|", list.Rows.Select(r => $"{r.Id}={r.Label}")));
        Check("W2b-2: a row with no string id is counted, never shown",
            list is not null && list.Skipped == 2, list is null ? "(null)" : $"skipped={list.Skipped}");
        Check("W2b-2: bytes that do not parse are UNREADABLE (null), not an empty list",
            PanelWire.ReadPanelList("not json") is null, "an unparseable list read as a list");
        Check("W2b-2: a JSON object is UNREADABLE too",
            PanelWire.ReadPanelList("{\"id\":\"a\"}") is null, "an object read as a list");
        // Row 746: the place that holds a pane's keyboard is a Tab stop only in a
        // panel with keys of its own (the engine's `keys`), and it has the panel's
        // name: a round of Tab met four stops with none.
        var focusList = PanelWire.ReadPanelList(
            "[{\"id\":\"layers_panel_content\",\"keys\":true,\"summary\":\"Layers\"},"
            + "{\"id\":\"swatches_panel_content\",\"keys\":false,\"summary\":\"Swatches\"},"
            + "{\"id\":\"old_panel_content\",\"summary\":\"Old\"},"
            + "{\"id\":\"odd_panel_content\",\"keys\":\"true\",\"summary\":null}]");
        string Place(string id, string? own, bool dialog) { var (n, s) = PanelWire.FocusPlaceOf(focusList, id, own, dialog); return $"{n}:{s}"; }
        Eq("row 746: a panel with keys is a Tab stop with its own name", "Layers:True", Place("layers_panel_content", null, false));
        Eq("row 746: a panel without keys has the name and is no stop", "Swatches:False", Place("swatches_panel_content", null, false));
        Eq("row 746: a list with no word of keys gives no stop", "Old:False", Place("old_panel_content", null, false));
        Eq("row 746: a word for keys is not a yes, and a panel with no name has its id", "odd_panel_content:False", Place("odd_panel_content", null, false));
        Eq("row 746: a dialog's pane is never a stop", "Layers:False", Place("layers_panel_content", null, true));
        Eq("row 746: a pane that no list names (the toolbar) has the name the window gave it", "Toolbar:False", Place("toolbar_pane", "Toolbar", false));
        Eq("row 746: ...and before the list has come too", "Toolbar:False",
            PanelWire.FocusPlaceOf(null, "toolbar_pane", "Toolbar", false) is var (tn, ts) ? $"{tn}:{ts}" : "");
        // ...and a ContentControl is a Tab stop unless it is told: each icon of the
        // Layers panel was one, with no name, and so was each row's picture, which
        // is made by `ContentControl PictureHost() => new() {..}`: both ways to
        // write it are asked. A field set later by a bare `new()` is not seen.
        var ccDir = new DirectoryInfo(AppContext.BaseDirectory);
        while (ccDir is not null && !File.Exists(Path.Combine(ccDir.FullName, "workspace", "workspace.json"))) { ccDir = ccDir.Parent; }
        var ccSrc = ccDir is null ? "" : File.ReadAllText(Path.Combine(ccDir.FullName, "prototypes", "sb_winui", "PaneView.cs"));
        const string ccWays = @"(?:new ContentControl\b|\bContentControl\??\s+\w+[^;{}\n]*=>?\s*new\b(?!\s+\w))";
        var ccMade = System.Text.RegularExpressions.Regex.Matches(ccSrc, ccWays + @"(?:\(\))?\s*\{(?:[^{}]|\{[^{}]*\})*\}").Select(m => m.Value).ToList();
        var ccStops = ccMade.Where(m => !m.Contains("IsTabStop = false", StringComparison.Ordinal)).Select(m => m.Split('\n')[0].Trim()).ToList();
        Check("row 746: every plain ContentControl a pane makes says that it is no Tab stop",
            ccMade.Count >= 4 && ccMade.Count == System.Text.RegularExpressions.Regex.Matches(ccSrc, ccWays).Count && ccStops.Count == 0,
            $"{ccMade.Count} made, stops: {string.Join(" | ", ccStops)}");
        var none = PanelWire.ReadPanelList("[]");
        Check("W2b-2: CONTROL: an empty array is an empty list, not a refusal",
            none is not null && none.Rows.Count == 0 && none.Skipped == 0,
            none is null ? "(null)" : $"rows={none.Rows.Count} skipped={none.Skipped}");

        // ===================================================================
        // W2b-3 — THE VALUE REPLAY'S READINGS AND ITS KNOB
        // ===================================================================
        //
        // ⛔ THE SHELL JUDGES NOTHING, SO WHAT IT WRITES MUST BE EXACTLY WHAT THE
        // PLAN SAID. `LeafValue` is the one reading the replay's row carries per
        // step, and the harness compares those readings with no tolerance: a
        // reader that returned a stale value, or an id-less text leaf's value, or
        // an empty string for a missing key, would hand the harness a wrong
        // number wearing the shape of a right one. The plan below has the real
        // Magic Wand leaves' shape (`jas_panel_plan`, 228) plus the leaves each
        // refusal needs.
        const string MwPlan =
            "{\"leaves\":["
            + "{\"path\":[0,0,0],\"type\":\"toggle\",\"id\":\"mwp_fill_color\",\"values\":{\"bind.checked\":\"true\"}},"
            + "{\"path\":[0,1,0],\"type\":\"text\",\"id\":\"\",\"values\":{\"bind.value\":\"9\"}},"
            + "{\"path\":[0,1,1],\"type\":\"number_input\",\"id\":\"mwp_fill_tolerance\","
            + "\"values\":{\"bind.disabled\":\"false\",\"bind.value\":\"32\"}},"
            + "{\"path\":[1,0,0],\"type\":\"text_input\",\"id\":\"blank_box\",\"values\":{\"bind.value\":\"\"}},"
            + "{\"path\":[2,0,0],\"type\":\"number_input\",\"id\":\"odd_box\",\"values\":{\"bind.value\":7}},"
            + "{\"path\":[3,0,0],\"type\":\"number_input\",\"id\":\"twice\",\"values\":{\"bind.value\":\"1\"}},"
            + "{\"path\":[3,0,1],\"type\":\"number_input\",\"id\":\"twice\",\"values\":{\"bind.value\":\"2\"}}"
            + "],\"chrome\":[],\"containers\":[],\"withheld\":[],\"unjoined\":[],\"icons\":{},\"height\":164}";

        Eq("W2b-3: a number leaf's value reads as the plan's own string",
            "32", PanelWire.LeafValue(MwPlan, "mwp_fill_tolerance", "bind.value"));
        Eq("W2b-3: a second key of the same leaf reads its own value",
            "false", PanelWire.LeafValue(MwPlan, "mwp_fill_tolerance", "bind.disabled"));
        Eq("W2b-3: a toggle's checked reads as the plan's canonical text",
            "true", PanelWire.LeafValue(MwPlan, "mwp_fill_color", "bind.checked"));
        Eq("W2b-3: a widget the plan does not hold is ABSENT",
            "ABSENT", PanelWire.LeafValue(MwPlan, "mwp_no_such_widget", "bind.value"));
        Eq("W2b-3: a key the leaf does not carry is ABSENT",
            "ABSENT", PanelWire.LeafValue(MwPlan, "mwp_fill_color", "bind.value"));
        Eq("W2b-3: an empty widget id is ABSENT, never an id-less text leaf's value",
            "ABSENT", PanelWire.LeafValue(MwPlan, "", "bind.value"));
        Eq("W2b-3: an empty string value is a value, not ABSENT",
            "", PanelWire.LeafValue(MwPlan, "blank_box", "bind.value"));
        Eq("W2b-3: a value that is not a string is UNREADABLE",
            "UNREADABLE", PanelWire.LeafValue(MwPlan, "odd_box", "bind.value"));
        Eq("W2b-3: a widget id the plan holds twice reads the first leaf",
            "1", PanelWire.LeafValue(MwPlan, "twice", "bind.value"));
        Eq("W2b-3: bytes that do not parse are UNREADABLE",
            "UNREADABLE", PanelWire.LeafValue("not json", "mwp_fill_tolerance", "bind.value"));
        Eq("W2b-3: the empty span a refused plan leaves is UNREADABLE",
            "UNREADABLE", PanelWire.LeafValue("", "mwp_fill_tolerance", "bind.value"));
        Eq("W2b-3: JSON with no leaves list is UNREADABLE, not ABSENT",
            "UNREADABLE", PanelWire.LeafValue("{\"height\":164}", "mwp_fill_tolerance", "bind.value"));
        Eq("W2b-3: a JSON array is UNREADABLE",
            "UNREADABLE", PanelWire.LeafValue("[]", "mwp_fill_tolerance", "bind.value"));
        Check("W2b-3: CONTROL: the two sentinels are distinct and neither is empty",
            PanelWire.Absent != PanelWire.Unreadable
            && PanelWire.Absent.Length > 0 && PanelWire.Unreadable.Length > 0,
            $"'{PanelWire.Absent}' '{PanelWire.Unreadable}'");

        Eq("W2b-3: the commit knob splits at the first colon",
            "mwp_fill_tolerance|40", ShowSplit(PanelWire.SplitCommitKnob("mwp_fill_tolerance:40")));
        Eq("W2b-3: a colon after the first stays in the text",
            "w|a:b", ShowSplit(PanelWire.SplitCommitKnob("w:a:b")));
        Eq("W2b-3: the text is kept verbatim, spaces and all",
            "w| 4 0 ", ShowSplit(PanelWire.SplitCommitKnob("w: 4 0 ")));
        Eq("W2b-3: an empty text is a text, and the core decides",
            "w|", ShowSplit(PanelWire.SplitCommitKnob("w:")));
        Eq("W2b-3: a knob with no colon is refused",
            "(null)", ShowSplit(PanelWire.SplitCommitKnob("mwp_fill_tolerance")));
        Eq("W2b-3: an empty widget is refused",
            "(null)", ShowSplit(PanelWire.SplitCommitKnob(":40")));
        Eq("W2b-3: a whitespace widget is refused, the knob's own unset predicate",
            "(null)", ShowSplit(PanelWire.SplitCommitKnob("  :40")));
        Eq("W2b-3: an empty knob is refused",
            "(null)", ShowSplit(PanelWire.SplitCommitKnob("")));

        // ─────────────────────────────────────────────────────────────
        // W2b-9: which of the core's two strings a control shows.
        //
        // The plan hands a `length_input` its raw value ("12") AND a
        // core-formatted display ("12 pt"). Every other port shows the
        // formatted one, because each formats at a view layer INSIDE the
        // interpreter; this shell is the first view that is outside one.
        // ─────────────────────────────────────────────────────────────
        Eq("W2b-9: the core's formatted display wins over the raw value",
            "12 pt", PanelWire.DisplayText("12 pt", "12"));
        // ⛔ THE ARM THAT MATTERS, AND THE ONE A `??` ON THE WRONG SIDE
        //    BREAKS: an EMPTY display is a real answer. A length whose bind
        //    resolves to anything but a number displays empty in every port,
        //    while its raw value may still be a string.
        Eq("W2b-9: an EMPTY display still wins -- presence, never truthiness",
            "", PanelWire.DisplayText("", "not-a-number"));
        Eq("W2b-9: no display sent, so the resolved value is shown",
            "12", PanelWire.DisplayText(null, "12"));
        Eq("W2b-9: neither sent is the empty string, never null",
            "", PanelWire.DisplayText(null, null));
        // The control: the two inputs are distinguishable, so the four cases
        // above are about the RULE and not about two strings that happen to
        // agree. Without this a reader cannot tell a working preference from
        // a function that returns its second argument.
        Check("W2b-9: CONTROL: display and value differ in the winning case",
            PanelWire.DisplayText("12 pt", "12") != "12",
            "the preference cannot be observed if the two agree");

        // ─────────────────────────────────────────────────────────────
        // A `color_swatch`'s fill (STATUS-flask §110: 228 of the Swatches
        // panel's 234 leaves were `[color_swatch]` placeholders). The core
        // sends `bind.color` as `#rrggbb`; the shell parses and computes
        // nothing else. A null is an EMPTY swatch, never black.
        // ─────────────────────────────────────────────────────────────
        Eq("swatch: #rrggbb is its three channels", "102,64,64", ShowRgb(PanelWire.SwatchColor("#664040")));
        Eq("swatch: either case", "255,255,255", ShowRgb(PanelWire.SwatchColor("#FFfFff")));
        Eq("swatch: black is a colour, not a failure", "0,0,0", ShowRgb(PanelWire.SwatchColor("#000000")));
        // One literal case per malformed string: check_title_oracle_ran sizes
        // cases by reading their names, and a name built in a loop cannot be
        // sized (#235 and this node both tripped it).
        Eq("swatch: no # is no colour", "(null)", ShowRgb(PanelWire.SwatchColor("664040")));
        Eq("swatch: five digits is no colour", "(null)", ShowRgb(PanelWire.SwatchColor("#66404")));
        Eq("swatch: seven digits is no colour", "(null)", ShowRgb(PanelWire.SwatchColor("#6640400")));
        Eq("swatch: a non-hex digit is no colour", "(null)", ShowRgb(PanelWire.SwatchColor("#gg0000")));
        Eq("swatch: empty is no colour", "(null)", ShowRgb(PanelWire.SwatchColor("")));
        Eq("swatch: the word null is no colour", "(null)", ShowRgb(PanelWire.SwatchColor("null")));
        Eq("swatch: a leading space is no colour", "(null)", ShowRgb(PanelWire.SwatchColor(" #664040")));
        Eq("swatch: a space inside, which HexNumber would accept is no colour", "(null)", ShowRgb(PanelWire.SwatchColor("# 12345")));

        // ─────────────────────────────────────────────────────────────
        // A `brush_preview`'s drawing (STATUS-flask §112: every preview was
        // an empty box, `values: {}`). The core sends `display["preview.svg"]`
        // and `display["preview.viewbox"]`, the pair an icon is drawn from;
        // the shell draws them or draws nothing. Both, or neither.
        // ─────────────────────────────────────────────────────────────
        Eq("preview: both halves draw", "0 0 40 40|<ellipse/>", ShowPreview(PanelWire.Preview("0 0 40 40", "<ellipse/>")));
        Eq("preview: no svg is no drawing", "(null)", ShowPreview(PanelWire.Preview("0 0 40 40", null)));
        Eq("preview: no viewbox is no drawing", "(null)", ShowPreview(PanelWire.Preview(null, "<ellipse/>")));
        Eq("preview: an empty svg is no drawing", "(null)", ShowPreview(PanelWire.Preview("0 0 40 40", "")));
        Eq("preview: a blank viewbox is no drawing", "(null)", ShowPreview(PanelWire.Preview("  ", "<ellipse/>")));
        // Row 648: a brush's stroke fills its tile; a glyph is an inset square.
        Eq("picture: a stroke takes its whole leaf", "(94, 30)", PanelWire.PictureSize(94, 30, whole: true).ToString());
        Eq("picture: a glyph is a square, 2 in from each side", "(12, 12)", PanelWire.PictureSize(20, 16, whole: false).ToString());
        Eq("picture: a glyph in a tiny leaf keeps its side", "(4, 4)", PanelWire.PictureSize(9, 4, whole: false).ToString());
        // Row 52 (jas 910): an element_preview's `thumbnail.svg` is ONE WHOLE
        // SVG DOCUMENT, drawn as sent: never wrapped (its namespaces are its
        // own) and never recoloured (the element keeps its colours).
        const string thumb = "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:jas=\"urn:jas:1\" viewBox=\"0 0 30 40\" preserveAspectRatio=\"xMidYMid meet\"><rect fill=\"currentColor\" jas:x=\"1\"/></svg>";
        Eq("thumbnail: a whole document is drawn verbatim", thumb, PanelWire.Thumbnail(thumb) ?? "(null)");
        Eq("thumbnail: no key is the blank square", "(null)", PanelWire.Thumbnail(null) ?? "(null)");
        Eq("thumbnail: an empty string is the blank square", "(null)", PanelWire.Thumbnail("  ") ?? "(null)");
        Eq("thumbnail: a fragment is not a document", "(null)", PanelWire.Thumbnail("<rect/>") ?? "(null)");
        Eq("664: the two previews are pictures", "True,True", $"{PanelWire.ShowsPicture("content")},{PanelWire.ShowsPicture("mask")}");
        Eq("664: a placeholder that declares none keeps its words", "False,False", $"{PanelWire.ShowsPicture(null)},{PanelWire.ShowsPicture("other")}");
        Eq("swatch: null is no colour", "(null)", ShowRgb(PanelWire.SwatchColor(null)));
        // ─────────────────────────────────────────────────────────────
        // §1.2: a dropdown's `items` channel, read from the core's OWN bytes:
        // the Layers type filter's entry after one pick checked `path` (so
        // "All" is no longer in force),
        // printed by `the_layers_filter_plan_carries_its_items_and_their_checks`
        // -- copied, never typed from the shape.
        // ─────────────────────────────────────────────────────────────
        const string LayersFilter = """
            [{"checked":false,"kind":"action","label":"All","value":"__all__"},{"checked":false,"kind":"toggle","label":"Layer","value":"layer"},{"checked":false,"kind":"toggle","label":"Group","value":"group"},{"checked":true,"kind":"toggle","label":"Path","value":"path"},{"checked":false,"kind":"toggle","label":"Rectangle","value":"rectangle"},{"checked":false,"kind":"toggle","label":"Circle","value":"circle"},{"checked":false,"kind":"toggle","label":"Ellipse","value":"ellipse"},{"checked":false,"kind":"toggle","label":"Polyline","value":"polyline"},{"checked":false,"kind":"toggle","label":"Polygon","value":"polygon"},{"checked":false,"kind":"toggle","label":"Text","value":"text"},{"checked":false,"kind":"toggle","label":"Text Path","value":"text_path"},{"checked":false,"kind":"toggle","label":"Line","value":"line"},{"checked":false,"kind":"toggle","label":"Compound Shape","value":"live"}]
            """;
        var filter = PanelWire.ReadItems(LayersFilter);
        Check("items: the Layers filter's channel reads", filter is not null && filter.Refused == 0, $"refused={filter?.Refused}");
        // Counts DERIVED from the fixture by a route the reader does not use.
        var wantRows = LayersFilter.Split("\"kind\":").Length - 1;
        var wantToggles = LayersFilter.Split("\"kind\":\"toggle\"").Length - 1;
        Eq("items: one row per item", wantRows.ToString(), (filter?.Rows.Count ?? -1).ToString());
        Eq("items: every toggle is a toggle row", wantToggles.ToString(),
            (filter?.Rows.Count(r => r.Kind == "toggle") ?? -1).ToString());
        Eq("items: the core's one check is the one read", "path",
            filter is null ? "(null)" : string.Join(",", filter.Rows.Where(r => r.Checked == true).Select(r => r.Value)));
        Eq("items: an action row carries the core's in-force check", "False",
            filter is null ? "(no list)" : filter.Rows.First(r => r.Kind == "action").Checked?.ToString() ?? "(null)");
        var inForce = PanelWire.ReadItems("""[{"kind":"action","value":"__all__","label":"All","checked":true}]""");
        Eq("items: an action in force reads true", "True", inForce?.Rows[0].Checked?.ToString() ?? "(null)");
        var badAction = PanelWire.ReadItems("""[{"kind":"action","value":"a","label":"A","checked":1}]""");
        Eq("items: an action's unreadable check is refused", "1", (badAction?.Refused ?? -1).ToString());
        Check("items: CONTROL: an unchecked toggle reads false, not unknown",
            filter is not null && filter.Rows.Any(r => r.Kind == "toggle" && r.Checked == false),
            "the check arms above would pass on a reader that made every check null");
        // An unknown check is its own state, and it is not unchecked.
        var unknown = PanelWire.ReadItems("""[{"kind":"toggle","value":"a","label":"A","checked":null}]""");
        Eq("items: a null check is unknown, not false", "(null)", unknown?.Rows[0].Checked?.ToString() ?? "(null)");
        Eq("items: the core's null is no list", "(null)", PanelWire.ReadItems("null") is null ? "(null)" : "list");
        Eq("items: an absent key is no list", "(null)", PanelWire.ReadItems(null) is null ? "(null)" : "list");
        var oddItems = PanelWire.ReadItems("""
            [{"kind":"submenu","value":"s","label":"S"},{"kind":"toggle","label":"no value"},
             {"kind":"toggle","value":"x","label":"X","checked":"yes"},{"kind":"separator"},
             {"kind":"action","value":"ok","label":"OK"}]
            """);
        Eq("items: an unreadable row is refused and counted", "3", (oddItems?.Refused ?? -1).ToString());
        Eq("items: ...and the readable rows are still offered", "separator,action",
            oddItems is null ? "(null)" : string.Join(",", oddItems.Rows.Select(r => r.Kind)));
        Eq("items: a plain pick is toggle", "toggle", PanelWire.PickEvent(false));
        Eq("items: an Alt pick is alt_toggle", "alt_toggle", PanelWire.PickEvent(true));

        // A swatch's tap reaches the core by its id OR its plan path
        // (STATUS-flask §114: a library tile has no id, only a path).
        Eq("addressable: an id alone", "True", PanelWire.Addressable("sp_recent_0", null).ToString());
        Eq("addressable: a plan path alone, a library swatch", "True", PanelWire.Addressable("", "[3,0,0,3]").ToString());
        Eq("addressable: neither an id nor a path", "False", PanelWire.Addressable("", null).ToString());
        Eq("addressable: a negative index is no plan path", "False", PanelWire.Addressable("", "[3,-1]").ToString());
        Eq("addressable: an empty array is no plan path", "False", PanelWire.Addressable("", "[]").ToString());
        Eq("addressable: text that is not JSON is no plan path", "False", PanelWire.Addressable("", "row 3").ToString());
        // jas §316 (#464): a plan entry names the events its node answers. A
        // press is routed on a leaf whose events hold `click`, whatever its kind
        // (an Artboards row's `text` was drawn deaf, STATUS-flask §315).
        static string Ev(string? json) => PanelWire.ReadEvents(json) is { } ev ? string.Join(",", ev) : "(null)";
        Eq("events: the declared order, read as sent", "click,click_and_wait", Ev("""["click","click_and_wait"]"""));
        Eq("events: a node that answers nothing", "", Ev("[]"));
        Eq("events: no channel, an older core, is no list", "(null)", Ev(null));
        Eq("events: a channel that is not an array is no list", "(null)", Ev("""{"click":true}"""));
        Eq("events: text that is not JSON is no list", "(null)", Ev("click"));
        Eq("events: a non-string entry is skipped, the rest read", "click", Ev("""[3,"click",null]"""));
        Eq("routes press: click with an id", "True", PanelWire.RoutesPress(new[] { "click" }, "ap_number", null).ToString());
        Eq("routes press: click with only a plan path", "True", PanelWire.RoutesPress(new[] { "click" }, "", "[0,2,1]").ToString());
        Eq("routes press: click with no address sends nothing", "False", PanelWire.RoutesPress(new[] { "click" }, "", null).ToString());
        Eq("routes press: events without click", "False", PanelWire.RoutesPress(new[] { "click_and_wait" }, "ap_name", null).ToString());
        Eq("routes press: an empty list", "False", PanelWire.RoutesPress(System.Array.Empty<string>(), "t", null).ToString());
        Eq("routes press: no list, an older core, routes nothing", "False", PanelWire.RoutesPress(null, "t", null).ToString());
        Eq("routes press: the name is exact, not a prefix", "False", PanelWire.RoutesPress(new[] { "click_and_wait", "clicks" }, "t", null).ToString());
        // -- bind.z_index (the 10-30 sitting, finding 12: "I cannot get the fill
        // swatch to come to the front") -------------------------------------------
        // The toolbar swatches bind `z_index: if state.fill_on_top then 2 else 1`;
        // the core resolves it into the leaf's values and the shell drew in plan
        // order regardless, so the stroke swatch was always on top. `ZIndex` reads
        // the resolved string; null is "no z", never a guessed 0.
        static string Z(string? s) => PanelWire.ZIndex(s) is { } z ? z.ToString(System.Globalization.CultureInfo.InvariantCulture) : "(null)";
        Eq("z_index: the core's \"2\" is 2", "2", Z("2"));
        Eq("z_index: \"1\" is 1", "1", Z("1"));
        Eq("z_index: a whole number written as a decimal is that integer", "2", Z("2.0"));
        Eq("z_index: a negative order is kept", "-1", Z("-1"));
        Eq("z_index: a fraction names no order and is refused", "(null)", Z("1.5"));
        Eq("z_index: a word is refused", "(null)", Z("top"));
        Eq("z_index: absent is no z", "(null)", Z(null));
        // -- PRESS-AND-HOLD (the 10-30 sitting, finding 1: "I can't see flyouts on
        // the toolbar"; the engine half is #771) -----------------------------------
        // A `mouse_down`/`mouse_up` reply carries `"timers"`: `{"start", "delay_ms"}`
        // or `{"cancel"}`. The shell runs the clock; the ENGINE keeps the effects and
        // decides on the tick. `TimerWire.Parse` reads the list; an absent key is
        // an empty list, never a throw.
        static string TP(string reply) => string.Join(",", TimerWire.Parse(reply).Acts.Select(a =>
            a.Cancel ? $"cancel:{a.Id}" : $"start:{a.Id}@{a.DelayMs}"));
        // #778's review: a malformed act is REFUSED BY NAME (its own JSON text),
        // never dropped silently. The engine emits none; the arm is the shape.
        static string TR(string reply) => string.Join(" | ", TimerWire.Parse(reply).Refused);
        // jas 864 item 4: a start names a `seq` and the tick echoes it, so a
        // tick from an earlier press of the same slot cannot run a later one.
        static string TS(string reply) => string.Join(",", TimerWire.Parse(reply).Acts.Select(a => a.Seq?.ToString() ?? "none"));
        Eq("timers: a start carries its seq", "7",
            TS("""{"timers":[{"start":"long_press_btn_hand_slot","delay_ms":250,"seq":7}]}"""));
        Eq("timers: a cancel names no seq", "none", TS("""{"timers":[{"cancel":"a"}]}"""));
        Eq("timers: a start with no seq still reads, seq none", "none", TS("""{"timers":[{"start":"a","delay_ms":5}]}"""));
        Eq("timers: a seq that is not a whole number is refused by name", """{"start":"a","delay_ms":5,"seq":"x"}""",
            TR("""{"timers":[{"start":"a","delay_ms":5,"seq":"x"}]}"""));
        {
            var tick = System.Text.Encoding.UTF8.GetString(
                PanelWire.EventJson("btn_hand_slot", "timer", "long_press_btn_hand_slot", false, false, false, false, seq: 7));
            Eq("timers: the tick echoes its seq", "True", tick.Contains("\"seq\":7").ToString());
            var plain = System.Text.Encoding.UTF8.GetString(
                PanelWire.EventJson("btn_hand_slot", "click", null, false, false, false, false));
            Eq("timers: a press carries no seq", "False", plain.Contains("seq").ToString());
        }
        Eq("timers: a start with its delay", "start:long_press_btn_hand_slot@250",
            TP("""{"doc_changed":false,"changed":[],"timers":[{"start":"long_press_btn_hand_slot","delay_ms":250}]}"""));
        Eq("timers: a cancel", "cancel:long_press_btn_hand_slot", TP("""{"timers":[{"cancel":"long_press_btn_hand_slot"}]}"""));
        Eq("timers: one reply can start one and cancel another, in order", "cancel:a,start:b@100",
            TP("""{"timers":[{"cancel":"a"},{"start":"b","delay_ms":100}]}"""));
        Eq("timers: well-formed acts refuse nothing", "", TR("""{"timers":[{"cancel":"a"},{"start":"b","delay_ms":100}]}"""));
        Eq("timers: absent when no timer act happened", "", TP("""{"doc_changed":false,"changed":[]}"""));
        Eq("timers: ...and an absent key refuses nothing", "", TR("""{"doc_changed":false,"changed":[]}"""));
        Eq("timers: a start with no delay is refused, not defaulted", "", TP("""{"timers":[{"start":"a"}]}"""));
        Eq("timers: ...and refused by name", """{"start":"a"}""", TR("""{"timers":[{"start":"a"}]}"""));
        Eq("timers: a negative delay is refused by name", """{"start":"a","delay_ms":-5}""", TR("""{"timers":[{"start":"a","delay_ms":-5}]}"""));
        Eq("timers: a fractional delay is refused by name", """{"start":"a","delay_ms":2.5}""", TR("""{"timers":[{"start":"a","delay_ms":2.5}]}"""));
        Eq("timers: an entry with no id is refused, the rest read", "start:b@10", TP("""{"timers":[{"delay_ms":10},{"start":"b","delay_ms":10}]}"""));
        Eq("timers: ...and the refused entry is named", """{"delay_ms":10}""", TR("""{"timers":[{"delay_ms":10},{"start":"b","delay_ms":10}]}"""));
        Eq("timers: an empty cancel id is refused by name", """{"cancel":""}""", TR("""{"timers":[{"cancel":""}]}"""));
        Eq("timers: an entry that is not an object is refused by name", "3", TR("""{"timers":[3]}"""));
        Eq("timers: an act naming both start and cancel is refused, not read as either", "",
            TP("""{"timers":[{"start":"a","delay_ms":5,"cancel":"a"}]}"""));
        Eq("timers: ...and named", """{"start":"a","delay_ms":5,"cancel":"a"}""",
            TR("""{"timers":[{"start":"a","delay_ms":5,"cancel":"a"}]}"""));
        Eq("timers: a timers key that is not a list is refused by name", """{"start":"a","delay_ms":5}""",
            TR("""{"timers":{"start":"a","delay_ms":5}}"""));
        Eq("timers: each refusal is its own entry, in order", """3 | {"cancel":7}""", TR("""{"timers":[3,{"cancel":"ok"},{"cancel":7}]}"""));
        Eq("timers: text that is not JSON is no acts, never a throw", "", TP("not json"));
        // #778's review: the shell's clocks are keyed as the engine keys its
        // pending set, by (panel, timer id). Two panels may pend the same id;
        // a cancel or a restart on one never stops the other's clock.
        static string PT(params string[] steps)
        {
            var t = new PendingTimers<string>();
            var taken = new List<string>();
            foreach (var s in steps)
            {
                var p = s.Split(' ');
                if (p[0] == "put") { t.Put(p[1], p[2], p[3]); }
                else { taken.Add(t.Take(p[1], p[2]) ?? "-"); }
            }
            return string.Join(",", taken) + "/" + t.Count.ToString(System.Globalization.CultureInfo.InvariantCulture);
        }
        Eq("pending timers: one panel's clock is taken back by its key", "c1/0", PT("put tb x c1", "take tb x"));
        Eq("pending timers: the same id on two panels is two clocks", "c2/1", PT("put tb x c1", "put lp x c2", "take lp x"));
        Eq("pending timers: a cancel on one panel leaves the other's", "-/1", PT("put tb x c1", "take lp x"));
        Eq("pending timers: a restart (take, then put) replaces only its own key", "c2,c1,c3/0",
            PT("put tb x c1", "put lp x c2", "take lp x", "put lp x c3", "take tb x", "take lp x"));
        Eq("pending timers: nothing pending takes nothing", "-/0", PT("take tb x"));
        // The CLICK after a long press (jas's ruling on point 4; the web, the port of
        // record, fires none): a press whose tick got a NON-EMPTY reply (the flyout
        // opened) drops the slot's click; a StaleTimer answer (cancelled or raced)
        // leaves it; a click before the answer waits for it, then goes or drops once.
        static string LP(params string[] steps)
        {
            var sent = 0;
            var g = new LongPressGate();
            foreach (var s in steps)
            {
                switch (s)
                {
                    case "press": g.Pressed(); break;
                    case "tick": g.TickSent(); break;
                    case "open": g.Answered(nonEmpty: true); break;
                    case "stale": g.Answered(nonEmpty: false); break;
                    case "click": g.Click(() => sent++); break;
                }
            }
            return sent.ToString(System.Globalization.CultureInfo.InvariantCulture);
        }
        Eq("long press: a plain click (no tick) clicks", "1", LP("press", "click"));
        Eq("long press: the flyout opened, so the release does not click", "0", LP("press", "tick", "open", "click"));
        Eq("long press: a stale tick (released first) leaves the click", "1", LP("press", "tick", "stale", "click"));
        Eq("long press: a click before the answer waits, then drops on open", "0", LP("press", "tick", "click", "open"));
        Eq("long press: a click before the answer waits, then goes once on stale", "1", LP("press", "tick", "click", "stale"));
        Eq("long press: a new press forgets the last one's flyout", "1", LP("press", "tick", "open", "click", "press", "click"));
        Eq("long press: an answer with no click pending sends nothing", "0", LP("press", "tick", "stale"));
        // An act reply's `dialog` is STATE (the dialog open after the act; jas's
        // ruling on #771's (a)), so a `mouse_up` after the flyout opened names the
        // same dialog again. The shell opens only when the reply names a dialog
        // that is not the one it shows. It compares with what it SHOWS, never the
        // last reply: a flyout closed by another door must open again.
        static string RO(string? reply, bool open, string? shown) => DialogWire.Reopens(reply, open, shown) ? "open" : "skip";
        Eq("dialog door: a dialog named while none is shown opens", "open", RO("hand_alternates", false, null));
        Eq("dialog door: the dialog already shown is not shown again", "skip", RO("hand_alternates", true, "hand_alternates"));
        Eq("dialog door: a different dialog opens", "open", RO("color_picker", true, "hand_alternates"));
        Eq("dialog door: the same id after it was closed elsewhere opens again", "open", RO("hand_alternates", false, "hand_alternates"));
        Eq("dialog door: no dialog named opens nothing", "skip", RO(null, false, null));
        Eq("dialog door: an empty name opens nothing", "skip", RO("", true, "hand_alternates"));
        // -- THE NON-MODAL LOOK (#783; the 10-30 sitting, finding 1) ---------------
        // A `modal: false` dialog is a POPOVER beside the control that opened it:
        // no dimming backdrop, no title bar, its top-left at the opener's right
        // edge and top (DIPs, in the dialog layer). A modal dialog keeps its look,
        // centred, whatever opened it. A non-modal one with no opener the shell
        // can place is centred, as the web centres one with no anchor.
        static string LK(bool modal, (double X, double Y, double W, double H)? anchor)
        {
            var k = DialogWire.Look(modal, anchor);
            var at = k.Left is { } l && k.Top is { } t
                ? $"at {l.ToString(System.Globalization.CultureInfo.InvariantCulture)},{t.ToString(System.Globalization.CultureInfo.InvariantCulture)}"
                : "centred";
            return $"{(k.Dim ? "dim" : "clear")},{(k.TitleBar ? "title" : "bare")},{at}";
        }
        Eq("dialog look: a modal dialog is dimmed, titled and centred", "dim,title,centred", LK(true, null));
        Eq("dialog look: ...even when a control opened it", "dim,title,centred", LK(true, (0, 120, 40, 40)));
        Eq("dialog look: a flyout sits at its slot's right edge and top, bare", "clear,bare,at 40,120", LK(false, (0, 120, 40, 40)));
        Eq("dialog look: the slot's own offset is kept", "clear,bare,at 46.5,200.25", LK(false, (4.5, 200.25, 42, 36)));
        Eq("dialog look: a flyout with no placeable opener is centred, still bare", "clear,bare,centred", LK(false, null));
        // The DISMISSING PRESS (#783's second door): a press outside a flyout
        // closes it and does NOTHING else, so neither the press nor its release
        // reaches what lies beneath. The smoke dismisses on the press and stays up,
        // clear, until that press's release.
        static string OP(params string[] steps)
        {
            var g = new OutsidePress();
            static string Opened(OutsidePress gate) { gate.Opened(); return "open"; }
            static string Pressed(OutsidePress gate) { gate.Pressed(); return "dismiss"; }
            return string.Join(",", steps.Select(s => s switch
            {
                "press" => Pressed(g),
                "closed" => g.HideOnClose() ? "hide" : "wait",
                "release" => g.Released() ? "go" : "-",
                "opened" => Opened(g),
                _ => "?",
            }));
        }
        Eq("outside press: dismiss on the press, hold the smoke to the release", "dismiss,wait,go", OP("press", "closed", "release"));
        Eq("outside press: a release before the close arrives, then the close hides", "dismiss,-,hide", OP("press", "release", "closed"));
        Eq("outside press: a close with no press held hides at once", "hide", OP("closed"));
        Eq("outside press: a refused dismiss leaves the dialog open; the next press is held afresh",
            "dismiss,-,dismiss,wait,go", OP("press", "release", "press", "closed", "release"));
        Eq("outside press: the gate forgets its press after the release", "dismiss,wait,go,hide", OP("press", "closed", "release", "closed"));
        Eq("outside press: a stray release with nothing held does nothing", "-", OP("release"));
        // #786's review (jas, LOW): a dialog that OPENS while a dismissing press
        // still holds the smoke (a key shortcut with the button down) is not the
        // one that press closed, so the release must not hide it.
        Eq("outside press: a dialog opened before the release survives it", "dismiss,wait,open,-",
            OP("press", "closed", "opened", "release"));
        Eq("outside press: ...and a later outside press dismisses it as usual", "dismiss,wait,open,-,dismiss,wait,go",
            OP("press", "closed", "opened", "release", "press", "closed", "release"));
        Eq("outside press: the SAME dialog redrawn before its close keeps the press held", "dismiss,open,wait,go",
            OP("press", "opened", "closed", "release"));
        // ROW 56 (#796): a labelled icon_button's `parts`, the icon's and the
        // label's rects in PLAN coordinates. The shell reads them relative to the
        // leaf's own origin (its one subtraction), and draws each where it is told.
        static string PR(string? json, long x, long y)
        {
            if (PanelWire.ReadParts(json, x, y) is not { } p) { return "(none)"; }
            static string R(PanelWire.PartRect r) => $"{r.X},{r.Y} {r.W}x{r.H}";
            return p.Label is { } l ? $"icon {R(p.Icon)} | label {R(l)}" : $"icon {R(p.Icon)} | no label";
        }
        Eq("parts: both, relative to the leaf's origin", "icon 10,4 28x28 | label 46,4 148x28",
            PR("""{"icon":{"x":110,"y":54,"w":28,"h":28},"label":{"x":146,"y":54,"w":148,"h":28}}""", 100, 50));
        Eq("parts: the icon alone (the engine sends no label with no room)", "icon 10,4 28x28 | no label",
            PR("""{"icon":{"x":110,"y":54,"w":28,"h":28}}""", 100, 50));
        Eq("parts: no key is no parts (an icon-only button)", "(none)", PR(null, 0, 0));
        Eq("parts: a label without an icon is no parts", "(none)", PR("""{"label":{"x":1,"y":1,"w":9,"h":9}}""", 0, 0));
        Eq("parts: an icon that is not four numbers is no parts", "(none)", PR("""{"icon":{"x":1,"y":1,"w":"9","h":9}}""", 0, 0));
        Eq("parts: an empty icon is no parts", "(none)", PR("""{"icon":{"x":1,"y":1,"w":0,"h":9}}""", 0, 0));
        Eq("parts: an empty label is dropped, the icon kept", "icon 1,1 9x9 | no label",
            PR("""{"icon":{"x":1,"y":1,"w":9,"h":9},"label":{"x":12,"y":1,"w":0,"h":9}}""", 0, 0));
        Eq("parts: text that is not JSON is no parts", "(none)", PR("parts", 0, 0));
        // #803's LOW (jas, 10-31), measured on the box: the refresh arm gave every
        // pane button a 1-DIP border (set when checked, the style's default when
        // cleared), so a labelled face's parts sat 1.33 DIP right and down of the
        // plan. A labelled face wears no border in either state, as the web's draws
        // none; an icon-only button keeps its checked edge.
        static string BE(bool on, bool labelled) => PanelWire.ButtonEdge(on, labelled) is { } e ? $"{e}" : "(style default)";
        Eq("edge: a labelled face, checked, has none", "0", BE(true, true));
        Eq("edge: a labelled face, unchecked, has none", "0", BE(false, true));
        Eq("edge: an icon-only button, checked, keeps its 1", "1", BE(true, false));
        Eq("edge: an icon-only button, unchecked, takes the style's", "(style default)", BE(false, false));
        // Row 69 (flask 719-721, jas 722), measured on the box at 150%: a text-faced
        // toggle's label line is 15.96 DIP high at the shell's font 12, and the plan
        // draws every toggle 20 high. WinUI's own top padding, 5 (laid out at 5.33),
        // ended the line at 21.29, and the toggle cut the bottom two pixel rows off
        // every descender. The label's top must leave the line a whole pixel row
        // (0.67 DIP at 150%) inside the toggle; 4 clears by 0.04 DIP, no row at all.
        static double LaidOutAt150(double dip) => Math.Round(dip * 1.5, MidpointRounding.AwayFromZero) / 1.5;
        var (padL, padT, padR, padB) = PanelWire.ToggleLabelPadding;
        Eq("toggle label: the template's left 8, a top of 3, nothing right or below", "8,3,0,0", $"{padL},{padT},{padR},{padB}");
        var toggleSpare = 20 - (LaidOutAt150(padT) + 15.96);
        Check("toggle label: its 15.96 line ends a whole pixel row inside the 20-DIP toggle at 150%",
            toggleSpare >= 2.0 / 3.0 - 0.01, $"spare {toggleSpare:0.##} DIP (needs 0.67)");
        // O97 (flask STATUS 727): every pane wrote its plan to the one SB_PLAN_OUT
        // file, newest first, and since the canvas pane got a plan (dc9bceab, 10-13,
        // its document tab) the canvas drew LAST. So rendered_tree.ps1 read the
        // canvas's plan for every panel and refused each run by name. With SB_PANEL
        // set, only that panel's pane writes the file; without it, every pane does.
        Check("plan out: with SB_PANEL set, the canvas pane does not write the plan file",
            !PanelWire.WritesPlanOut("canvas_pane", "layers_panel_content"), "canvas_pane wrote it");
        Check("plan out: with SB_PANEL set, the toolbar pane does not write the plan file",
            !PanelWire.WritesPlanOut("toolbar_pane", "layers_panel_content"), "toolbar_pane wrote it");
        Check("plan out: with SB_PANEL set, the named panel writes the plan file",
            PanelWire.WritesPlanOut("layers_panel_content", "layers_panel_content"), "the named panel did not");
        Check("plan out: with SB_PANEL unset or empty, every pane writes it (unchanged)",
            PanelWire.WritesPlanOut("canvas_pane", null) && PanelWire.WritesPlanOut("canvas_pane", ""), "a pane was silenced");
        // Dialogs at level 2 (flask STATUS 749): the open dialog's plan goes to the
        // same file ONLY when SB_PANEL names that dialog. Unset means "every pane"
        // for the dock, and a dialog must never overwrite the dock's file then.
        Check("plan out: a dialog SB_PANEL names writes the plan file",
            PanelWire.DialogWritesPlanOut("document_setup", "document_setup"), "the named dialog did not");
        Check("plan out: a dialog writes nothing with SB_PANEL unset or empty",
            !PanelWire.DialogWritesPlanOut("document_setup", null) && !PanelWire.DialogWritesPlanOut("document_setup", ""), "a dialog wrote over the dock's file");
        Check("plan out: a dialog writes nothing when SB_PANEL names a panel or another dialog",
            !PanelWire.DialogWritesPlanOut("document_setup", "layers_panel_content") && !PanelWire.DialogWritesPlanOut("document_setup", "print"), "the wrong dialog wrote");
        // The engine opener (piece 2, `jas_dialog_open`): SB_DIALOG_OPEN=<dialog id>
        // opens that dialog in the engine with no menubar item, and
        // SB_DIALOG_PARAMS its literal params (a JSON object, `{}` when unset), so a
        // level-2 run reaches a dialog only a panel, a tool or another dialog opens.
        {
            var dkUnset = PanelWire.DialogOpenKnob(null, null);
            Check("dialog open: unset asks for nothing", dkUnset.Id is null && dkUnset.Refusal is null, $"id={dkUnset.Id} refusal={dkUnset.Refusal}");
            var dkBlank = PanelWire.DialogOpenKnob("  ", "{\"x\":1}");
            Check("dialog open: a blank id asks for nothing, whatever the params", dkBlank.Id is null && dkBlank.Refusal is null, $"id={dkBlank.Id} refusal={dkBlank.Refusal}");
            var dkBare = PanelWire.DialogOpenKnob("color_picker", null);
            Eq("dialog open: an id alone opens it with {} params", "color_picker|{}|", $"{dkBare.Id}|{dkBare.Params}|{dkBare.Refusal}");
            var dkGiven = PanelWire.DialogOpenKnob(" layer_options ", " {\"layer\":0} ");
            Eq("dialog open: the id and params are trimmed and kept", "layer_options|{\"layer\":0}|", $"{dkGiven.Id}|{dkGiven.Params}|{dkGiven.Refusal}");
            var dkBadId = PanelWire.DialogOpenKnob("Color Picker", null);
            Eq("dialog open: an id that is not [a-z0-9_]+ is refused by name", "|SB_DIALOG_OPEN='Color Picker' is not a dialog id ([a-z0-9_]+)", $"{dkBadId.Id}|{dkBadId.Refusal}");
            var dkBadParams = PanelWire.DialogOpenKnob("color_picker", "[1,2]");
            Eq("dialog open: params that are not a JSON object are refused by name", "|SB_DIALOG_PARAMS='[1,2]' is not a JSON object", $"{dkBadParams.Id}|{dkBadParams.Refusal}");
        }
        // S1 (the dialog door, design §3): a `button`'s face and whether a press
        // can reach the core. A dialog's OK/Cancel carry NO id; the plan path is
        // their address, as a library swatch's is. `icon_button` keeps its rule.
        // Finding K (flask § 568): a `bind: label:` arrives as `bind.label` and
        // replaces every other label, as the web's render_button does.
        Eq("button: a bound label (bind.label) wins over everything", "Add Side",
            PanelWire.ButtonLabel("Add Side", "Save “doc.svg”", "OK", "tip", "b"));
        Eq("button: a bound label with no other label at all", "Add Side",
            PanelWire.ButtonLabel("Add Side", null, null, null, ""));
        Eq("button: an engine-resolved label wins over the literal", "Save “doc.svg”",
            PanelWire.ButtonLabel(null, "Save “doc.svg”", "OK", "tip", "b"));
        Eq("button: the literal label", "OK", PanelWire.ButtonLabel(null, null, "OK", "tip", "b"));
        Eq("button: no label falls back to the summary", "tip", PanelWire.ButtonLabel(null, null, null, "tip", "b"));
        Eq("button: then to the id", "b", PanelWire.ButtonLabel(null, null, null, null, "b"));
        Eq("button: nothing at all is an empty face, never null", "", PanelWire.ButtonLabel(null, null, null, null, ""));
        Eq("clickable: a button by plan path alone, a dialog's OK", "True",
            PanelWire.Clickable("button", "", "[1,0]").ToString());
        Eq("clickable: a button with neither id nor path", "False",
            PanelWire.Clickable("button", "", null).ToString());
        // ⛔ REVERSED on purpose (flask §272): 26 workspace icon_buttons carry no
        // id -- the canvas strip's close box and 23 tool-alternates buttons --
        // and the id rule left every one disabled. A plan path addresses them.
        Eq("clickable: an icon_button by plan path alone, the strip's close box", "True",
            PanelWire.Clickable("icon_button", "", "[1,0,0,1]").ToString());
        Eq("clickable: an icon_button with neither id nor path", "False",
            PanelWire.Clickable("icon_button", "", null).ToString());
        Eq("clickable: a dropdown keeps the id rule (its button sends nothing)", "False",
            PanelWire.Clickable("dropdown", "", "[2]").ToString());
        // #422: every action reply names a tab the SHELL must remove, or null.
        Eq("remove_tab: a reply naming tab 0", "0",
            ActWire.RemoveTab("""{"changed":[],"dialog":null,"doc_changed":false,"remove_tab":0}""")?.ToString() ?? "(null)");
        Eq("remove_tab: a reply naming tab 2", "2",
            ActWire.RemoveTab("""{"changed":[],"dialog":null,"doc_changed":false,"remove_tab":2}""")?.ToString() ?? "(null)");
        Eq("remove_tab: null names none", "(null)",
            ActWire.RemoveTab("""{"changed":[],"dialog":null,"doc_changed":false,"remove_tab":null}""")?.ToString() ?? "(null)");
        Eq("remove_tab: an older engine with no key names none", "(null)",
            ActWire.RemoveTab("""{"changed":[],"doc_changed":false}""")?.ToString() ?? "(null)");
        Eq("remove_tab: a negative or non-integer index names none", "(null)|(null)",
            (ActWire.RemoveTab("""{"remove_tab":-1}""")?.ToString() ?? "(null)") + "|"
            + (ActWire.RemoveTab("""{"remove_tab":"0"}""")?.ToString() ?? "(null)"));
        Eq("remove_tab: unreadable bytes name none", "(null)", ActWire.RemoveTab("{")?.ToString() ?? "(null)");
        Eq("close: 1 closed the document", "closed", ActWire.CloseReading(1));
        Eq("close: 0 found none open", "none-open", ActWire.CloseReading(0));
        Eq("close: 255 had no engine", "no-engine", ActWire.CloseReading(255));
        // jas §300: every act reply names a window close (`"close_window":
        // <bool>`): `quit` with nothing edited, and Save Changes' Don't Save.
        // The shell closes ONLY on a named true, never on a refusal or a guess.
        Eq("close_window: quit with nothing edited closes", "True",
            ActWire.CloseWindow("""{"changed":[],"close_window":true,"dialog":null,"doc_changed":false,"remove_tab":null}""").ToString());
        Eq("close_window: quit with an edit asks first and keeps the window", "False",
            ActWire.CloseWindow("""{"changed":[],"close_window":false,"dialog":"save_changes_window","doc_changed":false,"remove_tab":null}""").ToString());
        Eq("close_window: an older engine with no key keeps the window", "False",
            ActWire.CloseWindow("""{"changed":[],"dialog":null,"doc_changed":false}""").ToString());
        Eq("close_window: a non-boolean keeps the window", "False|False",
            ActWire.CloseWindow("""{"close_window":"true"}""").ToString() + "|"
            + ActWire.CloseWindow("""{"close_window":1}""").ToString());
        Eq("close_window: a refusal's empty reply keeps the window", "False", ActWire.CloseWindow("").ToString());
        Eq("close_window: unreadable bytes keep the window", "False", ActWire.CloseWindow("{").ToString());
        // jas §637 (#733): every act reply carries `"export_pdf": <file name> | null`.
        // A string asks the shell to save the document's PDF (`jas_document_pdf`)
        // under that suggested name; anything else saves nothing.
        Eq("export_pdf: Print's suggested name is read", "Untitled-1.pdf",
            ActWire.ExportPdf("""{"changed":[],"export_pdf":"Untitled-1.pdf","doc_changed":false}""") ?? "(null)");
        Eq("export_pdf: a null saves nothing", "(null)",
            ActWire.ExportPdf("""{"changed":[],"export_pdf":null}""") ?? "(null)");
        Eq("export_pdf: an older engine with no key saves nothing", "(null)",
            ActWire.ExportPdf("""{"changed":[],"doc_changed":false}""") ?? "(null)");
        Eq("export_pdf: a non-string or unreadable reply saves nothing", "(null)|(null)",
            (ActWire.ExportPdf("""{"export_pdf":1}""") ?? "(null)") + "|" + (ActWire.ExportPdf("{not json") ?? "(null)"));
        Check("export_pdf: bytes that open %PDF- are a PDF",
            ActWire.IsPdf(System.Text.Encoding.ASCII.GetBytes("%PDF-1.4 %...")), "");
        Check("export_pdf: empty or non-PDF bytes are not saved",
            !ActWire.IsPdf(Array.Empty<byte>()) && !ActWire.IsPdf(System.Text.Encoding.ASCII.GetBytes("<svg/>")), "");
        // The name is the ENGINE's suggestion, used as a FILE NAME only: a
        // path in it must never steer the write out of the chosen folder.
        Eq("export_pdf: a plain name is kept", "Untitled-1.pdf", ActWire.PdfFileName("Untitled-1.pdf") ?? "(null)");
        Eq("export_pdf: a name with a directory part is refused", "(null)|(null)|(null)",
            (ActWire.PdfFileName("../x.pdf") ?? "(null)") + "|" + (ActWire.PdfFileName(@"C:\t\x.pdf") ?? "(null)")
            + "|" + (ActWire.PdfFileName("a/b.pdf") ?? "(null)"));
        Eq("export_pdf: an empty name is refused", "(null)", ActWire.PdfFileName("") ?? "(null)");

        // jas §642 (#738): every layout reply carries `panes` and
        // `canvas_maximized`; an act reply carries `layout` (the whole layout) or
        // null. The shell SHOWS what they say and decides nothing.
        const string PanesLayout = """{"dock":{"groups":[]},"panes":{"toolbar":false,"canvas":true,"dock":true},"canvas_maximized":false}""";
        var panes = LayoutWire.Panes(PanesLayout);
        Eq("panes: read from a layout", "toolbar=False canvas=True dock=True max=False",
            panes is { } p0 ? $"toolbar={p0.Toolbar} canvas={p0.Canvas} dock={p0.Dock} max={p0.CanvasMaximized}" : "(null)");
        Check("panes: an older layout with no `panes` reads null, never 'all hidden'",
            LayoutWire.Panes("""{"dock":{"groups":[]}}""") is null, "");
        Check("panes: a non-bool member reads null",
            LayoutWire.Panes("""{"panes":{"toolbar":"no","canvas":true,"dock":true},"canvas_maximized":false}""") is null, "");
        Check("panes: unreadable bytes read null", LayoutWire.Panes("{nope") is null, "");
        Eq("layout: an act reply's layout is passed on whole", PanesLayout,
            ActWire.Layout("{\"changed\":[],\"layout\":" + PanesLayout + "}") ?? "(null)");
        Eq("layout: a null layout (no layout effect ran) is none", "(null)",
            ActWire.Layout("""{"changed":[],"layout":null}""") ?? "(null)");

        // jas row 312 (flask STATUS 1074, ruled 1076): the dock's width is the
        // ENGINE's. The shell sends a resize and draws `pane_widths.dock`, the width
        // the engine clamped it to (150-500), holding no clamp of its own; at launch
        // it seeds the engine with its own 237, so every plan is still asked at 228.
        static string Dw(double? v) => v is { } d ? d.ToString(System.Globalization.CultureInfo.InvariantCulture) : "(null)";
        Eq("dock width: read from a layout's pane_widths", "500",
            Dw(LayoutWire.DockPaneWidth("""{"panes":{"toolbar":true,"canvas":true,"dock":true},"canvas_maximized":false,"pane_widths":{"dock":500}}""")));
        Eq("dock width: no pane_widths (no pane layout, or an older engine) reads null, never a guessed width",
            "(null)", Dw(LayoutWire.DockPaneWidth(PanesLayout)));
        Eq("dock width: a non-number, or unreadable bytes, reads null", "(null)|(null)",
            Dw(LayoutWire.DockPaneWidth("""{"pane_widths":{"dock":"wide"}}""")) + "|" + Dw(LayoutWire.DockPaneWidth("{nope")));
        Eq("dock drag: a right-edge dock widens as the pointer moves LEFT, by the pointer's travel", "277|197",
            Dw(DockWire.DockWidthForDrag(237, 1000, 960)) + "|" + Dw(DockWire.DockWidthForDrag(237, 1000, 1040)));
        Eq("dock resize op: the dock by KIND (jas STATUS-flask 1080), no height, the width as asked", """{"op":"resize_pane","kind":"dock","width":237}|{"op":"resize_pane","kind":"dock","width":151.5}""",
            LayoutWire.ResizeDock(237) + "|" + LayoutWire.ResizeDock(151.5));
        // Measured live on Windows: widened to 500, each right-dock group drew its
        // 491 plan inside a 228-wide host (the view's constructor width), centred
        // 135 DIP in, its right part cut by the window. The snapshot named a width
        // only for an edge dock, so a right-dock (`dock{i}`) group never drew wider.
        Eq("snapshot width: a right-dock group and an edge group draw at their plan's width; a floating group keeps its own", "491|300|0",
            DockWire.SnapshotWidth("dock0", 491) + "|" + DockWire.SnapshotWidth("edgeL0g0", 300) + "|" + DockWire.SnapshotWidth("float3g0", 228));
        // jas row 313 (STATUS-flask 1083): a group that ENTERS the right dock after
        // a widen (a tear-out, then a redock) has no remembered width, so it was
        // planned at the 228 the dock opened with, in a 500 column. A right-dock
        // key with no width of its own takes the right dock's current plan width;
        // a floating group keeps the width it was asked at, as before.
        Eq("open width: own width wins; a right-dock key takes the dock's; a floating or edge key keeps its ask", "300|491|228|260",
            DockWire.OpenWidth("dock0", 300, 491, 228) + "|" + DockWire.OpenWidth("dock2", null, 491, 228) + "|"
            + DockWire.OpenWidth("float1g0", null, 491, 228) + "|" + DockWire.OpenWidth("edgeL0g0", 260, 491, 228));
        // jas's LOW on #1193 (STATUS-flask 1089): the edge case above has a width
        // of its own, so it witnesses "own wins" again. A NEW edge group has none
        // yet, and must keep its ask, not take the right dock's. The mutant that
        // tests "not floating" instead of "a dock{i} key" passed the four cases above.
        Eq("open width: an edge key with no width of its own keeps its ask, not the right dock's", "228",
            DockWire.OpenWidth("edgeL0g0", null, 491, 228).ToString(System.Globalization.CultureInfo.InvariantCulture));
        Eq("dock plan width: a drawn dock less its two pads and its border; today's 237 is 228", "228|141|491",
            Dw(DockWire.PaneAvailFor(237, 1)) + "|" + Dw(DockWire.PaneAvailFor(150, 1)) + "|" + Dw(DockWire.PaneAvailFor(500, 1)));
        Eq("layout: an older engine with no key is none", "(null)",
            ActWire.Layout("""{"changed":[]}""") ?? "(null)");

        // jas §644/#753: a key pressed in a focused PANEL goes to the panel door,
        // `{"panel": <content id>, "key", "mods"}`, which resolves the panel's
        // own `keyboard:` rows. Only the keys those rows bind are forwarded; an
        // unbound one comes back `UnboundPanelKey` and goes on to the document.
        var pk = System.Text.Json.JsonDocument.Parse(KeyWire.Request("ArrowDown", false, false, false, "layers_panel_content")!);
        Eq("panel key: the request names its panel", "layers_panel_content",
            pk.RootElement.TryGetProperty("panel", out var pkp) ? pkp.GetString() ?? "(null)" : "(absent)");
        Eq("panel key: ...and its key", "ArrowDown", pk.RootElement.GetProperty("key").GetString() ?? "");
        var dk = System.Text.Json.JsonDocument.Parse(KeyWire.Request("Delete", false, false, false)!);
        Check("panel key: a document key names no panel", !dk.RootElement.TryGetProperty("panel", out _), "");
        Eq("panel key: F2 is named", "F2", KeyWire.Name(0xF705) ?? "(null)");
        Check("panel key: the arrows, F2, Enter, Escape, Delete and Backspace are forwarded",
            new uint[] { 0xF700, 0xF701, 0xF702, 0xF703, 0xF705, 0x0D, 0x1B, 0x7F, 0x08 }.All(c => PanelKeys.Forwards(c, ctrl: false)), "");
        Check("panel key: Ctrl+A is forwarded (the tree's select-all)", PanelKeys.Forwards('a', ctrl: true), "");
        Check("panel key: a plain letter is not (it is the document's shortcut)", !PanelKeys.Forwards('a', ctrl: false), "");
        // jas §934 item 3 (row 119, #934): the engine sends a COMMAND chord no
        // panel row binds on to the menubar's route, so the shell offers every
        // Ctrl chord to the panel door. Ctrl+Z on a focused tree undoes there.
        Check("panel key: Ctrl+Z is forwarded (row 119: the door falls it through to Undo)", PanelKeys.Forwards('z', ctrl: true), "");
        Check("panel key: any Ctrl+letter is forwarded (the door, not the shell, decides who binds it)",
            "abcdefghijklmnopqrstuvwxyz".All(c => PanelKeys.Forwards(c, ctrl: true)), "");
        Check("panel key: Ctrl+= and Ctrl+- are forwarded (Zoom In and Out fall through too)",
            PanelKeys.Forwards('=', ctrl: true) && PanelKeys.Forwards('-', ctrl: true), "");
        Check("panel key: a plain letter is still not (A alone is the canvas's tool letter, never the door's)",
            !"abcdefghijklmnopqrstuvwxyz".Any(c => PanelKeys.Forwards(c, ctrl: false)), "");
        Check("panel key: no key code is not a chord", !PanelKeys.Forwards(0, ctrl: true), "");
        Check("panel key: Home and Tab are not", !PanelKeys.Forwards(0xF729, false) && !PanelKeys.Forwards(0x09, false), "");
        // flask §656: the keys a scrolling dock would take on their way up (the
        // arrows, Home, End) are routed from the pane's focus BEFORE the
        // scroller sees them; every other key bubbles as before.
        Check("panel key: the arrows, Home and End go before the scroller",
            new uint[] { 0xF700, 0xF701, 0xF702, 0xF703, 0xF729, 0xF72B }.All(PanelKeys.BeforeScroller), "");
        Check("panel key: F2, Enter, Escape, Delete, Backspace, Tab and a letter do not",
            !new uint[] { 0xF705, 0x0D, 0x1B, 0x7F, 0x08, 0x09, 'a', 0 }.Any(PanelKeys.BeforeScroller), "");
        // flask §1145, gap 2: a key's panel is the focused element's nearest
        // `*_panel_content` ancestor. A dock tab's OWN id ends the same way
        // (`{group}_tab_{panel}`, row 284), so a key on a focused tab went to the
        // door as a panel named after the tab and was refused: measured on the
        // box, Escape on the Swatches tab gave `KEY REFUSED key=Escape ...
        // panel=dock0_tab_swatches_panel_content ... "UnknownPanel"`.
        Check("panel key: a panel's content host names its panel", PanelKeys.IsPanelHost("color_panel_content"), "");
        var phTab = DockWire.TabAutomationId("dock0", "swatches_panel_content");
        Check("panel key: a docked tab's own id is not a panel (§1145: Escape on it was refused as UnknownPanel)",
            !PanelKeys.IsPanelHost(phTab), phTab);
        var phFloat = DockWire.TabAutomationId(LayoutWire.FloatKey(3, 1), "boolean_panel_content");
        Check("panel key: ...nor a floating group's tab", !PanelKeys.IsPanelHost(phFloat), phFloat);
        Check("panel key: a widget and a nameless element are not panels",
            !PanelKeys.IsPanelHost("sp_swap_btn") && !PanelKeys.IsPanelHost(""), "");
        // The tab test reads the `_tab_` infix, so it holds only while no panel
        // id carries one: every panel the bundle declares is still a host.
        var phDir = new DirectoryInfo(AppContext.BaseDirectory);
        while (phDir is not null && !File.Exists(Path.Combine(phDir.FullName, "workspace", "workspace.json"))) { phDir = phDir.Parent; }
        var phIds = phDir is null ? new List<string>() : System.Text.RegularExpressions.Regex
            .Matches(File.ReadAllText(Path.Combine(phDir.FullName, "workspace", "workspace.json")), "\"id\"\\s*:\\s*\"(\\w+_panel_content)\"")
            .Select(m => m.Groups[1].Value).Distinct(StringComparer.Ordinal).ToList();
        Check("panel key: every panel id in workspace.json is a host (none carries `_tab_`)",
            phIds.Count >= 10 && phIds.All(PanelKeys.IsPanelHost), $"{phIds.Count} ids; not hosts: [{string.Join(",", phIds.Where(i => !PanelKeys.IsPanelHost(i)))}]");
        // ...and the shell's walk asks this predicate rather than a suffix of its own.
        var phSrc = phDir is null ? "" : File.ReadAllText(Path.Combine(phDir.FullName, "prototypes", "sb_winui", "MainWindow.xaml.cs"));
        var phAt = phSrc.IndexOf("private static string? PanelKeyTarget(", StringComparison.Ordinal);
        var phBody = phAt < 0 ? "" : phSrc[phAt..Math.Min(phSrc.Length, phAt + 700)];
        Check("panel key: MainWindow's PanelKeyTarget names its panel by PanelKeys.IsPanelHost",
            phBody.Contains("PanelKeys.IsPanelHost(id)", StringComparison.Ordinal)
            && !phBody.Contains("EndsWith(\"_panel_content\"", StringComparison.Ordinal), phAt < 0 ? "PanelKeyTarget not found" : "");
        Check("panel key: an UnboundPanelKey refusal is read",
            KeyWire.UnboundPanelKey("""{"panel_event":"UnboundPanelKey","detail":"Delete"}"""), "");
        Check("panel key: any other refusal is not",
            !KeyWire.UnboundPanelKey("""{"panel_event":"KeyUnhandled","detail":"x"}""") && !KeyWire.UnboundPanelKey(""), "");
        // jas §647/#757: a text field the plan SHOWS that it did not show at the
        // last draw (F2's rename field) takes the keyboard, as the web's and the
        // Mac's rename inputs do; otherwise it appears and swallows nothing.
        var rows = new (string Path, string Type, bool Shown)[]
        {
            ("[3,0,6]", "text", true), ("[3,0,7]", "text_input", true),
            ("[3,1,7]", "text_input", false), ("[0,2]", "text_input", true), ("[0,3]", "number_input", true),
        };
        Eq("input focus: the shown fields, in plan order", "[3,0,7] [0,2]",
            string.Join(" ", PanelWire.ShownInputs(rows)));
        Eq("input focus: the first field shown now and not before takes focus", "[3,0,7]",
            PanelWire.InputToFocus(new HashSet<string> { "[0,2]" }, PanelWire.ShownInputs(rows)) ?? "(null)");
        Eq("input focus: nothing newly shown takes nothing", "(null)",
            PanelWire.InputToFocus(new HashSet<string> { "[0,2]", "[3,0,7]" }, PanelWire.ShownInputs(rows)) ?? "(null)");
        Eq("input focus: a panel's first draw takes nothing (an open never steals focus)", "(null)",
            PanelWire.InputToFocus(null, PanelWire.ShownInputs(rows)) ?? "(null)");
        // flask §656: a press on a leaf that does not answer `click` (a Layers
        // name answers only `double_click`) belongs to the innermost row around
        // it that does, as a click bubbles on the web. The row's surface is a
        // sibling beneath the leaf, so XAML never takes it there by itself.
        static PanelWire.HitBox Hit(string path, params string[] events) => new(path, "", 0, 0, 10, 10, events);
        var layerRows = new List<PanelWire.HitBox>
        {
            Hit("[3]", "click"), Hit("[3,5]", "click", "double_click"), Hit("[3,5,9]", "click"), Hit("[3,6]", "double_click"),
        };
        Eq("press target: a name's press goes to its row", "[3,5]",
            PanelWire.PressTarget(layerRows, "[3,5,7]")?.Path ?? "(null)");
        Eq("press target: the innermost answering row wins", "[3,5,9]",
            PanelWire.PressTarget(layerRows, "[3,5,9,0]")?.Path ?? "(null)");
        Eq("press target: a row that does not answer click is passed over", "[3]",
            PanelWire.PressTarget(layerRows, "[3,6,7]")?.Path ?? "(null)");
        Eq("press target: [3,5] does not enclose [3,50,7]", "[3]",
            PanelWire.PressTarget(layerRows, "[3,50,7]")?.Path ?? "(null)");
        Eq("press target: a row never encloses itself", "[3]",
            PanelWire.PressTarget(layerRows, "[3,5]")?.Path ?? "(null)");
        Eq("press target: nothing around it, nothing", "(null)",
            PanelWire.PressTarget(layerRows, "[4,0]")?.Path ?? "(null)");
        Eq("press target: no rows, nothing", "(null)",
            PanelWire.PressTarget(new List<PanelWire.HitBox>(), "[3,5,7]")?.Path ?? "(null)");
        // Which columns show: a pane is shown when the engine says so and the
        // canvas is not maximized (maximized gives the canvas the whole width).
        Eq("panes: the toolbar hidden, the dock shown", "toolbar=False dock=True",
            PaneRule.Shown(new PaneState(false, true, true, false)) is var s1 ? $"toolbar={s1.Toolbar} dock={s1.Dock}" : "");
        Eq("panes: maximized hides both side columns", "toolbar=False dock=False",
            PaneRule.Shown(new PaneState(true, true, true, true)) is var s2 ? $"toolbar={s2.Toolbar} dock={s2.Dock}" : "");
        Eq("panes: all shown", "toolbar=True dock=True",
            PaneRule.Shown(new PaneState(true, true, true, false)) is var s3 ? $"toolbar={s3.Toolbar} dock={s3.Dock}" : "");

        // jas §364 (plan § 5 slice 8): every act reply carries
        // `"clipboard_write": <text> | null`. A string goes on the system
        // clipboard UNCHANGED; anything else writes nothing.
        Eq("clipboard_write: Copy's text is read unchanged", "{\"a\":1}\n\u00e9",
            ActWire.ClipboardWrite("{\"changed\":[],\"clipboard_write\":\"{\\\"a\\\":1}\\n\u00e9\",\"doc_changed\":false}") ?? "(null)");
        Eq("clipboard_write: a null writes nothing", "(null)",
            ActWire.ClipboardWrite("""{"changed":[],"clipboard_write":null,"doc_changed":false}""") ?? "(null)");
        Eq("clipboard_write: an older engine with no key writes nothing", "(null)",
            ActWire.ClipboardWrite("""{"changed":[],"doc_changed":false}""") ?? "(null)");
        Eq("clipboard_write: a non-string writes nothing", "(null)|(null)",
            (ActWire.ClipboardWrite("""{"clipboard_write":1}""") ?? "(null)") + "|"
            + (ActWire.ClipboardWrite("""{"clipboard_write":{"text":"x"}}""") ?? "(null)"));
        Eq("clipboard_write: an empty reply or unreadable bytes write nothing", "(null)|(null)",
            (ActWire.ClipboardWrite("") ?? "(null)") + "|" + (ActWire.ClipboardWrite("{") ?? "(null)"));
        Eq("clipboard_write: an empty string is a string, written as it is", "",
            ActWire.ClipboardWrite("""{"clipboard_write":""}""") ?? "(null)");
        // A paste with no `clipboard` field is refused, nothing run, with
        // `{"panel_event":"NeedsClipboard","detail":"<action>"}` on the error
        // channel. The reader names the action, or null for any other channel.
        Eq("needs clipboard: the refusal names its action", "menu_paste",
            ActWire.NeedsClipboard("""{"panel_event":"NeedsClipboard","detail":"menu_paste"}""") ?? "(null)");
        Eq("needs clipboard: another refusal is not it", "(null)|(null)",
            (ActWire.NeedsClipboard("""{"panel_event":"KeyUnhandled","detail":"v"}""") ?? "(null)") + "|"
            + (ActWire.NeedsClipboard("""{"panel_event":"Unchanged","detail":"NeedsClipboard"}""") ?? "(null)"));
        Eq("needs clipboard: a clear or unreadable channel is not it", "(null)|(null)",
            (ActWire.NeedsClipboard("") ?? "(null)") + "|" + (ActWire.NeedsClipboard("{") ?? "(null)"));
        Eq("needs clipboard: a refusal with no detail still asks, unnamed", "",
            ActWire.NeedsClipboard("""{"panel_event":"NeedsClipboard"}""") ?? "(null)");
        Eq("a person's title: the document, its mark, the app", "a tree.svg - Jas|Untitled-1 * - Jas|Jas",
            TitleVerdict.ForPerson("a tree.svg", false) + "|" + TitleVerdict.ForPerson("Untitled-1", true) + "|" + TitleVerdict.ForPerson("", true));
        {
            var shown = Look.Read("""{"look":{"name":"light_gray","dark":false,"colors":{"text":"#1d1d1f","handle_hover":"rgba(0,0,0,0.1)"}}}""")!;
            Eq("look: the name, light, and the colours that are one", "light_gray|False|text=(29, 29, 31)",
                $"{shown.Name}|{shown.Dark}|" + string.Join(",", shown.Colors.Select(c => $"{c.Key}={c.Value}")));
            Eq("look: an arrangement without one, and no arrangement", "none|none",
                (Look.Read("""{"name":"Default"}""") is null ? "none" : "some") + "|" + (Look.Read("") is null ? "none" : "some"));
        }
        // The submenus whose rows the engine gives: drawn as they come, and a
        // chosen one goes back by its number, the separators counted.
        {
            const string menuRows = """{"menu_workspace":[{"kind":"item","label":"Mine","checked":true,"enabled":true},{"kind":"separator"},{"kind":"item","label":"Revert to Saved","checked":null,"enabled":false}]}""";
            Eq("menu rows: labels, marks and what can be chosen", "0:Mine:True:True|1:-::False|2:Revert to Saved::False",
                string.Join("|", MenuWire.Rows(menuRows, "menu_workspace")!.Select(r => $"{r.Row}:{r.Label ?? "-"}:{r.Checked}:{r.Enabled}")));
            Eq("menu rows: a submenu with none, and no answer", "none|none",
                (MenuWire.Rows(menuRows, "menu_appearance") is null ? "none" : "some") + "|" + (MenuWire.Rows("", "menu_workspace") is null ? "none" : "some"));
            Eq("menu request: an item, and a row", """{"menu_item":"menu_tile"}|{"menu_item":"menu_workspace","row":2}""",
                MenuWire.Request("menu_tile", null) + "|" + MenuWire.Request("menu_workspace", 2));
            static string Right(Func<string, (string, bool)?> menu) =>
                string.Join("|", MenuWire.AtTheDrawing(menu).Select(r => $"{r.Label ?? "-"}:{r.Enabled}"));
            Eq("the drawing's menu: with something selected", "menu_cut!:True|menu_copy!:True|menu_paste!:True|-:False|Delete:True|-:False|menu_select_all!:True",
                Right(id => (id + "!", true)));
            Eq("the drawing's menu: Delete goes with Cut, and a line the menus lack is left out",
                "menu_cut:False|menu_paste:True|-:False|Delete:False|-:False|menu_select_all:True",
                Right(id => id == "menu_copy" ? null : (id, id != "menu_cut")));
        }
        // The resend is THE SAME request with `clipboard` added: the text, or
        // a JSON null when the clipboard holds none or the read threw.
        Eq("with clipboard: the text is added to the same request",
            """{"menu_item":"paste","clipboard":"a\"b\n"}""",
            ActWire.WithClipboard("""{"menu_item":"paste"}""", "a\"b\n"));
        Eq("with clipboard: no text is a JSON null",
            """{"key":"v","mods":{"shift":false,"alt":false,"ctrl":true},"clipboard":null}""",
            ActWire.WithClipboard("""{"key":"v","mods":{"shift":false,"alt":false,"ctrl":true}}""", null));
        Eq("with clipboard: a second read replaces the first, never two keys",
            """{"menu_item":"paste","clipboard":"new"}""",
            ActWire.WithClipboard("""{"menu_item":"paste","clipboard":"old"}""", "new"));
        // Never retry silently, and never twice: a request that already
        // carried the clipboard and is refused for it again is a failure.
        Eq("clipboard step: a refusal for the clipboard reads it", "read",
            ActWire.ClipboardStep("menu_paste", carried: false));
        Eq("clipboard step: refused again after carrying it is a failure", "refused-again",
            ActWire.ClipboardStep("menu_paste", carried: true));
        Eq("clipboard step: any other refusal reads nothing", "none|none",
            ActWire.ClipboardStep(null, carried: false) + "|" + ActWire.ClipboardStep(null, carried: true));
        // jas §314: a key goes to the engine as `{"key": <name>, "mods": {...}}`
        // through `jas_dispatch_action`; the engine resolves it, the shell holds
        // no binding. Every flag is written, true or false.
        Eq("key: Delete with no modifier", """{"key":"Delete","mods":{"shift":false,"alt":false,"ctrl":false}}""",
            KeyWire.Request("Delete", shift: false, alt: false, ctrl: false) ?? "(null)");
        Eq("key: Ctrl+Shift+z", """{"key":"z","mods":{"shift":true,"alt":false,"ctrl":true}}""",
            KeyWire.Request("z", shift: true, alt: false, ctrl: true) ?? "(null)");
        Eq("key: a quote is escaped as JSON", """{"key":"\"","mods":{"shift":false,"alt":true,"ctrl":false}}""",
            KeyWire.Request("\"", shift: false, alt: true, ctrl: false) ?? "(null)");
        Eq("key: an empty name is no request", "(null)", KeyWire.Request("", false, false, false) ?? "(null)");
        // Row 733: Enter in a dialog; one repeated because it is held says so, and the engine presses nothing.
        Eq("key: a held Enter", """{"key":"Enter","mods":{"shift":false,"alt":false,"ctrl":false,"repeat":true}}""",
            KeyWire.Request("Enter", false, false, false, held: true) ?? "(null)");
        // flask §556 finding H: a refused command chord names its menu action,
        // which the shell runs; nothing else is read as one.
        Eq("key: a refused chord names its menu action", "save",
            KeyWire.MenuAction("""{"panel_event":"KeyUnhandled","detail":"s","menu_action":"save","params":{}}""") ?? "(null)");
        Eq("key: an unhandled key with no action names none", "(null)",
            KeyWire.MenuAction("""{"panel_event":"KeyUnhandled","detail":"k"}""") ?? "(null)");
        Eq("key: another refusal class is never a menu action", "(null)",
            KeyWire.MenuAction("""{"panel_event":"BadKey","detail":"s","menu_action":"save"}""") ?? "(null)");
        Eq("key: an empty or unreadable channel names none", "(null)|(null)|(null)",
            (KeyWire.MenuAction("") ?? "(null)") + "|" + (KeyWire.MenuAction("not json") ?? "(null)")
            + "|" + (KeyWire.MenuAction("""{"panel_event":"KeyUnhandled","menu_action":7}""") ?? "(null)"));
        // The gradient slider's picture (gradient.yaml grad_slider), DISPLAY ONLY
        // as in every port: `bind.stops` is the plan's JSON text, each stop
        // {color, location, midpoint_to_next?, opacity}, keys in any order.
        const string twoStops = """[{"color":"#000000","location":0,"midpoint_to_next":50,"opacity":100},{"color":"#ffffff","location":100,"opacity":100}]""";
        Eq("gradient: two stops parse with their fields", "#000000@0/50/100|#ffffff@100/50/100",
            string.Join("|", GradientSliderWire.Stops(twoStops)!.Select(st => $"{st.Color}@{st.Location}/{st.Midpoint}/{st.Opacity}")));
        Eq("gradient: a midpoint sits between its pair, at midpoint_to_next %", "0|25|80",
            string.Join("|", new[] { (0.0, 100.0, 0.0), (0.0, 50.0, 50.0), (60.0, 100.0, 50.0) }
                .Select(t => GradientSliderWire.MidpointLocation(new GradientSliderWire.Stop("#000000", 100, t.Item1, t.Item3),
                                                                 new GradientSliderWire.Stop("#000000", 100, t.Item2, 50)).ToString())));
        Eq("gradient: a percentage outside 0..100 is REFUSED, never clamped, and so is an unparsable list", "(null)|(null)|(null)|(null)|(null)",
            (GradientSliderWire.Stops("""[{"color":"#000000","location":-5},{"color":"#000000","location":40}]""")?.Count.ToString() ?? "(null)")
            + "|" + (GradientSliderWire.Stops("""[{"color":"#000000","location":0,"opacity":140},{"color":"#000000","location":40}]""")?.Count.ToString() ?? "(null)")
            + "|" + (GradientSliderWire.Stops("not json")?.Count.ToString() ?? "(null)")
            + "|" + (GradientSliderWire.Stops("""{"color":"#000000"}""")?.Count.ToString() ?? "(null)")
            + "|" + (GradientSliderWire.Stops("""[{"location":5}]""")?.Count.ToString() ?? "(null)"));
        Eq("gradient: the selected index reads -1 when absent or not a number", "0|-1|-1|2",
            $"{GradientSliderWire.Index("0")}|{GradientSliderWire.Index("-1")}|{GradientSliderWire.Index(null)}|{GradientSliderWire.Index("2")}");
        // Node 3b (council 10-21 ⑤): the pointer's DIPs as the gesture's RAW
        // parameters. The plan's slider is 24 DIP tall; at 200 wide the stop
        // radius is 4.8, the diamond 6, the bar's top 7, its width 190.4 and its
        // height 7.4, so its centre line is at 10.7. Expected values are from a
        // Python mirror of LayoutOf/Point, rounded to 6 places for the print.
        static string R6(double v) => Math.Round(v, 6).ToString(System.Globalization.CultureInfo.InvariantCulture);
        var slider = GradientSliderWire.LayoutOf(200, 24);
        Eq("gradient pointer: the layout at 200 x 24", "4.8|6|7|190.4|7.4",
            slider is { } sl ? $"{R6(sl.R)}|{R6(sl.D)}|{R6(sl.BarTop)}|{R6(sl.BarW)}|{R6(sl.BarH)}" : "(null)");
        string PointAt(double x, double y) =>
            slider is { } sl2 && GradientSliderWire.Point(sl2, x, y) is var (loc, dy) ? $"{R6(loc)}|{R6(dy)}" : "(null)";
        string RoundTrip(double loc) => slider is { } sl3 ? PointAt(GradientSliderWire.At(sl3, loc), 10.7) : "(null)";
        Eq("gradient pointer: a stop drawn at 0, 30 and 100 reads back its location, on the centre line",
            "0|0 30|0 100|0", $"{RoundTrip(0)} {RoundTrip(30)} {RoundTrip(100)}");
        Eq("gradient pointer: the surface's top-left corner is past the bar's start and above it, NOT clamped",
            "-2.521008|-10.7", PointAt(0, 0));
        Eq("gradient pointer: past the bar's end and below it, NOT clamped", "102.521008|20", PointAt(200, 30.7));
        Eq("gradient pointer: a rect with no room for a bar takes no gesture", "(null)|(null)",
            (GradientSliderWire.LayoutOf(9.6, 24) is null ? "(null)" : "layout") + "|"
            + (GradientSliderWire.LayoutOf(200, 2) is null ? "(null)" : "layout"));
        // Desk AED (flask §520): the diamond is drawn 6 DIP and was its own hit
        // area, so a press 3 DIP right of its centre on its middle row missed.
        // The target is the band above the bar, MidpointTarget wide, centred on
        // the diamond; the nearer diamond takes a press where two overlap. At
        // 200 x 24 the band is y 0..7 and a [0 100] pair's diamond is at x 100.
        var gStops = GradientSliderWire.Stops("""[{"color":"#000000","location":0},{"color":"#ffffff","location":100}]""")!;
        string MidAt(IReadOnlyList<GradientSliderWire.Stop> st, double x, double y) =>
            slider is { } sl4 ? GradientSliderWire.MidpointAt(sl4, st, x, y)?.ToString() ?? "(null)" : "(no layout)";
        // flask §527/§533: the drawn diamond is 6 DIP rotated 45°, so its top
        // corner reaches DiamondOverhang = 6 (√2 − 1) / 2 ≈ 1.242641 DIP above
        // the rect; the target reaches up with it, and no further.
        Eq("gradient target: the diamond's corner overhang above the rect",
            "1.242641", slider is { } sl5 ? GradientSliderWire.DiamondOverhang(sl5).ToString("0.######", System.Globalization.CultureInfo.InvariantCulture) : "(no layout)");
        Eq("gradient target: the rows above the rect where the corner is drawn hit, and above the corner nothing does",
            "0|0|(null)|(null)", $"{MidAt(gStops, 100, -1.2)}|{MidAt(gStops, 100, -1.24)}|{MidAt(gStops, 100, -1.25)}|{MidAt(gStops, 100, -2)}");
        Eq("gradient target: §520's misses now hit (+3,+3 middle row; +2,+0 top row) and the centre still does",
            "0|0|0", $"{MidAt(gStops, 103, 3)}|{MidAt(gStops, 102, 0)}|{MidAt(gStops, 100, 3)}");
        Eq("gradient target: half the target either side, and no further", "0|0|(null)|(null)",
            $"{MidAt(gStops, 100 - GradientSliderWire.MidpointTarget / 2, 3)}|{MidAt(gStops, 100 + GradientSliderWire.MidpointTarget / 2, 3)}"
            + $"|{MidAt(gStops, 100 - GradientSliderWire.MidpointTarget / 2 - 0.5, 3)}|{MidAt(gStops, 100 + GradientSliderWire.MidpointTarget / 2 + 0.5, 3)}");
        Eq("gradient target: the bar's top row is the bar's (add), never a diamond's", "(null)|(null)",
            $"{MidAt(gStops, 100, 7)}|{MidAt(gStops, 100, 12)}");
        // Stops 0, 5, 10: diamonds at x 9.56 and 19.08, 9.52 apart, so the targets overlap.
        var close = GradientSliderWire.Stops("""[{"color":"#000000","location":0},{"color":"#808080","location":5},{"color":"#ffffff","location":10}]""")!;
        Eq("gradient target: overlapping targets go to the NEARER diamond, both ways", "0|1|0|1",
            $"{MidAt(close, 14, 3)}|{MidAt(close, 15, 3)}|{MidAt(close, 9.56, 3)}|{MidAt(close, 19.08, 3)}");
        var drag =Parse(PanelWire.GestureJson("grad_slider", "drag",
            new Dictionary<string, object> { ["location"] = 30.5, ["dy"] = -2.0 }, false, true, false, false, "[0,3]"));
        Check("gradient gesture: value is an OBJECT of numbers, beside the widget, event, modifiers and path",
            drag is not null
            && Str(drag, "widget") == "grad_slider" && Str(drag, "event") == "drag" && Bool(drag, "shift") == true
            && drag.RootElement.TryGetProperty("value", out var dv) && dv.ValueKind == System.Text.Json.JsonValueKind.Object
            && dv.TryGetProperty("location", out var dl) && dl.ValueKind == System.Text.Json.JsonValueKind.Number && dl.GetDouble() == 30.5
            && dv.TryGetProperty("dy", out var ddy) && ddy.GetDouble() == -2.0
            && drag.RootElement.TryGetProperty("path", out var dp) && dp.GetArrayLength() == 2, Show(drag));
        var pressStop = Parse(PanelWire.GestureJson("grad_slider", "press",
            new Dictionary<string, object> { ["index"] = 1 }, false, false, false, false));
        Check("gradient gesture: a press's index crosses as an INTEGER (the engine reads it with as_i64)",
            pressStop is not null && pressStop.RootElement.TryGetProperty("value", out var pv)
            && pv.TryGetProperty("index", out var pi) && pi.TryGetInt64(out var piv) && piv == 1
            && pi.GetRawText() == "1", Show(pressStop));
        // The slider's keys (GRADIENT.md's keyboard table), by the VirtualKey's
        // NAME, as the web's `slider_key` names them: the arrows, Home and End,
        // and both deletes. Any other key names nothing and is left to the window.
        Eq("gradient keys: the table's keys by name", "Left|Right|Home|End|Delete|Backspace",
            string.Join("|", new[] { "Left", "Right", "Home", "End", "Delete", "Back" }
                .Select(k => GradientSliderWire.KeyName(k) ?? "(null)")));
        Eq("gradient keys: anything else names nothing", "(null)|(null)|(null)",
            string.Join("|", new[] { "Up", "A", "" }.Select(k => GradientSliderWire.KeyName(k) ?? "(null)")));
        // jas STATUS-flask 974 (WIDGET_EVENTS.md, the stops kind): a double click
        // on a STOP sends `double_press {index}` after its second release; a
        // double on a midpoint, or with nothing held, sends nothing.
        Eq("gradient double: a stop's double is double_press {index}", "{\"index\":1}",
            GradientSliderWire.DoublePress("stop", 1) is { } dblStop ? PanelWire.GestureRowValue(dblStop) : "(null)");
        Eq("gradient double: a midpoint's double sends nothing", "(null)",
            GradientSliderWire.DoublePress("midpoint", 0) is { } dblMid ? PanelWire.GestureRowValue(dblMid) : "(null)");
        Eq("gradient double: no held marker sends nothing", "(null)",
            GradientSliderWire.DoublePress(null, 0) is { } dblNone ? PanelWire.GestureRowValue(dblNone) : "(null)");
        Eq("gradient double: a stop with no index sends nothing", "(null)",
            GradientSliderWire.DoublePress("stop", -1) is { } dblIdx ? PanelWire.GestureRowValue(dblIdx) : "(null)");
        // The double is the SECOND press on the same stop inside the system's
        // double-click time and rectangle (WinUI raised no DoubleTapped on the
        // slider on the box: its marker press is handled and captured). Times in
        // microseconds (PointerPoint.Timestamp), positions and slop in DIPs.
        var first = new GradientSliderWire.Press(1, 1_000_000, 200, 30);
        Eq("gradient double: same stop, 300 ms later, same point", "True",
            GradientSliderWire.IsDouble(first, new GradientSliderWire.Press(1, 1_300_000, 200, 30), 500, 2, 2).ToString());
        Eq("gradient double: at exactly the double-click time", "True",
            GradientSliderWire.IsDouble(first, new GradientSliderWire.Press(1, 1_500_000, 201, 31), 500, 2, 2).ToString());
        Eq("gradient double: past the double-click time", "False",
            GradientSliderWire.IsDouble(first, new GradientSliderWire.Press(1, 1_500_001, 200, 30), 500, 2, 2).ToString());
        Eq("gradient double: another stop", "False",
            GradientSliderWire.IsDouble(first, new GradientSliderWire.Press(0, 1_100_000, 200, 30), 500, 2, 2).ToString());
        Eq("gradient double: outside the rectangle across", "False",
            GradientSliderWire.IsDouble(first, new GradientSliderWire.Press(1, 1_100_000, 202.5, 30), 500, 2, 2).ToString());
        Eq("gradient double: outside the rectangle down", "False",
            GradientSliderWire.IsDouble(first, new GradientSliderWire.Press(1, 1_100_000, 200, 27.5), 500, 2, 2).ToString());
        Eq("gradient double: no first press", "False",
            GradientSliderWire.IsDouble(null, new GradientSliderWire.Press(1, 1_100_000, 200, 30), 500, 2, 2).ToString());
        Eq("gradient double: a clock that ran backwards", "False",
            GradientSliderWire.IsDouble(first, new GradientSliderWire.Press(1, 900_000, 200, 30), 500, 2, 2).ToString());
        Eq("gradient gesture: the row token is the compact object", "{\"location\":30.5,\"dy\":-2}",
            PanelWire.GestureRowValue(new Dictionary<string, object> { ["location"] = 30.5, ["dy"] = -2.0 }));
        // The shell's named keys, by the code `OnKeyDown` sends (`JasCore.Key*`).
        // Tab is 0x09, a CONTROL character, so the character fallback names it
        // nothing: before Tab was in this table it reached `ApplyKey` as
        // `RUSTFAIL KEY UNNAMED` and the engine never saw it.
        var named = new (uint Code, string Name)[]
        {
            (0x08, "Backspace"), (0x09, "Tab"), (0x0D, "Enter"), (0x1B, "Escape"), (0x7F, "Delete"),
            (0xF700, "ArrowUp"), (0xF701, "ArrowDown"), (0xF702, "ArrowLeft"), (0xF703, "ArrowRight"),
            (0xF729, "Home"), (0xF72B, "End"),
        };
        Eq("key name: each named code is its engine key name",
            string.Join("|", named.Select(n => n.Name)),
            string.Join("|", named.Select(n => KeyWire.Name(n.Code) ?? "(null)")));
        Eq("key name: the eleven names are pairwise distinct", "11",
            named.Select(n => KeyWire.Name(n.Code)).Distinct().Count().ToString());
        Eq("key name: Tab is not a character, so only the table names it", "(null)|Tab",
            (KeyWire.CharName(0x09) ?? "(null)") + "|" + (KeyWire.Name(0x09) ?? "(null)"));
        Eq("key name: any other code is the character it produced, or none", "O|(null)",
            (KeyWire.Name('O') ?? "(null)") + "|" + (KeyWire.Name(0x07) ?? "(null)"));
        // Tab goes to the engine only from the CANVAS's focus; on a widget it is
        // the platform's focus traversal.
        Eq("tab: sent and kept from the canvas, left to the platform elsewhere", "True|False",
            KeyWire.TakesTab(fromCanvas: true) + "|" + KeyWire.TakesTab(fromCanvas: false));
        // flask §1146 (spec #1241): Tab on the canvas is the tool's only while it
        // captures the keyboard. The engine still decides; a Tab it leaves
        // UNHANDLED goes on as the platform's focus traversal. Measured before:
        // a forward Tab from launch reached 0 of 12 dock tabs (flask STATUS
        // §1145), because the canvas kept every Tab.
        const string tabUnhandled = """{"panel_event":"KeyUnhandled","detail":"Tab"}""";
        Eq("tab: an unhandled Tab leaves the canvas forward", "next",
            KeyWire.TabTraversal("Tab", false, false, false, tabUnhandled) ?? "(null)");
        Eq("tab: ...and an unhandled Shift+Tab backward", "previous",
            KeyWire.TabTraversal("Tab", true, false, false, tabUnhandled) ?? "(null)");
        Eq("tab: a Tab the tool took (no refusal) moves no focus", "(null)",
            KeyWire.TabTraversal("Tab", false, false, false, "") ?? "(null)");
        // The box showed the case the line above cannot: the Type tool DECLINES
        // Tab in a text session, so its refusal is KeyUnhandled too, and a
        // session's Tab left the canvas. The engine now says `captured: true`
        // (serde's field order, read as JSON, not as a substring).
        Eq("tab: a Tab a capturing tool declined (a text session) stays on the canvas", "(null)|(null)",
            (KeyWire.TabTraversal("Tab", false, false, false, """{"captured":true,"detail":"Tab","panel_event":"KeyUnhandled"}""") ?? "(null)") + "|"
            + (KeyWire.TabTraversal("Tab", true, false, false, """{"panel_event":"KeyUnhandled","detail":"Tab","captured":true}""") ?? "(null)"));
        Eq("tab: ...and `captured: false` is no capture", "next",
            KeyWire.TabTraversal("Tab", false, false, false, """{"captured":false,"detail":"Tab","panel_event":"KeyUnhandled"}""") ?? "(null)");
        Eq("tab: another refusal class moves no focus", "(null)",
            KeyWire.TabTraversal("Tab", false, false, false, """{"panel_event":"BadKey","detail":"Tab"}""") ?? "(null)");
        Eq("tab: Ctrl+Tab and Alt+Tab are not the traversal", "(null)|(null)",
            (KeyWire.TabTraversal("Tab", false, false, true, tabUnhandled) ?? "(null)") + "|"
            + (KeyWire.TabTraversal("Tab", false, true, false, tabUnhandled) ?? "(null)"));
        Eq("tab: any other unhandled key moves no focus", "(null)|(null)",
            (KeyWire.TabTraversal("a", false, false, false, """{"panel_event":"KeyUnhandled","detail":"a"}""") ?? "(null)") + "|"
            + (KeyWire.TabTraversal("Escape", false, false, false, """{"panel_event":"KeyUnhandled","detail":"Escape"}""") ?? "(null)"));
        // flask §1150 (jas §1147): a caret key (an arrow, Home, End) is the
        // document's only from the app's own surface, as on the web
        // (`arrows_reach_the_canvas`: the canvas, the app root, or nothing
        // focused). Measured before: with everything selected, an arrow on a
        // focused toolbar button nudged it, and on #1242 one on a dock tab did.
        var carets = new uint[] { 0xF700, 0xF701, 0xF702, 0xF703, 0xF729, 0xF72B };
        // jas's nit on #1245: three places type the six caret codes by hand. One
        // arm joins them: IsCaret and PanelKeys.BeforeScroller agree on every
        // 16-bit code, and this array is exactly that set.
        var caretMismatch = Enumerable.Range(0, 0x10000).Select(c => (uint)c)
            .Where(c => KeyWire.IsCaret(c) != PanelKeys.BeforeScroller(c)).Take(3).ToList();
        Check("caret: KeyWire.IsCaret is PanelKeys.BeforeScroller's set, code for code",
            caretMismatch.Count == 0, string.Join(",", caretMismatch.Select(c => $"0x{c:X}")));
        Eq("caret: ...and the six codes this test reads are that set", string.Join(",", carets.Select(c => $"{c:X}")),
            string.Join(",", Enumerable.Range(0, 0x10000).Select(c => (uint)c).Where(KeyWire.IsCaret).Select(c => $"{c:X}")));
        Check("caret: every caret key goes on from the canvas's focus",
            carets.All(c => KeyWire.CaretToDocument(c, fromCanvas: true, fromRoot: false)), "");
        Check("caret: ...and from the window's root (nothing focused)",
            carets.All(c => KeyWire.CaretToDocument(c, fromCanvas: false, fromRoot: true)), "");
        Check("caret: a focused control (a toolbar button, a dock tab) keeps its caret keys",
            !carets.Any(c => KeyWire.CaretToDocument(c, fromCanvas: false, fromRoot: false)), "");
        Check("caret: every other key goes on from anywhere (Escape, Delete, Enter, F2, a letter)",
            new uint[] { 0x1B, 0x7F, 0x08, 0x0D, 0xF705, 'a', 0x09 }.All(c => KeyWire.CaretToDocument(c, fromCanvas: false, fromRoot: false)), "");
        {
            var cdDir = new DirectoryInfo(AppContext.BaseDirectory);
            while (cdDir is not null && !File.Exists(Path.Combine(cdDir.FullName, "prototypes", "sb_winui", "MainWindow.xaml.cs"))) { cdDir = cdDir.Parent; }
            var cdSrc = cdDir is null ? "" : File.ReadAllText(Path.Combine(cdDir.FullName, "prototypes", "sb_winui", "MainWindow.xaml.cs"));
            var cdAt = cdSrc.IndexOf("private void OnKeyDown(", StringComparison.Ordinal);
            var cdEnd = cdAt < 0 ? -1 : cdSrc.IndexOf("_canvas.Key(code, mods); }", cdAt, StringComparison.Ordinal);
            var cdBody = cdAt < 0 || cdEnd < 0 ? "" : cdSrc[cdAt..cdEnd];
            var cdGate = cdBody.IndexOf("KeyWire.CaretToDocument(", StringComparison.Ordinal);
            var cdPanel = cdBody.IndexOf("PanelKeyTarget(", StringComparison.Ordinal);
            Check("caret: OnKeyDown gates the document's key door on CaretToDocument, after a panel host's forward",
                cdGate > 0 && cdPanel > 0 && cdGate > cdPanel, $"gate@{cdGate} panel@{cdPanel}");
        }
        // ...and the shell acts on it: the key door posts the traversal, and the
        // window moves focus from the canvas with WinUI's own search.
        {
            var tlDir = new DirectoryInfo(AppContext.BaseDirectory);
            while (tlDir is not null && !File.Exists(Path.Combine(tlDir.FullName, "prototypes", "sb_winui", "Canvas.cs"))) { tlDir = tlDir.Parent; }
            string Src(string f) => tlDir is null ? "" : File.ReadAllText(Path.Combine(tlDir.FullName, "prototypes", "sb_winui", f));
            var tlCanvas = Src("Canvas.cs");
            var tlAt = tlCanvas.IndexOf("private bool ApplyKey(", StringComparison.Ordinal);
            var tlEnd = tlAt < 0 ? -1 : tlCanvas.IndexOf("bool docChanged;", tlAt, StringComparison.Ordinal);
            var tlBody = tlAt < 0 || tlEnd < 0 ? "" : tlCanvas[tlAt..tlEnd];
            Check("tab: the key door's unhandled branch posts the traversal (KeyWire.TabTraversal -> TabLeftCanvas)",
                tlBody.Contains("KeyWire.TabTraversal(", StringComparison.Ordinal) && tlBody.Contains("TabLeftCanvas?.Invoke(", StringComparison.Ordinal),
                tlAt < 0 ? "ApplyKey not found" : "");
            var tlMain = Src("MainWindow.xaml.cs");
            Check("tab: the window wires it and moves focus with FocusManager.TryMoveFocus from the canvas",
                tlMain.Contains("_canvas.TabLeftCanvas = OnTabLeftCanvas;", StringComparison.Ordinal)
                && tlMain.Contains("FocusManager.TryMoveFocus(", StringComparison.Ordinal)
                && tlMain.Contains("FOCUS LEFT CANVAS", StringComparison.Ordinal), "");
        }
        // jas row 111 (spec #912): Window ▸ <panel> brings the panel's group into
        // the dock's view. Which group an act SHOWED, and how far to scroll.
        {
            static LayoutWire.Anchored D(params (string[] Panels, int Active)[] gs) =>
                new(0, gs.Select(g => new LayoutWire.Group(g.Panels, g.Active, false)).ToList());
            var before = D((["color", "swatches"], 0), (["align"], 0), (["artboards", "layers"], 0));
            Eq("show: a raised background tab names its group", "2",
                LayoutWire.ShownGroup(before, D((["color", "swatches"], 0), (["align"], 0), (["artboards", "layers"], 1)))?.ToString() ?? "none");
            Eq("show: an appended panel names its group", "1",
                LayoutWire.ShownGroup(before, D((["color", "swatches"], 0), (["align", "magic_wand"], 1), (["artboards", "layers"], 0)))?.ToString() ?? "none");
            Eq("show: a close names none (the group it leaves is not scrolled to)", "none",
                LayoutWire.ShownGroup(before, D((["swatches"], 0), (["align"], 0), (["artboards", "layers"], 0)))?.ToString() ?? "none");
            Eq("show: an unchanged layout names none", "none", LayoutWire.ShownGroup(before, before)?.ToString() ?? "none");
            Eq("show: with no layout before, none", "none", LayoutWire.ShownGroup(null, before)?.ToString() ?? "none");
            static string S(double? v) => v is { } d ? d.ToString("0.##", System.Globalization.CultureInfo.InvariantCulture) : "none";
            Eq("scroll: a group inside the viewport stays put", "none", S(LayoutWire.ScrollToShow(100, 200, 0, 600)));
            Eq("scroll: a group below the fold aligns its bottom", "300", S(LayoutWire.ScrollToShow(700, 200, 0, 600)));
            Eq("scroll: a group above the view aligns its top", "50", S(LayoutWire.ScrollToShow(50, 100, 400, 600)));
            Eq("scroll: a group taller than the viewport aligns its top", "700", S(LayoutWire.ScrollToShow(700, 900, 0, 600)));
            Eq("scroll: a group partly below aligns its bottom", "50", S(LayoutWire.ScrollToShow(500, 150, 0, 600)));
        }
        // FP-3: the dock is drawn from the ENGINE's layout (`jas_layout_state`),
        // its first anchored dock read strictly: a group is its panels (content
        // ids), its active index and its collapsed flag, all the engine's.
        const string state = """{"name":"Default","anchored":[{"id":0,"edge":"right","collapsed":false,"width":240.0,"groups":[{"panels":["color_panel_content","swatches_panel_content"],"active":1,"collapsed":false},{"panels":["layers_panel_content"],"active":0,"collapsed":true}]}],"floating":[],"z_order":[]}""";
        var dock = LayoutWire.Dock(state);
        Eq("layout: the anchored dock's id and groups read back", "0|color_panel_content,swatches_panel_content@1/False|layers_panel_content@0/True",
            dock is null ? "(null)" : dock.DockId + "|" + string.Join("|", dock.Groups.Select(g => $"{string.Join(",", g.Panels)}@{g.Active}/{g.Collapsed}")));
        // Each refusal is the control with ONE defect, so a reader that refused
        // everything could not pass (the control above reads).
        var defects = new[]
        {
            state.Replace("\"active\":1", "\"active\":2"),
            state.Replace("[\"layers_panel_content\"]", "[]"),
            state.Replace(",\"collapsed\":true}", "}"),
            state.Replace("\"anchored\":[{", "\"anchored\":[],\"x\":[{"),
            "not json",
            "",
        };
        Eq("layout: an out-of-range active, an empty group, a missing flag, no dock, bad JSON are each refused",
            string.Join("|", defects.Select(_ => "(null)")),
            string.Join("|", defects.Select(d => LayoutWire.Dock(d) is null ? "(null)" : "read")));
        // FP-4a: floating docks, drawn in the engine's stacking order (`z`
        // ascending, ties in the engine's list order); the shell holds no law.
        const string floats = """{"name":"Default","anchored":[{"id":0,"edge":"right","collapsed":false,"width":240.0,"groups":[{"panels":["color_panel_content"],"active":0,"collapsed":false}]}],"floating":[{"id":2,"collapsed":false,"width":240.0,"groups":[{"panels":["align_panel_content","boolean_panel_content"],"active":1,"collapsed":false}],"x":100.0,"y":50.5,"z":1},{"id":3,"collapsed":false,"width":200.0,"groups":[{"panels":["layers_panel_content"],"active":0,"collapsed":false}],"x":-20.0,"y":0.0,"z":0}],"z_order":[3,2]}""";
        var fl = LayoutWire.Floating(floats);
        Eq("floating: back to front by z, each with its position, width and groups", "3@-20,0w200:layers_panel_content|2@100,50.5w240:align_panel_content,boolean_panel_content",
            fl is null ? "(null)" : string.Join("|", fl.Select(f => FormattableString.Invariant($"{f.DockId}@{f.X},{f.Y}w{f.Width}:{string.Join(",", f.Groups.SelectMany(g => g.Panels))}"))));
        Eq("floating: no floating docks is an empty list, not a refusal", "0",
            LayoutWire.Floating(state)?.Count.ToString() ?? "(null)");
        // R1-4a (jas 752, 806): EVERY anchored dock, by its edge. A snap can put
        // a Left dock first in the engine's list, so the Right dock is found by
        // its edge, never as anchored[0].
        const string edges = """{"name":"Default","anchored":[{"id":7,"edge":"left","collapsed":false,"width":200.0,"groups":[{"panels":["layers_panel_content"],"active":0,"collapsed":false}]},{"id":0,"edge":"right","collapsed":false,"width":240.0,"groups":[{"panels":["color_panel_content"],"active":0,"collapsed":false}]},{"id":8,"edge":"bottom","collapsed":false,"width":180.0,"groups":[{"panels":["align_panel_content"],"active":0,"collapsed":false},{"panels":["stroke_panel_content"],"active":0,"collapsed":false}]}],"floating":[],"z_order":[],"edge_rects":{"left":{"x":72.0,"y":0.0,"w":200.0,"h":800.0},"bottom":{"x":272.0,"y":620.0,"w":688.0,"h":180.0},"canvas":{"x":272.0,"y":0.0,"w":688.0,"h":620.0}}}""";
        Eq("edges: the Right dock is found by its edge, not as anchored[0]", "0:color_panel_content",
            LayoutWire.Dock(edges) is { } rd ? $"{rd.DockId}:{string.Join(",", rd.Groups.SelectMany(g => g.Panels))}" : "(null)");
        Eq("edges: every anchored dock reads with its edge, in the engine's order", "left:7:1|right:0:1|bottom:8:2",
            LayoutWire.AnchoredDocks(edges) is { } all ? string.Join("|", all.Select(a => $"{a.Edge}:{a.Dock.DockId}:{a.Dock.Groups.Count}")) : "(null)");
        Eq("edges: an edge the engine never sends is refused, the whole read with it", "(null)",
            LayoutWire.AnchoredDocks(edges.Replace("\"edge\":\"bottom\"", "\"edge\":\"top\"")) is null ? "(null)" : "read");
        Eq("edges: a left or bottom group's pane key is edge-qualified; dock{i} stays the Right dock's", "edgeL7g0|edgeB8g1|(null)",
            (LayoutWire.EdgeKey("left", 7, 0) ?? "(null)") + "|" + (LayoutWire.EdgeKey("bottom", 8, 1) ?? "(null)") + "|" + (LayoutWire.EdgeKey("right", 0, 0) ?? "(null)"));
        string ShowRects(LayoutWire.EdgeRectSet? r) => r is null ? "(null)" : string.Join("|",
            new[] { ("L", r.Left), ("B", r.Bottom), ("C", (LayoutWire.EdgeRect?)r.Canvas) }.Select(p =>
                p.Item2 is { } e ? FormattableString.Invariant($"{p.Item1}{e.X},{e.Y},{e.W},{e.H}") : p.Item1 + "-"));
        Eq("edge rects: the engine's rectangles read back (the worked example)", "L72,0,200,800|B272,620,688,180|C272,0,688,620",
            ShowRects(LayoutWire.EdgeRects(edges)));
        Eq("edge rects: an absent edge reads none, the canvas still reads", "L72,0,200,800|B-|C272,0,688,800",
            ShowRects(LayoutWire.EdgeRects(edges.Replace("\"bottom\":{\"x\":272.0,\"y\":620.0,\"w\":688.0,\"h\":180.0}", "\"bottom\":null").Replace("\"h\":620.0}}", "\"h\":800.0}}"))));
        Eq("edge rects: null rects, no field, or a rect missing a side are each refused", "(null)|(null)|(null)",
            ShowRects(LayoutWire.EdgeRects(state.Replace("\"z_order\":[]", "\"z_order\":[],\"edge_rects\":null"))) + "|" + ShowRects(LayoutWire.EdgeRects(state)) + "|"
            + ShowRects(LayoutWire.EdgeRects(edges.Replace(",\"h\":180.0}", "}"))));
        // jas 823: the rects are no longer on the layout reply. They are the
        // answer to `jas_layout_edge_rects`, asked with the shell's own cell,
        // and that answer is the same `edge_rects` object the reader reads.
        Eq("edge rects: the query's bare answer reads as the layout reply's field did", "L0,40,220,600|B-|C220,40,780,600",
            ShowRects(LayoutWire.EdgeRects("""{"edge_rects":{"left":{"x":0.0,"y":40.0,"w":220.0,"h":600.0},"bottom":null,"canvas":{"x":220.0,"y":40.0,"w":780.0,"h":600.0}}}""")));
        Eq("edge cell: the shell's cell is sent in DIPs with every key the engine reads, culture-invariant",
            """{"x":0,"y":40.5,"w":1000,"h":600,"viewport_w":1300,"viewport_h":700}""",
            LayoutWire.EdgeCell(0, 40.5, 1000, 600, 1300, 700));
        // R1-4b S1 (flask 829): SB_DOCK_SNAP=<dock key>:<left|bottom> makes an edge
        // dock through the engine's OWN drop-snap (`detach_group` with a viewport,
        // dropped on that edge), the path a real drop takes. Anything else is refused.
        string ShowSnap((int Idx, string Edge)? p) => p is { } v ? $"{v.Idx}:{v.Edge}" : "(null)";
        Eq("dock snap: a dock key and the left or bottom edge parse", "2:left|0:bottom",
            ShowSnap(LayoutWire.ParseDockSnap("dock2:left", 5)) + "|" + ShowSnap(LayoutWire.ParseDockSnap(" dock0:bottom ", 5)));
        Eq("dock snap: right, an unknown edge, an out-of-range or non-dock key, or no edge are refused", "(null)|(null)|(null)|(null)|(null)|(null)",
            string.Join("|", new[] { "dock2:right", "dock2:top", "dock5:left", "float1:left", "dock2", "dock-1:left" }
                .Select(k => ShowSnap(LayoutWire.ParseDockSnap(k, 5)))));
        // R1-4b S2 (flask 829, jas 815): the rects the shell draws by, as one row,
        // and the refusal when a Left or Bottom dock has no rect to draw in.
        var s2Left = new LayoutWire.EdgeDock("left", new LayoutWire.Anchored(1, new List<LayoutWire.Group>()));
        var s2Right = new LayoutWire.EdgeDock("right", new LayoutWire.Anchored(0, new List<LayoutWire.Group>()));
        var s2Rects = LayoutWire.EdgeRects("""{"edge_rects":{"left":{"x":0.0,"y":0.0,"w":220.0,"h":912.6666870117188},"bottom":null,"canvas":{"x":220.0,"y":0.0,"w":1366.6666259765625,"h":912.6666870117188}}}""");
        Eq("edge rects row: each rect at two decimals, culture-invariant, an absent edge as -",
            "left=0,0,220,912.67 bottom=- canvas=220,0,1366.67,912.67", s2Rects is null ? "(null)" : LayoutWire.EdgeRectsRow(s2Rects));
        Eq("edge rects refusal: none when every edge dock has its rect, or there is no edge dock", "(ok)|(ok)",
            (LayoutWire.EdgeRectsMissing(new[] { s2Right, s2Left }, s2Rects) ?? "(ok)") + "|" + (LayoutWire.EdgeRectsMissing(new[] { s2Right }, null) ?? "(ok)"));
        Eq("edge rects refusal: null rects, or an edge dock whose rect is null, is named", "no rects for left|no rect for bottom",
            (LayoutWire.EdgeRectsMissing(new[] { s2Left }, null) ?? "(ok)") + "|"
            + (LayoutWire.EdgeRectsMissing(new[] { s2Left, new LayoutWire.EdgeDock("bottom", new LayoutWire.Anchored(2, new List<LayoutWire.Group>())) }, s2Rects) ?? "(ok)"));
        // R1-4b S3 (flask 829): each Left or Bottom dock group is a pane under its
        // own edge key (never `dock…`), with its panels and its active panel; the
        // Right dock is not here, it keeps `dock{i}`.
        var s3G = new List<LayoutWire.Group> { new(new[] { "layers", "color" }, 1, false), new(new[] { "stroke" }, 0, true) };
        var s3Docks = new[]
        {
            new LayoutWire.EdgeDock("right", new LayoutWire.Anchored(0, s3G)),
            new LayoutWire.EdgeDock("left", new LayoutWire.Anchored(1, s3G)),
            new LayoutWire.EdgeDock("bottom", new LayoutWire.Anchored(2, s3G.Take(1).ToList())),
        };
        Eq("edge keyed: left and bottom groups under their edge keys, the right dock left out",
            "edgeL1g0=layers,color@color|edgeL1g1=stroke@stroke|edgeB2g0=layers,color@color",
            string.Join("|", LayoutWire.EdgeKeyed(s3Docks).Select(k => $"{k.Key}={string.Join(",", k.Panels)}@{k.Active}")));
        Eq("edge keyed: no edge dock is no keys", "", string.Join("|", LayoutWire.EdgeKeyed(s3Docks.Take(1).ToList()).Select(k => k.Key)));
        // Rule 6: a Bottom dock's groups share its row equally, left to right.
        string ShowRect(LayoutWire.EdgeRect r) => string.Create(System.Globalization.CultureInfo.InvariantCulture, $"{r.X:0.##},{r.Y:0.##},{r.W:0.##},{r.H:0.##}");
        Eq("row shares: three groups split the row in equal shares, left to right",
            "220,692,300,220|520,692,300,220|820,692,300,220",
            string.Join("|", LayoutWire.RowShares(new LayoutWire.EdgeRect(220, 692, 900, 220), 3).Select(ShowRect)));
        Eq("row shares: one group takes the row; none takes nothing", "0,10,1000,180|",
            string.Join("|", LayoutWire.RowShares(new LayoutWire.EdgeRect(0, 10, 1000, 180), 1).Select(ShowRect)) + "|"
            + string.Join("|", LayoutWire.RowShares(new LayoutWire.EdgeRect(0, 10, 1000, 180), 0).Select(ShowRect)));
        // S4: the canvas is cut by the margin between the engine's canvas rect and the cell.
        string ShowCut((double L, double T, double R, double B)? c) => c is { } v
            ? string.Create(System.Globalization.CultureInfo.InvariantCulture, $"{v.L:0.##},{v.T:0.##},{v.R:0.##},{v.B:0.##}") : "(null)";
        Eq("canvas cut: a left column cuts the left, a bottom row the bottom, no rects cut nothing",
            "220,0,0,0|0,0,0,220|220,0,0,180|0,0,0,0",
            ShowCut(LayoutWire.CanvasCut(s2Rects, 1586.6666259765625, 912.6666870117188)) + "|"
            + ShowCut(LayoutWire.CanvasCut(LayoutWire.EdgeRects("""{"edge_rects":{"left":null,"bottom":{"x":0,"y":692.67,"w":1586.67,"h":220},"canvas":{"x":0,"y":0,"w":1586.67,"h":692.67}}}"""), 1586.67, 912.67)) + "|"
            + ShowCut(LayoutWire.CanvasCut(LayoutWire.EdgeRects("""{"edge_rects":{"left":{"x":0,"y":0,"w":220,"h":600},"bottom":{"x":220,"y":420,"w":780,"h":180},"canvas":{"x":220,"y":0,"w":780,"h":420}}}"""), 1000, 600)) + "|"
            + ShowCut(LayoutWire.CanvasCut(null, 1000, 600)));
        Eq("canvas cut: a canvas rect reaching outside the cell is refused, not drawn", "(null)|(null)",
            ShowCut(LayoutWire.CanvasCut(LayoutWire.EdgeRects("""{"edge_rects":{"left":null,"bottom":null,"canvas":{"x":0,"y":0,"w":1200,"h":900}}}"""), 1000, 600)) + "|"
            + ShowCut(LayoutWire.CanvasCut(LayoutWire.EdgeRects("""{"edge_rects":{"left":null,"bottom":null,"canvas":{"x":-5,"y":0,"w":1000,"h":600}}}"""), 1000, 600)));
        Eq("edge dock drawn row: each edge's dock, group count and rect, then the cut",
            "EDGE DOCK DRAWN left=dock1:2@0,0,220,912.67 bottom=- cut=220,0,0,0 cause=draw",
            LayoutWire.EdgeDockDrawnRow(s3Docks.Take(2).ToList(), s2Rects!, (220, 0, 0, 0), "draw"));
        // Q-flask-2 (flask 841): an edge group's panel is planned at ITS frame's
        // inner width, not the Right dock's 228: the frame's width less its
        // border and the pane's padding each side, whole DIPs. A Left dock's
        // groups share its column; a Bottom dock's groups each take a share.
        var q2Docks = new[]
        {
            new LayoutWire.EdgeDock("right", new LayoutWire.Anchored(0, s3G)),
            new LayoutWire.EdgeDock("left", new LayoutWire.Anchored(1, s3G)),
            new LayoutWire.EdgeDock("bottom", new LayoutWire.Anchored(2, s3G)),
        };
        var q2Rects = LayoutWire.EdgeRects("""{"edge_rects":{"left":{"x":0,"y":0,"w":220,"h":912.67},"bottom":{"x":220,"y":692.67,"w":1366.67,"h":220},"canvas":{"x":220,"y":0,"w":1366.67,"h":692.67}}}""")!;
        Eq("edge pane widths: a left column's groups at its width, a bottom row's at each share, less border and padding",
            "edgeL1g0=211|edgeL1g1=211|edgeB2g0=675|edgeB2g1=674",
            string.Join("|", LayoutWire.EdgePaneWidths(q2Docks, q2Rects, 4, 1).Select(kv => $"{kv.Key}={kv.Value}")));
        Eq("edge pane widths: a collapsed (36) left column still plans; an edge with no rect plans nothing", "edgeL1g0=27|edgeL1g1=27",
            string.Join("|", LayoutWire.EdgePaneWidths(q2Docks, LayoutWire.EdgeRects("""{"edge_rects":{"left":{"x":0,"y":0,"w":36,"h":900},"bottom":null,"canvas":{"x":36,"y":0,"w":964,"h":900}}}""")!, 4, 1).Select(kv => $"{kv.Key}={kv.Value}")));
        Eq("float pane widths: each floating group at its own frame's width, less both borders and the padding", "float7g0=210|float7g1=210|float9g0=290",
            string.Join("|", LayoutWire.FloatPaneWidths(new[] { new LayoutWire.Floated(7, 0, 0, 220, 0, s3G), new LayoutWire.Floated(9, 0, 0, 300, 1, new[] { s3G[0] }) }, 4, 1).Select(kv => $"{kv.Key}={kv.Value}")));
        // (A) W1a (flask 853): the agent session's wire on the C# side. The
        // bar reads `jas_mcp_pending`, `{"id","name"}` or `null`; anything else
        // is refused by name, never drawn as "no proposal".
        string ShowPending(McpWire.PendingRead r) => r.Why is not null ? "REFUSED " + r.Why : r.Id is null ? "none" : $"{r.Id}:{r.Name}";
        Eq("mcp pending: a proposal reads its id and name; null reads none",
            "p-0:nudge|none",
            ShowPending(McpWire.Pending("""{"id":"p-0","name":"nudge"}""")) + "|" + ShowPending(McpWire.Pending("null")));
        Eq("mcp pending: the empty span, a missing or non-string id or name, or bad JSON is refused by name",
            "REFUSED empty|REFUSED no id|REFUSED no name|REFUSED no id|REFUSED not JSON",
            string.Join("|", new[] { "", """{"name":"x"}""", """{"id":"p-1"}""", """{"id":3,"name":"x"}""", "{oops" }
                .Select(j => ShowPending(McpWire.Pending(j)))));
        // Client bytes arrive in arbitrary pieces; each whole LF-terminated line
        // goes to the engine AS BYTES (the engine answers bad UTF-8 itself),
        // once; a trailing CR is not part of it, an empty line is no line, and
        // a line past the cap is refused (null), not cut.
        string ShowLine(byte[]? l) => l is null ? "OVERFLOW" : System.Text.Encoding.UTF8.GetString(l);
        var split = new McpWire.LineSplitter(16);
        var got = new List<string>();
        foreach (var piece in new[] { "ab", "c\nde\r\n", "\n", "f" }) { got.AddRange(split.Feed(System.Text.Encoding.UTF8.GetBytes(piece)).Select(ShowLine)); }
        Eq("mcp lines: pieces join into whole lines, CRLF and empty lines handled, a partial line held",
            "abc|de|held=1", string.Join("|", got) + $"|held={split.Held}");
        var capped = new McpWire.LineSplitter(4);
        var over = capped.Feed(System.Text.Encoding.UTF8.GetBytes("abcdefg\nok\n"));
        Eq("mcp lines: a line past the cap is refused by name and the next line still reads",
            "OVERFLOW|ok|overflows=1", string.Join("|", over.Select(ShowLine)) + $"|overflows={capped.Overflows}");
        var rawLine = new McpWire.LineSplitter(16).Feed(new byte[] { 0x7B, 0xFF, 0x7D, 0x0A });
        Eq("mcp lines: a line's bytes pass through untouched, bad UTF-8 included (the engine answers it)",
            "7B-FF-7D", rawLine.Count == 1 && rawLine[0] is { } r0 ? BitConverter.ToString(r0) : "(lost)");
        // The bar's rows, written only when what it shows changes.
        Eq("mcp bar rows: shown, unchanged (no row), replaced, gone",
            "PROPOSAL SHOWN id=p-0 name=nudge|(none)|PROPOSAL GONE id=p-0; PROPOSAL SHOWN id=p-1 name=lift|PROPOSAL GONE id=p-1",
            string.Join("|", new[]
            {
                McpWire.BarRow(null, ("p-0", "nudge")) ?? "(none)",
                McpWire.BarRow(("p-0", "nudge"), ("p-0", "nudge")) ?? "(none)",
                McpWire.BarRow(("p-0", "nudge"), ("p-1", "lift")) ?? "(none)",
                McpWire.BarRow(("p-1", "lift"), null) ?? "(none)",
            }));
        Eq("mcp pipe: the pipe is named for the shell's own process", "jas-mcp-4242", McpWire.PipeName(4242));
        // jas 861: a load, an open, or a run panel-menu item can edit the
        // document (and so withdraw a pending proposal), so the drain that
        // holds one observes for the client -- as every drain does, failing safe.
        Eq("mcp observe: every drain observes while attached, a load, an open and a panel menu run included",
            "True|True|True|True|True",
            string.Join("|", new[] { "LoadCmd", "OpenCmd", "PanelMenuCmd", "ResizeCmd", "KeyCmd" }.Select(k => McpWire.ObserveAfter(k).ToString())));
        // SB_PROBE re-read (jas 1006 A, flask 1005): the drain in Canvas.cs's
        // ApplyBatch re-reads the probe after every command kind that a step or
        // a person's act can move the document with. A dialog event (OK), a
        // dismiss (a preview restored) and a panel-menu run did not, so a probe
        // read after a dialog's OK described the moment BEFORE it. Census over
        // the real source: every case kind is in the table, and a case arms the
        // probe exactly when the table says it does.
        var cvDir = new DirectoryInfo(AppContext.BaseDirectory);
        while (cvDir is not null && !File.Exists(Path.Combine(cvDir.FullName, "prototypes", "sb_winui", "Canvas.cs"))) { cvDir = cvDir.Parent; }
        var cvSrc = cvDir is null ? "" : File.ReadAllText(Path.Combine(cvDir.FullName, "prototypes", "sb_winui", "Canvas.cs"));
        var cvStart = cvSrc.IndexOf("private bool ApplyBatch(", StringComparison.Ordinal);
        var cvEnd = cvStart < 0 ? -1 : cvSrc.IndexOf("if (_mcpAttached && editing)", cvStart, StringComparison.Ordinal);
        var cvBody = cvStart < 0 || cvEnd < 0 ? "" : cvSrc[cvStart..cvEnd];
        var cvCases = System.Text.RegularExpressions.Regex.Matches(cvBody, @"^\s*case (\w+Cmd) \w+:", System.Text.RegularExpressions.RegexOptions.Multiline);
        var cvArms = new Dictionary<string, bool>(StringComparer.Ordinal);
        for (var ci = 0; ci < cvCases.Count; ci++)
        {
            var from = cvCases[ci].Index;
            var to = ci + 1 < cvCases.Count ? cvCases[ci + 1].Index : cvBody.Length;
            cvArms[cvCases[ci].Groups[1].Value] = cvBody[from..to].Contains("_probePending = true", StringComparison.Ordinal);
        }
        Check("probe census: ApplyBatch's cases were read from Canvas.cs", cvArms.Count >= 30, $"read {cvArms.Count} case(s)");
        var probeKinds = new[] { "PointerCmd", "KeyCmd", "PanelClickCmd", "MenuActionCmd", "DialogEventCmd", "DialogDismissCmd", "PanelMenuCmd", "PanelValueSynthCmd", "RowDragCmd" };
        Eq("probe census: the table's probing kinds are the nine that can move the document by an act",
            string.Join("|", probeKinds.OrderBy(k => k, StringComparer.Ordinal)),
            string.Join("|", ProbeWire.Kinds.Where(kv => kv.Value.Probes).Select(kv => kv.Key).OrderBy(k => k, StringComparer.Ordinal)));
        Eq("probe census: every kind the drain switches on is classified in ProbeWire.Kinds, and no stale kind is",
            "missing=|stale=",
            "missing=" + string.Join(",", cvArms.Keys.Where(k => !ProbeWire.Kinds.ContainsKey(k)).OrderBy(k => k, StringComparer.Ordinal))
            + "|stale=" + string.Join(",", ProbeWire.Kinds.Keys.Where(k => !cvArms.ContainsKey(k)).OrderBy(k => k, StringComparer.Ordinal)));
        // ROW 532: WHICH MENU ITEMS THE SHELL RUNS ITSELF. Undo and Redo were two of
        // them, sent as bare document ops: while text was being typed they took the
        // whole text at once, and they wrote no probe, so no script could read one.
        var mwSrc = cvDir is null ? "" : File.ReadAllText(Path.Combine(cvDir.FullName, "prototypes", "sb_winui", "MainWindow.xaml.cs"));
        var mwFrom = mwSrc.IndexOf("private void Invoke(string action, string itemId", StringComparison.Ordinal);
        var mwTo = mwFrom < 0 ? -1 : mwSrc.IndexOf("_canvas.MenuAction(new MenuActionCmd", mwFrom, StringComparison.Ordinal);
        Eq("menu census: the shell runs only Open, Save, Save As and Quit itself; every other item is the engine's, by its id",
            "open_file|quit|save|save_as",
            mwTo < 0 ? "Invoke was not found" : string.Join("|", System.Text.RegularExpressions.Regex.Matches(mwSrc[mwFrom..mwTo], @"case ""(\w+)"":")
                .Select(m => m.Groups[1].Value).OrderBy(k => k, StringComparer.Ordinal)));
        Check("probe census: every kind in the table says why", ProbeWire.Kinds.All(kv => kv.Value.Why.Length > 0), "a reason is empty");
        Eq("probe census: a drain case arms SB_PROBE exactly when ProbeWire.Kinds says it probes",
            string.Join("|", ProbeWire.Kinds.Where(kv => kv.Value.Probes).Select(kv => kv.Key).OrderBy(k => k, StringComparer.Ordinal)),
            string.Join("|", cvArms.Where(kv => kv.Value).Select(kv => kv.Key).OrderBy(k => k, StringComparer.Ordinal)));
        // ONE PROBE PER ACT (flask STATUS-flask 1124): the 11-28 nightly read
        // shortcut.nudge NOT RUN because its two keys landed in ONE drain, which
        // wrote ONE probe for both (`_probePending` is a bool), so PROBE seq=3
        // never came. Under SB_PROBE an act that earns a probe ends its batch;
        // the rest run as the next batch, each probe after its own re-read and
        // repaint. Without SB_PROBE nothing splits.
        Eq("one probe per act: under SB_PROBE, a command that armed the probe ends its batch",
            "True|False|False|False",
            string.Join("|", ProbeWire.EndsBatch(probing: true, armed: true), ProbeWire.EndsBatch(probing: true, armed: false),
                ProbeWire.EndsBatch(probing: false, armed: true), ProbeWire.EndsBatch(probing: false, armed: false)));
        Check("one probe per act: ApplyBatch's loop asks ProbeWire.EndsBatch after each command",
            System.Text.RegularExpressions.Regex.IsMatch(cvBody, @"ProbeWire\.EndsBatch\(ProbePath is not null, _probePending\)"),
            "no ProbeWire.EndsBatch(ProbePath is not null, _probePending) in ApplyBatch");
        var cvDrain = cvStart < 0 ? "" : cvSrc[Math.Max(0, cvStart - 4000)..cvStart];
        Check("one probe per act: the drain applies a batch's remainder until every command ran",
            System.Text.RegularExpressions.Regex.IsMatch(cvDrain, @"while \(start < batch\.Count\)") && cvDrain.Contains("ApplyBatch(batch, start, out start)", StringComparison.Ordinal),
            "the drain does not loop ApplyBatch(batch, start, out start) while start < batch.Count");
        // Row 314 (jas STATUS-flask 1086; flask 1084): UIA REACH, a census over the
        // shell's own source. A WinUI Border or panel has an automation peer only
        // while it has a Name. Measured 11-28: 309b's 9 summary-less surfaces left
        // UI Automation, and the floating dock's title (`float{id}_title`) was never
        // in it, so a driver could not find it by the id it was given. So every
        // element given an AutomationId is built as a type that makes its own peer,
        // or carries a non-empty literal Name. A site whose element is not built by
        // a `new` the census can read is listed by name, so a new one gets a look.
        static (int Sites, string Invisible, string Unread) UiReach(IReadOnlyDictionary<string, string> src)
        {
            var bare = new HashSet<string>(StringComparer.Ordinal) { "Border", "Grid", "StackPanel", "Canvas", "RelativePanel", "Panel" };
            var decl = new Dictionary<string, (string Base, bool Peer)>(StringComparer.Ordinal);
            foreach (var s in src.Values)
            {
                var cls = System.Text.RegularExpressions.Regex.Matches(s, @"\bclass (\w+)\s*:\s*([\w.]+)");
                for (var i = 0; i < cls.Count; i++)
                {
                    var end = i + 1 < cls.Count ? cls[i + 1].Index : s.Length;
                    decl[cls[i].Groups[1].Value] = (cls[i].Groups[2].Value.Split('.')[^1],
                        s[cls[i].Index..end].Contains("OnCreateAutomationPeer", StringComparison.Ordinal));
                }
            }
            bool OwnPeer(string t)
            {
                for (var hop = 0; hop < 5 && decl.TryGetValue(t, out var d); hop++)
                {
                    if (d.Peer) { return true; }
                    t = d.Base;
                }
                return !bare.Contains(t);
            }
            var sites = 0;
            var invisible = new List<string>();
            var unread = new List<string>();
            foreach (var (file, s) in src.OrderBy(kv => kv.Key, StringComparer.Ordinal))
            {
                foreach (System.Text.RegularExpressions.Match m in System.Text.RegularExpressions.Regex.Matches(s, @"SetAutomationId\((\w+),"))
                {
                    sites++;
                    var v = m.Groups[1].Value;
                    string type;
                    var from = 0;
                    if (v == "this")
                    {
                        var owner = System.Text.RegularExpressions.Regex.Matches(s[..m.Index], @"\bclass (\w+)");
                        type = owner.Count > 0 ? owner[^1].Groups[1].Value : "?";
                    }
                    else
                    {
                        var a = System.Text.RegularExpressions.Regex.Matches(s[..m.Index], @"\b" + v + @"\s*=(?![=>])\s*(?:new\s+([\w.]+))?");
                        if (a.Count == 0 || !a[^1].Groups[1].Success) { unread.Add(file + " " + v); continue; }
                        type = a[^1].Groups[1].Value.Split('.')[^1];
                        from = a[^1].Index;
                    }
                    var named = System.Text.RegularExpressions.Regex.IsMatch(
                        s[from..Math.Min(s.Length, m.Index + 600)], @"SetName\(" + v + @",\s*""[^""]+""");
                    if (!OwnPeer(type) && !named) { invisible.Add(file + " " + v + "=" + type); }
                }
            }
            return (sites, string.Join("|", invisible), string.Join("|", unread));
        }
        // The census's own control: it must find a bare Border, a peerless Grid
        // subclass and a typeless site, and pass a named Border and a subclass
        // that makes its own peer. Without this, "none found" could be blindness.
        const string uiSet = "Microsoft.UI.Xaml.Automation.AutomationProperties.SetAutomationId";
        var uiFixture = new Dictionary<string, string>(StringComparer.Ordinal)
        {
            ["F.cs"] = "internal sealed partial class Own : Grid { protected override AutomationPeer OnCreateAutomationPeer() => new GroupRowPeer(this); }\n"
                + "internal sealed partial class Plain : Grid { }\n"
                + "void M() {\n"
                + "  var bar = new Border { Height = 14 };\n  " + uiSet + "(bar, \"bar\");\n"
                + "  var tag = new Border();\n  " + uiSet + "(tag, \"tag\");\n  Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(tag, \"Tag\");\n"
                + "  var own = new Own();\n  " + uiSet + "(own, \"own\");\n"
                + "  var plain = new Plain();\n  " + uiSet + "(plain, \"plain\");\n"
                + "  var made = Build();\n  " + uiSet + "(made, \"made\");\n}\n",
        };
        var uiCtl = UiReach(uiFixture);
        Eq("UIA reach (control): a bare Border and a peerless Grid subclass are caught; a named Border and an own-peer subclass pass; a built element is listed",
            "5|F.cs bar=Border|F.cs plain=Plain|F.cs made", $"{uiCtl.Sites}|{uiCtl.Invisible}|{uiCtl.Unread}");
        var uiSrc = cvDir is null ? new Dictionary<string, string>(StringComparer.Ordinal)
            : Directory.GetFiles(Path.Combine(cvDir.FullName, "prototypes", "sb_winui"), "*.cs", SearchOption.TopDirectoryOnly)
                .ToDictionary(f => Path.GetFileName(f), f => File.ReadAllText(f), StringComparer.Ordinal);
        var uiReach = UiReach(uiSrc);
        Check("UIA reach: the census read the shell's AutomationId sites", uiReach.Sites >= 14, $"read {uiReach.Sites} site(s)");
        Eq("UIA reach: no element given an AutomationId is a Border or panel with no peer of its own and no literal Name",
            "", uiReach.Invisible);
        Eq("UIA reach: the sites the census cannot type are the two read by hand (a menu row's item, a pane leaf's built element)",
            "MainWindow.xaml.cs item|PaneView.cs el", uiReach.Unread);
        // Row 317a (jas STATUS-flask 1093, flask 1094): a leaf with no visible label
        // of its own (an input, a select, a slider, a swatch, a preview, a bar) is
        // named for a screen reader by its plan summary. Measured on the 16 panels
        // at launch: 84 such leaves had a summary in the plan and an EMPTY UIA Name.
        static string Ln(string? s) => s ?? "(null)";
        Eq("317a: a leaf with no label of its own takes its summary as its UIA Name; one that names itself, or has none, takes none",
            "Font size|Font family|Fill color|Mask preview|teeth|(null)|(null)|(null)|(null)|(null)",
            string.Join("|", new[]
            {
                PanelWire.LeafName("number_input", "Font size"), PanelWire.LeafName("select", "Font family"),
                PanelWire.LeafName("color_swatch", "Fill color"), PanelWire.LeafName("placeholder", "Mask preview"),
                PanelWire.LeafName("number_input", "teeth"),
                PanelWire.LeafName("button", "Add Tooth"), PanelWire.LeafName("toggle", "Bold", "Bold"),
                PanelWire.LeafName("separator", "Rule"), PanelWire.LeafName("number_input", null),
                PanelWire.LeafName("number_input", ""),
            }.Select(Ln)));
        // Census over the real source: every kind the pane's leaf switch builds is
        // classified in PanelWire.LeafNameKinds, and no stale kind is, so a new
        // leaf kind cannot slip in unnamed and unclassified.
        var lnSrc = cvDir is null ? "" : File.ReadAllText(Path.Combine(cvDir.FullName, "prototypes", "sb_winui", "PaneView.cs"));
        var lnStart = lnSrc.IndexOf("switch (leaf.Type)", StringComparison.Ordinal);
        var lnEnd = lnStart < 0 ? -1 : lnSrc.IndexOf("SetAutomationId(el, leaf.Id)", lnStart, StringComparison.Ordinal);
        var lnKinds = lnStart < 0 || lnEnd < 0 ? new HashSet<string>(StringComparer.Ordinal)
            : System.Text.RegularExpressions.Regex.Matches(lnSrc[lnStart..lnEnd], "case \"(\\w+)\"")
                .Select(m => m.Groups[1].Value).ToHashSet(StringComparer.Ordinal);
        Check("317a census: the leaf switch's kinds were read from PaneView.cs", lnKinds.Count >= 25, $"read {lnKinds.Count} kind(s)");
        Eq("317a census: every kind the leaf switch builds is classified in LeafNameKinds, and no stale kind is",
            "missing=|stale=",
            "missing=" + string.Join(",", lnKinds.Where(k => !PanelWire.LeafNameKinds.ContainsKey(k)).OrderBy(k => k, StringComparer.Ordinal))
            + "|stale=" + string.Join(",", PanelWire.LeafNameKinds.Keys.Where(k => !lnKinds.Contains(k)).OrderBy(k => k, StringComparer.Ordinal)));
        Check("317a census: every leaf kind says why", PanelWire.LeafNameKinds.All(kv => kv.Value.Why.Length > 0), "a reason is empty");
        // Row 317c (flask STATUS-flask 1110, the live witness of #1202): the
        // kinds 317a called "names itself" drop a summary the spec now gives.
        // A group (radio_group, icon_button_group, reference_point_widget) is a
        // Group or Custom peer with the id, read EMPTY although its options are
        // named; a checkbox with no label was named by its raw id, its summary
        // dropped. A visible label still wins over a summary.
        Eq("317c: a group kind names its group by its summary; a label-less checkbox or toggle takes its summary; a labelled one keeps its label",
            "Reference point|Show Hue on the color bar|Orientation|Print Process Cyan|Bold|(null)|(null)",
            string.Join("|", new[]
            {
                PanelWire.LeafName("reference_point_widget", "Reference point"),
                PanelWire.LeafName("radio_group", "Show Hue on the color bar"),
                PanelWire.LeafName("icon_button_group", "Orientation"),
                PanelWire.LeafName("checkbox", "Print Process Cyan", null),
                PanelWire.LeafName("toggle", "Bold", null),
                PanelWire.LeafName("checkbox", "Print Process Cyan", "Process Cyan"),
                PanelWire.LeafName("radio_group", null),
            }.Select(Ln)));
        Eq("317c: an option with an empty label takes its group's summary; a labelled option keeps its label",
            "Show Hue on the color bar|Left|Left|(null)",
            string.Join("|", new[]
            {
                PanelWire.OptionName("", "Show Hue on the color bar"), PanelWire.OptionName("Left", "Align"),
                PanelWire.OptionName("Left", null), PanelWire.OptionName("", null),
            }.Select(Ln)));
        // No leaf is named by its id: a fallback to `leaf.Id` made a missing name
        // look like a name, to a screen reader and to the census (Print's
        // pr_out_ink0_print read "pr_out_ink0_print").
        var idFallback = System.Text.RegularExpressions.Regex.Matches(lnSrc,
            @"Literal\(""(label|summary)""\)\s*\?\?\s*(leaf\.Literal\(""(label|summary)""\)\s*\?\?\s*)?leaf\.Id\b");
        Eq("317c: no naming in PaneView.cs falls back to the leaf's id", "0", idFallback.Count.ToString(System.Globalization.CultureInfo.InvariantCulture));
        // Row 331 (jas STATUS-flask 1131): a plain `icon` is decoration (no
        // summary, no label; the control beside it carries the name), so it
        // reaches no screen reader. UIA's Raw view hides an element but not its
        // children, so BuildIcon marks the host, its content, and the Image that
        // LoadIcon swaps in later (a ContentProperty callback).
        // Row 332: IsDecoration reads PanelWire.DecorationKinds, which arm 332
        // below pins to the fixture's `decoration` column.
        Eq("331/332: IsDecoration answers for the decoration kinds and no other",
            "icon=True|separator=True|spacer=True|icon_button=False|text=False|button=False",
            $"icon={PanelWire.IsDecoration("icon")}|separator={PanelWire.IsDecoration("separator")}|spacer={PanelWire.IsDecoration("spacer")}"
            + $"|icon_button={PanelWire.IsDecoration("icon_button")}|text={PanelWire.IsDecoration("text")}|button={PanelWire.IsDecoration("button")}");
        var biStart = lnSrc.IndexOf("private ContentControl BuildIcon(", StringComparison.Ordinal);
        var biEnd = biStart < 0 ? -1 : lnSrc.IndexOf("return host;", biStart, StringComparison.Ordinal);
        var biBody = biStart < 0 || biEnd < 0 ? "" : lnSrc[biStart..biEnd];
        // Row 332 (jas STATUS-flask 1134): every decoration kind (icon, separator,
        // spacer) is hidden by ONE rule in the leaf loop, after the switch, where
        // the AutomationId and Name are set; BuildIcon then marks only its
        // children (the text face and the Image LoadIcon swaps in).
        var llStart = lnSrc.IndexOf("SetAutomationId(el, leaf.Id)", StringComparison.Ordinal);
        var llEnd = llStart < 0 ? -1 : lnSrc.IndexOf(" Put(el);", llStart, StringComparison.Ordinal);
        var llBody = llStart < 0 || llEnd < 0 ? "" : lnSrc[llStart..llEnd];
        Check("332: the leaf loop hides every decoration kind in one place",
            System.Text.RegularExpressions.Regex.IsMatch(llBody, @"if \(PanelWire\.IsDecoration\(leaf\.Type\)\)\s*\{\s*HideFromReaders\(el\);\s*\}"),
            "no `if (PanelWire.IsDecoration(leaf.Type)) { HideFromReaders(el); }` between SetAutomationId and Put(el)");
        Eq("332: BuildIcon marks only its children (the text face and the swapped Image), not its host",
            "host=False|content=True|swapped=True",
            $"host={biBody.Contains("HideFromReaders(host)", StringComparison.Ordinal)}"
            + $"|content={biBody.Contains("HideFromReaders(host.Content as UIElement)", StringComparison.Ordinal)}"
            + $"|swapped={biBody.Contains("RegisterPropertyChangedCallback(ContentControl.ContentProperty", StringComparison.Ordinal)}");
        // Row 338 (jas STATUS-flask 1140; flask 1139): `element_preview` is a
        // decoration kind, so the leaf loop's rule hides its PreviewTile. Raw
        // hides an element, not its children: the tile's content host and the
        // Image LoadIcon swaps into it stayed in the control view, unnamed, so
        // BuildElementPreview marks them as BuildIcon marks its own.
        var bpStart = lnSrc.IndexOf("private PreviewTile BuildElementPreview(", StringComparison.Ordinal);
        var bpEnd = bpStart < 0 ? -1 : lnSrc.IndexOf("return tile;", bpStart, StringComparison.Ordinal);
        var bpBody = bpStart < 0 || bpEnd < 0 ? "" : lnSrc[bpStart..bpEnd];
        Eq("338: BuildElementPreview hides the thumbnail's content host, its content and the Image LoadIcon swaps in",
            "host=True|content=True|swapped=True",
            $"host={bpBody.Contains("HideFromReaders(host)", StringComparison.Ordinal)}"
            + $"|content={bpBody.Contains("HideFromReaders(host.Content as UIElement)", StringComparison.Ordinal)}"
            + $"|swapped={bpBody.Contains("RegisterPropertyChangedCallback(ContentControl.ContentProperty", StringComparison.Ordinal)}");
        // jas STATUS-flask 1133: nothing pinned what HideFromReaders DOES, so a
        // Raw -> Content edit stayed green in CI and only a box read saw it.
        var hfStart = lnSrc.IndexOf("private static void HideFromReaders(", StringComparison.Ordinal);
        var hfEnd = hfStart < 0 ? -1 : lnSrc.IndexOf("\n        }", hfStart, StringComparison.Ordinal);
        var hfBody = hfStart < 0 || hfEnd < 0 ? "" : lnSrc[hfStart..hfEnd];
        Check("332: HideFromReaders sets AccessibilityView.Raw",
            hfBody.Contains("AccessibilityView.Raw", StringComparison.Ordinal) && !hfBody.Contains("AccessibilityView.Content", StringComparison.Ordinal),
            $"HideFromReaders' body does not set AccessibilityView.Raw: [{hfBody.Replace("\n", " ")}]");
        // Row 321 (jas STATUS-flask 1107): the leaf-name table is a SPEC fixture,
        // workspace/tests/leaf_name_kinds.yaml, which the Mac and the web (row 318)
        // build against; Windows' table must equal it, kind for kind and
        // takes_summary for takes_summary. The fixture is one row per line, so a
        // line under `kinds:` that does not parse is refused by name.
        var lkPath = cvDir is null ? "" : Path.Combine(cvDir.FullName, "workspace", "tests", "leaf_name_kinds.yaml");
        var lkLines = lkPath.Length > 0 && File.Exists(lkPath) ? File.ReadAllLines(lkPath) : Array.Empty<string>();
        // Row 332: every row carries `decoration` (never a default by omission).
        var lkRow = new System.Text.RegularExpressions.Regex(
            @"^\s*-\s*\{\s*kind:\s*(\w+),\s*takes_summary:\s*(true|false),\s*decoration:\s*(true|false),\s*why:\s*""([^""]+)""\s*\}\s*$");
        var lkFixture = new Dictionary<string, bool>(StringComparer.Ordinal);
        var lkDecoration = new HashSet<string>(StringComparer.Ordinal);
        var lkUnparsed = new List<string>();
        foreach (var line in lkLines.Where(l => l.TrimStart().StartsWith("- ", StringComparison.Ordinal)))
        {
            var m = lkRow.Match(line);
            if (!m.Success || !lkFixture.TryAdd(m.Groups[1].Value, m.Groups[2].Value == "true")) { lkUnparsed.Add(line.Trim()); continue; }
            if (m.Groups[3].Value == "true") { lkDecoration.Add(m.Groups[1].Value); }
        }
        Check("321: the leaf-name fixture was read, every row parsed", lkFixture.Count >= 25 && lkUnparsed.Count == 0,
            $"read {lkFixture.Count} row(s); unparsed: {string.Join(" | ", lkUnparsed)}");
        Eq("321: PanelWire.LeafNameKinds equals workspace/tests/leaf_name_kinds.yaml (missing, stale, takes_summary)",
            "missing=|stale=|differs=",
            "missing=" + string.Join(",", PanelWire.LeafNameKinds.Keys.Where(k => !lkFixture.ContainsKey(k)).OrderBy(k => k, StringComparer.Ordinal))
            + "|stale=" + string.Join(",", lkFixture.Keys.Where(k => !PanelWire.LeafNameKinds.ContainsKey(k)).OrderBy(k => k, StringComparer.Ordinal))
            + "|differs=" + string.Join(",", PanelWire.LeafNameKinds.Where(kv => lkFixture.TryGetValue(kv.Key, out var f) && f != kv.Value.TakesSummary)
                .Select(kv => kv.Key).OrderBy(k => k, StringComparer.Ordinal)));
        // Row 332: Windows' decoration set equals the fixture's `decoration`
        // column (Rust foreach::DECORATION_KINDS and Swift decorationKinds are
        // pinned to it the same way), and the column is not empty.
        Eq("332: PanelWire.DecorationKinds equals the fixture's `decoration` column (missing, stale)",
            "read=True|missing=|stale=",
            $"read={lkDecoration.Count > 0}"
            + "|missing=" + string.Join(",", lkDecoration.Where(k => !PanelWire.DecorationKinds.Contains(k)).OrderBy(k => k, StringComparer.Ordinal))
            + "|stale=" + string.Join(",", PanelWire.DecorationKinds.Where(k => !lkDecoration.Contains(k)).OrderBy(k => k, StringComparer.Ordinal)));
        // Row 275 C2: the PROBE row's dialog= field, which prove_e2e reads for a
        // script's {"read": "dialog"}: the open dialog's id, `none` when none is
        // open (or none was ever read), and UNREADABLE for a plan that did not
        // parse, which a script can never expect.
        Eq("probe dialog field: open, closed, never read, unreadable",
            "artboard_options|none|none|UNREADABLE",
            string.Join("|", new[]
            {
                ProbeWire.DialogField(true, DialogWire.Read("""{"open":true,"id":"artboard_options","summary":"Artboard Options","modal":true,"depth":1,"plan":{}}""")),
                ProbeWire.DialogField(true, DialogWire.Read("""{"open":false}""")),
                ProbeWire.DialogField(false, null),
                ProbeWire.DialogField(true, null),
            }));
        // jas STATUS-flask 1042 item 3: after the last tab closes the engine still
        // answers jas_document_json with the closed document, so the probe asks
        // jas_document_is_open too. Closed is `doc=none`, with no document bytes
        // and doc_sha NONE (written as the sha, never hashed, as plan_sha and
        // tab_sha are), so a closed document can never pass for a reading.
        // Unknown (a null engine, 255) keeps the engine's bytes, as before.
        static string ShowDoc((string State, string Doc) r) => r.State + ":" + r.Doc;
        Eq("probe doc: open keeps the document, closed is none with no bytes, unknown keeps them",
            "open:{\"a\":1}|none:|unknown:{\"a\":1}|unknown:{\"a\":1}",
            string.Join("|", new byte[] { 1, 0, 255, 7 }.Select(b => ShowDoc(ProbeWire.Doc(b, "{\"a\":1}")))));
        Eq("probe doc sha: closed is NONE, an empty open read is EMPTY, else the digest",
            "NONE|EMPTY|h({\"a\":1})|h({\"a\":1})",
            string.Join("|", new[]
            {
                ProbeWire.DocSha("none", "", s => "h(" + s + ")"),
                ProbeWire.DocSha("open", "", s => "h(" + s + ")"),
                ProbeWire.DocSha("open", "{\"a\":1}", s => "h(" + s + ")"),
                ProbeWire.DocSha("unknown", "{\"a\":1}", s => "h(" + s + ")"),
            }));
        // Row 284 (jas STATUS-flask 1027 item 1): the dock's tab and the panel
        // menu's items carry an AutomationId a driver can find them by. Neither is
        // read aloud (a Name or HelpText would be), so a person hears nothing new.
        Eq("dock tab id: the group key and the panel content id",
            "dock4_tab_artboards_panel_content", DockWire.TabAutomationId("dock4", "artboards_panel_content"));
        Eq("panel menu item id: the item's action; a row with none has none",
            "open_artboard_options|",
            PanelMenuWire.ItemAutomationId(new PanelMenuRow(8, "item", "Artboard Options...", "open_artboard_options", true, null))
            + "|" + PanelMenuWire.ItemAutomationId(new PanelMenuRow(0, "item", "x", "", true, null)));
        // flask STATUS 1079 (jas 1073 item 3): a choice control (select,
        // icon_select, combo_box) draws inside its plan cell. WinUI 1.8's ComboBox
        // template gives its VISIBLE Background border MinWidth =
        // {ThemeResource ComboBoxThemeMinWidth} (64), which the control's own
        // MinWidth = 0 does not reach, so a cell under 64 DIP drew past its cell:
        // Gradient's 57-DIP size dropdown lost its right border at the panel edge.
        // The shell overrides that resource per control (lightweight styling).
        Eq("choice overrides: the template's minimum width is zero, so a cell under 64 DIP is honoured",
            "ComboBoxThemeMinWidth=0", string.Join(",", PanelWire.ChoiceThemeOverrides.Select(o =>
                o.Key + "=" + o.Value.ToString(System.Globalization.CultureInfo.InvariantCulture))));

        // Row 656: beside its words a choice control draws 4 DIP at each edge and
        // its arrow, 12 wide and 4 from the edge, in a column of its own. What is
        // left of the narrowest shipped cells must hold what they show first.
        Eq("choice arrow: a column of 20, the arrow 4 from its edge, so a cell of 100 leaves 72 for words",
            "20|4|72", PanelWire.ChoiceArrow.Column + "|" + PanelWire.ChoiceArrow.Right + "|"
            + (100 - 4 - 4 - PanelWire.ChoiceArrow.Column));

        // Row 656: a label is drawn at the size its spec declares, which the plan
        // sends among the leaf's numbers; at 12 when it sends none, or no size.
        Eq("word size: the plan's font_size, else 12",
            "10|9.5|12|12|12|12|12", string.Join("|", new[]
            {
                """{"font_size":10}""", """{"max":5,"font_size":9.5}""", "{}", null, """{"font_size":"10"}""", """{"font_size":0}""", "[",
            }.Select(j => PanelWire.ReadWordSize(j).ToString(System.Globalization.CultureInfo.InvariantCulture))));

        // Row 656: and in the middle of its place, not at its top.
        Eq("words top: half of what the line leaves of its place, never above it",
            "3.5|0|0", string.Join("|", new[] { (20.0, 13.0), (16.0, 16.0), (12.0, 16.0) }
                .Select(t => PanelWire.WordsTop(t.Item1, t.Item2).ToString(System.Globalization.CultureInfo.InvariantCulture))));
        // A dialog's sentence has room for its lines, and wraps; a label does not.
        Eq("a sentence wraps where the engine gave it lines, a label never",
            "True|False", $"{PanelWire.HasLines(51, 16)}|{PanelWire.HasLines(20, 16)}");

        // jas STATUS-flask 1045 (RULED: below): an open_menu popup opens BELOW the
        // button that asked, for parity with the Mac (#1141) and the web. Measured
        // on Windows in 1044 at WinUI's default, above it. WinUI still flips it
        // when there is no room below.
        Eq("open_menu popup: below the control that asked", "Bottom", PanelMenuWire.PopupPlacement);
        // Audit D's reading of ONE baseline probe, as a kind: "plan" (a slice proved
        // byte-exact by the probe's own plan_sha), "none" (a probe that carries no
        // panel plan, legitimately), or "bad" with its reason, never a skip.
        static string ShowProbePlan((string Kind, string? Plan, string? Why) r) => r.Kind + ":" + (r.Why ?? r.Plan ?? "");
        const string auSlice = """{"leaves":[],"height":0,"icons":[]}""";
        var auSliceSha = Convert.ToHexString(System.Security.Cryptography.SHA256.HashData(System.Text.Encoding.UTF8.GetBytes(auSlice))).ToLowerInvariant()[..16];
        Eq("audit D probe: a slice that matches its plan_sha is a plan",
            "plan:" + auSlice, ShowProbePlan(AuditProbePlan("{\"plan_sha\":\"" + auSliceSha + "\",\"plan\":" + auSlice + "}", "align_panel_content")));
        Eq("audit D probe: a probe with no plan slice is bad, by name",
            "bad:no plan slice", ShowProbePlan(AuditProbePlan("{\"plan_sha\":\"NONE\"}", "")));
        // Row 284: a dock run sets no SB_PANEL, so its probe carries `"plan":null`
        // with plan_sha NONE, and its baseline is frozen with plan_panel "".
        Eq("audit D probe: a dock run's probe (no plan, plan_sha NONE, plan_panel \"\") carries none",
            "none:", ShowProbePlan(AuditProbePlan("{\"plan_sha\":\"NONE\",\"plan\":null}", "")));
        Eq("audit D probe: no plan under a baseline that names a panel is bad, by name",
            "bad:no plan, but its baseline names plan_panel 'align_panel_content'",
            ShowProbePlan(AuditProbePlan("{\"plan_sha\":\"NONE\",\"plan\":null}", "align_panel_content")));
        Eq("audit D probe: a null plan whose plan_sha is a hash is bad, by its sha",
            "bad:slice sha 74234e98afe7498f != plan_sha 0123456789abcdef",
            ShowProbePlan(AuditProbePlan("{\"plan_sha\":\"0123456789abcdef\",\"plan\":null}", "")));
        static (string Kind, string? Plan, string? Why) AuditProbePlan(string body, string? planPanel)
        {
            var at = body.LastIndexOf(",\"plan\":", StringComparison.Ordinal);
            if (at < 0 || !body.EndsWith("}", StringComparison.Ordinal)) { return ("bad", null, "no plan slice"); }
            var plan = body.Substring(at + 8, body.Length - at - 9);
            var rec = System.Text.RegularExpressions.Regex.Match(body, "\"plan_sha\":\"([0-9A-Za-z]+)\"").Groups[1].Value;
            if (plan == "null" && rec == "NONE")
            {
                return planPanel == "" ? ("none", null, null) : ("bad", null, $"no plan, but its baseline names plan_panel '{planPanel}'");
            }
            var sha = Convert.ToHexString(System.Security.Cryptography.SHA256.HashData(System.Text.Encoding.UTF8.GetBytes(plan))).ToLowerInvariant()[..16];
            if (sha != rec) { return ("bad", null, $"slice sha {sha} != plan_sha {rec}"); }
            return ("plan", plan, null);
        }
        // THE CLASS AUDIT, arm D (jas STATUS-flask 1024 item 1): the shell's plan
        // readers over the WHOLE corpus of the engine's real plan bytes, the
        // e2e baselines' probes (each plan sliced raw from the probe body and
        // proved byte-exact by the probe's own plan_sha; a dock run's probe
        // carries no plan, and AuditProbePlan names it). Every plan parses for
        // HitBoxes and ActiveBoxes (null is "the plan does not parse", never "no
        // boxes"), and LeafValue reads back every string value of every leaf with
        // an id, as the panel value scenes read them. A producer that renames or
        // drops a field the readers use reds this arm, not a live run.
        var auDir = new DirectoryInfo(AppContext.BaseDirectory);
        while (auDir is not null && !Directory.Exists(Path.Combine(auDir.FullName, "prototypes", "sb_winui", "e2e_baselines"))) { auDir = auDir.Parent; }
        int auPlans = 0, auValues = 0;
        var auBad = new List<string>();
        var auNoPlan = new List<string>();
        var auDockRuns = new List<string>();
        if (auDir is not null)
        {
            foreach (var bd in Directory.GetDirectories(Path.Combine(auDir.FullName, "prototypes", "sb_winui", "e2e_baselines")).OrderBy(x => x, StringComparer.Ordinal))
            {
                var pf = Path.Combine(bd, "probe.json");
                if (!File.Exists(pf)) { continue; }
                var body = File.ReadAllText(pf);
                var bf = Path.Combine(bd, "baseline.json");
                string? planPanel = null;
                if (File.Exists(bf))
                {
                    using var bdoc = System.Text.Json.JsonDocument.Parse(File.ReadAllText(bf));
                    if (bdoc.RootElement.TryGetProperty("plan_panel", out var ppEl)) { planPanel = ppEl.GetString(); }
                }
                if (planPanel == "") { auDockRuns.Add(Path.GetFileName(bd)); }
                var probePlan = AuditProbePlan(body, planPanel);
                if (probePlan.Kind == "bad") { auBad.Add(Path.GetFileName(bd) + ":" + probePlan.Why); continue; }
                if (probePlan.Kind == "none") { auNoPlan.Add(Path.GetFileName(bd)); continue; }
                var plan = probePlan.Plan!;
                auPlans++;
                if (PanelWire.HitBoxes(plan) is null) { auBad.Add(Path.GetFileName(bd) + ":HitBoxes null"); }
                if (PanelWire.ActiveBoxes(plan) is null) { auBad.Add(Path.GetFileName(bd) + ":ActiveBoxes null"); }
                using var pd = System.Text.Json.JsonDocument.Parse(plan);
                // The schema census: every key PaneView's plan reader takes with a
                // hard GetProperty is on every real leaf and on the root, so a
                // producer that renames or drops one reds here (the value arm
                // below would read nothing and pass).
                foreach (var rk in new[] { "leaves", "height", "icons" })
                {
                    if (!pd.RootElement.TryGetProperty(rk, out _)) { auBad.Add($"{Path.GetFileName(bd)}:root has no '{rk}'"); }
                }
                foreach (var leaf in pd.RootElement.TryGetProperty("leaves", out var lv0) ? lv0.EnumerateArray() : default)
                {
                    foreach (var lk in new[] { "id", "type", "path", "rect", "static", "display", "values" })
                    {
                        if (!leaf.TryGetProperty(lk, out _)) { auBad.Add($"{Path.GetFileName(bd)}:a leaf has no '{lk}'"); }
                    }
                    if (leaf.TryGetProperty("rect", out var auRect))
                    {
                        foreach (var rk in new[] { "x", "y", "w", "h" })
                        {
                            if (!auRect.TryGetProperty(rk, out _)) { auBad.Add($"{Path.GetFileName(bd)}:a leaf rect has no '{rk}'"); }
                        }
                    }
                }
                var seen = new HashSet<string>(StringComparer.Ordinal);
                foreach (var leaf in pd.RootElement.GetProperty("leaves").EnumerateArray())
                {
                    if (!leaf.TryGetProperty("id", out var lid) || lid.GetString() is not { Length: > 0 } id || !seen.Add(id)) { continue; }
                    if (!leaf.TryGetProperty("values", out var vs) || vs.ValueKind != System.Text.Json.JsonValueKind.Object) { continue; }
                    foreach (var kv in vs.EnumerateObject())
                    {
                        if (kv.Value.ValueKind != System.Text.Json.JsonValueKind.String) { continue; }
                        auValues++;
                        var auGot = PanelWire.LeafValue(plan, id, kv.Name);
                        if (auGot != kv.Value.GetString()) { auBad.Add($"{Path.GetFileName(bd)}:{id}.{kv.Name} read '{auGot}' want '{kv.Value.GetString()}'"); }
                    }
                }
            }
        }
        Eq("audit D: the shell's plan readers read every real plan in the baseline corpus (HitBoxes, ActiveBoxes, LeafValue)",
            "plans=corpus values=read failed=0",
            $"plans={(auPlans >= 100 ? "corpus" : auPlans.ToString(System.Globalization.CultureInfo.InvariantCulture))} values={(auValues >= 100 ? "read" : auValues.ToString(System.Globalization.CultureInfo.InvariantCulture))} failed={auBad.Count}"
            + (auBad.Count > 0 ? " " + string.Join(" | ", auBad.Take(3)) : ""));
        // Row 284: the probes that carry no plan are exactly the dock runs, read from
        // each baseline.json on its own, so a no-plan probe is never a silent skip.
        Eq("audit D: a probe carries no plan exactly when its baseline is a dock run's (plan_panel \"\")",
            string.Join(",", auDockRuns), string.Join(",", auNoPlan));
        // Row 284 (jas STATUS-flask 1027 item 2): SB_PANEL_SEED, a script's
        // app_state, read in its RULED form only (`panels.<content id>.<key>`,
        // what Rust's replay and the Mac's ScriptPanelSeeds apply). Anything
        // else is refused by name, never dropped; each seed crosses the door as
        // {panel, key, value} with the value's JSON as written.
        static string ShowSeeds((IReadOnlyList<(string Panel, string Key, string ValueJson)> Seeds, string? Refusal) r) =>
            r.Refusal is { } why ? "REFUSED: " + why : string.Join(";", r.Seeds.Select(s => $"{s.Panel}.{s.Key}={s.ValueJson}"));
        Eq("seed knob: unset or empty seeds nothing", "|", ShowSeeds(SeedWire.Seeds(null)) + "|" + ShowSeeds(SeedWire.Seeds("")));
        Eq("seed knob: the ruled form, in order, each value as written",
            "artboards_panel_content.artboards_panel_selection=[\"zs8ap4x3\"];layers_panel_content.collapsed_paths=[[0,1]]",
            ShowSeeds(SeedWire.Seeds("""{"panels":{"artboards_panel_content":{"artboards_panel_selection":["zs8ap4x3"]},"layers_panel_content":{"collapsed_paths":[[0,1]]}}}""")));
        Eq("seed knob: an empty object seeds nothing", "", ShowSeeds(SeedWire.Seeds("{}")));
        Eq("seed knob: a top-level key that is not the ruled form is REFUSED by name",
            "REFUSED: app_state.fill_color is not a ruled form: seed a panel's declared state as app_state.panels.<content id>.<key>",
            ShowSeeds(SeedWire.Seeds("""{"fill_color":"#fff"}""")));
        Eq("seed knob: a panel entry that is not an object is REFUSED by name",
            "REFUSED: app_state.panels.artboards_panel_content is not an object",
            ShowSeeds(SeedWire.Seeds("""{"panels":{"artboards_panel_content":3}}""")));
        Eq("seed knob: JSON that does not parse, or is not an object, is REFUSED by name",
            "REFUSED: SB_PANEL_SEED does not parse as JSON|REFUSED: SB_PANEL_SEED is not an object",
            ShowSeeds(SeedWire.Seeds("{nope")) + "|" + ShowSeeds(SeedWire.Seeds("[1]")));
        // The knob crosses into session 1 on a scheduled task's command line,
        // which strips a JSON's double quotes (measured: the first seeded live
        // run read "does not parse"), so it may come as `b64:<base64 UTF-8>`.
        Eq("seed knob: the b64: form decodes to the same seeds",
            "artboards_panel_content.artboards_panel_selection=[\"zs8ap4x3\"]",
            ShowSeeds(SeedWire.Seeds("b64:" + Convert.ToBase64String(System.Text.Encoding.UTF8.GetBytes("""{"panels":{"artboards_panel_content":{"artboards_panel_selection":["zs8ap4x3"]}}}""")))));
        Eq("seed knob: a b64: payload that does not decode is REFUSED by name",
            "REFUSED: SB_PANEL_SEED's b64: payload does not decode", ShowSeeds(SeedWire.Seeds("b64:%%%")));
        Eq("seed door envelope: panel, key, and the value's JSON as written",
            """{"panel":"artboards_panel_content","key":"artboards_panel_selection","value":["zs8ap4x3"]}""",
            SeedWire.Envelope("artboards_panel_content", "artboards_panel_selection", """["zs8ap4x3"]"""));
        // jas STATUS-flask 1031: after a menu act the shell asks the engine whether
        // a document is open (jas_document_is_open), so File > New after the last
        // tab closed lifts the no-document cover. 1 open, 0 closed; 255 (a null
        // engine) or any other value is unknown, and the cover is left as it is.
        Eq("document open: 1 is open, 0 is closed, anything else is unknown",
            "True|False|(unknown)|(unknown)",
            string.Join("|", new byte[] { 1, 0, 255, 7 }.Select(b => DocumentWire.OpenOf(b) is bool o ? o.ToString() : "(unknown)")));
        // (A) W1c: the bar's label, as the Mac's ProposalBarView draws it; no bar when none is pending.
        Eq("mcp bar: the label names the proposal; none pending shows no bar",
            "Proposed: nudge|(no bar)",
            (McpWire.BarText(McpWire.Pending("""{"id":"p-0","name":"nudge"}""")) ?? "(no bar)") + "|" + (McpWire.BarText(McpWire.Pending("null")) ?? "(no bar)"));
        Eq("mcp bar: a refused read shows no bar (its refusal is the shell's row, not a label)",
            "(no bar)", McpWire.BarText(McpWire.Pending("")) ?? "(no bar)");
        // R1-4b S5 (flask 829): an edge group's gestures are addressed by ITS dock
        // id, never the Right dock's. A key names the (dock id, group index) every
        // layout verb takes, and a floating key its dock too.
        string ShowAddr((int DockId, int GroupIdx)? a) => a is { } v ? $"{v.DockId}/{v.GroupIdx}" : "(null)";
        Eq("group address: a Right dock key takes the Right dock's id; an edge key names its own dock", "0/3|7/0|8/1|5/2|1/4",
            ShowAddr(LayoutWire.GroupAddress("dock3", 0)) + "|" + ShowAddr(LayoutWire.GroupAddress("edgeL7g0", 0)) + "|"
            + ShowAddr(LayoutWire.GroupAddress("edgeB8g1", 0)) + "|" + ShowAddr(LayoutWire.GroupAddress("dock2", 5))
            + "|" + ShowAddr(LayoutWire.GroupAddress("float1g4", 0)));
        Eq("group address: a malformed or signed key, or a floating dock's own, is no address", "(null)|(null)|(null)|(null)|(null)|(null)|(null)|(null)",
            string.Join("|", new[] { "float1", "edgeL7", "edgeX7g0", "edgeL7g-1", "dockx", "edgeL7g0x", "toolbar", "edgeLg0" }
                .Select(k => ShowAddr(LayoutWire.GroupAddress(k, 0)))));
        var edgesCollapsed = edges.Replace("\"panels\":[\"stroke_panel_content\"],\"active\":0,\"collapsed\":false", "\"panels\":[\"stroke_panel_content\"],\"active\":0,\"collapsed\":true");
        string ShowColl(bool? c) => c is { } v ? (v ? "true" : "false") : "(null)";
        Eq("group collapsed: read from the dock and group the key names", "false|false|false|true",
            string.Join("|", new[] { "dock0", "edgeL7g0", "edgeB8g0", "edgeB8g1" }.Select(k => ShowColl(LayoutWire.GroupCollapsed(edgesCollapsed, k)))));
        Eq("group collapsed: a group out of range, an edge the dock is not on, or no such dock is no answer", "(null)|(null)|(null)|(null)",
            string.Join("|", new[] { "edgeB8g2", "edgeL8g0", "edgeL9g0", "dock1" }.Select(k => ShowColl(LayoutWire.GroupCollapsed(edgesCollapsed, k)))));
        Eq("dock snap: the drop lands ON the edge, with the cell as the viewport",
            """{"op":"detach_group","dock_id":0,"group_idx":2,"x":0,"y":300,"viewport_w":1000,"viewport_h":600}|{"op":"detach_group","dock_id":0,"group_idx":1,"x":500,"y":600,"viewport_w":1000,"viewport_h":600}""",
            LayoutWire.DetachGroupToEdge(0, 2, "left", 1000, 600) + "|" + LayoutWire.DetachGroupToEdge(0, 1, "bottom", 1000, 600));
        var floatDefects = new[]
        {
            floats.Replace(",\"x\":100.0", ""),
            floats.Replace(",\"z\":0}", "}"),
            floats.Replace("\"active\":1", "\"active\":5"),
            floats.Replace("\"floating\":[{", "\"floating\":{\"a\":[{").Replace("],\"z_order\"", "]},\"z_order\""),
        };
        Eq("floating: a missing x, a missing z, an active outside its group, a floating that is not a list are each refused",
            string.Join("|", floatDefects.Select(_ => "(null)")),
            string.Join("|", floatDefects.Select(d => LayoutWire.Floating(d) is null ? "(null)" : "read")));
        Eq("floating: the four ops are the engine's verbs, addressed by dock id",
            """{"op":"bring_to_front","dock_id":2}|{"op":"set_floating_position","dock_id":2,"x":12.5,"y":-3}|{"op":"redock","dock_id":2}|{"op":"detach_group","dock_id":0,"group_idx":1,"x":300,"y":40}""",
            string.Join("|", LayoutWire.BringToFront(2), LayoutWire.SetFloatingPosition(2, 12.5, -3), LayoutWire.Redock(2), LayoutWire.DetachGroup(0, 1, 300, 40)));
        // FP-5: a tab or a group strip dragged out of the dock and released over
        // the canvas tears out. A press that barely moved is a click, and a release
        // outside the canvas cell (back over the dock) is no drop.
        Eq("tear-out: past the threshold and inside the canvas, and not otherwise",
            "True|False|False|False|False|True",
            string.Join("|", new[]
            {
                LayoutWire.TearsOut(dx: 30, dy: 0, x: 400, y: 300, w: 800, h: 600),
                LayoutWire.TearsOut(dx: 3, dy: 4, x: 400, y: 300, w: 800, h: 600),
                LayoutWire.TearsOut(dx: 30, dy: 0, x: 801, y: 300, w: 800, h: 600),
                LayoutWire.TearsOut(dx: 30, dy: 0, x: -1, y: 300, w: 800, h: 600),
                LayoutWire.TearsOut(dx: 30, dy: 0, x: 400, y: 601, w: 800, h: 600),
                LayoutWire.TearsOut(dx: 0, dy: -9, x: 0, y: 0, w: 800, h: 600),
            }));
        Eq("tear-out: a tab's op is detach_panel, with no viewport (the shell draws one anchored dock, so it never snaps)",
            """{"op":"detach_panel","dock_id":0,"group_idx":2,"panel_idx":1,"x":350.5,"y":40}""",
            LayoutWire.DetachPanel(0, 2, 1, 350.5, 40));
        // "Tabs and groups" of WORKSPACE.md: two groups, 200 wide, one over the other,
        // their rows of tabs 24 high; the upper one 124 high with two tabs of 50, the lower 84 high with one.
        var dropGroups = new List<PanesWire.GroupBox>
        {
            new("float2g0", 2, 0, new(900, 0, 50, 50), new(900, 0, 50, 50), 24, [new(900, 0, 50, 24)]),
            new("dock0", 0, 0, new(1000, 0, 200, 124), new(1000, 0, 200, 124), 24, [new(1010, 2, 50, 20), new(1060, 2, 50, 20)]),
            new("dock1", 0, 1, new(1000, 124, 200, 84), new(1000, 124, 200, 84), 148, [new(1010, 126, 50, 20)]),
        };
        string ShowPlace(double x, double y) => PanesWire.Find(x, y, dropGroups) is { } p
            ? $"{p.DockId}/{p.Group}{(p.Tab is { } t ? $"#{t}" : "")} {p.Bar.X},{p.Bar.Y},{p.Bar.W},{p.Bar.H}" : "(none)";
        Eq("drop: over a tab, before it in its left half and after it from the middle on; over the rest of the row, at the end",
            "0/0#0 1010,2,3,20|0/0#1 1060,2,3,20|0/0#2 1107,2,3,20|0/0#2 1107,2,3,20",
            string.Join("|", ShowPlace(1034, 10), ShowPlace(1035, 10), ShowPlace(1085, 10), ShowPlace(1150, 10)));
        Eq("drop: over a body, above the group in its upper half and below it from the middle on; over no group, nowhere",
            "0/0 1000,0,200,3|0/1 1000,124,200,3|0/2 1000,205,200,3|(none)|2/0#1 947,0,3,24",
            string.Join("|", ShowPlace(1100, 61), ShowPlace(1100, 62), ShowPlace(1100, 170), ShowPlace(1100, 300), ShowPlace(940, 10)));
        Eq("drop: the edges of the window, 20 or nearer, left before right before bottom", "left|(none)|right|bottom|left",
            string.Join("|", new[] { (20.0, 300.0), (21, 300), (780, 300), (400, 580), (5, 599) }.Select(p => PanesWire.Near(p.Item1, p.Item2, 800, 600) ?? "(none)")));
        Eq("drop: a panel among tabs, a group at a gap, and both let go elsewhere, as the engine reads them",
            """{"op":"drop_on_dock","dock_id":0,"group_idx":1,"panel_idx":2,"to_dock_id":3,"to_group_idx":4,"to_index":0}|{"op":"drop_on_dock","dock_id":0,"group_idx":1,"to_dock_id":3,"to_group_idx":4}|{"op":"detach_panel","dock_id":0,"group_idx":1,"panel_idx":2,"x":5,"y":6.5,"viewport_w":800,"viewport_h":600}|{"op":"detach_group","dock_id":0,"group_idx":1,"x":5,"y":6.5,"viewport_w":800,"viewport_h":600}""",
            string.Join("|", LayoutWire.DropOnDock((0, 1), 2, (3, 4), 0), LayoutWire.DropOnDock((0, 1), null, (3, 4), null),
                LayoutWire.LetGo((0, 1), 2, 5, 6.5, 800, 600), LayoutWire.LetGo((0, 1), null, 5, 6.5, 800, 600)));
        // The panes: what is asked, what is read, and what a press brings forward.
        Eq("panes: a look asks with the room alone; a hand adds what it does and where",
            """{"w":1400,"h":874}|{"w":1400,"h":874,"hand":"title","x":3,"y":4.5,"pane":"dock"}|{"w":1400,"h":874,"hand":"divider","x":3,"y":4.5,"at":1}""",
            string.Join("|", PanesWire.Ask(1400, 874, null, null, null, 0, 0), PanesWire.Ask(1400, 874, "title", "dock", null, 3, 4.5),
                PanesWire.Ask(1400, 874, "divider", null, 1, 3, 4.5)));
        const string panesJson = """{"panes":[{"x":0.0,"y":0.0,"w":72.0,"h":874.0,"pane":"toolbar","z":1,"shown":true,"collapsed":false},{"x":72.0,"y":0.0,"w":1088.0,"h":874.0,"pane":"canvas","z":2,"shown":true,"collapsed":false},{"x":1364.0,"y":0.0,"w":36.0,"h":874.0,"pane":"dock","z":3,"shown":false,"collapsed":true}],"maximized":false,"edge_rects":{"left":null,"bottom":null,"canvas":{"x":72.0,"y":0.0,"w":1088.0,"h":874.0}},"dividers":[{"x":69.0,"y":0.0,"w":6.0,"h":874.0,"at":5,"across":true}],"marks":[{"x":-2.0,"y":0.0,"w":4.0,"h":874.0}]}""";
        var laid = PanesWire.Read(panesJson);
        Check("panes: the answer is read whole", laid is { Maximized: false, Dock: { Collapsed: true, Shown: false, Z: 3 }, Dividers: [{ Snap: 5, Across: true }], Marks.Count: 1 }
            && laid.Canvas.At == new PanesWire.Box(72, 0, 1088, 874), laid?.ToString() ?? "(null)");
        Check("panes: an answer without one of them is refused", PanesWire.Read(panesJson.Replace("\"pane\":\"dock\"", "\"pane\":\"desk\"")) is null && PanesWire.Read("") is null, "read it");
        Check("panes: a press brings forward what lies behind a pane that shows, and no maximised canvas",
            laid is not null && laid.IsBehind("toolbar") && !laid.IsBehind("canvas") && !laid.IsBehind("dock")
            && !(laid with { Maximized = true, Canvas = laid.Canvas with { Z = 0 } }).IsBehind("canvas"), "wrong");
        Check("panes: a frame of 1 and a title of 20 stand round what is in a pane, and nothing round a maximised canvas",
            PanesWire.Inside(new(72, 10, 100, 200), false) == new PanesWire.Box(73, 31, 98, 178) && PanesWire.Inside(new(0, 0, 9, 9), true) == new PanesWire.Box(0, 0, 9, 9)
            && PanesWire.Inside(new(0, 0, 1, 9), false) == new PanesWire.Box(1, 21, 0, 0), "wrong");
        // Rows that are dragged: which row the pointer is over, what is asked, and where the mark stands.
        var dragRows = new List<PanelWire.HitBox>
        {
            new("[3,0]", "", 0, 100, 240, 24, ["click", "drag_start", "drag_end"]),
            new("[3,0,2]", "lp_eye", 0, 124, 16, 16, ["click"]),
            new("[3,1]", "", 0, 124, 240, 24, ["click", "drag_start", "drag_end"]),
        };
        string ShowRow(double x, double y) => RowWire.RowAt(dragRows, x, y) is { } r ? $"{r.Path} {r.At}" : "(none)";
        Eq("row drag: the row under the pointer and how far down it, their end below them, and none beside or above them",
            "[3,0] 0|[3,0] 0.5|[3,1] 0| 1|(none)|(none)", string.Join("|", ShowRow(5, 100), ShowRow(239, 112), ShowRow(5, 124), ShowRow(5, 148), ShowRow(5, 99), ShowRow(240, 112)));
        Eq("row drag: what the hand does, and the row under it if there is one",
            """{"panel":"layers_panel_content","hand":"over","row":[3,1],"at":0.25}|{"panel":"layers_panel_content","hand":"over","below":true}|{"panel":"layers_panel_content","hand":"cancel"}""",
            string.Join("|", RowWire.Ask("layers_panel_content", "over", ("[3,1]", 0.25)), RowWire.Ask("layers_panel_content", "over", ("", 1)), RowWire.Ask("layers_panel_content", "cancel", null)));
        string ShowMark(string json) => RowWire.Mark(RowWire.Read(json), dragRows) is { } m ? $"{m.X},{m.Y},{m.W},{m.H}" : "(none)";
        const string markJson = """{"held":true,"doc_changed":false,"refused":false,"row":[3,1],"edge":"top","x":56}""";
        Eq("row drag: a line at the top or the bottom of its row, an outline round it, and nothing where the rows may not go",
            "56,124,184,2|56,146,184,2|0,124,240,24|(none)|(none)|(none)",
            string.Join("|", ShowMark(markJson), ShowMark(markJson.Replace("top", "bottom")), ShowMark(markJson.Replace("top", "all").Replace("56", "0")),
                ShowMark(markJson.Replace("\"refused\":false", "\"refused\":true")), ShowMark(markJson.Replace("[3,1]", "null")), ShowMark(markJson.Replace("[3,1]", "[3,9]"))));
        Eq("row drag: a row deeper than the panel is wide has a line of no length", "296,124,0,2", ShowMark(markJson.Replace("56", "296")));
        Check("row drag: the answer says whether the drag goes on and whether a closed row opens", RowWire.Read(markJson) is { Held: true, Opens: null }
            && RowWire.Read("""{"held":false,"doc_changed":true}""") is { Held: false, DocChanged: true, Row: null }
            && RowWire.Read(markJson.Replace("\"x\":56", "\"x\":0,\"opens\":[3,1],\"after_ms\":500")) is { Opens: "[3,1]", AfterMs: 500 } && RowWire.Read("") is null, "read it");
        const string nameJson = """{"id":"ab01","tab":0,"name":"Cover","left":30.5,"bottom":20.0,"width":120.0,"size":12.0}""";
        var naming = NameFieldWire.Read(nameJson);
        Check("name field: the artboard, its name and the place are read, and nothing for the empty answer",
            naming is { Id: "ab01", Tab: 0, Name: "Cover", Left: 30.5, Bottom: 20, Width: 120, Size: 12, Height: 20 } && NameFieldWire.Read("") is null, naming?.ToString() ?? "(null)");
        Check("name field: the same one wherever the view goes, and another for another artboard or drawing", naming is not null
            && naming.Same(NameFieldWire.Read(nameJson.Replace("30.5", "-4"))) && !naming.Same(NameFieldWire.Read(nameJson.Replace("ab01", "ab02")))
            && !naming.Same(NameFieldWire.Read(nameJson.Replace("\"tab\":0", "\"tab\":1"))) && !naming.Same(null), "wrong");
        Eq("name field: what is run when it is left, with a text and with Escape",
            """{"action":"confirm_artboard_rename","params":{"artboard_id":"ab01","new_name":"New"}}|{"action":"cancel_artboard_rename","params":{"artboard_id":"ab01"}}""",
            NameFieldWire.Left("ab01", "New") + "|" + NameFieldWire.Left("ab01", null));
        string PageSheet(string shown, string count)
        {
            var told = new Dictionary<string, string> { ["page.shown"] = shown, ["page.count"] = count, ["page.w"] = "200", ["page.h"] = "258.82" };
            return PageWire.Read(k => told.GetValueOrDefault(k)) is { } s ? $"{s.Words} {s.W}x{s.H} {s.Go(-1) ?? "-"} {s.Go(1) ?? "-"}" : "(none)";
        }
        Eq("page picture: which sheet it is, its size, and where the two buttons go",
            "1 of 3 200x258.82 - 2|2 of 3 200x258.82 1 3|3 of 3 200x258.82 2 -|1 of 1 200x258.82 - -|(none)",
            string.Join("|", PageSheet("1", "3"), PageSheet("2", "3"), PageSheet("3", "3"), PageSheet("1", "1"), PageSheet("", "3")));
        Check("row to show: the panel and the row's path, and nothing for the empty answer",
            RowWire.ReadShow("""{"panel":"layers_panel_content","row":[3,1]}""") == ("layers_panel_content", "[3,1]") && RowWire.ReadShow("") is null, "read it");
        // A field that the engine hears of at every letter.
        var typing = new FieldWire.Typed { Last = "abc" };
        Eq("typing: each new text is sent once, and the engine's own text put in the box is not",
            "False|True|False|True|True|False", string.Join("|", typing.Sends("abc"), typing.Sends("abcd"), typing.Sends("abcd"), typing.Sends("abc"),
                typing.Owed, new Func<bool>(() => { typing.Last = "12 pt"; return typing.Sends("12 pt"); })()));
        Eq("opacity: the core's number, and full for what is none", "0.5|1|0|1|1|1",
            string.Join("|", new[] { "0.5", "1", "0", null, "x", "7" }.Select(o => PanelWire.ContractNumber(FieldWire.Opacity(o)))));
        Eq("swatches: a colour, none, a slot with nothing in it, and the stroke's ring", "#102030,0,,|#ffffff,0,crossed,|empty,0,,dashed|#102030,6,,|#ffffff,6,crossed,",
            string.Join("|", new[] { ("#102030", false), ("none", false), ("empty", false), ("#102030", true), ("none", true) }
                .Select(c => FieldWire.FaceOf(c.Item1, c.Item2)).Select(f => $"{f.Colour},{f.Ring},{(f.Crossed ? "crossed" : "")},{(f.Dashed ? "dashed" : "")}")));
        Eq("fields: what cannot be used is pale, by its kind", "0.35|0.35|0.4|0.4|1|1",
            string.Join("|", new[] { "button", "icon_button", "checkbox", "radio", "slider" }.Select(k => FieldWire.Pale(k, true)).Append(FieldWire.Pale("button", false)).Select(PanelWire.ContractNumber)));
        Eq("options: one that is off, and the row under a divider", "a|b,divided|c,off",
            string.Join("|", PanelWire.ReadOptions("""[{"kind":"option","value":"a","label":"A"},{"kind":"separator"},{"kind":"option","value":"b","label":"B"},{"kind":"option","value":"c","label":"C","disabled":true}]""")!
                .Items.Select(o => o.Value + (o.Divided ? ",divided" : "") + (o.Off ? ",off" : ""))));
        Eq("keys: a list, a slider and a radio keep all without Ctrl, a button Enter and the space bar", "chooser:13,32,65|button:13,32|other:|chooser+ctrl:",
            string.Join("|", new[] { ("chooser", KeyWire.Focused.Chooser, false), ("button", KeyWire.Focused.Button, false), ("other", KeyWire.Focused.Other, false), ("chooser+ctrl", KeyWire.Focused.Chooser, true) }
                .Select(c => c.Item1 + ":" + string.Join(",", new[] { 13, 32, 65 }.Where(k => KeyWire.KeptBy(c.Item2, k, c.Item3))))));
        Eq("keys: a field keeps what edits its text, and no other chord", "ACXVZ,2E,24,25,11|VZ|AG",
            string.Join("|",
                string.Concat("ACXVZGSNOW".Where(k => KeyWire.KeptBy(KeyWire.Focused.Field, k, true))) + ","
                    + string.Join(",", new[] { 0x2E, 0x24, 0x25, 0x11, 0xBB, 0x31 }.Where(k => KeyWire.KeptBy(KeyWire.Focused.Field, k, true)).Select(k => k.ToString("X"))),
                string.Concat("ACXVZG".Where(k => KeyWire.KeptBy(KeyWire.Focused.Field, k, true, shift: true))),
                string.Concat("AG".Where(k => KeyWire.KeptBy(KeyWire.Focused.Field, k, false)))));
        Eq("keys: AltGr is no chord with the character it gives; Ctrl, Alt and Shift stay what they are", "0|1|8|2|1",
            string.Join("|", new uint[] { 10, 11, 8, 2, 1 }.Select(KeyWire.TypedMods)));
        Eq("keys: a character, a dead key, a control character, nothing", "True|True|False|False",
            string.Join("|", KeyWire.IsTyped(1, '@'), KeyWire.IsTyped(-1, '^'), KeyWire.IsTyped(1, (char)7), KeyWire.IsTyped(0, (char)0)));
        Eq("revert: the question is the web page's", "Revert to the saved version of \"plan.svg\"?\nAll current modifications will be lost.", MenuWire.RevertQuestion("plan.svg"));
        Eq("dialog: the title bar says the title, else the summary", "New Brush|Brush Options",
            string.Join("|", new[] { "\"title\":\"New Brush\",", "" }.Select(t => DialogWire.Read("{\"open\":true," + t + "\"id\":\"brush_options\",\"summary\":\"Brush Options\",\"plan\":{}}")!.Title)));
        Eq("rows: a control stands in the row that its path begins with", "[3,0]|[3]|[]", string.Join("|", FieldWire.RowOf("[3,0,1]"), FieldWire.RowOf("[3,0]"), FieldWire.RowOf("[3]")));
        Eq("clamp: the window's resize sends the engine's clamp with the canvas cell's size",
            """{"op":"clamp_floating_docks","viewport_w":1024.5,"viewport_h":600}""", LayoutWire.ClampFloatingDocks(1024.5, 600));
        Eq("floating: a floating group's pane key never starts with `dock`", "float2g0|float13g4",
            LayoutWire.FloatKey(2, 0) + "|" + LayoutWire.FloatKey(13, 4));
        // FP-6's scene: SB_DOCK_FLOAT_TOUR=<key>,<key>. The plan is decided here;
        // the shell only sends each op and reports each placement.
        static string TK(string? k, int n) { var t = FloatTour.Parse(k, n); return t is null ? "refused" : $"{t.Hi}|{t.Lo}"; }
        Eq("float tour knob: two anchored keys, the higher index detached first", "3|1", TK("dock1,dock3", 5));
        Eq("float tour knob: order and whitespace do not matter", "3|1", TK(" dock3 , dock1 ", 5));
        Eq("float tour knob: one key, the same key twice, a key past the dock, a floating key, unset: each refused",
            "refused|refused|refused|refused|refused",
            string.Join("|", TK("dock1", 5), TK("dock1,dock1", 5), TK("dock1,dock5", 5), TK("float1g0,dock1", 5), TK(null, 5)));
        static LayoutWire.Floated Fd(int id, double x, double y, int z) =>
            new(id, x, y, 240, z, new[] { new LayoutWire.Group(new[] { "p" }, 0, false) });
        var tour = FloatTour.Parse("dock1,dock3", 5)!;
        var answers = new[]
        {
            new[] { Fd(1, 300, 40, 0) },
            new[] { Fd(1, 300, 40, 0), Fd(2, 520, 40, 1) },
            new[] { Fd(1, 300, 260, 0), Fd(2, 520, 40, 1) },
            new[] { Fd(2, 520, 40, 1), Fd(1, 300, 260, 2) },
            new[] { Fd(2, 520, 40, 1) },
            Array.Empty<LayoutWire.Floated>(),
        };
        var log = new List<string>();
        foreach (var answer in answers)
        {
            var step = tour.Next(0);
            log.Add(step is null ? "(none)" : $"{step.Op} {step.Group} {step.Row}");
            Check("float tour: a second op while one is in flight is refused", tour.Next(0) is null, "issued two");
            log.Add(tour.Observe(answer) ?? "(none)");
        }
        Eq("float tour: six ops, each on the previous answer, and each answer read",
            string.Join("\n", new[]
            {
                """{"op":"detach_group","dock_id":0,"group_idx":3,"x":300,"y":40} dock3 FLOAT TOUR STEP n=1 op=detach_group group=dock3 x=300 y=40 via=synth""",
                "FLOAT TOUR READ n=1 docks=1 at=[1@300,40z0]",
                """{"op":"detach_group","dock_id":0,"group_idx":1,"x":520,"y":40} dock1 FLOAT TOUR STEP n=2 op=detach_group group=dock1 x=520 y=40 via=synth""",
                "FLOAT TOUR READ n=2 docks=2 at=[1@300,40z0;2@520,40z1]",
                """{"op":"set_floating_position","dock_id":1,"x":300,"y":260} float1 FLOAT TOUR STEP n=3 op=set_floating_position dock=1 x=300 y=260 via=synth""",
                "FLOAT TOUR READ n=3 docks=2 at=[1@300,260z0;2@520,40z1]",
                """{"op":"bring_to_front","dock_id":1} float1 FLOAT TOUR STEP n=4 op=bring_to_front dock=1 via=synth""",
                "FLOAT TOUR READ n=4 docks=2 at=[2@520,40z1;1@300,260z2]",
                """{"op":"redock","dock_id":1} float1 FLOAT TOUR STEP n=5 op=redock dock=1 via=synth""",
                "FLOAT TOUR READ n=5 docks=1 at=[2@520,40z1]",
                """{"op":"redock","dock_id":2} float2 FLOAT TOUR STEP n=6 op=redock dock=2 via=synth""",
                "FLOAT TOUR READ n=6 docks=0 at=[]",
            }),
            string.Join("\n", log));
        Check("float tour: after six answers it is finished and issues nothing", tour.Finished && tour.Next(0) is null, $"finished={tour.Finished}");
        Check("float tour: a placement nobody asked for (a resize) is not an answer", FloatTour.Parse("dock1,dock3", 5)!.Observe(answers[0]) is null, "read it");
        var lost = FloatTour.Parse("dock1,dock3", 5)!;
        lost.Next(0);
        lost.Observe(Array.Empty<LayoutWire.Floated>());
        var refused = lost.Next(0);
        Eq("float tour: a detach that floated nothing leaves no dock to address, so step 2 is REFUSED by name",
            "(no op) RUSTFAIL FLOAT TOUR REFUSED step=2 -- step 1 left 0 floating dock(s), not 1",
            refused is null ? "(null)" : $"{refused.Op ?? "(no op)"} {refused.Row}");
        Check("float tour: ...and a refused tour is finished", lost.Finished, "still running");
        // Q-flask-1 (flask 839): a group collapse answered while a tour step is in
        // flight (SB_DOCK_COLLAPSE beside SB_DOCK_FLOAT_TOUR) is not the step's
        // answer. A detach or redock answers on a DRAW (no group); a float op
        // answers under its own `float{id}`; any other group is someone else's.
        var race = FloatTour.Parse("dock1,dock3", 5)!;
        race.Next(0); race.Observe(answers[0]);
        race.Next(0);
        var raced = new List<string>
        {
            race.Observe(answers[0], "dock0") ?? "(ignored)",
            race.Next(0) is null ? "(still in flight)" : "(issued)",
            race.Observe(answers[1]) ?? "(none)",
        };
        race.Next(0);
        raced.Add(race.Observe(answers[2], "dock0") ?? "(ignored)");
        raced.Add(race.Observe(answers[2], "float1") ?? "(none)");
        Eq("float tour: another group's answer is ignored and the step stays in flight; its own draw or group is read",
            "(ignored)|(still in flight)|FLOAT TOUR READ n=2 docks=2 at=[1@300,40z0;2@520,40z1]|(ignored)|FLOAT TOUR READ n=3 docks=2 at=[1@300,260z0;2@520,40z1]",
            string.Join("|", raced));
        // Q-flask-4 (jas 844): the tour matches answers by GROUP, so a collapse of
        // one of the tour's own keys would still race it; that pair is refused by
        // name, and this is how the shell asks.
        var tourKeys = FloatTour.Parse("dock1,dock3", 5)!;
        Eq("float tour: it names exactly its two keys", "True|True|False|False|False",
            string.Join("|", new[] { "dock1", "dock3", "dock0", "float1", "dock13" }.Select(k => tourKeys.Names(k).ToString())));
        var noB = FloatTour.Parse("dock1,dock3", 5)!;
        noB.Next(0); noB.Observe(answers[0]); noB.Next(0); noB.Observe(answers[0]);
        Eq("float tour: a second detach that floated no NEW dock is refused at step 3",
            "RUSTFAIL FLOAT TOUR REFUSED step=3 -- step 2 left 1 floating dock(s), not 2",
            noB.Next(0)?.Row ?? "(null)");
        // jas §750 (1): a raise reorders the z-sorted floating list and keeps every
        // key's panels, so it is drawn in place; a panel that changes group, a
        // detach and a redock change the map and republish.
        static List<(string Key, List<string> Panels)> Kp(params (string, string[])[] g) =>
            g.Select(x => (x.Item1, x.Item2.ToList())).ToList();
        var twoFloats = Kp(("dock0", new[] { "a" }), ("float1g0", new[] { "b" }), ("float2g0", new[] { "c" }));
        Eq("structure: a raise (the floats reordered by z) keeps the structure",
            "True", LayoutWire.SameStructure(twoFloats, Kp(("dock0", new[] { "a" }), ("float2g0", new[] { "c" }), ("float1g0", new[] { "b" }))).ToString());
        Eq("structure: the identical list keeps it", "True", LayoutWire.SameStructure(twoFloats, twoFloats).ToString());
        Eq("structure: a panel moved between two groups (same keys) changes it",
            "False", LayoutWire.SameStructure(Kp(("dock0", new[] { "a", "b" }), ("dock1", new[] { "c" })),
                                              Kp(("dock0", new[] { "a" }), ("dock1", new[] { "b", "c" }))).ToString());
        Eq("structure: a group's own tab order changing changes it",
            "False", LayoutWire.SameStructure(Kp(("dock0", new[] { "a", "b" })), Kp(("dock0", new[] { "b", "a" }))).ToString());
        Eq("structure: a detach (a key gone, a key new) changes it",
            "False", LayoutWire.SameStructure(Kp(("dock0", new[] { "a" }), ("dock1", new[] { "b" })),
                                              Kp(("dock0", new[] { "a" }), ("float1g0", new[] { "b" }))).ToString());
        Eq("structure: an unreadable answer (null) is never the same", "False", LayoutWire.SameStructure(twoFloats, null).ToString());
        Eq("float at: the engine's docks as one row field, fractions kept", "[1@300.5,40z0;2@-20,0z3]",
            FloatTour.At(new[] { Fd(1, 300.5, 40, 0), Fd(2, -20, 0, 3) }));
        Eq("layout: the chevron's op is the engine's toggle verb, addressed by dock and group",
            """{"op":"toggle_group_collapsed","dock_id":3,"group_idx":1}""", LayoutWire.ToggleCollapsed(3, 1));
        Eq("key: a character name is that one character, a control character none", "O|=|(null)|(null)",
            (KeyWire.CharName('O') ?? "(null)") + "|" + (KeyWire.CharName('=') ?? "(null)") + "|"
            + (KeyWire.CharName(0x07) ?? "(null)") + "|" + (KeyWire.CharName(0x7F) ?? "(null)"));
        // Typed characters come one UTF-16 unit at a time: an emoji is two.
        string TypedUnits(string utf16)
        {
            var halfWaiting = '\0';
            return string.Join("|", utf16.Select(half => KeyWire.Joined(ref halfWaiting, half) is uint whole ? KeyWire.Name(whole) ?? "(null)" : "."));
        }
        Eq("key: an emoji's two halves are one character", ".|\U0001F600|a", TypedUnits("\U0001F600a"));
        Eq("key: two emoji in a row are two characters", ".|\U0001F600|.|\U0001F680", TypedUnits("\U0001F600\U0001F680"));
        Eq("key: a first half alone is nothing, and the next character is itself", ".|a|b", TypedUnits("\uD83Dab"));
        Eq("key: a second half alone is nothing", ".|a", TypedUnits("\uDE00a"));
        Eq("key: a half that waited is not joined past another character", ".|a|.", TypedUnits("\uD83Da\uDE00"));
        Eq("key: the last first half is the one that is joined", ".|.|\U0001F600", TypedUnits("\uD83E\uD83D\uDE00"));
        // jas §305: Save All names `"save_all_then_close": <bool>`, never with
        // `close_window`. The SHELL saves every modified document, then closes
        // only if every save succeeded. Only a named true acts.
        Eq("save_all_then_close: Save All names it", "True",
            ActWire.SaveAllThenClose("""{"changed":[],"close_window":false,"dialog":null,"doc_changed":false,"remove_tab":null,"save_all_then_close":true}""").ToString());
        Eq("save_all_then_close: a false, a missing key or a non-boolean names none", "False|False|False",
            ActWire.SaveAllThenClose("""{"save_all_then_close":false}""").ToString() + "|"
            + ActWire.SaveAllThenClose("""{"close_window":true}""").ToString() + "|"
            + ActWire.SaveAllThenClose("""{"save_all_then_close":"true"}""").ToString());
        Eq("save_all_then_close: a refusal or unreadable bytes name none", "False|False",
            ActWire.SaveAllThenClose("").ToString() + "|" + ActWire.SaveAllThenClose("{").ToString());
        Eq("save_all_then_close: close_window alone is not a save", "False",
            ActWire.SaveAllThenClose("""{"close_window":true,"save_all_then_close":null}""").ToString());
        // The keys that count while they are held, and the wheel's way.
        Eq("held: the keys the engine is told of", "Shift|Control|Alt|Z|Space|(null)|(null)",
            string.Join("|", new[] { 0x10, 0x11, 0x12, 0x5A, 0x20, 0x41, 0x25 }.Select(k => KeyWire.HeldName(k, onSurface: true) ?? "(null)")));
        Eq("held: Space on a button is the button's", "(null)|Shift",
            (KeyWire.HeldName(0x20, onSurface: false) ?? "(null)") + "|" + KeyWire.HeldName(0x10, onSurface: false));
        Eq("wheel: a notch towards the hand scrolls down by 100", "(0, 100)", KeyWire.WheelWay(-120, sideways: false, shift: false).ToString());
        Eq("wheel: with Shift it goes sideways", "(100, 0)", KeyWire.WheelWay(-120, sideways: false, shift: true).ToString());
        Eq("wheel: two fingers to the right", "(25, 0)", KeyWire.WheelWay(30, sideways: true, shift: false).ToString());
        // Save All's walk over the documents with unsaved changes, and Save at
        // the closing of one tab.
        Eq("save all: a document to save, none left, no answer", "save|close|keep",
            $"{ActWire.SaveAllStep(1)}|{ActWire.SaveAllStep(0)}|{ActWire.SaveAllStep(255)}");
        Eq("save_then_close_tab: only a named true", "True|False|False",
            $"{ActWire.SaveThenCloseTab("""{"save_then_close_tab":true}""")}|{ActWire.SaveThenCloseTab("""{"save_all_then_close":true}""")}|{ActWire.SaveThenCloseTab("")}");
        // Pick from Screen.
        Eq("screen pick: only a named true", "True|False|False",
            $"{ActWire.PickScreenColor("""{"pick_screen_color":true}""")}|{ActWire.PickScreenColor("""{"doc_changed":true}""")}|{ActWire.PickScreenColor("")}");
        Eq("screen pick: a pixel's colour, whatever its fourth byte says", "#0a64ff|#000001",
            $"{ScreenPickWire.Hex(0xFF0A64FF)}|{ScreenPickWire.Hex(1)}");
        Eq("screen pick: the act of the Color panel", """{"action":"set_active_color","params":{"color":"#0a64ff"}}""", ScreenPickWire.Chosen("#0a64ff"));
        Eq("screen pick: black on yellow, white on blue", "True|False",
            $"{ScreenPickWire.BlackInk(0xFFFF00)}|{ScreenPickWire.BlackInk(0x0000FF)}");
        Eq("screen pick: the glass is beyond the pointer, at the end before it", "124|1776",
            $"{ScreenPickWire.GlassAt(100, 100, 24, 1920)}|{ScreenPickWire.GlassAt(1900, 100, 24, 1920)}");
        Eq("close: any other byte is no answer, never a guess", "unknown(7)", ActWire.CloseReading(7));
        Eq("clickable: an icon_button with an id", "True",
            PanelWire.Clickable("icon_button", "tb_rect", null).ToString());
        // S3 (jas §282, #429): the two radio kinds' events. `radio` is a check
        // kind (`click`); `radio_group` an option kind (`toggle` carrying the
        // option's id). The engine refuses a press on the checked one
        // (`AlreadyChecked`); the shell never decides that itself.
        // jas §287 (#434): a `reference_point_widget` plans its kind's nine
        // anchors as option rows; the face lays any perfect-square count out as
        // a square grid, row by row, and refuses any other count.
        // #431: an `icon_button_group`'s option rows name an `icon`, which the
        // plan's `icons` map carries; the reader keeps the name, or null.
        var iconRows = PanelWire.ReadOptions("""[{"kind":"option","value":"portrait","label":"portrait","icon":"orientation_portrait","selected":false},{"kind":"option","value":"x","label":"x","selected":true}]""");
        Eq("options: a row's icon is read", "orientation_portrait", iconRows?.Items[0].Icon ?? "(null)");
        Eq("options: a row with no icon reads none", "(null)", iconRows?.Items[1].Icon ?? "(null)");
        Eq("icon group: two buttons in a 56x28 rect are 28 square", "28", PanelWire.GroupCellSide(56, 28, 2).ToString());
        Eq("icon group: a narrow rect shares its width", "20", PanelWire.GroupCellSide(40, 28, 2).ToString());
        Eq("icon group: no options is no cell", "0", PanelWire.GroupCellSide(56, 28, 0).ToString());
        Eq("grid: nine rows are three columns", "3", PanelWire.GridColumns(9)?.ToString() ?? "(null)");
        Eq("grid: four rows are two columns", "2", PanelWire.GridColumns(4)?.ToString() ?? "(null)");
        Eq("grid: one row is one column", "1", PanelWire.GridColumns(1)?.ToString() ?? "(null)");
        Eq("grid: no rows is no grid", "(null)", PanelWire.GridColumns(0)?.ToString() ?? "(null)");
        Eq("grid: eight rows are no square, refused", "(null)", PanelWire.GridColumns(8)?.ToString() ?? "(null)");
        Eq("grid: the sixth row (middle_right) sits at row 1, column 2", "1|2",
            PanelWire.GridCell(5, 3) is var (gr, gc) ? $"{gr}|{gc}" : "");
        Eq("grid: the last row (bottom_right) sits at row 2, column 2", "2|2",
            PanelWire.GridCell(8, 3) is var (lr, lc) ? $"{lr}|{lc}" : "");
        Eq("radio: a radio sends click, no value", "click|(null)",
            PanelWire.RadioEvent("radio", "x") is var (re, rv) ? $"{re}|{rv ?? "(null)"}" : "");
        Eq("radio: a radio_group sends toggle with the option's id", "toggle|s",
            PanelWire.RadioEvent("radio_group", "s") is var (ge, gv) ? $"{ge}|{gv ?? "(null)"}" : "");
        var radioRows = PanelWire.ReadOptions("""[{"kind":"option","value":"h","label":"","selected":true}]""");
        Eq("radio_group: a one-option row with an empty label is read, not refused", "1|0|True",
            radioRows is null ? "(null)" : $"{radioRows.Items.Count}|{radioRows.Refused}|{radioRows.Items[0].Selected}");
        Eq("radio_group: an empty label is shown empty, never the option's id", "",
            radioRows is null ? "(null)" : PanelWire.RadioFace(radioRows.Items[0]));
        Eq("radio_group: a label is shown as sent", "Fit",
            PanelWire.ReadOptions("""[{"kind":"option","value":"fit","label":"Fit","selected":false}]""") is { } fr ? PanelWire.RadioFace(fr.Items[0]) : "(null)");
        // S3 (jas §279): a `separator`'s rule. The plan carries no orientation
        // (not a STATIC_KEY), so the rule follows the rect the plan placed:
        // wider than tall is horizontal, else vertical; an empty rect is none.
        // jas §293 (#439): a declared `orientation` wins over the rect's shape;
        // the shape rule is only for a separator that declares none.
        Eq("separator: a declared vertical rule in a wide rect is vertical", "vertical", PanelWire.SeparatorRule("vertical", 300, 9) ?? "(null)");
        Eq("separator: a declared horizontal rule in a tall rect is horizontal", "horizontal", PanelWire.SeparatorRule("horizontal", 1, 16) ?? "(null)");
        Eq("separator: an unknown orientation draws nothing, never a guess", "(null)", PanelWire.SeparatorRule("diagonal", 300, 9) ?? "(null)");
        Eq("separator: a declared rule in an empty rect draws nothing", "(null)", PanelWire.SeparatorRule("vertical", 0, 16) ?? "(null)");
        Eq("separator: a wide rect is a horizontal rule", "horizontal", PanelWire.SeparatorRule(null, 300, 9) ?? "(null)");
        Eq("separator: a tall rect is a vertical rule (the picker's swatch rule)", "vertical", PanelWire.SeparatorRule(null, 1, 16) ?? "(null)");
        Eq("separator: a square rect is horizontal", "horizontal", PanelWire.SeparatorRule(null, 8, 8) ?? "(null)");
        Eq("separator: an empty rect draws nothing", "(null)|(null)",
            (PanelWire.SeparatorRule(null, 0, 9) ?? "(null)") + "|" + (PanelWire.SeparatorRule(null, 300, 0) ?? "(null)"));
        // S2 (the dialog door): `jas_dialog_plan`'s reply (#419) and the `dialog`
        // an act's reply names (#414). A reply the shell cannot read is NULL,
        // never a closed dialog: "closed" would hide a dialog the engine holds.
        var shut = DialogWire.Read("""{"open":false}""");
        Eq("dialog: closed reads closed", "False", shut is null ? "(null)" : shut.Open.ToString());
        var open = DialogWire.Read("""
            {"open":true,"id":"save_changes_tab","summary":"Save changes?","modal":true,"depth":2,
             "plan":{"height":66,"leaves":[],"icons":{}}}
            """);
        Eq("dialog: open reads its id, summary, modal and depth", "True|save_changes_tab|Save changes?|True|2",
            open is null ? "(null)" : $"{open.Open}|{open.Id}|{open.Summary}|{open.Modal}|{open.Depth}");
        Eq("dialog: the plan is passed on as the planner wrote it", "66",
            open?.PlanJson is { } pj ? System.Text.Json.JsonDocument.Parse(pj).RootElement.GetProperty("height").GetRawText() : "(null)");
        Eq("dialog: a summary the engine sent as null is the id", "save_changes_tab",
            DialogWire.Read("""{"open":true,"id":"save_changes_tab","summary":null,"modal":true,"depth":1,"plan":{}}""")?.Summary ?? "(null)");
        Eq("dialog: open with no plan is unreadable, never closed", "(null)",
            DialogWire.Read("""{"open":true,"id":"x","depth":1}""")?.Open.ToString() ?? "(null)");
        Eq("dialog: open with no id is unreadable", "(null)",
            DialogWire.Read("""{"open":true,"depth":1,"plan":{}}""")?.Open.ToString() ?? "(null)");
        Eq("dialog: the empty span is unreadable", "(null)", DialogWire.Read("")?.Open.ToString() ?? "(null)");
        Eq("dialog: bytes that are not JSON are unreadable", "(null)", DialogWire.Read("{open")?.Open.ToString() ?? "(null)");
        // jas §271: the reply carries the dialog's DECLARED width, or null (18 of
        // 33 declare none, and the web sizes those to content). The shell plans
        // at the declared width, else at its own default.
        Eq("dialog width: a declared width is read", "460",
            DialogWire.Read("""{"open":true,"id":"document_setup","depth":1,"width":460,"plan":{}}""")?.Width?.ToString() ?? "(null)");
        Eq("dialog width: null is no declared width", "(null)",
            DialogWire.Read("""{"open":true,"id":"x","depth":1,"width":null,"plan":{}}""")?.Width?.ToString() ?? "(null)");
        Eq("dialog width: an older engine with no key is no declared width, and the dialog still reads", "True|(null)",
            DialogWire.Read("""{"open":true,"id":"x","depth":1,"plan":{}}""") is { } nw ? $"{nw.Open}|{nw.Width?.ToString() ?? "(null)"}" : "(null)");
        Eq("dialog width: zero or negative is no width", "(null)|(null)",
            (DialogWire.Read("""{"open":true,"id":"x","depth":1,"width":0,"plan":{}}""")?.Width?.ToString() ?? "(null)") + "|"
            + (DialogWire.Read("""{"open":true,"id":"x","depth":1,"width":-5,"plan":{}}""")?.Width?.ToString() ?? "(null)"));
        Eq("dialog width: a string is no width", "(null)",
            DialogWire.Read("""{"open":true,"id":"x","depth":1,"width":"460","plan":{}}""")?.Width?.ToString() ?? "(null)");
        Eq("dialog width: plan at the declared width", "720", DialogWire.PlanWidth(720, 420).ToString());
        Eq("dialog width: plan at the default when none is declared", "420", DialogWire.PlanWidth(null, 420).ToString());
        Eq("dialog: an act's reply naming a dialog", "layer_options",
            DialogWire.Named("""{"changed":[],"doc_changed":false,"dialog":"layer_options"}""") ?? "(null)");
        Eq("dialog: an act's reply with dialog null names none", "(null)",
            DialogWire.Named("""{"changed":[],"doc_changed":false,"dialog":null}""") ?? "(null)");
        Eq("dialog: an act's reply with no dialog key names none", "(null)",
            DialogWire.Named("""{"changed":[],"doc_changed":false}""") ?? "(null)");
        Eq("dialog: an unreadable act reply names none", "(null)", DialogWire.Named("nope") ?? "(null)");
        // jas §284 (a): after every pointer release the shell reads the plan and
        // publishes only a reading that differs from what is shown.
        var relShut = DialogWire.Read("""{"open":false}""");
        var relScale = DialogWire.Read("""{"open":true,"id":"scale_options","depth":1,"plan":{}}""");
        Eq("release: nothing shown, a tool opened a dialog -> publish", "True",
            DialogWire.AfterRelease(null, relScale).ToString());
        Eq("release: nothing shown, none open -> publish nothing", "False",
            DialogWire.AfterRelease(null, relShut).ToString());
        Eq("release: the shown dialog is still open -> publish nothing", "False",
            DialogWire.AfterRelease("scale_options", relScale).ToString());
        Eq("release: another dialog than the shown one -> publish", "True",
            DialogWire.AfterRelease("shear_options", relScale).ToString());
        Eq("release: the shown dialog closed -> publish", "True",
            DialogWire.AfterRelease("scale_options", relShut).ToString());
        Eq("release: an unreadable plan is published, never swallowed", "True",
            DialogWire.AfterRelease(null, null).ToString());
        Check("swatch: CONTROL: two colours read differently",
            ShowRgb(PanelWire.SwatchColor("#664040")) != ShowRgb(PanelWire.SwatchColor("#406640")),
            "a parser that ignores its input would pass every case above but the null ones");

        // ─────────────────────────────────────────────────────────────
        // W2b-9: which name a glyph is looked up under.
        //
        // The producer (`panel_plan.rs::icon_names`) special-cases the `icon`
        // TYPE and reads `name`; every other kind names its glyph under
        // `icon`. A shell that looked only under `icon` resolves every bare
        // `icon` to null and never asks for the SVG.
        // ─────────────────────────────────────────────────────────────
        Eq("W2b-9: an icon_button names its glyph under `icon`",
            "plus", Show(PanelWire.IconName(null, "plus", null, "icon_button")));
        // ⛔ THE ARM FOR THE BUG THIS FOUND: without the type-gated `name`
        //    branch this is null, and all 15 bare icons draw an empty face.
        Eq("W2b-9: a bare `icon` node names its glyph under `name`",
            "char_size", Show(PanelWire.IconName(null, null, "char_size", "icon")));
        // ⛔ AND THE BRANCH IS TYPE-GATED: `name` is a STATIC_KEYS display
        //    string other kinds carry, so reading it unconditionally would
        //    turn some other widget's label into an icon lookup.
        Eq("W2b-9: `name` on a NON-icon kind is not a glyph lookup",
            "(null)", Show(PanelWire.IconName(null, null, "char_size", "text")));
        Eq("W2b-9: a resolved bind.icon wins over both literals",
            "bound", Show(PanelWire.IconName("bound", "literal", "named", "icon")));
        Eq("W2b-9: nothing named is null, so the caller counts an icon-text",
            "(null)", Show(PanelWire.IconName(null, null, null, "icon")));
        // The control: the three inputs are pairwise distinct in the winning
        // case, so the precedence above is observable. Without it a reader
        // cannot tell a working precedence from a function returning its first
        // non-null argument in some other order.
        Check("W2b-9: CONTROL: the icon-name inputs differ in the winning case",
            PanelWire.IconName("bound", "literal", "named", "icon") == "bound"
            && PanelWire.IconName(null, "literal", "named", "icon") == "literal"
            && PanelWire.IconName(null, null, "named", "icon") == "named",
            "the three sources must be separable");

        // ─────────────────────────────────────────────────────────────
        // W-b: the options channel, read from the core's OWN bytes.
        //
        // Each fixture below is a `panel_plan` entry's `options`, printed by
        // the Rust core at `jas/panel-plan-options-channel` with op_mode bound
        // to "multiply", the arrowhead scale to 100.0 and the bullets to
        // "bullet-disc" -- copied, never typed from the shape.
        // ─────────────────────────────────────────────────────────────
        const string OpMode = """
            [{"kind":"option","label":"Normal","selected":false,"value":"normal"},{"kind":"separator"},{"kind":"option","label":"Darken","selected":false,"value":"darken"},{"kind":"option","label":"Multiply","selected":true,"value":"multiply"},{"kind":"option","label":"Color Burn","selected":false,"value":"color_burn"},{"kind":"separator"},{"kind":"option","label":"Lighten","selected":false,"value":"lighten"},{"kind":"option","label":"Screen","selected":false,"value":"screen"},{"kind":"option","label":"Color Dodge","selected":false,"value":"color_dodge"},{"kind":"separator"},{"kind":"option","label":"Overlay","selected":false,"value":"overlay"},{"kind":"option","label":"Soft Light","selected":false,"value":"soft_light"},{"kind":"option","label":"Hard Light","selected":false,"value":"hard_light"},{"kind":"separator"},{"kind":"option","label":"Difference","selected":false,"value":"difference"},{"kind":"option","label":"Exclusion","selected":false,"value":"exclusion"},{"kind":"separator"},{"kind":"option","label":"Hue","selected":false,"value":"hue"},{"kind":"option","label":"Saturation","selected":false,"value":"saturation"},{"kind":"option","label":"Color","selected":false,"value":"color"},{"kind":"option","label":"Luminosity","selected":false,"value":"luminosity"}]
            """;
        const string ArrowScale = """
            [{"kind":"option","label":"50%","selected":false,"value":"50"},{"kind":"option","label":"75%","selected":false,"value":"75"},{"kind":"option","label":"100%","selected":true,"value":"100"},{"kind":"option","label":"150%","selected":false,"value":"150"},{"kind":"option","label":"200%","selected":false,"value":"200"},{"kind":"option","label":"300%","selected":false,"value":"300"},{"kind":"option","label":"400%","selected":false,"value":"400"}]
            """;
        const string Bullets = """
            [{"glyph":"—","kind":"option","label":"None","selected":false,"value":""},{"glyph":"•","kind":"option","label":"Disc","selected":true,"value":"bullet-disc"},{"glyph":"○","kind":"option","label":"Open Circle","selected":false,"value":"bullet-open-circle"},{"glyph":"■","kind":"option","label":"Square","selected":false,"value":"bullet-square"},{"glyph":"□","kind":"option","label":"Open Square","selected":false,"value":"bullet-open-square"},{"glyph":"–","kind":"option","label":"Dash","selected":false,"value":"bullet-dash"},{"glyph":"✓","kind":"option","label":"Check","selected":false,"value":"bullet-check"}]
            """;
        var op = PanelWire.ReadOptions(OpMode);
        Check("W-b: op_mode's channel reads", op is not null && op.Refused == 0, $"refused={op?.Refused}");
        // The counts are DERIVED from the fixture's own rows, by a route the
        // reader does not use (a substring count), never typed.
        var wantValues = OpMode.Split("\"kind\":\"option\"").Length - 1;
        var wantDividers = OpMode.Split("\"kind\":\"separator\"").Length - 1;
        Eq("W-b: every value is an item", wantValues.ToString(), (op?.Items.Count ?? -1).ToString());
        Eq("W-b: every divider is a row and NOT an item",
            (wantValues + wantDividers).ToString(), (op?.Rows.Count ?? -1).ToString());
        // ⛔ THE TRAP: a shell that looped the raw list put "separator" on the
        //    blend-mode menu, where picking it commits that string.
        Check("W-b: no item is a divider, and no item's value is the divider token",
            op is not null && op.Items.All(r => !r.Separator && r.Value != "separator"),
            "a divider reached the list as a value");
        Check("W-b: CONTROL: the fixture really carries dividers",
            wantDividers > 0, "the arm above would pass on a list with none");
        // The CORE marked the row; the shell compares nothing to find it.
        Eq("W-b: the selected index is the row the core marked",
            "multiply", op is not null && op.SelectedIndex >= 0 ? op.Items[op.SelectedIndex].Value : "(none)");
        // Dropping the dividers SHIFTS indices, so an index read off the raw
        // rows would land one row early here: "multiply" follows a divider.
        Check("W-b: CONTROL: the selected row sits after a divider (the shift is exercised)",
            op is not null && op.Rows.FindIndex(r => r.Selected) != op.SelectedIndex,
            "the raw-row index and the item index agree, so the shift is untested");

        var scale = PanelWire.ReadOptions(ArrowScale);
        // ⛔ IT SENDS THE VALUE, NEVER THE LABEL: "150%" would be refused.
        Eq("W-b: a pick sends the row's value, not its label",
            "150", Show(scale is null ? null : PanelWire.ChoiceCommit(3, scale.Items, "100")));
        Check("W-b: CONTROL: label and value differ on that row",
            scale is not null && scale.Items[3].Label != scale.Items[3].Value, "the arm above cannot tell them apart");
        // ⛔ Putting the control back to the core's value fires the same
        //    selection event a person's pick does; it must send NOTHING.
        Eq("W-b: re-selecting the value the core shows sends nothing",
            "(null)", Show(scale is null ? null : PanelWire.ChoiceCommit(scale.SelectedIndex, scale.Items, "100")));
        Eq("W-b: no item picked sends nothing",
            "(null)", Show(scale is null ? null : PanelWire.ChoiceCommit(-1, scale.Items, "100")));
        Eq("W-b: an index past the list sends nothing",
            "(null)", Show(scale is null ? null : PanelWire.ChoiceCommit(scale.Items.Count, scale.Items, "100")));

        var bullets = PanelWire.ReadOptions(Bullets);
        Eq("W-b: an icon_select item shows its glyph beside its label",
            "\u2022  Disc", bullets is null ? "(null)" : PanelWire.ChoiceText(bullets.Items[1]));
        Eq("W-b: a row with no glyph shows its label alone",
            "150%", scale is null ? "(null)" : PanelWire.ChoiceText(scale.Items[3]));
        // An EMPTY value is a value ("None"), and it is sent as one.
        Eq("W-b: the empty value is committable",
            "", Show(bullets is null ? null : PanelWire.ChoiceCommit(0, bullets.Items, "bullet-disc")));

        // NULL MEANS NO LIST, AND IS NOT AN EMPTY ONE.
        Eq("W-b: the core's null is no list", "(null)", PanelWire.ReadOptions("null") is null ? "(null)" : "list");
        Eq("W-b: an absent key is no list", "(null)", PanelWire.ReadOptions(null) is null ? "(null)" : "list");
        Eq("W-b: unreadable bytes are no list", "(null)", PanelWire.ReadOptions("{not json") is null ? "(null)" : "list");
        Eq("W-b: CONTROL: an empty array IS a list, of nothing",
            "0", (PanelWire.ReadOptions("[]")?.Rows.Count ?? -1).ToString());
        // An unknown kind, or an option missing a string, is COUNTED.
        var odd = PanelWire.ReadOptions("""
            [{"kind":"heading","label":"x"},{"kind":"option","label":"no value","selected":false},
             {"kind":"option","value":"ok","label":"OK","selected":false}]
            """);
        Eq("W-b: an unreadable row is refused and counted", "2", (odd?.Refused ?? -1).ToString());
        Eq("W-b: ...and the readable one is still offered", "ok", odd is null || odd.Items.Count != 1 ? "(wrong)" : odd.Items[0].Value);
        Eq("W-b: nothing marked is index -1, never 0", "-1", (odd?.SelectedIndex ?? 99).ToString());

        // A rebuild keys on the LIST and not the selection, which moves every tick.
        var moved = PanelWire.ReadOptions(OpMode.Replace("\"selected\":true", "\"selected\":false"));
        Eq("W-b: a moved selection keeps the signature", op?.Signature ?? "a", moved?.Signature ?? "b");
        var relabeled = PanelWire.ReadOptions(OpMode.Replace("\"Darken\"", "\"Darker\""));
        Check("W-b: a changed label changes the signature",
            relabeled is not null && op is not null && relabeled.Signature != op.Signature, "a relabel would not rebuild");

        // -- A POINTER POSITION IS FLOAT32 NOISE AROUND A WHOLE PIXEL (2026-10-11) --
        // WinRT's `Point` is two floats. With the canvas at a layout-rounded
        // physical origin that is not a whole DIP (122 px = 81.333... DIPs, the
        // toolbar column), `GetCurrentPoint(Canvas)` subtracts two inexact
        // floats, and a mouse on a whole pixel came back a hair off it: the E2E
        // drag landed x1=5.999992 for the spec's 6.0. The mechanism, rebuilt
        // on that drag's own release (canvas x 108 px, origin 122 px):
        float winDip = 230f / 1.5f, originDip = 122f / 1.5f;
        double raw = (double)(winDip - originDip) * 1.5;
        Check("snap: CONTROL -- the float32 route really is off the whole pixel", raw != 108.0, $"raw={raw:R}");
        Eq("snap: ...and the snap returns the whole pixel", "108", PointerWire.Snap(raw).ToString("R"));
        Eq("snap: just above a whole pixel snaps down", "54", PointerWire.Snap(54.00001).ToString("R"));
        Eq("snap: just below a whole pixel snaps up", "54", PointerWire.Snap(53.99999).ToString("R"));
        Eq("snap: a half pixel is a real position, kept", "54.5", PointerWire.Snap(54.5).ToString("R"));
        Eq("snap: a pen's sub-pixel position is kept", "54.25", PointerWire.Snap(54.25).ToString("R"));
        Eq("snap: just outside the window is kept", "54.002", PointerWire.Snap(54.002).ToString("R"));
        Eq("snap: a negative position (a drag off the canvas) snaps too", "-3", PointerWire.Snap(-3.000004).ToString("R"));
        // -- G11 STEP 3: THE CANVAS DOUBLE-CLICK (jas sections 756, 758) --------
        // WinUI raises DoubleTapped ON THE SECOND PRESS (measured on the Windows
        // box at 60 and 150 ms gaps), and the corpus's order is press, release,
        // press, release, double_click. So a DoubleTapped inside an open gesture
        // only marks the double, and the release that closes that gesture sends
        // it, after the release. A DoubleTapped with no gesture open (raised
        // after the release) sends it at once.
        {
            var g = new DoubleClickGate();
            Check("double: DoubleTapped inside a gesture sends nothing yet", !g.OnDoubleTapped(gestureOpen: true), "sent at the press");
            Check("double: ...the real release that closes it sends the double", g.TakeOnRelease(real: true), "not sent at the release");
            Check("double: ...once: the next release sends none", !g.TakeOnRelease(real: true), "sent twice");
        }
        {
            var g = new DoubleClickGate();
            Check("double: DoubleTapped after the release sends at once", g.OnDoubleTapped(gestureOpen: false), "held with no gesture to close");
            Check("double: ...and leaves nothing for the next release", !g.TakeOnRelease(real: true), "sent again at the next release");
        }
        {
            var g = new DoubleClickGate();
            g.OnDoubleTapped(gestureOpen: true);
            Check("double: a lost capture drops the pending double", !g.TakeOnRelease(real: false), "sent on a capture-lost release");
            Check("double: ...and it stays dropped", !g.TakeOnRelease(real: true), "a dropped double came back");
        }
        Check("double: a release with no DoubleTapped sends none", !new DoubleClickGate().TakeOnRelease(real: true), "a plain click sent a double");
        // -- STEP 3: THE TOOLBAR IS ON BY DEFAULT under `app` (2026-10-11) -----
        // `SB_TOOLBAR=0` is the one way off; any other value, or none, is on.
        // Off `app` the old refusal stands for a value that ASKS for it, and
        // `0` (asking for nothing) is never refused.
        Eq("toolbar: unset under app is ON (the default)", "on", PaneKnobs.Toolbar(null, true));
        Eq("toolbar: blank under app is unset, so ON", "on", PaneKnobs.Toolbar("  ", true));
        Eq("toolbar: 0 under app is OFF", "off", PaneKnobs.Toolbar("0", true));
        Eq("toolbar: 0 with whitespace under app is OFF", "off", PaneKnobs.Toolbar(" 0 ", true));
        Eq("toolbar: 1 under app is ON", "on", PaneKnobs.Toolbar("1", true));
        Eq("toolbar: unset off app is OFF, never refused", "off", PaneKnobs.Toolbar(null, false));
        Eq("toolbar: 0 off app is OFF, never refused", "off", PaneKnobs.Toolbar("0", false));
        Eq("toolbar: 1 off app is REFUSED by name, as before", "refused", PaneKnobs.Toolbar("1", false));
        // -- HIS NOTE 4a (2026-10-11, over VNC): "I can't see the menus" ----------
        // `menubar.yaml` writes mnemonics as `&File`; WinUI does not parse `&`, so
        // the in-window MenuBar showed `&File` literally. `MenuWire.Label` gives
        // the text to show and the access key, `&&` being a literal ampersand.
        static string ML(string? raw) { var (t, k) = MenuWire.Label(raw); return t + "|" + k; }
        Eq("menu: &File is File, key F", "File|F", ML("&File"));
        Eq("menu: &Open... is Open..., key O", "Open...|O", ML("&Open..."));
        Eq("menu: a mid-word marker, Save &As...", "Save As...|A", ML("Save &As..."));
        Eq("menu: && is a literal ampersand, and no key", "Fish & Chips|", ML("Fish && Chips"));
        Eq("menu: no marker, no key", "Plain|", ML("Plain"));
        Eq("menu: null is empty, never a throw", "|", ML(null));
        Eq("menu: a trailing & marks nothing and is kept", "Trail&|", ML("Trail&"));
        Eq("menu: only the FIRST marker is the key", "AB|A", ML("&A&B"));
        // Over the REAL spec: every `label:` in menubar.yaml, shown, carries no
        // `&` marker -- and the read found labels at all (an empty read passes
        // nothing, so it is counted).
        var mbDir = new DirectoryInfo(AppContext.BaseDirectory);
        while (mbDir is not null && !File.Exists(Path.Combine(mbDir.FullName, "workspace", "menubar.yaml"))) { mbDir = mbDir.Parent; }
        var mbLabels = mbDir is null ? new List<string>() : System.Text.RegularExpressions.Regex
            .Matches(File.ReadAllText(Path.Combine(mbDir.FullName, "workspace", "menubar.yaml")), "label:\\s*\"([^\"]*)\"")
            .Select(m => m.Groups[1].Value).ToList();
        Check("menu: the spec's menubar.yaml was read, with its labels", mbLabels.Count >= 40, $"read {mbLabels.Count} label(s)");
        var mbMarked = mbLabels.Where(l => System.Text.RegularExpressions.Regex.IsMatch(MenuWire.Label(l).Text, "&[^&\\s]")).ToList();
        Eq("menu: no shown menubar.yaml label keeps an & marker", "", string.Join(",", mbMarked));
        // -- MENU SHORTCUTS (the 10-30 sitting, finding 2: "the keyboard shortcuts
        // don't seem to work") ------------------------------------------------------
        // `ShortcutWire.Parse` gives a `shortcut:` string's virtual-key code and
        // modifiers, or null. Two ways the old parse went wrong: `=` and `-` named
        // no key (Zoom In / Zoom Out had no accelerator, UNPARSED since 09-09), and
        // a DIGIT parsed as a NUMBER through `Enum.TryParse<VirtualKey>`, so
        // "Ctrl+1" bound VirtualKey 1 (the left mouse button), never the 1 key.
        static string SK(string? s) => ShortcutWire.Parse(s) is { } c
            ? $"{c.Key:X2}{(c.Ctrl ? "+C" : "")}{(c.Shift ? "+S" : "")}{(c.Alt ? "+A" : "")}"
            : "(null)";
        Eq("shortcut: Ctrl+= is VK_OEM_PLUS (0xBB), the =/+ key", "BB+C", SK("Ctrl+="));
        Eq("shortcut: Ctrl+- is VK_OEM_MINUS (0xBD)", "BD+C", SK("Ctrl+-"));
        Eq("shortcut: Ctrl+1 is the 1 key (0x31), never VirtualKey 1 = LeftButton", "31+C", SK("Ctrl+1"));
        Eq("shortcut: Ctrl+0 is the 0 key (0x30), never VirtualKey 0 = None", "30+C", SK("Ctrl+0"));
        Eq("shortcut: Ctrl+Alt+2 keeps both modifiers", "32+C+A", SK("Ctrl+Alt+2"));
        Eq("shortcut: Ctrl+Shift+Z", "5A+C+S", SK("Ctrl+Shift+Z"));
        Eq("shortcut: a lowercase letter is its key", "41+C", SK("Ctrl+a"));
        Eq("shortcut: a named key, Delete", "2E", SK("Delete"));
        Eq("shortcut: a function key, F2 (VK_F2 = 0x71)", "71", SK("F2"));
        Eq("shortcut: an unknown key is refused, never guessed", "(null)", SK("Ctrl+§"));
        Eq("shortcut: a word that names no key is refused", "(null)", SK("Ctrl+Plus1"));
        Eq("shortcut: modifiers alone are refused", "(null)", SK("Ctrl+Shift"));
        Eq("shortcut: two keys are refused, not the last one kept", "(null)", SK("Ctrl+A+B"));
        Eq("shortcut: null is null, never a throw", "(null)", SK(null));
        // The =/- keys are the KEY HANDLER's, never an accelerator: a
        // KeyboardAccelerator on VK_OEM_PLUS or VK_OEM_MINUS left the View menu
        // opening with ZERO items (measured 10-30, both ways). `ChordChar` is the
        // character OnKeyDown sends the engine for such a key; null for the rest.
        static string CC(int vk) => ShortcutWire.ChordChar(vk) is { } c ? ((char)c).ToString() : "(null)";
        Eq("chord char: VK_OEM_PLUS sends '='", "=", CC(0xBB));
        Eq("chord char: VK_OEM_MINUS sends '-'", "-", CC(0xBD));
        Eq("chord char: a letter is not the handler's (its accelerator stays)", "(null)", CC(0x41));
        Eq("chord char: a digit is the handler's, for a text being typed takes it", "1", CC(0x31));
        // Over the REAL spec: every `shortcut:` menubar.yaml shows parses, and the
        // read found them at all.
        var mbShortcuts = mbDir is null ? new List<string>() : System.Text.RegularExpressions.Regex
            .Matches(File.ReadAllText(Path.Combine(mbDir.FullName, "workspace", "menubar.yaml")), "shortcut:\\s*\"([^\"]+)\"")
            .Select(m => m.Groups[1].Value).ToList();
        Check("shortcut: the spec's menubar.yaml shortcuts were read", mbShortcuts.Count >= 20, $"read {mbShortcuts.Count}");
        Eq("shortcut: every menubar.yaml shortcut parses (none UNPARSED)", "",
            string.Join(",", mbShortcuts.Where(s => ShortcutWire.Parse(s) is null)));
        // -- SB_TOOL BY NAME (2026-10-11): an input script names its tool
        // (`"tool": "rect"`); the shell resolves it against the CORE's own list
        // (`jas_tool_name`), so no list is copied here. An index still works.
        var tools = new[] { "selection", "partial_selection", "rect", "ellipse" };
        Eq("tool: a name is its index in the core's list", "2", ToolKnob.Resolve("rect", tools).ToString());
        Eq("tool: an index below the count is itself", "1", ToolKnob.Resolve("1", tools).ToString());
        Eq("tool: whitespace around a name is trimmed", "3", ToolKnob.Resolve(" ellipse ", tools).ToString());
        Eq("tool: an unknown name is refused (-1), never selection", "-1", ToolKnob.Resolve("rectangle", tools).ToString());
        Eq("tool: an index past the count is refused", "-1", ToolKnob.Resolve("4", tools).ToString());
        Eq("tool: names compare ordinally, so Rect is not rect", "-1", ToolKnob.Resolve("Rect", tools).ToString());
        Eq("tool: a negative number is refused", "-1", ToolKnob.Resolve("-1", tools).ToString());

        // -- THE GRADIENT TILE (jas 917: the preset strip's leaves, #969/#970) ------
        // `bind.gradient` is one library gradient as JSON; the tile draws its
        // stops as a ramp, linear at its angle (0 = left to right, 90 = bottom to
        // top, as the web's `90 - angle` CSS reads it) or radial.
        var tileBw = """{"_index":0,"angle":0,"aspect_ratio":100,"dither":false,"method":"classic","name":"Black to White","stops":[{"color":"#000000","location":0,"midpoint_to_next":50,"opacity":100},{"color":"#ffffff","location":100,"midpoint_to_next":50,"opacity":40}],"type":"linear"}""";
        var tile = GradientTileWire.Read(tileBw);
        Eq("tile: a library gradient reads its type, angle and stops", "linear|0|#000000@0/100,#ffffff@100/40",
            tile is null ? "(null)" : $"{tile.Value.Type}|{tile.Value.Angle}|{string.Join(",", tile.Value.Stops.Select(st => $"{st.Color}@{st.Location}/{st.Opacity}"))}");
        Eq("tile: radial is read as radial", "radial",
            GradientTileWire.Read("""{"type":"radial","stops":[{"color":"#000000","location":0},{"color":"#ffffff","location":100}]}""")?.Type ?? "(null)");
        Eq("tile: no type is linear, no angle is 0", "linear|0",
            GradientTileWire.Read("""{"stops":[{"color":"#000000","location":0},{"color":"#ffffff","location":100}]}""") is { } t0 ? $"{t0.Type}|{t0.Angle}" : "(null)");
        Eq("tile: fewer than two stops, bad stops, no stops, not JSON, null: no ramp (the muted tile)", "(null)|(null)|(null)|(null)|(null)",
            string.Join("|", new[] {
                """{"stops":[{"color":"#000000","location":0}]}""",
                """{"stops":[{"color":"#000000","location":0},{"color":"#ffffff","location":140}]}""",
                """{"type":"linear"}""", "{x", null }
                .Select(j => GradientTileWire.Read(j) is null ? "(null)" : "read")));
        static string Ends(double a, double w = 32, double h = 24) { var e = GradientTileWire.Ends(a, w, h); return FormattableString.Invariant($"{e.Sx:0.###},{e.Sy:0.###}>{e.Ex:0.###},{e.Ey:0.###}"); }
        Eq("tile: angle 0 runs left to right", "0,0.5>1,0.5", Ends(0));
        Eq("tile: angle 90 runs bottom to top", "0.5,1>0.5,0", Ends(90));
        Eq("tile: angle 180 runs right to left", "1,0.5>0,0.5", Ends(180));
        Eq("tile: angle -90 runs top to bottom", "0.5,0>0.5,1", Ends(-90));
        // jas's nit (11-18): CSS runs the line corner to corner, length
        // |W cos a| + |H sin a|, so an off-axis ramp spans the whole tile.
        Eq("tile: 45 degrees on a square runs corner to corner", "0,1>1,0", Ends(45, 24, 24));
        { var e45 = GradientTileWire.Ends(45, 32, 24);
          Eq("tile: 45 degrees on a 32x24 tile ends on the corners' perpendiculars", "0.0625,1.0833>0.9375,-0.0833",
             FormattableString.Invariant($"{e45.Sx:0.0000},{e45.Sy:0.0000}>{e45.Ex:0.0000},{e45.Ey:0.0000}")); }

        // -- THE PANEL MENU (the owner's note 3, 2026-10-12) ----------------------
        // `jas_panel_menu` rows, read as the shell draws them. The shell evaluates
        // nothing: label, enabled and checked are the core's.
        var pmJson = "[{\"index\":0,\"kind\":\"item\",\"label\":\"Grayscale\",\"action\":\"set_color_panel_mode\",\"enabled\":true,\"checked\":false},"
                   + "{\"index\":1,\"kind\":\"item\",\"label\":\"HSB\",\"action\":\"set_color_panel_mode\",\"enabled\":true,\"checked\":true},"
                   + "{\"index\":2,\"kind\":\"separator\"},"
                   + "{\"index\":3,\"kind\":\"item\",\"label\":\"Create New Swatch...\",\"action\":null,\"enabled\":false,\"checked\":null},"
                   + "{\"index\":4,\"kind\":\"unknown\"}]";
        var pm = PanelMenuWire.Parse(pmJson);
        Eq("panel menu: one row per node, in order", "0,1,2,3,4", string.Join(",", pm.Select(r => r.Index)));
        Eq("panel menu: kinds are read, an unknown one kept as unknown", "item,item,separator,item,unknown", string.Join(",", pm.Select(r => r.Kind)));
        Eq("panel menu: a checkable row carries its state", "False,True", $"{pm[0].Checked},{pm[1].Checked}");
        Check("panel menu: a non-checkable row has no check state (null, not false)", pm[3].Checked is null, $"{pm[3].Checked}");
        Check("panel menu: enabled is the core's", pm[1].Enabled && !pm[3].Enabled, $"{pm[1].Enabled},{pm[3].Enabled}");
        Eq("panel menu: a null action reads empty", "", pm[3].Action);
        Check("panel menu: empty or unreadable is an empty menu, never a throw", PanelMenuWire.Parse("").Count == 0 && PanelMenuWire.Parse("{x").Count == 0, "threw or read rows");
        // SB_PANEL_MENU_SYNTH=<group key>:<index>.
        static string PK(string? k) { var r = PanelMenuWire.SynthKnob(k); return r is null ? "refused" : $"{r.Value.Group}|{r.Value.Index}"; }
        Eq("panel menu knob: group and index", "dock1|0", PK("dock1:0"));
        Eq("panel menu knob: whitespace trimmed", "dock3|12", PK(" dock3 : 12 "));
        Eq("panel menu knob: no index is refused", "refused", PK("dock1"));
        Eq("panel menu knob: a negative or non-number index is refused", "refused,refused", PK("dock1:-1") + "," + PK("dock1:x"));
        Eq("panel menu knob: unset is refused (the caller reads it as not asked)", "refused", PK(null));

        // -- ROW 257 D4: A LAYERS ROW'S CONTEXT MENU (jas_panel_row_menu) -----------
        // The fixture is the ENGINE's export for the default document's layer row
        // (ffi.rs `the_layer_row_menu_export_is_the_shells_fixture` pins it), so
        // this reads real bytes, never a hand-typed reading of the header.
        var rmDir = new DirectoryInfo(AppContext.BaseDirectory);
        while (rmDir is not null && !File.Exists(Path.Combine(rmDir.FullName, "test_fixtures", "panel_row_menu", "layers_layer_row.json"))) { rmDir = rmDir.Parent; }
        var rmJson = rmDir is null ? "" : File.ReadAllText(Path.Combine(rmDir.FullName, "test_fixtures", "panel_row_menu", "layers_layer_row.json"));
        var rm = RowMenuWire.Parse(rmJson);
        Check("row menu: the engine's fixture was found and read", rm.Count == 8, $"{rm.Count} entries (dir {(rmDir?.FullName ?? "NOT FOUND")})");
        Eq("row menu: entries keep the export's declared indices, in order", "0,1,2,3,4,5,6,7", string.Join(",", rm.Select(r => r.Index)));
        Eq("row menu: the separators are where the export put them", "3,5", string.Join(",", rm.Where(r => r.Separator).Select(r => r.Index)));
        Eq("row menu: labels are the export's", "Options for Layer...|Duplicate|Delete Selection",
            string.Join("|", rm.Where(r => !r.Separator).Take(3).Select(r => r.Label)));
        Eq("row menu: enabled is the engine's (Flatten and Collect are off on this row)", "6,7",
            string.Join(",", rm.Where(r => !r.Separator && !r.Enabled).Select(r => r.Index)));
        Eq("row menu: an item's action is read", "duplicate_layer_selection", rm[1].Action);
        Check("row menu: empty or unreadable is an empty menu, never a throw",
              RowMenuWire.Parse("").Count == 0 && RowMenuWire.Parse("{x").Count == 0 && RowMenuWire.Parse("{}").Count == 0, "threw or read entries");
        // The pick: the index crosses as a JSON NUMBER (the engine reads it with
        // as_u64, so a string "1" is refused MissingValue), with the row's path.
        Eq("row menu pick: {widget, event, value as a number, path}",
            "{\"widget\":\"context_menu\",\"event\":\"context_menu\",\"value\":1,\"alt\":false,\"shift\":false,\"ctrl\":false,\"meta\":false,\"path\":[3,1]}",
            System.Text.Encoding.UTF8.GetString(RowMenuWire.PickJson(1, "[3,1]") ?? Array.Empty<byte>()));
        Check("row menu pick: no path, a bad path or a negative index sends nothing",
              RowMenuWire.PickJson(1, null) is null && RowMenuWire.PickJson(1, "x") is null && RowMenuWire.PickJson(-1, "[3,1]") is null, "a pick was built");

        // -- ROW 8 (jas §915/§916): AN items_from ITEM'S ROWS, THE POPUP, THE WRITES --
        // A plan row may carry `rows` (a dynamic submenu) and `id`; no `rows` key
        // is a plain item, and `rows: []` is an EMPTY submenu, not a plain item.
        var libJson = "[{\"index\":0,\"kind\":\"item\",\"id\":\"bp_menu_open_library\",\"label\":\"Open Brush Library\",\"action\":null,\"enabled\":true,\"checked\":null,"
                    + "\"rows\":[{\"index\":0,\"label\":\"Default Brushes\",\"action\":\"toggle_brush_library_open\",\"enabled\":true,\"checked\":true},"
                    + "{\"index\":1,\"label\":\"Other\",\"action\":\"toggle_brush_library_open\",\"enabled\":false,\"checked\":null}]},"
                    + "{\"index\":1,\"kind\":\"item\",\"id\":null,\"label\":\"Save Brush Library\",\"action\":\"save_brush_library\",\"enabled\":true,\"checked\":null},"
                    + "{\"index\":2,\"kind\":\"item\",\"label\":\"Open Gradient Library\",\"action\":null,\"enabled\":true,\"checked\":null,\"rows\":[]}]";
        var lib = PanelMenuWire.Parse(libJson);
        Eq("row 8: an items_from item's rows are read, in order", "Default Brushes,Other", string.Join(",", lib[0].Rows?.Select(r => r.Label) ?? new[] { "(null)" }));
        Eq("row 8: a submenu row carries its own index, enabled and check state", "0:True:True,1:False:(null)",
            string.Join(",", lib[0].Rows?.Select(r => $"{r.Index}:{r.Enabled}:{r.Checked?.ToString() ?? "(null)"}") ?? new[] { "(null)" }));
        Check("row 8: no rows key is a plain item (null, not empty)", lib[1].Rows is null, $"{lib[1].Rows?.Count}");
        Check("row 8: rows [] is an EMPTY submenu (not null)", lib[2].Rows is { Count: 0 }, $"{lib[2].Rows?.Count.ToString() ?? "null"}");
        Eq("row 8: the plan row's id is read; null or absent reads empty", "bp_menu_open_library||", $"{lib[0].Id}|{lib[1].Id}|{lib[2].Id}");
        Eq("row 8: the row an act reply's menu names is found by id", "0", PanelMenuWire.ById(lib, "bp_menu_open_library")?.Index.ToString() ?? "(null)");
        Eq("row 8: an id no row carries finds nothing (never row 0)", "(null),(null)",
            (PanelMenuWire.ById(lib, "bp_menu_nope")?.Index.ToString() ?? "(null)") + "," + (PanelMenuWire.ById(lib, "")?.Index.ToString() ?? "(null)"));
        Eq("row 8: a plain menu click is {panel, menu_index}", "{\"panel\":\"brushes_panel_content\",\"menu_index\":1}", PanelMenuWire.RunJson("brushes_panel_content", 1, -1));
        Eq("row 8: a submenu row click adds row", "{\"panel\":\"brushes_panel_content\",\"menu_index\":0,\"row\":1}", PanelMenuWire.RunJson("brushes_panel_content", 0, 1));
        Eq("row 8: an act reply's menu is read", "bp_menu_open_library",
            ActWire.Menu("""{"changed":[],"doc_changed":false,"menu":"bp_menu_open_library","writes":[]}""") ?? "(null)");
        Eq("row 8: menu null, absent, a non-string or unreadable is no popup", "(null)|(null)|(null)|(null)",
            (ActWire.Menu("""{"menu":null}""") ?? "(null)") + "|" + (ActWire.Menu("""{"changed":[]}""") ?? "(null)") + "|"
            + (ActWire.Menu("""{"menu":3}""") ?? "(null)") + "|" + (ActWire.Menu("{x") ?? "(null)"));
        var writesReply = """{"changed":[],"writes":[{"kind":"brush_library","slug":"my_set","manifest":{"name":"My Set","brushes":[]}},"""
                        + """{"kind":"swatch_library","slug":"warm2","manifest":{"name":"Warm"}},{"kind":"gradient_library","slug":"g","manifest":{"name":"G"}},"""
                        + """{"kind":"brush_library","slug":"../evil","manifest":{}},{"kind":"brush_library","slug":"Caps","manifest":{}},"""
                        + """{"kind":"brush_library","slug":"","manifest":{}},{"kind":"font_library","slug":"x","manifest":{}},"""
                        + """{"kind":"swatch_library","slug":"nomanifest"}]}""";
        var writes = ActWire.Writes(writesReply);
        Eq("row 8: every write is read, in order", "8", writes.Count.ToString());
        Eq("row 8: a write's path is the kind's, under the root",
            "brushes/my_set/library.json|swatches/warm2.json|gradients/g.json",
            string.Join("|", writes.Take(3).Select(w => LibraryWrite.RelativePath(w.Kind, w.Slug) ?? "(refused)")));
        Eq("row 8: a slug outside [a-z0-9_]+ and an unknown kind are refused",
            "(refused)|(refused)|(refused)|(refused)",
            string.Join("|", writes.Skip(3).Take(4).Select(w => LibraryWrite.RelativePath(w.Kind, w.Slug) ?? "(refused)")));
        Check("row 8: the manifest is the whole library JSON, verbatim", writes[0].Manifest is { } m0 && m0.Contains("\"name\":\"My Set\"") && m0.Contains("\"brushes\":[]"), writes[0].Manifest ?? "(null)");
        Check("row 8: a write with no manifest carries none (the caller refuses it)", writes[7].Manifest is null, writes[7].Manifest ?? "(null)");
        Eq("row 8: no writes key, [] or unreadable is no write", "0,0,0",
            $"{ActWire.Writes("""{"changed":[]}""").Count},{ActWire.Writes("""{"writes":[]}""").Count},{ActWire.Writes("{x").Count}");

        // The reply's changed rows against the plan read after the click. #360's
        // plan PRUNES a hidden node's rows and lists the node in `hidden`, so a
        // changed row under a hidden path is not drawn and cannot disagree: it is
        // counted as hidden, never as a mismatch. Measured live 2026-10-12: Color's
        // hex commit read delta-mismatch=12, all 12 under the hidden mode groups.
        static string DH(string reply, string plan) { var d = PanelWire.CheckDelta(reply, plan, "p"); return $"{d.Mismatch}|{d.Hidden}"; }
        const string dhRow = "{\"panel\":\"p\",\"path\":[1,1,2,1,1],\"key\":\"bind.value\",\"value\":\"0\"}";
        static string DhPlan(string hidden) => "{\"chrome\":[],\"containers\":[],\"withheld\":[],\"hidden\":" + hidden
            + ",\"leaves\":[{\"path\":[2,1],\"values\":{\"bind.value\":\"ff0000\"}}]}";
        Eq("delta: a changed row under a HIDDEN path is hidden, not a mismatch",
            "0|1", DH("{\"changed\":[" + dhRow + "]}", DhPlan("[[1,1,2]]")));
        Eq("delta: CONTROL -- the same row with nothing hidden is a mismatch",
            "1|0", DH("{\"changed\":[" + dhRow + "]}", DhPlan("[]")));
        Eq("delta: CONTROL -- the hidden test is by PATH PREFIX, not text: [1,1,20] does not hide [1,1,2,...]",
            "1|0", DH("{\"changed\":[" + dhRow + "]}", DhPlan("[[1,1,20]]")));
        Eq("delta: a drawn row that agrees is 0; one that disagrees is a mismatch",
            "0|0,1|0",
            DH("{\"changed\":[{\"panel\":\"p\",\"path\":[2,1],\"key\":\"bind.value\",\"value\":\"ff0000\"}]}", DhPlan("[]")) + ","
            + DH("{\"changed\":[{\"panel\":\"p\",\"path\":[2,1],\"key\":\"bind.value\",\"value\":\"00ff00\"}]}", DhPlan("[]")));
        Eq("delta: another panel's row is not this plan's to check",
            "0|0", DH("{\"changed\":[{\"panel\":\"q\",\"path\":[9],\"key\":\"k\",\"value\":\"v\"}]}", DhPlan("[]")));
        Eq("delta: a plan with no `hidden` key (older core) hides nothing",
            "1|0", DH("{\"changed\":[" + dhRow + "]}", "{\"chrome\":[],\"containers\":[],\"withheld\":[],\"leaves\":[]}"));
        Check("delta: unreadable is named, never 0",
            PanelWire.CheckDelta("{x", "{}", "p").Mismatch.StartsWith("UNREADABLE("), PanelWire.CheckDelta("{x", "{}", "p").Mismatch);

        // FORK A (#384): a `slider` is an input kind. The plan's `numbers` channel
        // carries the node's literal min/max/step; the shell draws a track from
        // them and commits the dragged number as TEXT at release. ⛔ THE ENGINE
        // PARSES, CLAMPS AND SNAPS (`widget_commit::parse_commit`); the shell
        // must not, so nothing here rounds, clamps or snaps a dragged value.
        static string Track(string? json) => PanelWire.ReadSliderTrack(json) is { } t
            ? $"{t.Min.ToString(System.Globalization.CultureInfo.InvariantCulture)}..{t.Max.ToString(System.Globalization.CultureInfo.InvariantCulture)}"
              + $"/{(t.Step is { } st ? st.ToString(System.Globalization.CultureInfo.InvariantCulture) : "-")}"
            : "(null)";
        Eq("slider: a track is the plan's min..max/step", "0..359/1", Track("{\"min\":0,\"max\":359,\"step\":1}"));
        Eq("slider: a step is optional (the engine snaps, the track only draws)", "0..100/-", Track("{\"min\":0,\"max\":100}"));
        Eq("slider: fractional numbers survive", "-1.5..2.25/0.25", Track("{\"min\":-1.5,\"max\":2.25,\"step\":0.25}"));
        Eq("slider: no `numbers` (an older core) is no track -- a counted placeholder, never a guessed 0..100",
            "(null)", Track(null));
        Eq("slider: a missing max is no track", "(null)", Track("{\"min\":0}"));
        Eq("slider: min >= max is no track", "(null)", Track("{\"min\":5,\"max\":5}"));
        Eq("slider: a non-number bound is no track", "(null)", Track("{\"min\":\"0\",\"max\":100}"));
        Eq("slider: a non-positive step is dropped, not used", "0..100/-", Track("{\"min\":0,\"max\":100,\"step\":0}"));
        Eq("slider: unreadable numbers are no track, never a throw", "(null)", Track("{x"));

        static string Pos(string? v) => PanelWire.SliderPosition(v) is { } d
            ? d.ToString(System.Globalization.CultureInfo.InvariantCulture) : "(null)";
        Eq("slider: the core's value places the thumb", "212", Pos("212"));
        Eq("slider: the value is read invariantly (a '.' decimal on any culture)", "33.5", Pos("33.5"));
        Eq("slider: an empty or absent value places nothing", "(null)|(null)", Pos("") + "|" + Pos(null));
        Eq("slider: a non-number value places nothing", "(null)", Pos("abc"));

        Eq("slider: a release commits the dragged number as invariant text", "212.4", Show(PanelWire.SliderCommit(212.4, "100")));
        Eq("slider: a whole number commits without a decimal", "50", Show(PanelWire.SliderCommit(50.0, "40")));
        Eq("slider: the shell does NOT snap or clamp -- 359.7 on a 0..359 step-1 track is sent as dragged",
            "359.7", Show(PanelWire.SliderCommit(359.7, "359")));
        Eq("slider: a release where the core's value already is sends nothing", "(null)", Show(PanelWire.SliderCommit(50.0, "50")));
        Eq("slider: CONTROL -- equality is numeric, not textual (\"50.0\" is 50)", "(null)", Show(PanelWire.SliderCommit(50.0, "50.0")));
        Eq("slider: a release over no readable core value commits", "7", Show(PanelWire.SliderCommit(7.0, null)));
        Eq("slider: a value within 1e-5 of 0 commits fixed-point, never an exponent", "0.0000025", Show(PanelWire.SliderCommit(0.0000025, "0")));
        Eq("slider: a value below the 17th decimal commits as 0, still in the grammar", "0", Show(PanelWire.SliderCommit(1e-20, "1")));

        // -- CONTROLS BELOW THEIR TEMPLATE'S HEIGHT (the 10-30 sitting, findings
        // 14 and 15) ---------------------------------------------------------------
        // WinUI's Slider stacks a 14-DIP margin, an 18-DIP thumb and a 14-DIP
        // margin (46 DIP); in Swatch Options' 12-DIP rows the track was clipped
        // and only the thumb's top showed. `SliderFit` gives the thumb that fits,
        // centred by equal margins, or null when the plan's height already fits.
        static string SF(double h) => PanelWire.SliderFit(h) is { } f
            ? FormattableString.Invariant($"{f.Thumb:0.##}/{f.Inner:0.##}/{f.Margin:0.##}") : "(null)";
        Eq("slider fit: a 12-DIP row gets a 10-DIP thumb, centred by 1-DIP margins", "10/6.67/1", SF(12));
        Eq("slider fit: 20 DIP gets an 18-DIP thumb (never larger than WinUI's)", "18/12/1", SF(20));
        Eq("slider fit: 30 DIP keeps the 18-DIP thumb, centred by 6-DIP margins", "18/12/6", SF(30));
        Eq("slider fit: an 8-DIP row gets the 6-DIP thumb it has room for", "6/4/1", SF(8));
        // No floor and no clamp (check_shell_interaction_path, F-6): a row with
        // no room for a thumb between its 1-DIP edges is REFUSED, never drawn
        // with a thumb it cannot hold.
        Eq("slider fit: a row with no room for a thumb is refused, never floored", "(null)", SF(2));
        Eq("slider fit: a 20.5-DIP row holds the template's 18-DIP thumb, centred by 1.25-DIP margins", "18/12/1.25", SF(20.5));
        Eq("slider fit: just under that, the thumb is the room the row has", "17.5/11.67/1", SF(19.5));
        Eq("slider fit: the template's own 46 DIP needs nothing", "(null)", SF(46));
        Eq("slider fit: taller than the template needs nothing", "(null)", SF(120));
        Eq("slider fit: no height is no fit, never a throw", "(null)", SF(0));
        Check("slider fit: margins + thumb fill the planned height exactly (12, 20, 30)",
            new[] { 12.0, 20.0, 30.0 }.All(h => PanelWire.SliderFit(h) is { } f && Math.Abs(2 * f.Margin + f.Thumb - h) < 1e-9), "");
        // WinUI's RadioButton draws its 20-DIP circle centred in a FIXED 32-DIP row
        // (no theme resource sizes it), so the color picker's short rows showed
        // half circles. `RadioScale` maps the natural 32 DIP onto the plan's height.
        static string RS(double h) => PanelWire.RadioScale(h) is { } s ? FormattableString.Invariant($"{s:0.###}") : "(null)";
        Eq("radio scale: a 16-DIP row draws the radio at half size", "0.5", RS(16));
        Eq("radio scale: a 20-DIP row", "0.625", RS(20));
        Eq("radio scale: the template's 32 DIP needs no scale", "(null)", RS(32));
        Eq("radio scale: taller needs none", "(null)", RS(40));
        Eq("radio scale: no height is no scale, never a throw", "(null)", RS(0));

        // FORK B2 (#394): the colour bar sends its POINT, u = x / width and
        // v = y / height from its own top-left, as invariant text with no space.
        // The engine maps and clamps; the shell does neither.
        Eq("color_bar: a point is u,v over the bar's own size", "0.25,0.5", Show(PanelWire.ColorBarPoint(30, 12, 120, 24)));
        Eq("color_bar: the corners are 0 and 1", "0,0|1,1", Show(PanelWire.ColorBarPoint(0, 0, 120, 24)) + "|" + Show(PanelWire.ColorBarPoint(120, 24, 120, 24)));
        Eq("color_bar: the shell does NOT clamp -- a captured pointer past the edge is sent as given",
            "-0.1,1.5", Show(PanelWire.ColorBarPoint(-12, 36, 120, 24)));
        Eq("color_bar: fractions are sent fixed-point, to 15 significant digits", "0.333333333333333,0.125", Show(PanelWire.ColorBarPoint(40, 3, 120, 24)));
        // The contract's number grammar has no exponent, and .NET's round-trip
        // text writes one below 1e-5: a press a hair from an edge must not be refused.
        Eq("color_bar: a tiny u is fixed-point, never an exponent", "0.00000166666666667,0.5", Show(PanelWire.ColorBarPoint(0.0005, 150, 300, 300)));
        Eq("color_bar: a tiny v is fixed-point, never an exponent", "0.5,0.00000166666666667", Show(PanelWire.ColorBarPoint(150, 0.0005, 300, 300)));
        Eq("color_bar: an unsized bar names no point", "(null)|(null)", Show(PanelWire.ColorBarPoint(1, 1, 0, 24)) + "|" + Show(PanelWire.ColorBarPoint(1, 1, 120, double.NaN)));
        Eq("color_bar: a non-finite pointer names no point", "(null)", Show(PanelWire.ColorBarPoint(double.PositiveInfinity, 1, 120, 24)));
        Eq("color_bar: a held move to a new point sends a change", "0.5,0.5", Show(PanelWire.ColorBarChange("0.5,0.5", "0.25,0.5")));
        Eq("color_bar: the first change after the press sends", "0.5,0.5", Show(PanelWire.ColorBarChange("0.5,0.5", null)));
        Eq("color_bar: a move that names the same point sends nothing", "(null)", Show(PanelWire.ColorBarChange("0.5,0.5", "0.5,0.5")));
        Eq("color_bar: no point, no change", "(null)", Show(PanelWire.ColorBarChange(null, "0.5,0.5")));
        // Finding 13, step 4: the Color Picker's strip (`color_hue_bar`) sends
        // ONE number, v (its pick never reads a u; WIDGET_EVENTS.md); the field
        // (`color_gradient`) and the colour bar send the point u,v.
        Eq("picker point: the strip sends v alone", "0.25", Show(PanelWire.PickerPoint("color_hue_bar", 10, 45, 32, 180)));
        Eq("picker point: the strip's v ignores x entirely", "0.25", Show(PanelWire.PickerPoint("color_hue_bar", 999, 45, 32, 180)));
        Eq("picker point: the field sends u,v", "0.5,0.25", Show(PanelWire.PickerPoint("color_gradient", 90, 45, 180, 180)));
        Eq("picker point: the colour bar sends u,v as before", "0.25,0.5", Show(PanelWire.PickerPoint("color_bar", 30, 12, 120, 24)));
        Eq("picker point: an unsized strip names no point", "(null)", Show(PanelWire.PickerPoint("color_hue_bar", 1, 1, 32, 0)));
        Eq("picker point: a non-finite pointer on the strip names no point", "(null)", Show(PanelWire.PickerPoint("color_hue_bar", 1, double.NaN, 32, 180)));
        Eq("picker point: a tiny v is fixed-point, never an exponent", "0.00000277777777778", Show(PanelWire.PickerPoint("color_hue_bar", 0, 0.0005, 32, 180)));
        // §252 (#399): the bar's picture is `display.picture`, a BMP data URI. The
        // shell decodes it and draws it; anything else draws no picture.
        static string Hex(byte[]? b) => b is null ? "(null)" : Convert.ToHexString(b);
        Eq("color_bar picture: a BMP data URI decodes to its bytes", "424D0102", Hex(PanelWire.PictureBytes("data:image/bmp;base64,Qk0BAg==")));
        Eq("color_bar picture: no picture, no bytes", "(null)|(null)", Hex(PanelWire.PictureBytes(null)) + "|" + Hex(PanelWire.PictureBytes("")));
        Eq("color_bar picture: another media type is refused", "(null)", Hex(PanelWire.PictureBytes("data:image/png;base64,Qk0BAg==")));
        Eq("color_bar picture: a URI that is not base64 is refused", "(null)", Hex(PanelWire.PictureBytes("data:image/bmp,Qk0BAg==")));
        Eq("color_bar picture: malformed base64 is refused", "(null)", Hex(PanelWire.PictureBytes("data:image/bmp;base64,Qk0*Ag==")));
        // §255 (#403): the canvas pane's document tabs. A tab row is a CHROME
        // container carrying `bind.active`; its id is withheld, so it is read by
        // path. The D2D surface starts where the plan puts `drawing_surface`.
        const string canvasPlan = """
            {"chrome":[
              {"path":[0],"type":"container","id":"canvas_tab_bar","rect":{"x":0,"y":0,"w":1600,"h":24},"values":{"bind.visible":"true"},"static":{},"display":{}},
              {"path":[0,0],"type":"container","id":"","rect":{"x":0,"y":0,"w":128,"h":24},"values":{"bind.active":"true"},"static":{},"display":{}},
              {"path":[0,1],"type":"container","id":"","rect":{"x":128,"y":0,"w":128,"h":24},"values":{"bind.active":"false"},"static":{},"display":{}},
              {"path":[1],"type":"container","id":"drawing_surface","rect":{"x":0,"y":24,"w":1600,"h":876},"values":{},"static":{},"display":{}},
              {"path":[1,0],"type":"container","id":"","rect":{"x":0,"y":30,"w":50,"h":20},"values":{"bind.active":"true"},"static":{},"display":{}}],
             "leaves":[],"containers":[],"hidden":[[1,0]]}
            """;
        static string Boxes(List<PanelWire.ActiveBox>? bs) => bs is null ? "(null)"
            : string.Join(" ", bs.Select(b => $"{b.Path}@{b.X},{b.Y},{b.W}x{b.H}:{(b.Active ? "on" : "off")}"));
        Eq("canvas tabs: each chrome row carrying bind.active is a box, in plan order, a hidden one skipped",
            "[0,0]@0,0,128x24:on [0,1]@128,0,128x24:off", Boxes(PanelWire.ActiveBoxes(canvasPlan)));
        Eq("canvas tabs: a plan with no active rows has no boxes", "",
            Boxes(PanelWire.ActiveBoxes("""{"chrome":[{"path":[0],"type":"container","id":"x","rect":{"x":0,"y":0,"w":9,"h":9},"values":{},"static":{},"display":{}}],"hidden":[]}""")));
        Eq("canvas tabs: an unparseable plan has no boxes", "(null)", Boxes(PanelWire.ActiveBoxes("{")));
        // §260: the certificate's reading of the tab strip -- each tab's path,
        // whether it is active, and its label (the text leaf under it) -- so a
        // regression in the tab's name or its active state fails `tree`.
        const string tabPlan = """
            {"chrome":[
              {"path":[0],"type":"container","id":"canvas_tab_bar","rect":{"x":0,"y":0,"w":1600,"h":24},"values":{"bind.visible":"true"},"static":{},"display":{}},
              {"path":[0,0],"type":"container","id":"","rect":{"x":0,"y":0,"w":128,"h":24},"values":{"bind.active":"true"},"static":{},"display":{}},
              {"path":[0,1],"type":"container","id":"","rect":{"x":128,"y":0,"w":128,"h":24},"values":{"bind.active":"false"},"static":{},"display":{}},
              {"path":[1,0],"type":"container","id":"","rect":{"x":0,"y":30,"w":50,"h":20},"values":{"bind.active":"true"},"static":{},"display":{}}],
             "leaves":[
              {"path":[0,0,0],"type":"text","id":"","rect":{"x":8,"y":2,"w":80,"h":20},"values":{"content":"tabréct.svg"},"static":{},"display":{}},
              {"path":[0,0,1],"type":"icon_button","id":"","rect":{"x":100,"y":4,"w":12,"h":12},"values":{},"static":{"icon":"close"},"display":{}},
              {"path":[0,1,0],"type":"text","id":"","rect":{"x":136,"y":2,"w":80,"h":20},"values":{},"static":{"content":"Untitled-2"},"display":{}},
              {"path":[1,0,0],"type":"text","id":"","rect":{"x":0,"y":30,"w":50,"h":20},"values":{"content":"hidden"},"static":{},"display":{}}],
             "containers":[],"hidden":[[1,0]]}
            """;
        Eq("canvas tab reading: each tab's path, active state and label, in plan order, a hidden one skipped",
            "[0,0]=on:\"tabréct.svg\" [0,1]=off:\"Untitled-2\"", Show(PanelWire.TabReading(tabPlan)));
        Eq("canvas tab reading: a mutant label reads differently",
            "False", (PanelWire.TabReading(tabPlan) == PanelWire.TabReading(tabPlan.Replace("tabréct.svg", "tabrect.svg"))).ToString());
        Eq("canvas tab reading: a mutant active state reads differently",
            "False", (PanelWire.TabReading(tabPlan) == PanelWire.TabReading(tabPlan.Replace("\"bind.active\":\"false\"", "\"bind.active\":\"true\""))).ToString());
        Eq("canvas tab reading: a tab without a text leaf reads an empty label", "[0,0]=on:\"\" [0,1]=off:\"\"",
            Show(PanelWire.TabReading(canvasPlan)));
        Eq("canvas tab reading: a plan with no tabs reads empty, an unparseable one null", "|(null)",
            Show(PanelWire.TabReading("""{"chrome":[],"leaves":[],"hidden":[]}""")) + "|" + Show(PanelWire.TabReading("{")));
        // §265: the probe's tab reading names WHY there is no reading. A strip that
        // is not open is NONE; a plan that does not parse is UNREADABLE, never NONE,
        // so a parse failure cannot match a baseline frozen with no strip.
        Eq("canvas tab probe: no strip open reads NONE", "NONE", PanelWire.TabProbeReading(false, null));
        Eq("canvas tab probe: an open strip whose plan does not parse reads UNREADABLE", "UNREADABLE", PanelWire.TabProbeReading(true, "{"));
        Eq("canvas tab probe: an open strip reads its tabs", "[0,0]=on:\"\" [0,1]=off:\"\"", PanelWire.TabProbeReading(true, canvasPlan));
        Eq("canvas tab probe: an open strip with no tabs reads empty, not NONE", "", PanelWire.TabProbeReading(true, """{"chrome":[],"leaves":[],"hidden":[]}"""));
        Eq("no document: the logo of the plan, and none while there is a document", "<svg/>|none",
            PanelWire.Logo("""{"leaves":[{"type":"text","display":{}},{"type":"brand_logo","display":{"logo.svg":"<svg/>"}}]}""")
            + "|" + (PanelWire.Logo("""{"leaves":[{"type":"text"}]}""") ?? "none"));
        Eq("canvas tabs: the surface starts where the plan places it", "24", Show(PanelWire.SurfaceTop(canvasPlan, "drawing_surface")?.ToString()));
        Eq("canvas tabs: a plan without the surface names no top", "(null)|(null)",
            Show(PanelWire.SurfaceTop(canvasPlan, "no_such")?.ToString()) + "|" + Show(PanelWire.SurfaceTop("{", "drawing_surface")?.ToString()));
        Eq("color_bar picture: bytes that are not a BMP are refused", "(null)|(null)", Hex(PanelWire.PictureBytes("data:image/bmp;base64,iVBORw==")) + "|" + Hex(PanelWire.PictureBytes("data:image/bmp;base64,")));

        // #397: the dirty flag is the MODEL's answer (`jas_document_modified`),
        // never a reply's `doc_changed` (a selection repaints and is not an edit).
        static string Dirty(byte b) => TitleVerdict.DirtyFromModel(b) is { } d ? (d ? "dirty" : "clean") : "(no answer)";
        Eq("dirty: the model's 1 is modified", "dirty", Dirty(1));
        Eq("dirty: the model's 0 is saved", "clean", Dirty(0));
        Eq("dirty: 255 (no engine) is no answer -- never read as saved", "(no answer)", Dirty(255));
        Eq("dirty: any other byte is no answer, never a guess", "(no answer)", Dirty(2));

        // O97 rung B (design 2026-10-31): a leaf is CLIPPED when a descendant's
        // bounds, transformed into the leaf's own coordinates, pass its plan rect
        // by more than the tolerance on any side. The cases are the two sitting
        // findings (14 radio, 15 slider) and #770's fixes for them.
        static string Over((double L, double T, double R, double B)? o) => o is { } v ? PanelWire.ClipOverText(v) : "(null)";
        static (double X, double Y, double W, double H)[] B(params (double X, double Y, double W, double H)[] b) => b;
        Eq("clip: a descendant inside the plan rect is not clipped", "(null)", Over(PanelWire.ClipOverflow(119, 12, B((0, 0, 119, 12), (4, 2, 10, 8)))));
        Eq("clip: finding 15, a 32-DIP slider body centred in a 12-DIP rect, spills 10 above and 10 below", "0,10,0,10", Over(PanelWire.ClipOverflow(119, 12, B((0, -10, 119, 32)))));
        Eq("clip: finding 14, a 32-DIP radio row in a 12-DIP rect, spills 20 below", "0,0,0,20", Over(PanelWire.ClipOverflow(60, 12, B((0, 0, 60, 32)))));
        Eq("clip: #770's radio, scaled whole by a Viewbox the plan's height, is not clipped", "(null)", Over(PanelWire.ClipOverflow(12, 12, B((0, 0, 12, 12), (0.4, 0.4, 11.2, 11.2)))));
        Eq("clip: an overflow at the tolerance is not reported, one above it is", "(null)|0,0,0.6,0",
            Over(PanelWire.ClipOverflow(10, 10, B((0, 0, 10.5, 10)))) + "|" + Over(PanelWire.ClipOverflow(10, 10, B((0, 0, 10.6, 10)))));
        Eq("clip: each side reports its LARGEST overflow over all descendants", "3,1,2,4",
            Over(PanelWire.ClipOverflow(10, 10, B((-1, -1, 5, 5), (-3, 0, 5, 5), (6, 6, 6, 8), (8, 0, 3, 5)))));
        Eq("clip: a descendant with no layout (NaN or infinite bounds) is skipped, never read as a spill", "(null)",
            Over(PanelWire.ClipOverflow(10, 10, B((double.NaN, 0, 5, 5), (0, 0, double.PositiveInfinity, 5)))));
        Eq("clip: no descendants is not clipped (the walk's own count says whether it ran)", "(null)", Over(PanelWire.ClipOverflow(10, 10, B())));
        // flask STATUS 735, measured on cp_h (plan 87x12): the parts that DRAW, as
        // (x, y, w, h) in the leaf. A part is LOST when under half its area is
        // inside the plan rect; the thumb's 2-DIP halo at value 0 is not a loss.
        var cphFixed = B((0, 5.3, 87, 4), (-2, 0, 16, 14), (2, 0, 10, 10));
        var cphBroken = B((0, 14, 87, 4), (-2, 5.3, 24, 16.7), (2, 12.7, 10, 10));
        Eq("clip lost: finding 15 FIXED (SliderFit on): the halo spills 2 and nothing is lost", "(null)", Over(PanelWire.ClipLost(87, 12, cphFixed)));
        Eq("clip lost: finding 15 BROKEN (SliderFit off): the track, the ring and the thumb are lost, over their bounds", "2,0,0,10.7", Over(PanelWire.ClipLost(87, 12, cphBroken)));
        Eq("clip lost: a ComboBox's one drawing part, exactly its plan rect, is not lost", "(null)", Over(PanelWire.ClipLost(172, 20, B((0, 0, 172, 20)))));
        Eq("clip lost: a part exactly half inside is kept, one just under half is lost", "(null)|0,0,0,5.2",
            Over(PanelWire.ClipLost(10, 10, B((0, 5, 10, 10)))) + "|" + Over(PanelWire.ClipLost(10, 10, B((0, 5.2, 10, 10)))));
        Eq("clip lost: a part with no area (a zero-height line) is never judged lost", "(null)", Over(PanelWire.ClipLost(10, 10, B((0, 20, 10, 0)))));
        Eq("clip lost: one lost part among kept ones reports only the lost part's overflow", "0,0,0,8",
            Over(PanelWire.ClipLost(10, 10, B((-1, 0, 5, 5), (0, 14, 10, 4)))));
        var savedCulture = System.Globalization.CultureInfo.CurrentCulture;
        System.Globalization.CultureInfo.CurrentCulture = new System.Globalization.CultureInfo("de-DE");
        Eq("clip: the over= text is invariant (a decimal POINT under a comma culture), so the row stays four fields", "0,0,0.6,12.2",
            PanelWire.ClipOverText((0, 0, 0.6, 12.24)));
        Eq("clip: the plan= text is <w>x<h>, invariant", "119.5x12", PanelWire.ClipSizeText(119.5, 12));
        System.Globalization.CultureInfo.CurrentCulture = savedCulture;

        // O97 rung C (re-priced 10-31 on flask STATUS 737: no cross-renderer pixel
        // threshold exists, so C reads STRUCTURE). Draw order, finding 12: for each
        // pair of overlapping leaves where one carries `bind.z_index`, the EXPECTED
        // top is the higher planned z (absent = 0), ties to the later plan order.
        // The cases are the fill/stroke widget's real plan rects (30.8 at 5.04 and
        // 18.48) in both `fill_on_top` states.
        static string Probes(IReadOnlyList<PanelWire.ZProbe> ps) =>
            ps.Count == 0 ? "(none)" : string.Join(";", ps.Select(p => $"{p.Upper}>{p.Lower}@{PanelWire.ClipSizeText(p.X, p.Y)}"));
        static (string Who, double X, double Y, double W, double H, int? Z)[] L(params (string Who, double X, double Y, double W, double H, int? Z)[] l) => l;
        Eq("zorder: fill_on_top (fill z 2, stroke z 1, stroke LATER in plan order) expects FILL on top, probed at the overlap's centre",
            "fill>stroke@27.2x27.2", Probes(PanelWire.OverlapProbes(L(("fill", 5.04, 5.04, 30.8, 30.8, 2), ("stroke", 18.48, 18.48, 30.8, 30.8, 1)))));
        Eq("zorder: fill_on_top false (fill z 1, stroke z 2) expects STROKE on top",
            "stroke>fill@27.2x27.2", Probes(PanelWire.OverlapProbes(L(("fill", 5.04, 5.04, 30.8, 30.8, 1), ("stroke", 18.48, 18.48, 30.8, 30.8, 2)))));
        Eq("zorder: the two states probe DIFFERENT tops (the table's two rows must not collapse)", "True",
            (Probes(PanelWire.OverlapProbes(L(("fill", 5.04, 5.04, 30.8, 30.8, 2), ("stroke", 18.48, 18.48, 30.8, 30.8, 1))))
             != Probes(PanelWire.OverlapProbes(L(("fill", 5.04, 5.04, 30.8, 30.8, 1), ("stroke", 18.48, 18.48, 30.8, 30.8, 2))))).ToString());
        Eq("zorder: equal planned z ties to the LATER plan order (the Canvas's own rule)",
            "b>a@5x5", Probes(PanelWire.OverlapProbes(L(("a", 0, 0, 10, 10, 1), ("b", 0, 0, 10, 10, 1)))));
        Eq("zorder: an absent z is 0, so a planned z 1 on the EARLIER leaf still wins",
            "a>b@5x5", Probes(PanelWire.OverlapProbes(L(("a", 0, 0, 10, 10, 1), ("b", 0, 0, 10, 10, null)))));
        Eq("zorder: a pair with no planned z on either side is not probed (overlap alone is not this finding)",
            "(none)", Probes(PanelWire.OverlapProbes(L(("a", 0, 0, 10, 10, null), ("b", 5, 5, 10, 10, null)))));
        Eq("zorder: leaves that only touch, or overlap by no more than half a DIP, are not probed",
            "(none)", Probes(PanelWire.OverlapProbes(L(("a", 0, 0, 10, 10, 2), ("b", 10, 0, 10, 10, 1), ("c", 0, 9.5, 10, 10, 1)))));
        Eq("zorder: every overlapping pair is probed, in plan order",
            "a>b@10x5;a>c@15x5;c>b@12.5x5", Probes(PanelWire.OverlapProbes(L(("a", 0, 0, 20, 10, 3), ("b", 5, 0, 10, 10, null), ("c", 10, 0, 10, 10, 1)))));
        Eq("zorder: a leaf with no area (or no layout) is never probed",
            "(none)", Probes(PanelWire.OverlapProbes(L(("a", 0, 0, 10, 10, 2), ("b", 2, 2, 0, 5, 1), ("c", double.NaN, 0, 5, 5, 1)))));

        // Rung C, finding 6: a surface whose plan carries a `bind.border` must DRAW
        // one, of the plan's width and colour. Null is a pass; the answer is the
        // `why=` text of a PANEL MISDRAWN row. A spelling SurfaceBorder refuses is a
        // miss too, so a parser that refuses everything cannot agree with itself.
        static string Why(string? w) => w ?? "(null)";
        (byte R, byte G, byte B) grey = (0x55, 0x55, 0x55);
        Eq("border: the select square drawn as planned (1px #555555) passes", "(null)",
            Why(PanelWire.BorderMiss("1px solid #555555", (1, 1, 1, 1), grey)));
        Eq("border: a surface with no planned border is not judged, whatever it draws", "(null)|(null)",
            Why(PanelWire.BorderMiss(null, (0, 0, 0, 0), null)) + "|" + Why(PanelWire.BorderMiss("", (2, 2, 2, 2), grey)));
        Eq("border: finding 6 BROKEN, a planned border with no thickness drawn", "none",
            Why(PanelWire.BorderMiss("1px solid #555555", (0, 0, 0, 0), grey)));
        Eq("border: a thickness with no visible brush draws nothing", "none",
            Why(PanelWire.BorderMiss("1px solid #555555", (1, 1, 1, 1), null)));
        Eq("border: one side missing is a miss, named by its sides", "width:1,1,0,1/1",
            Why(PanelWire.BorderMiss("1px solid #555555", (1, 1, 0, 1), grey)));
        Eq("border: the wrong colour is a miss, both colours named", "colour:#000000/#555555",
            Why(PanelWire.BorderMiss("1px solid #555555", (1, 1, 1, 1), ((byte)0, (byte)0, (byte)0))));
        Eq("border: a planned spelling the shell refuses is a miss (it draws nothing), not a skip", "refused",
            Why(PanelWire.BorderMiss("1px dashed #555555", (0, 0, 0, 0), null)));

        // Row 194 (WORKSPACE.md "A Group's Tab Bar"; flask STATUS 1064): when a
        // group's tabs do not fit, each LABEL shrinks, by the web's law
        // (`dock_panel.rs` `tab_style`: flex-shrink 1, min-width 0, a fixed
        // padding). A tab's fixed part (padding, border, margin) never shrinks;
        // its label shrinks in proportion to its natural width, so one overflow is
        // shared by every label. Measured broken on Windows 11-28: Window >
        // Gradient made dock4 Artboards 97 · Layers 70 · Symbols 86 · Gradient 9 px.
        static string Widths(double[] w) => string.Join(",", w.Select(v => v.ToString("0.##", System.Globalization.CultureInfo.InvariantCulture)));
        Eq("tab widths: tabs that fit keep their natural widths",
            "97,70,86", Widths(DockWire.TabWidths(new double[] { 97, 70, 86 }, new double[] { 16, 16, 16 }, 271)));
        Eq("tab widths: a row exactly as wide as the room is untouched",
            "100,60", Widths(DockWire.TabWidths(new double[] { 100, 60 }, new double[] { 20, 20 }, 160)));
        Eq("tab widths: an overflow is shared by the LABELS in proportion (labels 80,40,60,40 share 60)",
            "78.18,49.09,63.64,49.09", Widths(DockWire.TabWidths(new double[] { 100, 60, 80, 60 }, new double[] { 20, 20, 20, 20 }, 240)));
        var shared = DockWire.TabWidths(new double[] { 97, 70, 86, 82 }, new double[] { 16, 16, 16, 16 }, 271);
        Eq("tab widths: a shrunk row fills the room exactly, and no tab is cut to a sliver",
            "271|True", Widths(new[] { shared.Sum() }) + "|" + shared.All(w => w > 40));
        Eq("tab widths: a label never goes below zero; the fixed parts stay (the bar then clips, it never scrolls)",
            "20,20,20,20", Widths(DockWire.TabWidths(new double[] { 100, 60, 80, 60 }, new double[] { 20, 20, 20, 20 }, 50)));
        Eq("tab widths: an unbounded or unusable room keeps natural widths / fixed parts",
            "100,60|20,20", Widths(DockWire.TabWidths(new double[] { 100, 60 }, new double[] { 20, 20 }, double.PositiveInfinity))
            + "|" + Widths(DockWire.TabWidths(new double[] { 100, 60 }, new double[] { 20, 20 }, double.NaN)));
        Eq("tab widths: no tabs is no widths", "", Widths(DockWire.TabWidths(Array.Empty<double>(), Array.Empty<double>(), 100)));

        // Row 528: shared table of tool state -> canonical cursor token -> shell
        // cursor (`test_fixtures/cursor_states/cursor_states.json`). Windows'
        // `CursorWire.ShapeNames` must equal the fixture's `windows` column
        // (zero missing, zero stale, zero mismatch), and unknown/empty tokens
        // fall back safely to `"Arrow"`.
        var csPath = cvDir is null ? "" : Path.Combine(cvDir.FullName, "test_fixtures", "cursor_states", "cursor_states.json");
        var csFixture = new Dictionary<string, string?>(StringComparer.Ordinal);
        if (csPath.Length > 0 && File.Exists(csPath))
        {
            using var csDoc = System.Text.Json.JsonDocument.Parse(File.ReadAllText(csPath));
            foreach (var prop in csDoc.RootElement.GetProperty("shell_mappings").EnumerateObject())
            {
                var win = prop.Value.GetProperty("windows");
                csFixture[prop.Name] = win.ValueKind == System.Text.Json.JsonValueKind.Null ? null : win.GetString();
            }
        }
        Check("528: the cursor_states fixture was read", csFixture.Count >= 20, $"read {csFixture.Count} token(s) from '{csPath}'");
        Eq("528: CursorWire.ShapeNames equals test_fixtures/cursor_states/cursor_states.json (missing, stale, differs)",
            "missing=|stale=|differs=",
            "missing=" + string.Join(",", csFixture.Keys.Where(k => !CursorWire.ShapeNames.ContainsKey(k)).OrderBy(k => k, StringComparer.Ordinal))
            + "|stale=" + string.Join(",", CursorWire.ShapeNames.Keys.Where(k => !csFixture.ContainsKey(k)).OrderBy(k => k, StringComparer.Ordinal))
            + "|differs=" + string.Join(",", csFixture.Where(kv => CursorWire.ShapeNames.TryGetValue(kv.Key, out var got) && got != kv.Value)
                .Select(kv => kv.Key).OrderBy(k => k, StringComparer.Ordinal)));
        Eq("528: CursorWire.ShapeNameFor handles dynamic tokens, none, and unknown fallback",
            "SizeNorthwestSoutheast|SizeNortheastSouthwest|SizeNorthSouth|SizeWestEast|SizeAll|art:grabbing|IBeam|art:blank|Arrow",
            string.Join("|", new[]
            {
                CursorWire.ShapeNameFor("nwse-resize"),
                CursorWire.ShapeNameFor("nesw-resize"),
                CursorWire.ShapeNameFor("ns-resize"),
                CursorWire.ShapeNameFor("ew-resize"),
                CursorWire.ShapeNameFor("move"),
                CursorWire.ShapeNameFor("grabbing"),
                CursorWire.ShapeNameFor("text"),
                CursorWire.ShapeNameFor("none"),
                CursorWire.ShapeNameFor("unknown_token"),
            }));
        // Every cursor that is drawn has a drawing, with its hot point on it or in the middle of it.
        string Looks(string name, double scale)
        {
            if (CursorArt.Draw(name, scale) is not { } art) { return "no such drawing"; }
            int A(int x, int y) => art.Bgra[(y * art.Pixels + x) * 4 + 3];
            var all = Enumerable.Range(0, art.Pixels * art.Pixels).Count(i => art.Bgra[i * 4 + 3] > 0);
            return $"{art.Pixels} {(all == 0 ? "blank" : A(art.HotX, art.HotY) > 0 ? "at its point" : "beside its point")} {(all > 0 && A(art.Pixels - 1, art.Pixels - 1) > 0 ? "cut off" : "whole")}";
        }
        Eq("528: each drawn cursor has its drawing", "art:blank=32 blank whole|art:copy=32 at its point whole|art:grabbing=32 at its point whole|art:hollow_arrow=32 at its point whole"
            + "|art:hollow_arrow_plus=32 at its point whole|art:open_hand=32 at its point whole|art:zoom_in=32 at its point whole|art:zoom_out=32 at its point whole",
            string.Join("|", CursorWire.ShapeNames.Values.Where(v => v.StartsWith("art:")).Distinct().OrderBy(v => v, StringComparer.Ordinal).Select(v => $"{v}={Looks(v[4..], 1)}")));
        Eq("528: a drawn cursor is as large as the screen's scale wants, and another name has none", "48 at its point whole|no such drawing", Looks("zoom_in", 1.5) + "|" + Looks("Arrow", 1));

        Console.WriteLine();
        Console.WriteLine($"--- {_passed} passed, {_failed} failed, of {_passed + _failed} case(s) ---");
        return _failed == 0 ? 0 : 1;
    }
}
