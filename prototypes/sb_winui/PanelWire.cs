namespace SbWinUi;

/// <summary>
/// W2b-2: what a panel control SENDS the core, what a row SAYS it sent, and
/// the list of panels the pane offers, read from the core's own bytes.
///
/// ⛔ PURE ON PURPOSE: no WinUI, no device, no engine. `sb_winui_tests` links
/// this file, so the desktop-less runner in `windows-shell-compile` drives it.
/// Everything here that a person's input reaches would otherwise first run on
/// kenai.
///
/// ⛔ AND IT DECIDES NOTHING ABOUT A VALUE. The text a person typed crosses as
/// TEXT; the core parses it by the widget's kind (`WIDGET_EVENTS.md`), and a
/// refusal is the core's. The one choice made here is WHEN a focus loss
/// commits, and that is about the shell's own control, not the value.
/// </summary>
internal static class PanelWire
{
    /// <summary>
    /// The reply's changed rows for <paramref name="panelId"/> checked against the
    /// plan read AFTER the click. `Mismatch` is how many disagree, as text ("0"
    /// when all agree; `UNREADABLE(..)` when either side does not parse). A row
    /// whose value the plan withheld (a template) agrees when `withheld` names it.
    /// A row under one of the plan's `hidden` paths (#360: the plan prunes a
    /// hidden node's rows) is not drawn and cannot disagree: it is counted in
    /// `Hidden`, never as a mismatch. The test is by PATH PREFIX, element-wise.
    /// Measured live 2026-10-12: Color's hex commit read 12 "mismatches", every
    /// one a slider of a mode group the plan had hidden.
    /// </summary>
    internal static (string Mismatch, int Hidden) CheckDelta(string reply, string plan, string panelId)
    {
        try
        {
            using var answer = System.Text.Json.JsonDocument.Parse(reply);
            using var doc = System.Text.Json.JsonDocument.Parse(plan);
            var values = new Dictionary<string, string>();
            foreach (var list in new[] { "chrome", "leaves", "containers" })
            {
                foreach (var e in doc.RootElement.GetProperty(list).EnumerateArray())
                {
                    var path = e.GetProperty("path").GetRawText();
                    foreach (var kv in e.GetProperty("values").EnumerateObject())
                    {
                        values[path + "|" + kv.Name] = kv.Value.GetString() ?? "";
                    }
                }
            }
            var withheld = new HashSet<string>();
            foreach (var w in doc.RootElement.GetProperty("withheld").EnumerateArray())
            {
                withheld.Add(w.GetProperty("path").GetRawText() + "|" + w.GetProperty("key").GetString());
            }
            var hidden = new List<long[]>();
            if (doc.RootElement.TryGetProperty("hidden", out var hs))
            {
                foreach (var h in hs.EnumerateArray()) { hidden.Add(h.EnumerateArray().Select(x => x.GetInt64()).ToArray()); }
            }

            int bad = 0, under = 0;
            foreach (var row in answer.RootElement.GetProperty("changed").EnumerateArray())
            {
                if (row.GetProperty("panel").GetString() != panelId) { continue; }
                var p = row.GetProperty("path").EnumerateArray().Select(x => x.GetInt64()).ToArray();
                if (hidden.Any(h => h.Length <= p.Length && h.SequenceEqual(p.Take(h.Length)))) { under++; continue; }
                var k = row.GetProperty("path").GetRawText() + "|" + row.GetProperty("key").GetString();
                var v = row.GetProperty("value").GetString() ?? "";
                var agrees = values.TryGetValue(k, out var inPlan) ? inPlan == v : withheld.Contains(k);
                if (!agrees) { bad++; }
            }
            return (bad.ToString(), under);
        }
        catch (Exception ex)
        {
            return ($"UNREADABLE({ex.GetType().Name})", 0);
        }
    }

    /// <summary>The row form of "this event carried no value" (a press).</summary>
    internal const string NoValue = "-";

    /// <summary>
    /// The event JSON for `jas_panel_behavior`, written by a serializer.
    ///
    /// A press (`click`) carries NO `value` key. A commit carries the TEXT the
    /// control holds as a JSON STRING, always: the header refuses a `value`
    /// that is not a string as `BadValue`, so a shell that sent `40` as a
    /// number would have every commit refused.
    /// </summary>
    /// W2b-19: `path` is the leaf's PLAN path as the plan printed it (`[0,1,2]`).
    /// The core resolves a path to the row it names, which is the only way a row
    /// a `foreach` stamped out can be addressed (its id names a template). A
    /// path that is not a JSON array of non-negative integers is left out, so
    /// the event falls back to the widget id rather than carrying garbage.
    /// jas item 40: a `keydown` also carries `key`, the key's W3C name
    /// (<see cref="KeyName"/>); every other event carries none.
    internal static byte[] EventJson(string widget, string eventName, string? value,
                                     bool alt, bool shift, bool ctrl, bool meta,
                                     string? path = null, string? key = null, long? seq = null)
    {
        var ev = new Dictionary<string, object>
        {
            ["widget"] = widget,
            ["event"] = eventName,
            ["alt"] = alt,
            ["shift"] = shift,
            ["ctrl"] = ctrl,
            ["meta"] = meta,
        };
        if (value is not null) { ev["value"] = value; }
        if (key is not null) { ev["key"] = key; }
        if (seq is { } n) { ev["seq"] = n; }
        if (PlanPath(path) is { } p) { ev["path"] = p; }
        return System.Text.Json.JsonSerializer.SerializeToUtf8Bytes(ev);
    }

    /// <summary>
    /// jas item 40: the W3C name a text field's key crosses as, from WinUI's
    /// `VirtualKey` name, or null for a key the box keeps (it types, moves the
    /// caret, or has no behaviour in any template yet). Only Enter and Escape
    /// have behaviours today (`layers.yaml`, `artboards.yaml`); sending every
    /// keystroke would cross the boundary once per character to be refused
    /// `EmptyBehavior`.
    /// </summary>
    internal static string? KeyName(string virtualKey) => virtualKey switch
    {
        "Enter" => "Enter",
        "Escape" => "Escape",
        _ => null,
    };

    /// <summary>
    /// Whether the plan says a node answers <paramref name="eventName"/>
    /// (<see cref="ReadEvents"/>). No channel answers nothing.
    /// </summary>
    internal static bool Answers(IReadOnlyList<string>? events, string eventName) =>
        events is not null && events.Contains(eventName);

    /// <summary>
    /// The plan paths of the `text_input`s a draw shows, in plan order. A number's
    /// or a length's field that comes with a choice takes no keyboard.
    /// </summary>
    internal static List<string> ShownInputs(IEnumerable<(string Path, string Type, bool Shown)> leaves) =>
        leaves.Where(l => l.Shown && l.Type == "text_input")
              .Select(l => l.Path).ToList();

    /// <summary>
    /// jas §647/#757: the field to give the keyboard after a draw: the first one
    /// shown now that the last draw of the same panel did not show (F2's rename
    /// field), as the web's and the Mac's rename inputs take focus when they
    /// appear. Null when none is new, and on a panel's first draw
    /// (<paramref name="before"/> null), so opening a panel never takes focus.
    /// </summary>
    internal static string? InputToFocus(IReadOnlySet<string>? before, IReadOnlyList<string> now) =>
        before is null ? null : now.FirstOrDefault(p => !before.Contains(p));

    /// <summary>
    /// flask §656: the row a press on <paramref name="leafPath"/> belongs to when
    /// the leaf does not answer `click` itself: the innermost surface whose path
    /// strictly encloses the leaf's and which routes `click`
    /// (<see cref="RoutesPress"/>), as a click bubbles to its row on the web. A
    /// Layers name answers only `double_click`, and a surface is a SIBLING drawn
    /// beneath its leaves, so without this the name took the press and sent
    /// nothing. Null when no surface around the leaf answers.
    /// </summary>
    internal static HitBox? PressTarget(IReadOnlyList<HitBox> hits, string leafPath)
    {
        HitBox? best = null;
        foreach (var hit in hits)
        {
            // "[3,5" + "," so that [3,5] encloses [3,5,7] and not [3,50,7].
            var prefix = hit.Path.TrimEnd(']') + ",";
            if (!leafPath.StartsWith(prefix, StringComparison.Ordinal)) { continue; }
            if (!RoutesPress(hit.Events, hit.Id, hit.Path)) { continue; }
            if (best is null || hit.Path.Length > best.Path.Length) { best = hit; }
        }
        return best;
    }

    /// <summary>
    /// The event JSON for a gesture on a stops kind (`WIDGET_EVENTS.md` §The
    /// stops kind): `value` is an OBJECT of the gesture's RAW parameters (an
    /// `index`, a `pair`, a `location` in percent, a `dy` in DIPs), never a
    /// string, because the engine reads them as numbers. Everything else is
    /// <see cref="EventJson"/>'s envelope. The shell computes no step of the
    /// slider law; the engine does.
    /// </summary>
    internal static byte[] GestureJson(string widget, string gesture, IReadOnlyDictionary<string, object> parameters,
                                       bool alt, bool shift, bool ctrl, bool meta, string? path = null)
    {
        var ev = new Dictionary<string, object>
        {
            ["widget"] = widget,
            ["event"] = gesture,
            ["alt"] = alt,
            ["shift"] = shift,
            ["ctrl"] = ctrl,
            ["meta"] = meta,
            ["value"] = parameters,
        };
        if (PlanPath(path) is { } p) { ev["path"] = p; }
        return System.Text.Json.JsonSerializer.SerializeToUtf8Bytes(ev);
    }

    /// <summary>A gesture's parameters as one whitespace-free row token: the
    /// compact JSON object, with a space escaped as <see cref="RowValue"/> does.</summary>
    internal static string GestureRowValue(IReadOnlyDictionary<string, object> parameters) =>
        System.Text.Json.JsonSerializer.Serialize(parameters).Replace(" ", "\\u0020");

    /// <summary>
    /// §1.2: a dropdown entry's `items` from its raw JSON
    /// (`panel_plan.rs::items_of`). Null when the core sent `null` (no `items`
    /// list), when the key is absent, or when the bytes are not an array.
    ///
    /// ⛔ THE SHELL DECIDES NOTHING ABOUT A ROW. A divider is `kind: separator`;
    /// an `action` or `toggle` row carries a `value` string (what a pick sends
    /// back) and a `label` string; its `checked` is `true`, `false`, or null
    /// (unknown), as the core sent it: a toggle's membership in
    /// `bind.checked_in`, or whether an action is already in force. Any other `kind`, a row missing a
    /// string, or a `checked` that is not a boolean or null is COUNTED in
    /// `Refused` and not offered.
    /// </summary>
    internal static PaneItems? ReadItems(string? json)
    {
        if (json is null) { return null; }
        try
        {
            using var doc = System.Text.Json.JsonDocument.Parse(json);
            var root = doc.RootElement;
            if (root.ValueKind != System.Text.Json.JsonValueKind.Array) { return null; }
            var rows = new List<PaneItem>();
            var refused = 0;
            foreach (var row in root.EnumerateArray())
            {
                var kind = Str(row, "kind");
                if (kind == "separator")
                {
                    rows.Add(new PaneItem(true, "separator", "", "", null));
                    continue;
                }
                if ((kind != "action" && kind != "toggle")
                    || Str(row, "value") is not { } value || Str(row, "label") is not { } label)
                {
                    refused++;
                    continue;
                }
                bool? isChecked = null;
                if (row.TryGetProperty("checked", out var c))
                {
                    switch (c.ValueKind)
                    {
                        case System.Text.Json.JsonValueKind.True: isChecked = true; break;
                        case System.Text.Json.JsonValueKind.False: isChecked = false; break;
                        case System.Text.Json.JsonValueKind.Null: break;
                        default: refused++; continue;
                    }
                }
                rows.Add(new PaneItem(false, kind, value, label, isChecked));
            }
            return new PaneItems(rows, refused);
        }
        catch (System.Text.Json.JsonException)
        {
            return null;
        }
    }

    /// <summary>§1.2: the event a pick sends (WIDGET_EVENTS.md): `toggle`, or
    /// `alt_toggle` with Alt held. They are not synonyms; each runs only its
    /// own behaviors.</summary>
    internal static string PickEvent(bool alt) => alt ? "alt_toggle" : "toggle";

    /// <summary>
    /// Whether a tap on a control can reach the core: by its id, or by its
    /// plan path (<see cref="PlanPath"/>), which is how a row a `foreach`
    /// stamped out is addressed (a library swatch has no id at all;
    /// STATUS-flask §114). The swatch's gate and its `unaddressable` count
    /// both read this, so the two cannot disagree.
    /// </summary>
    internal static bool Addressable(string id, string? path) =>
        id.Length > 0 || PlanPath(path) is not null;

    /// <summary>
    /// A leaf's resolved `bind.z_index` as a draw order, or null. The core
    /// resolves the binding (the toolbar swatches: `if state.fill_on_top then 2
    /// else 1`); the shell only applies it. A fraction or a word names no order
    /// and is refused, never rounded.
    /// </summary>
    internal static int? ZIndex(string? resolved) =>
        double.TryParse(resolved, System.Globalization.NumberStyles.Float,
                        System.Globalization.CultureInfo.InvariantCulture, out var d)
        && d == Math.Floor(d) && d is >= int.MinValue and <= int.MaxValue
            ? (int)d
            : null;

    /// <summary>
    /// The events a plan entry says its node ANSWERS (`"events"`, #464), in
    /// the order the core sent them. Null when there is no channel (an older
    /// core) or it is not an array; a non-string entry is skipped. `[]` is an
    /// answer: the node answers nothing.
    /// </summary>
    internal static IReadOnlyList<string>? ReadEvents(string? eventsJson)
    {
        if (string.IsNullOrEmpty(eventsJson)) { return null; }
        try
        {
            using var doc = System.Text.Json.JsonDocument.Parse(eventsJson);
            var root = doc.RootElement;
            if (root.ValueKind != System.Text.Json.JsonValueKind.Array) { return null; }
            var events = new List<string>();
            foreach (var v in root.EnumerateArray())
            {
                if (v.ValueKind == System.Text.Json.JsonValueKind.String) { events.Add(v.GetString()!); }
            }
            return events;
        }
        catch (System.Text.Json.JsonException) { return null; }
    }

    /// <summary>
    /// Whether a press on a leaf is sent as `click`: the plan says the node
    /// answers `click`, and the leaf has an address (<see cref="Addressable"/>).
    /// The shell does not decide by kind (jas §316): an Artboards row's `text`
    /// answers `click`, a heading's does not. No list routes nothing.
    /// </summary>
    internal static bool RoutesPress(IReadOnlyList<string>? events, string id, string? path) =>
        events is not null && events.Contains("click") && Addressable(id, path);

    /// <summary>
    /// S1: a `button`'s face. A `bind: label:` expression arrives in the
    /// leaf's `values` as `bind.label` and replaces the label, as the web's
    /// `render_button` does (a Concepts operation button's "Add Side", the
    /// Opacity panel's Make Mask / Release); until 2026-10-26 the shell never
    /// read it and drew those buttons blank (flask STATUS § 568, finding K).
    /// Next, the core resolves a `{{`-bearing label into `values` as `label`
    /// (Save Changes' "Save {{param.filename}}") and sends a literal one in
    /// `static`; the resolved one wins over the literal. With no label, the
    /// summary, then the id, as `icon_button`'s text face falls back. Never null.
    /// </summary>
    internal static string ButtonLabel(string? bindLabel, string? resolvedLabel, string? literalLabel, string? summary, string id) =>
        bindLabel ?? resolvedLabel ?? literalLabel ?? summary ?? id;

    /// <summary>
    /// S1: whether a press on a button can reach the core, so whether it is
    /// enabled. A `button` or `icon_button` is addressed like a swatch
    /// (<see cref="Addressable"/>): a dialog's OK and Cancel, the canvas
    /// strip's close box and the 23 tool-alternates buttons carry NO id, only
    /// a plan path (#420). Any other kind drawn as a button (a dropdown, whose
    /// button sends nothing itself) keeps the id rule.
    /// </summary>
    internal static bool Clickable(string type, string id, string? path) =>
        type is "button" or "icon_button" ? Addressable(id, path) : id.Length > 0;

    /// <summary>
    /// S3: which rule a `separator` draws in its rect. A declared
    /// `orientation` (a STATIC_KEY since #439) wins; an unknown one draws
    /// nothing rather than a guess. A separator that declares none follows
    /// the plan's own geometry: wider than tall (or square) is horizontal,
    /// taller is vertical. An empty rect draws nothing (null).
    /// </summary>
    internal static string? SeparatorRule(string? declared, double w, double h) =>
        w <= 0 || h <= 0 ? null
        : declared is null ? (w >= h ? "horizontal" : "vertical")
        : declared is "horizontal" or "vertical" ? declared
        : null;

    /// <summary>
    /// S3 (#429, WIDGET_EVENTS.md): what a press on a radio sends. `radio` is a
    /// check kind: `click`, no value. `radio_group` is an option kind: `toggle`
    /// carrying the pressed option's id. A press on the checked one is the
    /// engine's to refuse (`AlreadyChecked`), never filtered here.
    /// </summary>
    internal static (string Event, string? Value) RadioEvent(string type, string optionValue) =>
        type == "radio_group" ? ("toggle", optionValue) : ("click", null);

    /// <summary>
    /// #434: a `reference_point_widget`'s rows are its kind's nine anchors, row
    /// by row. The face lays any perfect-square count out as a square grid and
    /// refuses (null) any other, so it never assumes nine.
    /// </summary>
    internal static int? GridColumns(int count)
    {
        for (var n = 1; n * n <= count; n++)
        {
            if (n * n == count) { return n; }
        }
        return null;
    }

    /// <summary>
    /// #431: an `icon_button_group`'s buttons sit side by side in the plan's
    /// rect, each square: the rect's height, or an equal share of its width
    /// when that is narrower. No options is no cell.
    /// </summary>
    internal static double GroupCellSide(double w, double h, int count) =>
        count <= 0 ? 0 : (w / count < h ? w / count : h);

    /// <summary>Row-by-row placement: the <paramref name="index"/>th row's cell.</summary>
    internal static (int Row, int Column) GridCell(int index, int columns) => (index / columns, index % columns);

    /// <summary>A `radio_group` option's face: its label as the core sent it,
    /// empty included (the picker's channel radios carry none), never its id.</summary>
    internal static string RadioFace(PaneOption row) => row.Label;

    /// <summary>A plan path's text as integers, or null when it is not one.</summary>
    internal static int[]? PlanPath(string? path)
    {
        if (string.IsNullOrEmpty(path)) { return null; }
        try
        {
            var p = System.Text.Json.JsonSerializer.Deserialize<int[]>(path);
            return p is { Length: > 0 } && p.All(i => i >= 0) ? p : null;
        }
        catch (System.Text.Json.JsonException)
        {
            return null;
        }
    }

    /// <summary>
    /// A value as a row prints it: one whitespace-free token, so a reader's
    /// `key=\S+` takes all of it. The text is JSON-encoded (quoted), with a
    /// space written as `\u0020`; a press prints <see cref="NoValue"/>, which
    /// no encoded string can equal because an encoded string is quoted.
    /// </summary>
    internal static string RowValue(string? value)
    {
        if (value is null) { return NoValue; }
        // The default encoder already writes every control character and every
        // non-ASCII character as an escape, so an ASCII space is the only
        // whitespace left to encode.
        return System.Text.Json.JsonSerializer.Serialize(value).Replace(" ", "\\u0020");
    }

    /// <summary>
    /// Does losing focus commit this text? Only when it differs from what the
    /// core last showed, compared ORDINALLY. Enter always commits; a focus
    /// change that edited nothing must not run a panel's behaviors.
    /// </summary>
    internal static bool CommitOnBlur(string text, string shown)
    {
        return !string.Equals(text, shown, StringComparison.Ordinal);
    }

    /// <summary>
    /// The pane's panel list from `jas_panel_list`'s bytes: each row's `id`,
    /// and the label to show (its `summary`, or the id when the core sent
    /// none). A row with no string id cannot be opened, so it is COUNTED in
    /// `Skipped` and never shown. `Keyed` holds the ids whose `keys` is true.
    ///
    /// ⛔ NULL MEANS UNREADABLE, and it is not an empty list: bytes that do not
    /// parse, or parse to anything but an array, return null so the caller
    /// reports a refusal instead of drawing an empty selector.
    /// </summary>
    internal static PanelChoices? ReadPanelList(string json)
    {
        try
        {
            using var doc = System.Text.Json.JsonDocument.Parse(json);
            if (doc.RootElement.ValueKind != System.Text.Json.JsonValueKind.Array) { return null; }
            var rows = new List<(string Id, string Label)>();
            var keyed = new HashSet<string>(StringComparer.Ordinal);
            var skipped = 0;
            foreach (var row in doc.RootElement.EnumerateArray())
            {
                if (row.ValueKind != System.Text.Json.JsonValueKind.Object
                    || !row.TryGetProperty("id", out var id)
                    || id.ValueKind != System.Text.Json.JsonValueKind.String
                    || id.GetString() is not { Length: > 0 } idText)
                {
                    skipped++;
                    continue;
                }
                var label = row.TryGetProperty("summary", out var summary)
                            && summary.ValueKind == System.Text.Json.JsonValueKind.String
                            && summary.GetString() is { Length: > 0 } summaryText
                    ? summaryText
                    : idText;
                rows.Add((idText, label));
                if (row.TryGetProperty("keys", out var keys) && keys.ValueKind == System.Text.Json.JsonValueKind.True) { keyed.Add(idText); }
            }
            return new PanelChoices(rows, skipped, keyed);
        }
        catch (System.Text.Json.JsonException)
        {
            return null;
        }
    }

    /// <summary>
    /// Row 746: the place that holds a pane's keyboard when no control of it
    /// does (<see cref="FocusPlace"/>): its name, for a screen reader, and
    /// whether a round of Tab stops there. It stops only in a panel with keys of
    /// its own (Layers, Artboards), where the arrows and F2 then work; in any
    /// other it is an empty stop. The name is the engine's list's; a pane that is
    /// no panel (the toolbar) has the one the window gave it, <paramref name="own"/>.
    /// </summary>
    internal static (string Name, bool Stop) FocusPlaceOf(PanelChoices? list, string id, string? own, bool dialog) =>
        (own ?? list?.Rows.Where(r => r.Id == id).Select(r => r.Label).FirstOrDefault() ?? id,
         !dialog && list is not null && list.Keyed.Contains(id));

    /// <summary>
    /// W2b-9: the string a control SHOWS — the core's formatted `display`
    /// when it sent one, else the resolved value.
    ///
    /// ⛔ PRESENCE, NEVER TRUTHINESS. An EMPTY display is a real answer and
    /// must win over a non-empty value: a `length_input` whose bind resolves
    /// to anything but a number displays empty in every port
    /// (`length::format(None, ..)`), while its raw value may still be a
    /// string. A `?? ` on the display would show that string and no port does.
    ///
    /// ⛔ AND THE SHELL STILL COMPUTES NOTHING. `display` arrives already
    /// formatted — unit appended, converted out of pt, rounded to the widget's
    /// precision — because that is interpretation and the core owns it. The
    /// one choice here is WHICH of two strings the core sent to show.
    /// </summary>
    internal static string DisplayText(string? display, string? value) => display ?? value ?? "";

    /// <summary>
    /// A `color_swatch` leaf's fill, from the `bind.color` string the core
    /// sends: `#rrggbb` (either case) and nothing else, or null. A null is
    /// drawn as an EMPTY swatch (a recent-colour slot with no colour yet),
    /// never as black, because black is a colour a swatch can hold.
    ///
    /// ⛔ `AllowHexSpecifier` ALONE, never `NumberStyles.HexNumber`: that one
    /// also allows leading and trailing white space, so "# 12345" would read
    /// its first channel as 0x01 and pass as a colour.
    /// </summary>
    internal static (byte R, byte G, byte B)? SwatchColor(string? hex)
    {
        if (hex is null || hex.Length != 7 || hex[0] != '#') { return null; }
        const System.Globalization.NumberStyles Hex = System.Globalization.NumberStyles.AllowHexSpecifier;
        var inv = System.Globalization.CultureInfo.InvariantCulture;
        if (byte.TryParse(hex.AsSpan(1, 2), Hex, inv, out var r)
            && byte.TryParse(hex.AsSpan(3, 2), Hex, inv, out var g)
            && byte.TryParse(hex.AsSpan(5, 2), Hex, inv, out var b))
        {
            return (r, g, b);
        }
        return null;
    }

    /// <summary>
    /// Row 52: an `element_preview` leaf's thumbnail, the core's
    /// `display["thumbnail.svg"]`, or null for the blank square.
    ///
    /// ⛔ IT IS ONE WHOLE SVG DOCUMENT, NOT THE BRUSH PAIR. It is drawn as sent:
    /// never wrapped (it declares its own `jas:` and `inkscape:` namespaces, and
    /// a strict reader refuses an undeclared prefix) and never recoloured (the
    /// element keeps its own colours). No key, a blank string, or anything that
    /// is not an `&lt;svg` document is the blank square the core means by
    /// sending none.
    /// </summary>
    internal static string? Thumbnail(string? svg) =>
        svg is not null && svg.TrimStart().StartsWith("<svg", StringComparison.Ordinal) ? svg : null;

    /// <summary>Row 664: whether a `placeholder` declares a picture (its `preview` is one the core draws).</summary>
    internal static bool ShowsPicture(string? preview) => preview is "content" or "mask";

    /// <summary>
    /// A `brush_preview` leaf's drawing: the core's `preview.viewbox` and
    /// `preview.svg` (the elements, painted in `currentColor`), the same pair an
    /// icon is drawn from, or null. BOTH OR NEITHER: a drawing with no box, or a
    /// box with nothing in it, is drawn as the empty tile the core means by
    /// sending no preview (a brush type with no preview), never half-drawn.
    /// </summary>
    internal static (string Viewbox, string Svg)? Preview(string? viewbox, string? svg) =>
        string.IsNullOrWhiteSpace(viewbox) || string.IsNullOrWhiteSpace(svg) ? null : (viewbox, svg);

    /// <summary>
    /// The size a picture is drawn at in a leaf of `w` x `h`. A `brush_preview`
    /// takes the WHOLE leaf, its own shape kept inside (the core's box is the
    /// smallest tile's: row 648 put a stroke 46 wide in a square of 10). A glyph
    /// is a square inset by 2 a side, this shell's own choice, or the whole side
    /// where that would leave nothing.
    /// </summary>
    internal static (double W, double H) PictureSize(double w, double h, bool whole)
    {
        if (whole) { return (w, h); }
        var side = Math.Min(w, h) - 4;
        if (side < 1) { side = Math.Min(w, h); }
        return (side, side);
    }

    /// <summary>
    /// W2b-9: which name a leaf's glyph is looked up under.
    ///
    /// ⛔ AN `icon` NODE NAMES ITS GLYPH UNDER `name`, NOT `icon`, AND NOTHING
    /// ELSE DOES. This mirrors the PRODUCER exactly --
    /// `panel_plan.rs::icon_names` carries the same special case:
    ///
    ///     push(&amp;st["icon"]);
    ///     if entry["type"] == "icon" { push(&amp;st["name"]); }
    ///     push(&amp;entry["values"]["bind.icon"]);
    ///
    /// which is how the plan's `icons` map acquires the definition at all. A
    /// shell that looked only under `icon` would resolve EVERY bare `icon` to
    /// null: it draws an empty face, counts an `icon-text`, and never asks for
    /// the SVG -- a complete, silent failure that passes every gate, because
    /// nothing downstream knows a glyph was expected.
    ///
    /// ⛔ AND THE `name` BRANCH IS TYPE-GATED DELIBERATELY. `name` is a
    /// STATIC_KEYS display string that other kinds also carry, so reading it
    /// unconditionally would make some other widget's label into an icon
    /// lookup. The producer gates it on the type; so does this.
    ///
    /// A resolved `bind.icon` wins over either literal, as in every port.
    /// </summary>
    internal static string? IconName(string? boundIcon, string? literalIcon, string? literalName, string type)
        => boundIcon ?? literalIcon ?? (type == "icon" ? literalName : null);

    /// <summary>
    /// W-b: a plan entry's `options` from its raw JSON (`panel_plan.rs::options_of`).
    ///
    /// Null when the core sent `null` (the node declares no list), when the key
    /// is absent, or when the bytes are not an array: a list control built from
    /// no list is the degenerate control this channel exists to prevent, so the
    /// caller must be able to tell "no list" from "an empty one".
    ///
    /// ⛔ THE SHELL DECIDES NOTHING ABOUT A ROW. A divider is a row whose `kind`
    /// is `separator`, and the core says so; an option's `value` is the text to
    /// commit, and `selected` is the core's answer to which row is the bound
    /// value. Any other `kind`, or an option missing its `value` or `label`
    /// string, is COUNTED in `Refused` and not offered.
    /// </summary>
    internal static PaneOptions? ReadOptions(string? json)
    {
        if (json is null) { return null; }
        try
        {
            using var doc = System.Text.Json.JsonDocument.Parse(json);
            var root = doc.RootElement;
            if (root.ValueKind != System.Text.Json.JsonValueKind.Array) { return null; }
            var rows = new List<PaneOption>();
            var refused = 0;
            var divided = false;
            foreach (var row in root.EnumerateArray())
            {
                var kind = Str(row, "kind");
                if (kind == "separator")
                {
                    rows.Add(new PaneOption(true, "", "", null, false));
                    divided = true;
                    continue;
                }
                if (kind != "option" || Str(row, "value") is not { } value || Str(row, "label") is not { } label)
                {
                    refused++;
                    continue;
                }
                var selected = row.TryGetProperty("selected", out var sel)
                               && sel.ValueKind == System.Text.Json.JsonValueKind.True;
                var off = row.TryGetProperty("disabled", out var no) && no.ValueKind == System.Text.Json.JsonValueKind.True;
                rows.Add(new PaneOption(false, value, label, Str(row, "glyph"), selected, Str(row, "icon"), off, divided));
                divided = false;
            }
            return new PaneOptions(rows, refused);
        }
        catch (System.Text.Json.JsonException)
        {
            return null;
        }
    }

    internal static string? Str(System.Text.Json.JsonElement row, string key) =>
        row.ValueKind == System.Text.Json.JsonValueKind.Object
        && row.TryGetProperty(key, out var v)
        && v.ValueKind == System.Text.Json.JsonValueKind.String
            ? v.GetString()
            : null;

    /// <summary>
    /// What an editable combo sends when a person LEAVES it (flask § 451,
    /// § 457): the typed text, as a text box's blur commits it, or null. Null
    /// when focus stayed inside the combo (into its own dropdown), when there
    /// is no readable text or it is empty or whitespace (flask § 459: putting
    /// the box back after a commit can leave it empty, and the next blur sent
    /// "" to the engine), when the text is what the core showed (its value
    /// or its label: <c>CommitOnBlur</c>'s rule), and when it names an item,
    /// which is a pick and goes by the selection path as Enter's does.
    /// </summary>
    internal static string? ComboBlurCommit(string? typed, string shownValue, string shownText,
        IEnumerable<string> itemTexts, bool focusStaysInCombo)
    {
        if (focusStaysInCombo || string.IsNullOrWhiteSpace(typed)) { return null; }
        if (!CommitOnBlur(typed, shownValue) || !CommitOnBlur(typed, shownText)) { return null; }
        return itemTexts.Any(t => string.Equals(t, typed, StringComparison.Ordinal)) ? null : typed;
    }

    /// <summary>
    /// W-b: what picking item <paramref name="picked"/> sends: its `value` text,
    /// or null when nothing is to be sent -- no item (-1, or out of range), or
    /// the item whose value the core already shows (<paramref name="shown"/>).
    ///
    /// ⛔ THE SECOND NULL IS THE ONE THAT MATTERS. Putting a list control back
    /// to the core's value raises the same selection-changed event a person's
    /// pick does, so without it every plan the core publishes would commit its
    /// own value back and run the widget's behaviors -- `CommitOnBlur`'s rule,
    /// for a list.
    ///
    /// ⛔ AND IT SENDS THE VALUE, NEVER THE LABEL: `stk_start_arrowhead_scale`
    /// labels 100 as "100%", and the core's commit parse accepts `100`.
    /// </summary>
    internal static string? ChoiceCommit(int picked, List<PaneOption> items, string? shown)
    {
        if (picked < 0 || picked >= items.Count) { return null; }
        var value = items[picked].Value;
        return string.Equals(value, shown, StringComparison.Ordinal) ? null : value;
    }

    /// <summary>
    /// Whether an EDITABLE combo's selection change is a person's pick: one made
    /// in its list, open now or closed by that same pick. Any other move is the
    /// platform COMPLETING typed text to an option (`13` to `135`), and it is not
    /// sent; the typed text goes by Enter or blur. flask § 499: after a
    /// re-entry completed `13`, Enter committed the selected `135` over a typed
    /// `31`.
    ///
    /// ⛔ NOT "the box shows the item's text": a completion WRITES that text, so
    /// that test passed it (§ 500). And there is no pick with the list closed:
    /// Down there changes nothing (§ 500, measured), so the list is the only door.
    /// </summary>
    internal static bool EditablePickIsReal(bool dropDownOpen, bool listJustClosed) =>
        dropDownOpen || listJustClosed;

    /// <summary>
    /// The item Up or Down picks in an editable combo with its list SHUT: the
    /// one after (or before) the core's own, staying put at either end; from a free
    /// value (no item, -1), Down picks the first and Up the last. -1 when the
    /// list is empty. flask § 505: the platform's own Down stepped the box
    /// `90` to `135` and sent nothing, so the shell takes the key and picks.
    /// </summary>
    internal static int ArrowPick(int coreIndex, int count, bool down)
    {
        if (count <= 0) { return -1; }
        if (coreIndex < 0 || coreIndex >= count) { return down ? 0 : count - 1; }
        if (down) { return coreIndex == count - 1 ? coreIndex : coreIndex + 1; }
        return coreIndex == 0 ? 0 : coreIndex - 1;
    }

    /// <summary>
    /// The text an editable combo's blur commits: the editor's, unless the
    /// platform has BLANKED it, when it is what the person last typed. flask
    /// § 504: putting the selection back to -1 blanked the editor after the
    /// undo had written the typed `13`, so the blur read `''` and the entry was
    /// lost. A box the person emptied themselves types `''`, which stays blank.
    /// </summary>
    internal static string? BlurText(string? box, string? typed) =>
        string.IsNullOrEmpty(box) ? typed : box;

    /// <summary>
    /// What Enter in an editable combo sends, from the EDITOR's text: the value
    /// of the item it names, or the text itself when it names none; nothing
    /// when it is the core's own value or text, or blank. The shell takes Enter
    /// itself (flask § 503: the platform's Enter resolved its own stale text,
    /// `135`, over the editor's `31`, and raised no TextSubmitted).
    /// </summary>
    internal static string? EnterCommit(string? typed, string shownValue, string shownText, List<PaneOption> items)
    {
        if (string.IsNullOrWhiteSpace(typed)) { return null; }
        var named = items.FindIndex(r => string.Equals(ChoiceText(r), typed, StringComparison.Ordinal));
        if (named >= 0) { return ChoiceCommit(named, items, shownValue); }
        return CommitOnBlur(typed, shownValue) && CommitOnBlur(typed, shownText) ? typed : null;
    }

    /// <summary>
    /// W-b: the text an item shows in the list. An `icon_select` row carries a
    /// `glyph` (a single mark, "•") beside its label, and both are shown; any
    /// other row shows its label.
    /// </summary>
    internal static string ChoiceText(PaneOption row) =>
        row.Glyph is { Length: > 0 } g ? $"{g}  {row.Label}" : row.Label;

    /// <summary>One part of a leaf (row 56), relative to the leaf's own origin, in DIPs.</summary>
    internal readonly record struct PartRect(double X, double Y, double W, double H);

    /// <summary>
    /// #803's LOW (jas, 10-31), measured on the box: the border a pane button
    /// wears, applied on every refresh. A labelled face (row 56's parts) wears
    /// none in either state: its parts are in the leaf's own coordinates and the
    /// web's face draws no border, so the style's 1-DIP border put both parts
    /// 1.33 DIP right and down of the plan. Any other button keeps its checked
    /// edge (1); unchecked it takes the style's (null: clear the local value).
    /// </summary>
    internal static double? ButtonEdge(bool on, bool labelledFace) => labelledFace ? 0 : on ? 1 : null;

    /// <summary>
    /// Row 69 (flask 719-721, jas 722), measured on the box at 150%: the padding
    /// around a text-faced toggle's label, in DIPs. WinUI's CheckBox template puts
    /// its label 5 down (8,5,0,0), laid out at 5.33; the label's line at the
    /// shell's font 12 is 15.96 high, so it ended at 21.29 inside a toggle the plan
    /// draws 20 high, and the toggle cut the bottom two pixel rows off every
    /// descender ("g", "p", "y"). A top of 3 ends the line at 19.29, a whole pixel
    /// row to spare; 4 would clear by 0.04 DIP. The left 8 is the template's own.
    /// </summary>
    internal static (double Left, double Top, double Right, double Bottom) ToggleLabelPadding => (8, 3, 0, 0);

    /// <summary>
    /// Whether a pane writes its plan to `SB_PLAN_OUT` (#323's file, which
    /// rendered_tree.ps1 compares with the live window). Every pane writes the
    /// ONE file, newest first, so with no owner the last pane to draw wins: since
    /// the canvas pane got a plan (10-13, its document tab) it drew last, and
    /// rendered_tree read the canvas's plan for every panel and refused each run
    /// (flask STATUS 727). With `SB_PANEL` set, only that panel's pane writes it;
    /// unset or empty, every pane does, as before.
    /// </summary>
    internal static bool WritesPlanOut(string paneId, string? panelKnob) =>
        string.IsNullOrEmpty(panelKnob) || string.Equals(paneId, panelKnob, StringComparison.Ordinal);

    /// <summary>
    /// Whether the open dialog's plan goes to `SB_PLAN_OUT` (dialogs at level 2,
    /// flask STATUS 749): only when `SB_PANEL` names THAT dialog. Unset means
    /// "every pane" for the dock, and a dialog never overwrites the dock's file.
    /// </summary>
    internal static bool DialogWritesPlanOut(string dialogId, string? panelKnob) =>
        !string.IsNullOrEmpty(panelKnob) && string.Equals(dialogId, panelKnob, StringComparison.Ordinal);

    /// <summary>
    /// The engine opener (piece 2): `SB_DIALOG_OPEN=&lt;dialog id&gt;` opens that
    /// dialog in the engine through `jas_dialog_open`, with no menubar item, and
    /// `SB_DIALOG_PARAMS` is its literal params, a JSON object (`{}` when unset).
    /// Unset or blank asks for nothing. An id that is not `[a-z0-9_]+`, or params
    /// that are not an object, is refused by name; JSON inside the braces is the
    /// engine's to refuse (`BadJson`, `UnliteralParam`), and it names its reason.
    /// </summary>
    internal static (string? Id, string Params, string? Refusal) DialogOpenKnob(string? idKnob, string? paramsKnob)
    {
        if (string.IsNullOrWhiteSpace(idKnob)) { return (null, "{}", null); }
        var id = idKnob.Trim();
        foreach (var c in id)
        {
            if (!(c is >= 'a' and <= 'z' || c is >= '0' and <= '9' || c == '_'))
            {
                return (null, "{}", $"SB_DIALOG_OPEN='{idKnob}' is not a dialog id ([a-z0-9_]+)");
            }
        }
        var ps = string.IsNullOrWhiteSpace(paramsKnob) ? "{}" : paramsKnob.Trim();
        if (!ps.StartsWith('{') || !ps.EndsWith('}'))
        {
            return (null, "{}", $"SB_DIALOG_PARAMS='{paramsKnob}' is not a JSON object");
        }
        return (id, ps, null);
    }

    /// <summary>A labelled icon_button's parts (row 56): its icon, and its label when the engine planned room for one.</summary>
    internal sealed record LeafParts(PartRect Icon, PartRect? Label);

    /// <summary>
    /// ROW 56 (#796): a labelled `icon_button`'s `parts`, the icon's and the
    /// label's rects, which the engine plans in plan coordinates. Read relative to
    /// the leaf's own origin (`leafX`, `leafY`), the shell's one subtraction; the
    /// shell does no layout of its own. Null (an icon-only button) when there is no
    /// `parts`, no usable icon (four numbers, a positive size), or the text is not
    /// JSON. A label of no width is dropped and the icon kept.
    /// </summary>
    internal static LeafParts? ReadParts(string? partsJson, long leafX, long leafY)
    {
        if (string.IsNullOrEmpty(partsJson)) { return null; }
        try
        {
            using var doc = System.Text.Json.JsonDocument.Parse(partsJson);
            PartRect? Read(string key)
            {
                if (doc.RootElement.ValueKind != System.Text.Json.JsonValueKind.Object
                    || !doc.RootElement.TryGetProperty(key, out var r)
                    || r.ValueKind != System.Text.Json.JsonValueKind.Object) { return null; }
                double? N(string k) => r.TryGetProperty(k, out var v) && v.ValueKind == System.Text.Json.JsonValueKind.Number
                    ? v.GetDouble() : null;
                return N("x") is { } x && N("y") is { } y && N("w") is { } w && N("h") is { } h && w > 0 && h > 0
                    ? new PartRect(x - leafX, y - leafY, w, h)
                    : null;
            }
            return Read("icon") is { } icon ? new LeafParts(icon, Read("label")) : null;
        }
        catch (System.Text.Json.JsonException)
        {
            return null;
        }
    }

    /// <summary>
    /// FORK A (#384): a `slider`'s track, from the plan's `numbers` channel (the
    /// node's LITERAL min/max/step). Null -- a counted placeholder, never a guessed
    /// range -- when the core sent no `numbers` (an older core), a bound is missing
    /// or not a number, or min is not below max. A non-positive step is dropped.
    /// ⛔ THE TRACK ONLY DRAWS: the engine parses, clamps and snaps every commit
    /// (`widget_commit::parse_commit`), so nothing here enforces these numbers.
    /// </summary>
    internal static SliderTrack? ReadSliderTrack(string? numbersJson)
    {
        if (string.IsNullOrEmpty(numbersJson)) { return null; }
        try
        {
            using var doc = System.Text.Json.JsonDocument.Parse(numbersJson);
            var root = doc.RootElement;
            if (root.ValueKind != System.Text.Json.JsonValueKind.Object) { return null; }
            double? Num(string key) =>
                root.TryGetProperty(key, out var v) && v.ValueKind == System.Text.Json.JsonValueKind.Number
                    ? v.GetDouble() : null;
            if (Num("min") is not { } min || Num("max") is not { } max || min >= max) { return null; }
            var step = Num("step") is { } st && st > 0 ? st : (double?)null;
            return new SliderTrack(min, max, step);
        }
        catch (System.Text.Json.JsonException) { return null; }
    }

    /// <summary>
    /// Row 656: how far below the top of its place a line of words begins, so
    /// that it stands in the middle. A line taller than its place begins at the top.
    /// </summary>
    internal static double WordsTop(double place, double line) => line < place ? (place - line) / 2 : 0;

    /// <summary>
    /// Whether the engine gave words room for more than one line: a sentence of
    /// a dialog, which breaks into lines where a label of a panel is cut short.
    /// </summary>
    internal static bool HasLines(double place, double line) => place >= 2 * line;

    /// <summary>Row 656: the size of a leaf's words when its spec gives none.</summary>
    internal const double DefaultWordSize = 12;

    /// <summary>
    /// Row 656: the size of a leaf's words, from the plan's `numbers.font_size`,
    /// which is the spec's `style.font_size`. The panels' labels declare 9 to 12,
    /// and drawn all at 12 the longer ones were cut (`Arrowhea...`). The default
    /// when the plan sends none, or a number that is no size.
    /// </summary>
    internal static double ReadWordSize(string? numbersJson)
    {
        if (string.IsNullOrEmpty(numbersJson)) { return DefaultWordSize; }
        try
        {
            using var doc = System.Text.Json.JsonDocument.Parse(numbersJson);
            var root = doc.RootElement;
            return root.ValueKind == System.Text.Json.JsonValueKind.Object
                && root.TryGetProperty("font_size", out var v) && v.ValueKind == System.Text.Json.JsonValueKind.Number
                && v.GetDouble() is > 0 and var size ? size : DefaultWordSize;
        }
        catch (System.Text.Json.JsonException) { return DefaultWordSize; }
    }

    /// <summary>
    /// FORK A: where the core's value puts the thumb, read invariantly. Null when
    /// the core sent no number; the thumb is then left where it is.
    /// </summary>
    internal static double? SliderPosition(string? coreValue) =>
        double.TryParse(coreValue, System.Globalization.NumberStyles.Float,
                        System.Globalization.CultureInfo.InvariantCulture, out var d) ? d : null;

    /// <summary>
    /// FORK A: the text a slider's RELEASE commits -- the dragged number as the
    /// contract writes it (<see cref="ContractNumber"/>) -- or null when it is numerically the value
    /// the core already shows (a release that moved nothing sends nothing, as
    /// <see cref="ChoiceCommit"/> does). ⛔ NO SNAP, NO CLAMP: the engine's.
    /// </summary>
    internal static string? SliderCommit(double dragged, string? shown) =>
        SliderPosition(shown) is { } at && at == dragged
            ? null
            : ContractNumber(dragged);

    /// <summary>
    /// How a WinUI Slider fits a planned height (the 10-30 sitting, finding 15):
    /// the thumb, its inner dot, and the equal margins that centre it, or null
    /// when the plan's height already holds the template. WinAppSDK 1.8's
    /// template stacks `SliderPreContentMargin` (14), an 18-DIP thumb and
    /// `SliderPostContentMargin` (14): 46 DIP. In Swatch Options' 12-DIP rows
    /// the track was clipped and only the thumb's top showed. The shell sets
    /// these as the control's own theme resources.
    ///
    /// ⛔ NO FLOOR, NO CLAMP (check_shell_interaction_path, F-6). The template's
    /// own 18-DIP thumb when the row holds it between 1-DIP edges; otherwise
    /// the thumb the row has room for. A row with no room for any thumb is
    /// REFUSED (null), never drawn with one it cannot hold. A first version
    /// floored the thumb at 6 DIP, which gave a 2-DIP row a NEGATIVE margin.
    /// </summary>
    internal static (double Thumb, double Inner, double Margin)? SliderFit(double planHeight)
    {
        const double natural = 14 + 18 + 14, templateThumb = 18, edges = 2;
        if (!(planHeight > edges) || planHeight >= natural) { return null; }
        var thumb = planHeight >= templateThumb + edges ? templateThumb : planHeight - edges;
        return (thumb, Math.Round(thumb * 2 / 3, 2), (planHeight - thumb) / 2);
    }

    /// <summary>
    /// The scale that fits a WinUI RadioButton into a planned height (finding
    /// 14), or null when it fits as it is. Its template draws a 20-DIP circle
    /// centred in a FIXED 32-DIP row, and no theme resource sizes either, so
    /// the color picker's shorter rows showed part of a circle.
    /// </summary>
    internal static double? RadioScale(double planHeight) =>
        planHeight > 0 && planHeight < RadioNaturalHeight ? planHeight / RadioNaturalHeight : null;

    /// <summary>The row height WinUI's RadioButton template draws in.</summary>
    internal const double RadioNaturalHeight = 32;

    /// <summary>
    /// A number as the contract's grammar writes it (`WIDGET_EVENTS.md`):
    /// invariant, fixed-point, to 15 significant digits. ⛔ NEVER `"R"`: .NET's
    /// round-trip text writes an EXPONENT below 1e-5 (`1.6666666666666667E-06`),
    /// which the grammar refuses, so a value a hair from 0 was a `BadValue`.
    /// </summary>
    internal static string ContractNumber(double d) =>
        d.ToString("0.#################", System.Globalization.CultureInfo.InvariantCulture);

    /// <summary>
    /// FORK B2 (#394): the colour bar's POINT under the pointer, `u,v`, with
    /// u = x / width and v = y / height from the bar's own top-left, as invariant
    /// fixed-point text (<see cref="ContractNumber"/>) and no space. ⛔ NOT CLAMPED: a captured pointer past the
    /// edge is sent as given, and the engine clamps and maps it
    /// (`color_util::color_bar_rgb`). An unsized bar or a non-finite pointer
    /// names no point.
    /// </summary>
    internal static string? ColorBarPoint(double x, double y, double width, double height) =>
        double.IsFinite(x) && double.IsFinite(y) && double.IsFinite(width) && double.IsFinite(height)
        && width > 0 && height > 0
            ? ContractNumber(x / width) + "," + ContractNumber(y / height)
            : null;

    /// <summary>
    /// Finding 13, step 4: the point a picker surface sends. The Color Picker's
    /// strip (`color_hue_bar`) sends ONE number, `v`, since its pick never reads
    /// a `u` (WIDGET_EVENTS.md); the field (`color_gradient`) and the colour bar
    /// send `u,v` (<see cref="ColorBarPoint"/>). Null when the surface or the
    /// pointer names no point.
    /// </summary>
    internal static string? PickerPoint(string kind, double x, double y, double width, double height) =>
        kind == "color_hue_bar"
            ? double.IsFinite(y) && double.IsFinite(height) && height > 0 ? ContractNumber(y / height) : null
            : ColorBarPoint(x, y, width, height);

    /// <summary>
    /// A held move sends `change` only when it names a new point, so a pointer
    /// that reports the same spot twice costs the engine nothing.
    /// </summary>
    internal static string? ColorBarChange(string? point, string? lastSent) =>
        point is not null && point != lastSent ? point : null;

    /// <summary>
    /// jas §612: a layout container that answers events (a Layers or Artboards
    /// row, the Layers select square), by path; drawn as a transparent surface
    /// beneath its children, so a child's own control wins the press. Row 662: a
    /// section (a `disclosure`) is the bar that the plan calls `parts.header`,
    /// not its whole rect, with its name in <c>Section</c> and its fold.
    /// </summary>
    internal sealed record HitBox(string Path, string Id, double X, double Y, double W, double H, IReadOnlyList<string> Events,
                                  string? Background = null, string? Border = null, bool? Selected = null, string? Summary = null,
                                  string? Section = null, bool Folded = false);

    /// <summary>
    /// Row 309b (jas STATUS-flask 1077): a hit surface's accessible Name, its
    /// plan summary (row 309a resolves a row's own template, `{{brush.name}}`),
    /// or EMPTY with none, so a screen reader falls through to the row's own
    /// text rather than reading a plan path aloud.
    /// </summary>
    internal static string SurfaceName(HitBox hit) => hit.Summary ?? "";

    /// <summary>
    /// Row 309b: a hit surface's HelpText, `surface <plan path>`: the key a
    /// harness driver finds a row's surface by (`send_hand.ps1`'s collector),
    /// moved off the Name a screen reader speaks.
    /// </summary>
    internal static string SurfaceHelpText(string path) => "surface " + path;

    /// <summary>
    /// Row 317a (jas STATUS-flask 1093, flask 1094): every leaf kind the pane
    /// builds, and whether it takes its plan summary as its UI Automation Name.
    /// A kind with no visible label of its own (an input, a select, a slider, a
    /// swatch, a preview, a bar) had an EMPTY Name, so a screen reader announced
    /// an unnamed edit box or tile: measured, 84 such leaves on the 16 panels at
    /// launch, each with a summary in its plan. A kind that names itself (its
    /// text, its label, its options) or is decoration takes none here.
    /// </summary>
    internal static readonly IReadOnlyDictionary<string, (bool TakesSummary, string Why)> LeafNameKinds =
        new Dictionary<string, (bool, string)>(StringComparer.Ordinal)
        {
            ["number_input"] = (true, "a text box shows only its value"),
            ["length_input"] = (true, "a text box shows only its value and unit"),
            ["text_input"] = (true, "a text box shows only what is typed"),
            ["select"] = (true, "a combo box shows only its current option"),
            ["icon_select"] = (true, "a combo box shows only its current icon"),
            ["combo_box"] = (true, "an editable combo box shows only its value"),
            ["dropdown"] = (true, "a combo box shows only its current option"),
            ["slider"] = (true, "a slider shows only its thumb"),
            ["color_swatch"] = (true, "a swatch shows only its colour"),
            ["placeholder"] = (true, "a preview tile shows only a picture"),
            ["element_preview"] = (false, "drawn only as the Layers row's thumbnail (lp_preview), beside the name text that names the row (row 338)"),
            ["brush_preview"] = (true, "a preview shows only a picture"),
            ["page_preview"] = (true, "the picture of a printed page shows only a picture; its two buttons have names of their own"),
            ["color_bar"] = (true, "a colour bar shows only colour"),
            ["color_hue_bar"] = (true, "a hue bar shows only colour"),
            ["color_gradient"] = (true, "a gradient field shows only colour"),
            ["gradient_slider"] = (true, "a gradient strip shows only colour and stops"),
            ["gradient_tile"] = (true, "a gradient tile shows only its gradient"),
            ["text"] = (false, "its own text is its name"),
            ["button"] = (false, "its label is its name"),
            ["icon_button"] = (true, "row 318: its face is a picture, so it is named by its summary"),
            ["toggle"] = (true, "row 317c: a toggle with no visible label takes its summary; a labelled one is named by its label"),
            ["checkbox"] = (true, "row 317c: a checkbox with no visible label takes its summary; a labelled one is named by its label"),
            ["radio"] = (true, "row 317c: a radio with no visible label takes its summary; a labelled one is named by its label"),
            ["radio_group"] = (true, "row 317c: the group is named by its summary; each option by its label, or by the summary when its label is empty"),
            ["icon_button_group"] = (true, "row 317c: the group is named by its summary; each option by its label, or by the summary when its label is empty"),
            ["reference_point_widget"] = (true, "row 317c: the grid is named by its summary; each anchor cell by its label"),
            ["icon"] = (false, "decoration"),
            ["separator"] = (false, "decoration"),
            ["spacer"] = (false, "decoration"),
        };

    /// <summary>
    /// Row 317a: the UI Automation Name a leaf takes from its plan summary, or
    /// null when its kind names itself, is decoration, or it has no summary.
    /// </summary>
    internal static string? LeafName(string kind, string? summary, string? label = null) =>
        summary is { Length: > 0 } && LeafNameKinds.TryGetValue(kind, out var k) && k.TakesSummary
            && !(LabelledKinds.Contains(kind) && label is { Length: > 0 }) ? summary : null;

    /// <summary>Row 317c: the kinds whose visible label, when they have one,
    /// is their name (a summary names only a label-less one).</summary>
    internal static readonly IReadOnlySet<string> LabelledKinds =
        new HashSet<string>(StringComparer.Ordinal) { "toggle", "checkbox", "radio" };

    /// <summary>
    /// Row 317c (flask STATUS-flask 1110): the UI Automation Name of one option
    /// of a `radio_group` or `icon_button_group` (or a reference point's cell):
    /// its own label, or, when that label is empty, its group's summary. A
    /// one-option radio (the colour picker's channel radios) IS its group's
    /// control, so its empty label left the only pressable element unnamed.
    /// </summary>
    internal static string? OptionName(string? label, string? groupSummary) =>
        label is { Length: > 0 } ? label : groupSummary is { Length: > 0 } ? groupSummary : null;

    /// <summary>
    /// Row 332: the leaf kinds drawn only for the eye, the shared fixture's
    /// <c>decoration</c> column (<c>workspace/tests/leaf_name_kinds.yaml</c>),
    /// pinned to it by the C# arm 332, as Rust <c>foreach::DECORATION_KINDS</c>
    /// and Swift <c>decorationKinds</c> are by their own tests.
    /// </summary>
    internal static readonly IReadOnlySet<string> DecorationKinds =
        new HashSet<string>(StringComparer.Ordinal) { "element_preview", "icon", "separator", "spacer" };

    /// <summary>
    /// Row 331 (jas STATUS-flask 1131): whether a leaf kind is decoration, drawn
    /// but hidden from screen readers. A plain <c>icon</c> has no summary and
    /// no label: the control beside it carries the name
    /// (<c>workspace/tests/leaf_name_kinds.yaml</c>), so a reader that stopped
    /// on it would hear an unnamed image. The web hides it with
    /// <c>aria-hidden</c>, the Mac with <c>accessibilityHidden</c>. Row 332: it
    /// reads <see cref="DecorationKinds"/>, so a separator and a spacer answer
    /// true too; hiding them in the shell is the Windows half of row 332.
    /// </summary>
    internal static bool IsDecoration(string kind) => DecorationKinds.Contains(kind);

    /// <summary>
    /// jas §927 item 1: a plan entry's `selected`, the engine's resolution of
    /// the node's `bind.selected_in` membership (by the web's own law, so the
    /// shell tests no list). True or false as sent; null when the entry has no
    /// `selected` (the node declares no `selected_in`, or an older core) or
    /// carries anything but a bool.
    /// </summary>
    internal static bool? ReadSelected(System.Text.Json.JsonElement entry) =>
        entry.ValueKind == System.Text.Json.JsonValueKind.Object && entry.TryGetProperty("selected", out var s)
            ? s.ValueKind switch
            {
                System.Text.Json.JsonValueKind.True => true,
                System.Text.Json.JsonValueKind.False => false,
                _ => null,
            }
            : null;

    /// <summary>
    /// jas §927 item 1: a selected tile's outline, the web's
    /// `outline:2px solid #007aff` (the swatch tile's `SwatchBorder::Selected`
    /// and the brush tile's alike). Null for an unselected tile or one with no
    /// `selected`: it keeps its own edge.
    /// </summary>
    internal static (double Width, byte R, byte G, byte B)? TileOutline(bool? selected) =>
        selected == true ? (2, 0x00, 0x7A, 0xFF) : null;

    /// <summary>
    /// Row 185: whether a panel event repaints the canvas. It does when the
    /// document moved, and also when the engine answered CHANGED (a clear error
    /// channel) with the document unchanged: an Alt-click on the mask preview
    /// toggles mask isolation, model state the frame draws and the document
    /// does not hold. An `Unchanged` answer with no document change does not.
    /// </summary>
    internal static bool PanelEventRepaints(bool docChanged, string channel) =>
        docChanged || channel.Length == 0;

    /// <summary>
    /// jas §941 (row 169 slice 3): a `placeholder` leaf's persistent highlight,
    /// the web's `render_placeholder` `outline:2px solid #4a90d9` with
    /// `outline-offset:-2px` (inset), while `bind.checked` reads "true". The
    /// Opacity previews use it to mark the active editing target. Null draws
    /// no outline. Only the canonical "true" checks it.
    /// </summary>
    internal static (double Width, byte R, byte G, byte B)? PlaceholderOutline(string? @checked) =>
        @checked == "true" ? (2, 0x4A, 0x90, 0xD9) : null;

    /// <summary>jas §941: a placeholder's opacity, the web's `opacity:0.5` while `bind.disabled` reads "true", else 1.</summary>
    internal static double PlaceholderOpacity(string? disabled) => disabled == "true" ? 0.5 : 1;

    /// <summary>
    /// jas §941: whether a press on a placeholder is sent as `click`. The plan
    /// must say the node answers it and the node must have an address
    /// (<see cref="RoutesEvent"/>), and it must not be disabled: the web gives
    /// a disabled placeholder no handler. Read at the press, since
    /// `bind.disabled` moves without a rebuild.
    /// </summary>
    internal static bool PlaceholderSendsClick(IReadOnlyList<string>? events, string id, string? path, string? disabled) =>
        disabled != "true" && RoutesEvent(events, id, path, "click");

    /// <summary>
    /// Row 752: whether a `color_swatch` is a button: the plan says it answers a
    /// click, it has an address, and it is no item of a list (`bind.selected_in`).
    /// SCHEMA.md, "A swatch that is pressed".
    /// </summary>
    internal static bool SwatchIsButton(IReadOnlyList<string>? events, string id, string? path, string? selectedIn) =>
        selectedIn is null && RoutesEvent(events, id, path, "click");

    /// <summary>Row 752: whether a swatch's plan disables it now: no Tab stop, and a press does nothing.</summary>
    internal static bool SwatchIsDead(string? disabled) => disabled == "true";

    /// <summary>jas §941: a placeholder's face, the web's `[{summary}]`, else `[{type}]`.</summary>
    internal static string PlaceholderText(string? summary, string type) =>
        $"[{(string.IsNullOrEmpty(summary) ? type : summary)}]";

    /// <summary>
    /// jas STATUS-flask 967: a placeholder tile's UIA <c>IsEnabled</c>, the plan's
    /// <c>bind.disabled</c> turned round. A Grid's plain peer always says enabled,
    /// so the rendered tree read `op_mask_preview enabled: plan=false rendered=true`.
    /// </summary>
    internal static bool PlaceholderEnabled(string? disabled) => disabled != "true";

    /// <summary>
    /// jas §941: a placeholder's UIA `ItemStatus`: `checked` and/or `disabled`,
    /// space-separated, exactly when the plan says so. A Grid's peer has no
    /// toggle state a reader can see, so this is how a driver reads the
    /// highlight. Its enabled state is also on the peer's own `IsEnabled`
    /// (<see cref="PlaceholderEnabled"/>, jas STATUS-flask 967/968).
    /// </summary>
    internal static string PlaceholderStatus(string? @checked, string? disabled) =>
        string.Join(" ", new[] { @checked == "true" ? "checked" : null, disabled == "true" ? "disabled" : null }.Where(s => s is not null));

    /// <summary>
    /// jas §927 item 1: a tile's UIA `ItemStatus`, `selected` exactly when the
    /// plan says so, as an option button's is.
    /// </summary>
    internal static string TileStatus(bool? selected) => selected == true ? "selected" : "";

    /// <summary>
    /// jas §630: a surface's paint, from its `bind.background`: a `#rrggbb`
    /// paints (a panel-selected row's highlight); `transparent`, an absent key
    /// or anything else paints nothing. Never a guess: an unresolved template
    /// is withheld by the plan and would not arrive, and if it did it is not a
    /// colour.
    /// </summary>
    internal static (byte R, byte G, byte B)? SurfaceFill(string? background) => SwatchColor(background);

    /// <summary>
    /// The 10-30 sitting, finding 6: a surface's border, from its `bind.border`
    /// (#769 binds the Layers select square's, e.g. `1px solid #555555`; the
    /// colour follows the appearance). Exactly `&lt;w&gt;px solid #rrggbb` with a
    /// positive width draws; any other spelling (another style, no colour, a
    /// template) is refused, never guessed.
    /// </summary>
    internal static (double Width, byte R, byte G, byte B)? SurfaceBorder(string? border)
    {
        if (border is null) { return null; }
        var m = System.Text.RegularExpressions.Regex.Match(border,
            @"^\s*(\d+(?:\.\d+)?)px\s+solid\s+(#[0-9a-fA-F]{6})\s*$");
        if (!m.Success
            || !double.TryParse(m.Groups[1].Value, System.Globalization.NumberStyles.Float,
                                System.Globalization.CultureInfo.InvariantCulture, out var width)
            || !(width > 0)
            || SwatchColor(m.Groups[2].Value) is not { } c) { return null; }
        return (width, c.R, c.G, c.B);
    }

    /// <summary>
    /// O97 rung B: how far a leaf's content passes its plan rect. Each bound is a
    /// descendant's rendered rect, already transformed into the LEAF's coordinates
    /// (so a Viewbox's scale counts, as #770's radios need), and the leaf's rect is
    /// [0,w] × [0,h]. The answer is the largest overflow on each side (left, top,
    /// right, bottom), or null when none passes <paramref name="tol"/>. A bound that
    /// is not finite (a descendant with no layout) is skipped, never read as a
    /// spill. No bounds is null: whether the walk RAN is its own count, not this.
    /// </summary>
    internal static (double L, double T, double R, double B)? ClipOverflow(
        double w, double h, IEnumerable<(double X, double Y, double W, double H)> bounds, double tol = 0.5)
    {
        double l = 0, t = 0, r = 0, b = 0;
        foreach (var (x, y, bw, bh) in bounds)
        {
            if (!double.IsFinite(x) || !double.IsFinite(y) || !double.IsFinite(bw) || !double.IsFinite(bh)) { continue; }
            // A running maximum per side, written out: the interaction-path gate
            // refuses the clamp form, and this is a comparison, not a clamp.
            if (-x > l) { l = -x; }
            if (-y > t) { t = -y; }
            if (x + bw - w > r) { r = x + bw - w; }
            if (y + bh - h > b) { b = y + bh - h; }
        }
        return l > tol || t > tol || r > tol || b > tol ? (l, t, r, b) : null;
    }

    /// <summary>
    /// O97 rung B, THE RULE THE ARM JUDGES BY (flask STATUS 734–735, measured): a
    /// drawing part is LOST when under <paramref name="minInside"/> of its area lies
    /// inside the plan rect [0,w] × [0,h]. Spill alone is not a loss: a fixed
    /// slider's thumb halo spills 2 DIP and draws, while finding 15's broken slider
    /// has its track wholly outside and its ring 0.37 inside. The answer is
    /// <see cref="ClipOverflow"/> over the LOST parts only, or null when none is
    /// lost. A part with no area is never judged.
    /// </summary>
    internal static (double L, double T, double R, double B)? ClipLost(
        double w, double h, IEnumerable<(double X, double Y, double W, double H)> parts, double minInside = 0.5)
    {
        static double Overlap(double a0, double a1, double b0, double b1)
        {
            var lo = a0 > b0 ? a0 : b0;
            var hi = a1 < b1 ? a1 : b1;
            return hi > lo ? hi - lo : 0;
        }
        var lost = new List<(double X, double Y, double W, double H)>();
        foreach (var p in parts)
        {
            if (!double.IsFinite(p.X) || !double.IsFinite(p.Y) || !double.IsFinite(p.W) || !double.IsFinite(p.H)) { continue; }
            var area = p.W * p.H;
            if (!(area > 0)) { continue; }
            var inside = Overlap(p.X, p.X + p.W, 0, w) * Overlap(p.Y, p.Y + p.H, 0, h);
            if (inside / area < minInside) { lost.Add(p); }
        }
        return lost.Count == 0 ? null : ClipOverflow(w, h, lost, tol: 0);
    }

    /// <summary>A clip's `over=` text: four invariant numbers, at most one decimal, so a comma culture cannot split the field.</summary>
    internal static string ClipOverText((double L, double T, double R, double B) o) =>
        string.Join(",", new[] { o.L, o.T, o.R, o.B }.Select(v => v.ToString("0.#", System.Globalization.CultureInfo.InvariantCulture)));

    /// <summary>A clipped leaf's `plan=` text, `<w>x<h>`, invariant like <see cref="ClipOverText"/>.</summary>
    internal static string ClipSizeText(double w, double h) =>
        w.ToString("0.#", System.Globalization.CultureInfo.InvariantCulture) + "x"
        + h.ToString("0.#", System.Globalization.CultureInfo.InvariantCulture);

    /// <summary>
    /// O97 rung C, one draw-order probe: at (<see cref="X"/>, <see cref="Y"/>), the
    /// centre of two leaves' overlap in pane coordinates, <see cref="Upper"/> must be
    /// drawn over <see cref="Lower"/>. Names are the leaves' ids (or plan paths).
    /// </summary>
    internal sealed record ZProbe(string Upper, string Lower, double X, double Y);

    /// <summary>
    /// O97 rung C, the draw-order arm (the 10-30 sitting, finding 12: the stroke
    /// swatch was always drawn over the fill). For each pair of leaves, in plan
    /// order, whose rects overlap by more than <paramref name="minSide"/> on both
    /// axes and where at least one carries a planned `bind.z_index`, the EXPECTED
    /// top: the higher planned z (absent = 0, as `Canvas.ZIndex` defaults), ties to
    /// the LATER leaf (the Canvas draws later children over earlier ones). This is
    /// the plan's answer only; what the compositor stacks is measured by the shell
    /// at the probe point. Overlap alone is not this finding, so a pair with no
    /// planned z is never probed, and a leaf with no area or no layout never is.
    /// </summary>
    internal static IReadOnlyList<ZProbe> OverlapProbes(
        IReadOnlyList<(string Who, double X, double Y, double W, double H, int? Z)> leaves, double minSide = 0.5)
    {
        static bool Laid((string Who, double X, double Y, double W, double H, int? Z) l) =>
            double.IsFinite(l.X) && double.IsFinite(l.Y) && double.IsFinite(l.W) && double.IsFinite(l.H) && l.W > 0 && l.H > 0;
        var probes = new List<ZProbe>();
        for (var i = 0; i < leaves.Count; i++)
        {
            var a = leaves[i];
            if (!Laid(a)) { continue; }
            for (var j = i + 1; j < leaves.Count; j++)
            {
                var b = leaves[j];
                if (!Laid(b) || (a.Z is null && b.Z is null)) { continue; }
                var x0 = a.X > b.X ? a.X : b.X;
                var x1 = a.X + a.W < b.X + b.W ? a.X + a.W : b.X + b.W;
                var y0 = a.Y > b.Y ? a.Y : b.Y;
                var y1 = a.Y + a.H < b.Y + b.H ? a.Y + a.H : b.Y + b.H;
                if (!(x1 - x0 > minSide) || !(y1 - y0 > minSide)) { continue; }
                var aOnTop = (a.Z ?? 0) > (b.Z ?? 0);
                var (upper, lower) = aOnTop ? (a.Who, b.Who) : (b.Who, a.Who);
                probes.Add(new ZProbe(upper, lower, (x0 + x1) / 2, (y0 + y1) / 2));
            }
        }
        return probes;
    }

    /// <summary>
    /// O97 rung C, the border arm (the 10-30 sitting, finding 6: the Layers select
    /// square drew no border). A surface whose plan carries a non-empty
    /// `bind.border` must DRAW one: <paramref name="drawn"/> is the Border's
    /// thickness per side (left, top, right, bottom) and <paramref name="colour"/>
    /// its brush's colour, or null when the brush shows nothing. Null is a pass
    /// (or no border planned); otherwise the `why=` text of a PANEL MISDRAWN row:
    /// `none`, `width:&lt;l,t,r,b&gt;/&lt;planned&gt;`, `colour:#drawn/#planned`, or
    /// `refused` for a planned spelling <see cref="SurfaceBorder"/> does not draw.
    /// Whether a border is PLANNED is the string's presence, never the parser's
    /// answer, so a parser that refuses everything is a miss on every surface.
    /// </summary>
    internal static string? BorderMiss(string? planned, (double L, double T, double R, double B) drawn,
                                       (byte R, byte G, byte B)? colour)
    {
        if (string.IsNullOrWhiteSpace(planned)) { return null; }
        if (SurfaceBorder(planned) is not { } want) { return "refused"; }
        if (colour is not { } got || !(drawn.L > 0 || drawn.T > 0 || drawn.R > 0 || drawn.B > 0)) { return "none"; }
        static string N(double v) => v.ToString("0.#", System.Globalization.CultureInfo.InvariantCulture);
        if (drawn.L != want.Width || drawn.T != want.Width || drawn.R != want.Width || drawn.B != want.Width)
        {
            return $"width:{N(drawn.L)},{N(drawn.T)},{N(drawn.R)},{N(drawn.B)}/{N(want.Width)}";
        }
        if (got.R != want.R || got.G != want.G || got.B != want.B)
        {
            return $"colour:#{got.R:x2}{got.G:x2}{got.B:x2}/#{want.R:x2}{want.G:x2}{want.B:x2}";
        }
        return null;
    }

    /// <summary>
    /// flask STATUS 1079: the WinUI theme resources a choice control (select,
    /// icon_select, combo_box) overrides in its own Resources, so it draws inside
    /// its plan cell. `ComboBoxThemeMinWidth` (64 in WinUI 1.8's generic.xaml) is
    /// the MinWidth of the template's VISIBLE Background border; the control's own
    /// `MinWidth = 0` does not reach it, so a cell under 64 DIP drew past its
    /// cell (the Gradient panel's 57-DIP size dropdown lost its right border at
    /// the panel's edge).
    /// </summary>
    internal static IReadOnlyList<(string Key, double Value)> ChoiceThemeOverrides { get; } =
        new[] { ("ComboBoxThemeMinWidth", 0.0) };

    /// <summary>
    /// Row 656: what a choice control's arrow takes of its cell. WinUI 1.8's
    /// ComboBox template gives the arrow a column of 38 DIP, as a number and not
    /// as a resource, and stands the 12 DIP arrow 14 from its right edge. The
    /// panels' menus are narrow: Opacity's mode menu had 39 DIP left for its words
    /// and read `Norma`. The arrow keeps its size, 4 DIP from the edge as the
    /// words are from theirs.
    /// </summary>
    internal static (double Column, double Right) ChoiceArrow { get; } = (20.0, 4.0);

    /// <summary>
    /// jas §612: the plan's layout containers (`chrome` and `containers`, in plan
    /// order) whose `events` is non-empty, with any under a `hidden` path
    /// skipped. Leaves are their own controls and never surfaces. Null when the
    /// plan does not parse: never read as "no surfaces".
    /// </summary>
    internal static List<HitBox>? HitBoxes(string planJson) => Boxes(planJson)?.Where(b => b.Events.Count > 0).ToList();

    /// <summary>
    /// The containers that answer nothing and have an edge or a ground of their
    /// own (a dialog's framed group, a Concepts row): drawn, and never pressed.
    /// </summary>
    internal static List<HitBox>? Frames(string planJson) =>
        Boxes(planJson)?.Where(b => b.Events.Count == 0 && (b.Background ?? b.Border) is not null).ToList();

    private static List<HitBox>? Boxes(string planJson)
    {
        try
        {
            using var doc = System.Text.Json.JsonDocument.Parse(planJson);
            var root = doc.RootElement;
            var hidden = new List<long[]>();
            if (root.TryGetProperty("hidden", out var hs))
            {
                foreach (var h in hs.EnumerateArray()) { hidden.Add(h.EnumerateArray().Select(x => x.GetInt64()).ToArray()); }
            }
            var boxes = new List<HitBox>();
            foreach (var list in new[] { "chrome", "containers" })
            {
                if (!root.TryGetProperty(list, out var entries)) { continue; }
                foreach (var e in entries.EnumerateArray())
                {
                    var events = ReadEvents(e.TryGetProperty("events", out var evs) ? evs.GetRawText() : null) ?? new List<string>();
                    var p = e.GetProperty("path").EnumerateArray().Select(x => x.GetInt64()).ToArray();
                    if (hidden.Any(h => h.Length <= p.Length && h.SequenceEqual(p.Take(h.Length)))) { continue; }
                    var r = e.GetProperty("rect");
                    string? section = null;
                    if (e.TryGetProperty("parts", out var parts) && parts.ValueKind == System.Text.Json.JsonValueKind.Object
                        && parts.TryGetProperty("header", out var bar))
                    {
                        r = bar;
                        section = Said(e, "values", "label") ?? Said(e, "static", "label") ?? "";
                    }
                    boxes.Add(new HitBox(
                        e.GetProperty("path").GetRawText(),
                        e.TryGetProperty("id", out var id) ? id.GetString() ?? "" : "",
                        r.GetProperty("x").GetDouble(), r.GetProperty("y").GetDouble(),
                        r.GetProperty("w").GetDouble(), r.GetProperty("h").GetDouble(),
                        events,
                        Said(e, "values", "bind.background") ?? Said(e, "display", "background"),
                        Said(e, "values", "bind.border") ?? Said(e, "display", "border"),
                        ReadSelected(e),
                        e.TryGetProperty("static", out var st) && st.ValueKind == System.Text.Json.JsonValueKind.Object
                            && st.TryGetProperty("summary", out var sm) && sm.ValueKind == System.Text.Json.JsonValueKind.String
                            ? sm.GetString() : section,
                        section,
                        section is not null && Said(e, "values", "bind.collapsed") == "true"));
                }
            }
            return boxes;
        }
        catch (Exception ex) when (ex is System.Text.Json.JsonException or InvalidOperationException or KeyNotFoundException)
        {
            return null;
        }
    }

    /// <summary>One string of an entry's `values` or `static`; null when it is not there.</summary>
    private static string? Said(System.Text.Json.JsonElement entry, string map, string key) =>
        entry.TryGetProperty(map, out var m) && m.ValueKind == System.Text.Json.JsonValueKind.Object
        && m.TryGetProperty(key, out var v) && v.ValueKind == System.Text.Json.JsonValueKind.String ? v.GetString() : null;

    /// <summary>
    /// Whether a gesture on a node is sent as <paramref name="eventName"/>: the
    /// plan says the node answers it, and the node has an address
    /// (<see cref="Addressable"/>). <see cref="RoutesPress"/> is this for `click`.
    /// </summary>
    internal static bool RoutesEvent(IReadOnlyList<string>? events, string id, string? path, string eventName) =>
        Answers(events, eventName) && Addressable(id, path);

    /// <summary>§255: a chrome row carrying `bind.active` (a document tab), by path; drawn behind its leaves.</summary>
    internal sealed record ActiveBox(string Path, double X, double Y, double W, double H, bool Active);

    /// <summary>
    /// §255 (#403): the plan's chrome rows that carry `bind.active`, in plan
    /// order, with any row under one of the plan's `hidden` paths skipped. A
    /// `foreach` row's id is withheld, so a row is named by its PATH (the same
    /// raw text a leaf's path is). Null when the plan does not parse. The shell
    /// only reads `"true"`: which tab is active is the engine's answer.
    /// </summary>
    internal static List<ActiveBox>? ActiveBoxes(string planJson)
    {
        try
        {
            using var doc = System.Text.Json.JsonDocument.Parse(planJson);
            var root = doc.RootElement;
            var hidden = new List<long[]>();
            if (root.TryGetProperty("hidden", out var hs))
            {
                foreach (var h in hs.EnumerateArray()) { hidden.Add(h.EnumerateArray().Select(x => x.GetInt64()).ToArray()); }
            }
            var boxes = new List<ActiveBox>();
            foreach (var e in root.GetProperty("chrome").EnumerateArray())
            {
                if (!e.GetProperty("values").TryGetProperty("bind.active", out var active)) { continue; }
                var p = e.GetProperty("path").EnumerateArray().Select(x => x.GetInt64()).ToArray();
                if (hidden.Any(h => h.Length <= p.Length && h.SequenceEqual(p.Take(h.Length)))) { continue; }
                var r = e.GetProperty("rect");
                boxes.Add(new ActiveBox(
                    e.GetProperty("path").GetRawText(),
                    r.GetProperty("x").GetDouble(), r.GetProperty("y").GetDouble(),
                    r.GetProperty("w").GetDouble(), r.GetProperty("h").GetDouble(),
                    active.GetString() == "true"));
            }
            return boxes;
        }
        catch (Exception ex) when (ex is System.Text.Json.JsonException or InvalidOperationException or KeyNotFoundException)
        {
            return null;
        }
    }

    /// <summary>
    /// §265: the probe's reading of the canvas strip, naming WHY there is none.
    /// `NONE` when the strip is not open; `UNREADABLE` when it is open and its
    /// plan does not parse (a parse failure must never read as "no strip", or it
    /// would match a baseline frozen without one); otherwise <see cref="TabReading"/>.
    /// Neither sentinel can collide with a reading, which is empty or opens with `[`.
    /// </summary>
    internal static string TabProbeReading(bool open, string? planJson) =>
        !open ? "NONE" : (planJson is null ? null : TabReading(planJson)) ?? "UNREADABLE";

    /// <summary>
    /// §260: the canvas strip as a certificate reads it -- each tab (a row
    /// <see cref="ActiveBoxes"/> finds) as `path=on|off:"label"`, space-joined in
    /// plan order, where the label is the first text leaf under the tab's path
    /// (its resolved `content`, else the literal). Only the engine's answers are
    /// read, never a rect, so the reading moves when a tab's NAME or ACTIVE STATE
    /// does and not when the strip is laid out differently. Empty for a plan with
    /// no tabs; null when the plan does not parse.
    /// </summary>
    internal static string? TabReading(string planJson)
    {
        var boxes = ActiveBoxes(planJson);
        if (boxes is null) { return null; }
        try
        {
            using var doc = System.Text.Json.JsonDocument.Parse(planJson);
            var leaves = doc.RootElement.TryGetProperty("leaves", out var ls)
                ? ls.EnumerateArray().ToList() : new List<System.Text.Json.JsonElement>();
            var parts = new List<string>();
            foreach (var b in boxes)
            {
                var p = System.Text.Json.JsonDocument.Parse(b.Path).RootElement.EnumerateArray().Select(x => x.GetInt64()).ToArray();
                var label = "";
                foreach (var l in leaves)
                {
                    if (l.GetProperty("type").GetString() != "text") { continue; }
                    var lp = l.GetProperty("path").EnumerateArray().Select(x => x.GetInt64()).ToArray();
                    if (lp.Length <= p.Length || !lp.Take(p.Length).SequenceEqual(p)) { continue; }
                    label = (l.GetProperty("values").TryGetProperty("content", out var v) ? v.GetString() : null)
                        ?? (l.GetProperty("static").TryGetProperty("content", out var s) ? s.GetString() : null)
                        ?? "";
                    break;
                }
                var quoted = label.Replace("\\", "\\\\").Replace("\"", "\\\"");
                parts.Add($"{b.Path}={(b.Active ? "on" : "off")}:\"{quoted}\"");
            }
            return string.Join(" ", parts);
        }
        catch (Exception ex) when (ex is System.Text.Json.JsonException or InvalidOperationException or KeyNotFoundException)
        {
            return null;
        }
    }


    /// <summary>
    /// The logo that a pane's plan shows where no document is open, an SVG; null
    /// while there is one.
    /// </summary>
    internal static string? Logo(string planJson)
    {
        using var doc = System.Text.Json.JsonDocument.Parse(planJson);
        foreach (var leaf in doc.RootElement.GetProperty("leaves").EnumerateArray())
        {
            if (leaf.GetProperty("type").GetString() == "brand_logo"
                && leaf.TryGetProperty("display", out var shown) && shown.TryGetProperty("logo.svg", out var svg)) { return svg.GetString(); }
        }
        return null;
    }

    /// <summary>
    /// §255: the y at which the chrome container <paramref name="surfaceId"/>
    /// starts, so the shell's own drawing surface sits where the plan puts it and
    /// the strip above it is the plan's. Null when the plan does not parse or
    /// does not place it.
    /// </summary>
    internal static long? SurfaceTop(string planJson, string surfaceId)
    {
        try
        {
            using var doc = System.Text.Json.JsonDocument.Parse(planJson);
            foreach (var e in doc.RootElement.GetProperty("chrome").EnumerateArray())
            {
                if (e.GetProperty("id").GetString() == surfaceId) { return e.GetProperty("rect").GetProperty("y").GetInt64(); }
            }
            return null;
        }
        catch (Exception ex) when (ex is System.Text.Json.JsonException or InvalidOperationException or KeyNotFoundException)
        {
            return null;
        }
    }

    /// <summary>
    /// §252 (#399): the bytes of a `display.picture`, a `data:image/bmp;base64,`
    /// URI. Null for no picture, another media type, malformed base64, or bytes
    /// that do not open with the BMP signature `BM`. Decoding is all the shell
    /// does: every pixel is already the engine's colour.
    /// </summary>
    internal static byte[]? PictureBytes(string? uri)
    {
        const string prefix = "data:image/bmp;base64,";
        if (uri is null || !uri.StartsWith(prefix, StringComparison.Ordinal)) { return null; }
        try
        {
            var bytes = Convert.FromBase64String(uri.Substring(prefix.Length));
            return bytes.Length >= 2 && bytes[0] == (byte)'B' && bytes[1] == (byte)'M' ? bytes : null;
        }
        catch (FormatException) { return null; }
    }

    /// <summary>A reading of a leaf the plan does not hold, or of a key the leaf does not carry.</summary>
    internal const string Absent = "ABSENT";

    /// <summary>A reading from bytes that are not a plan, or of a value that is not a string.</summary>
    internal const string Unreadable = "UNREADABLE";

    /// <summary>
    /// W2b-3: one resolved value of one plan leaf, exactly as the plan carries
    /// it -- the reading the value replay's row reports at each step.
    ///
    /// Returns the value string of `values[key]` on the FIRST leaf whose `id`
    /// is <paramref name="widgetId"/>; <see cref="Absent"/> when no leaf has
    /// that id (an empty id is never matched, so an id-less text leaf is never
    /// read) or the leaf carries no such key; <see cref="Unreadable"/> when the
    /// bytes are not a plan (no parse, not an object, no `leaves` array) or
    /// the value is not a string.
    ///
    /// ⛔ AN EMPTY STRING IS A VALUE, NOT ABSENT. A reader that folded the two
    /// would hand the harness a missing reading that looks like a real one.
    /// </summary>
    internal static string LeafValue(string planJson, string widgetId, string key)
    {
        if (widgetId.Length == 0) { return Absent; }
        try
        {
            using var doc = System.Text.Json.JsonDocument.Parse(planJson);
            var root = doc.RootElement;
            if (root.ValueKind != System.Text.Json.JsonValueKind.Object
                || !root.TryGetProperty("leaves", out var leaves)
                || leaves.ValueKind != System.Text.Json.JsonValueKind.Array)
            {
                return Unreadable;
            }
            foreach (var leaf in leaves.EnumerateArray())
            {
                if (leaf.ValueKind != System.Text.Json.JsonValueKind.Object
                    || !leaf.TryGetProperty("id", out var id)
                    || id.ValueKind != System.Text.Json.JsonValueKind.String
                    || !string.Equals(id.GetString(), widgetId, StringComparison.Ordinal))
                {
                    continue;
                }
                if (!leaf.TryGetProperty("values", out var values)
                    || values.ValueKind != System.Text.Json.JsonValueKind.Object
                    || !values.TryGetProperty(key, out var value))
                {
                    return Absent;
                }
                return value.ValueKind == System.Text.Json.JsonValueKind.String
                    ? value.GetString() ?? Unreadable
                    : Unreadable;
            }
            return Absent;
        }
        catch (System.Text.Json.JsonException)
        {
            return Unreadable;
        }
    }

    /// <summary>
    /// W2b-3: `SB_PANEL_COMMIT=&lt;widget&gt;:&lt;text&gt;` as (widget, text),
    /// split at the FIRST `:`, ordinal. The text is kept verbatim -- spaces,
    /// later colons, or nothing at all: the core decides what it means.
    ///
    /// Null when there is no `:`, or when the widget is empty or whitespace
    /// (the predicate every pane knob uses for unset), so the caller refuses
    /// the knob by name instead of replaying on a widget nobody named. The
    /// harness splits with the same rule (`Split-SbCommitKnob`).
    /// </summary>
    internal static (string Widget, string Text)? SplitCommitKnob(string knob)
    {
        var colon = knob.IndexOf(':', StringComparison.Ordinal);
        if (colon < 0) { return null; }
        var widget = knob[..colon];
        if (string.IsNullOrWhiteSpace(widget)) { return null; }
        return (widget, knob[(colon + 1)..]);
    }
}

/// <summary>
/// §1.2: one row of a dropdown's `items` channel. `Kind` is `action` or
/// `toggle` (a separator carries neither value nor label). `Checked` is the
/// core's answer (a toggle's membership, an action's being in force), and null
/// when the core does not know it: never read as false by the reader. See <see cref="PanelWire.ReadItems"/>.
/// </summary>
internal sealed record PaneItem(bool Separator, string Kind, string Value, string Label, bool? Checked);

/// <summary>§1.2: a dropdown's items as the core sent them, and how many rows
/// this shell could not read (COUNTED, never guessed at).</summary>
internal sealed record PaneItems(List<PaneItem> Rows, int Refused);

/// <summary>FORK A: a slider's drawn range, from the plan's `numbers`.</summary>
internal sealed record SliderTrack(double Min, double Max, double? Step);

/// <summary>
/// W-b: one row of a plan entry's `options` channel. A separator carries no
/// value and is never offered; see <see cref="PanelWire.ReadOptions"/>.
/// </summary>
internal sealed record PaneOption(bool Separator, string Value, string Label, string? Glyph, bool Selected, string? Icon = null,
                                  bool Off = false, bool Divided = false);

/// <summary>
/// W-b: a leaf's options as the core sent them, and how many rows this shell
/// could not read (an unknown `kind`, or an option row missing a string). A
/// refused row is COUNTED, never guessed at.
/// </summary>
internal sealed record PaneOptions(List<PaneOption> Rows, int Refused)
{
    /// <summary>
    /// The rows a list control holds: the VALUES, in order, separators dropped.
    /// ⛔ A ComboBox item is selectable, so a divider placed among the items
    /// would be a value a person can pick. The row after one is `Divided`, and a
    /// list draws the line as that row's upper edge.
    /// </summary>
    internal List<PaneOption> Items => Rows.Where(r => !r.Separator).ToList();

    /// <summary>
    /// The index into <see cref="Items"/> of the row the core marked
    /// `selected`, or -1 when it marked none (a free combo entry, a dialog's
    /// display-only "Custom"). The shell compares no values to find it.
    /// </summary>
    internal int SelectedIndex => Items.FindIndex(r => r.Selected);

    /// <summary>What a rebuild keys on: the list, never the selection, which moves.</summary>
    internal string Signature => string.Join(";", Rows.Select(r =>
        r.Separator ? "-" : $"{RowToken(r.Value)}={RowToken(r.Label)}={RowToken(r.Glyph ?? "")}"));

    private static string RowToken(string s) => System.Text.Json.JsonSerializer.Serialize(s);
}

/// <summary>The panels the pane can show, in the core's order, and how many rows could not be offered.</summary>
internal sealed record PanelChoices(List<(string Id, string Label)> Rows, int Skipped, IReadOnlySet<string> Keyed);

/// <summary>
/// Step 3 (2026-10-11): which panes a run opens, from its knobs. Pure, so
/// `sb_winui_tests` drives it.
/// </summary>
internal static class PaneKnobs
{
    /// <summary>The toolbar is ON BY DEFAULT under `app`: `SB_TOOLBAR=0` is the
    /// one way off, and any other value, or none, is on. Off `app` a value that
    /// asks for it is "refused" (refused by name, never ignored), and `0`, which
    /// asks for nothing, is "off". Blank is unset, the same predicate as every
    /// other pane knob.</summary>
    internal static string Toolbar(string? knob, bool appScene)
    {
        var v = string.IsNullOrWhiteSpace(knob) ? null : knob.Trim();
        if (v == "0") return "off";
        if (appScene) return "on";
        return v is null ? "off" : "refused";
    }
}

/// <summary>
/// A menu label as `menubar.yaml` writes it, as WinUI must show it. Pure, so
/// `sb_winui_tests` drives it.
/// </summary>
internal static class MenuWire
{
    /// <summary>What File > Revert asks (APP.md, "Revert"), in the web page's words.</summary>
    internal static string RevertQuestion(string document) =>
        $"Revert to the saved version of \"{document}\"?\nAll current modifications will be lost.";

    /// <summary>`&File` is "File" with access key "F". `&&` is a literal `&`;
    /// the FIRST single `&` before a character marks the key; a trailing `&`
    /// marks nothing and is kept. WinUI parses none of this itself, so without
    /// it the in-window MenuBar showed `&File` (his note 4a, 2026-10-11).</summary>
    internal static (string Text, string Key) Label(string? raw)
    {
        if (string.IsNullOrEmpty(raw)) return ("", "");
        var text = new System.Text.StringBuilder(raw.Length);
        var key = "";
        for (var i = 0; i < raw.Length; i++)
        {
            if (raw[i] == '&' && i + 1 < raw.Length)
            {
                if (raw[i + 1] == '&') { text.Append('&'); i++; continue; }
                if (key == "") key = raw[i + 1].ToString().ToUpperInvariant();
                continue;
            }
            text.Append(raw[i]);
        }
        return (text.ToString(), key);
    }

    /// <summary>What a chosen item sends: its id, and in a submenu whose rows the
    /// engine gives the number of the row.</summary>
    internal static string Request(string itemId, int? row)
    {
        var request = new System.Text.Json.Nodes.JsonObject { ["menu_item"] = itemId };
        if (row is { } n) { request["row"] = n; }
        return request.ToJsonString();
    }

    /// <summary>
    /// The rows that the engine gives the submenu <paramref name="id"/>
    /// (`jas_menu_rows`), each with the number it goes back by; null when it
    /// gives none. A row with no label is a separator.
    /// </summary>
    internal static List<(int Row, string? Label, bool? Checked, bool Enabled)>? Rows(string rowsJson, string id)
    {
        if (rowsJson.Length == 0) { return null; }
        using var doc = System.Text.Json.JsonDocument.Parse(rowsJson);
        if (!doc.RootElement.TryGetProperty(id, out var rows)) { return null; }
        return rows.EnumerateArray().Select((r, i) =>
        {
            if (r.GetProperty("kind").GetString() != "item") { return (i, (string?)null, (bool?)null, false); }
            return (i, r.GetProperty("label").GetString(), Mark(r), r.GetProperty("enabled").GetBoolean());
        }).ToList();
    }

    /// <summary>
    /// The menu at a right click on the drawing, as the Mac app has it: lines of
    /// the Edit menu, with its words and its say on what can be chosen, and Delete,
    /// which the menus lack and which goes with Cut. A row with no label is a
    /// separator; a line that the menus do not hold is left out.
    /// </summary>
    internal static List<(string Id, string? Label, bool Enabled)> AtTheDrawing(Func<string, (string Text, bool Enabled)?> line)
    {
        var rows = new List<(string, string?, bool)>();
        foreach (var id in new[] { "menu_cut", "menu_copy", "menu_paste", "", DeleteLine, "", "menu_select_all" })
        {
            if (id.Length == 0) { rows.Add(("", null, false)); }
            else if (id == DeleteLine) { rows.Add((id, "Delete", line("menu_cut")?.Enabled == true)); }
            else if (line(id) is { } l) { rows.Add((id, l.Text, l.Enabled)); }
        }
        return rows;
    }

    /// <summary>The line that is the Delete key.</summary>
    internal const string DeleteLine = "canvas_delete";

    /// <summary>A row's check mark: null for one that never has any.</summary>
    internal static bool? Mark(System.Text.Json.JsonElement row) =>
        row.TryGetProperty("checked", out var c) ? c.ValueKind switch
        {
            System.Text.Json.JsonValueKind.True => true,
            System.Text.Json.JsonValueKind.False => false,
            _ => null,
        } : null;
}

/// <summary>
/// A menu `shortcut:` ("Ctrl+Shift+S") as a Windows virtual-key code and its
/// modifiers, or null. Pure, so `sb_winui_tests` drives it; MainWindow makes
/// the KeyboardAccelerator from it.
///
/// ⛔ NULL, NEVER A GUESS: a wrong accelerator silently steals a keystroke. The
/// 10-30 sitting (finding 2) found the old parse wrong both ways: `=` and `-`
/// named no key, so Zoom In and Zoom Out had none; and a DIGIT went through
/// `Enum.TryParse&lt;VirtualKey&gt;` as a NUMBER, so "Ctrl+1" bound VirtualKey 1,
/// the left mouse button, and never the 1 key.
/// </summary>
internal static class ShortcutWire
{
    internal readonly record struct Chord(int Key, bool Ctrl, bool Shift, bool Alt);

    // The named keys a shortcut may spell out, as virtual-key codes.
    private static readonly Dictionary<string, int> Named = new(StringComparer.OrdinalIgnoreCase)
    {
        ["Backspace"] = 0x08, ["Tab"] = 0x09, ["Enter"] = 0x0D, ["Escape"] = 0x1B, ["Space"] = 0x20,
        ["PageUp"] = 0x21, ["PageDown"] = 0x22, ["End"] = 0x23, ["Home"] = 0x24,
        ["Left"] = 0x25, ["Up"] = 0x26, ["Right"] = 0x27, ["Down"] = 0x28,
        ["Insert"] = 0x2D, ["Delete"] = 0x2E,
    };

    internal static Chord? Parse(string? spec)
    {
        if (string.IsNullOrWhiteSpace(spec)) { return null; }
        bool ctrl = false, shift = false, alt = false;
        int? key = null;
        foreach (var raw in spec.Split('+', StringSplitOptions.RemoveEmptyEntries))
        {
            var part = raw.Trim();
            switch (part)
            {
                case "Ctrl": ctrl = true; continue;
                case "Shift": shift = true; continue;
                case "Alt": alt = true; continue;
            }
            // A second key is not a chord; keeping the last one would be a guess.
            if (key is not null) { return null; }
            key = KeyOf(part);
            if (key is null) { return null; }
        }
        return key is { } k ? new Chord(k, ctrl, shift, alt) : null;
    }

    /// <summary>
    /// The character OnKeyDown sends the engine for a key the KEY HANDLER owns,
    /// or null. `=` and `-`: a KeyboardAccelerator on VK_OEM_PLUS or
    /// VK_OEM_MINUS left the View menu opening with ZERO items (measured 10-30,
    /// both ways), so Ctrl+= and Ctrl+- go the Ctrl+letter route instead. The
    /// digits: Ctrl+2 does nothing while a text is typed, which the engine knows.
    /// </summary>
    internal static int? ChordChar(int virtualKey) => virtualKey switch
    {
        0xBB => '=',
        0xBD => '-',
        >= '0' and <= '9' => virtualKey,
        _ => null,
    };

    private static int? KeyOf(string part)
    {
        if (part.Length == 1)
        {
            var c = char.ToUpperInvariant(part[0]);
            if (c is >= 'A' and <= 'Z') { return c; }   // VK_A..VK_Z
            if (c is >= '0' and <= '9') { return c; }   // VK_0..VK_9, the top row
            if (c == '=') { return 0xBB; }              // VK_OEM_PLUS, the =/+ key
            if (c == '-') { return 0xBD; }              // VK_OEM_MINUS
            return null;
        }
        if (Named.TryGetValue(part, out var named)) { return named; }
        if (part.Length is 2 or 3 && part[0] is 'F' or 'f'
            && int.TryParse(part[1..], out var f) && f is >= 1 and <= 24)
        {
            return 0x6F + f;                             // VK_F1 = 0x70
        }
        return null;
    }
}

/// <summary>
/// SB_TOOL, read against the core's own tool list. Pure, so `sb_winui_tests`
/// drives it.
/// </summary>
internal static class ToolKnob
{
    /// <summary>The index `knob` names in `names` (the core's `jas_tool_name`
    /// list): a decimal index below the count, or a tool name compared
    /// ordinally. -1 refuses it, and the caller refuses the run by name; a run
    /// that asked for a tool must never silently get selection.</summary>
    internal static int Resolve(string? knob, IReadOnlyList<string> names)
    {
        var v = knob?.Trim() ?? "";
        if (v.Length == 0) return -1;
        if (v.All(char.IsAsciiDigit))
        {
            return int.TryParse(v, out var i) && i < names.Count ? i : -1;
        }
        for (var i = 0; i < names.Count; i++)
        {
            if (string.Equals(names[i], v, StringComparison.Ordinal)) return i;
        }
        return -1;
    }
}

/// <summary>
/// One row of `jas_panel_menu`: a node of a panel's `menu:`, as the core
/// evaluated it. `Checked` is null for a row that is not checkable. `Id` is
/// the node's `id` ("" when it has none). `Rows` (jas §915, row 8) is an
/// `items_from` item's submenu: null for a plain item (no `rows` key), and
/// an EMPTY list for a submenu with no rows, which is still a submenu.
/// </summary>
internal sealed record PanelMenuRow(int Index, string Kind, string Label, string Action, bool Enabled, bool? Checked,
                                    string Id = "", IReadOnlyList<PanelMenuSubRow>? Rows = null);

/// <summary>
/// One entry of `jas_panel_row_menu` (row 257): a separator, or an item with
/// the label, enabled state and action the ENGINE resolved in the row's scope.
/// `Index` is the item's place in the DECLARED list, the value a pick sends.
/// </summary>
internal sealed record RowMenuEntry(int Index, bool Separator, string Label, bool Enabled, string Action);

/// <summary>
/// A row's context menu (row 257 D4), read off the engine's export and sent
/// back as a pick. Pure, so `sb_winui_tests` drives it. The shell evaluates
/// nothing: label, enabled and the action are the engine's.
/// </summary>
internal static class RowMenuWire
{
    /// <summary>The export's array. Empty, unreadable or not an array is an
    /// empty menu, never a throw; the caller reports the count it drew.</summary>
    internal static List<RowMenuEntry> Parse(string? json)
    {
        var rows = new List<RowMenuEntry>();
        if (string.IsNullOrWhiteSpace(json)) return rows;
        try
        {
            using var doc = System.Text.Json.JsonDocument.Parse(json);
            if (doc.RootElement.ValueKind != System.Text.Json.JsonValueKind.Array) return rows;
            foreach (var r in doc.RootElement.EnumerateArray())
            {
                var index = r.TryGetProperty("index", out var i) && i.TryGetInt32(out var iv) ? iv : rows.Count;
                var sep = r.TryGetProperty("separator", out var s) && s.ValueKind == System.Text.Json.JsonValueKind.True;
                rows.Add(new RowMenuEntry(index, sep, Str(r, "label"), !sep && Enabled(r), Str(r, "action")));
            }
        }
        catch (System.Text.Json.JsonException) { rows.Clear(); }
        return rows;

        static string Str(System.Text.Json.JsonElement e, string k) =>
            e.TryGetProperty(k, out var v) && v.ValueKind == System.Text.Json.JsonValueKind.String ? v.GetString() ?? "" : "";
        static bool Enabled(System.Text.Json.JsonElement e) =>
            !e.TryGetProperty("enabled", out var v) || v.ValueKind != System.Text.Json.JsonValueKind.False;
    }

    /// <summary>
    /// The pick of item <paramref name="index"/> at row <paramref name="path"/>
    /// (the row's plan path, the one its events carry), for `jas_panel_behavior`:
    /// `{"widget":"context_menu","event":"context_menu","value":&lt;index&gt;,…,"path":[…]}`.
    /// The index is a JSON NUMBER: the engine reads it as an unsigned integer and
    /// refuses a string `MissingValue`. Null when the path does not parse or the
    /// index is negative, so nothing is sent.
    /// </summary>
    internal static byte[]? PickJson(int index, string? path, bool alt = false, bool shift = false,
                                     bool ctrl = false, bool meta = false)
    {
        if (index < 0 || PanelWire.PlanPath(path) is not { } p) { return null; }
        var ev = new Dictionary<string, object>
        {
            ["widget"] = "context_menu",
            ["event"] = "context_menu",
            ["value"] = index,
            ["alt"] = alt,
            ["shift"] = shift,
            ["ctrl"] = ctrl,
            ["meta"] = meta,
            ["path"] = p,
        };
        return System.Text.Json.JsonSerializer.SerializeToUtf8Bytes(ev);
    }
}

/// <summary>
/// One row of an `items_from` item's submenu (jas §915), as the core evaluated
/// it. A click sends it back by `Index` as `{"panel", "menu_index", "row"}`.
/// </summary>
internal sealed record PanelMenuSubRow(int Index, string Label, string Action, bool Enabled, bool? Checked);

/// <summary>
/// The panel menu (the owner's note 3, 2026-10-12), read off the core's rows
/// and the synth knob. Pure, so `sb_winui_tests` drives it. The shell
/// evaluates nothing here: label, enabled and checked are the core's.
/// </summary>
internal static class PanelMenuWire
{
    /// <summary>
    /// jas STATUS-flask 1045: where an `open_menu` popup opens against the
    /// control that asked, as a FlyoutPlacementMode member's name (the shell
    /// parses it, so a misspelling throws at the first popup): BELOW it, as the
    /// Mac (#1141) and the web place it. WinUI still flips a flyout that has no
    /// room below.
    /// </summary>
    internal const string PopupPlacement = "Bottom";

    /// <summary>
    /// Row 284 (jas STATUS-flask 1027): the AutomationId of a panel-menu item,
    /// its action, so a driver picks the item a script's `panel_menu` step names
    /// by the command it dispatches (TESTING.md section 6). Empty for a row with
    /// no action. An AutomationId is not read aloud, so a person hears nothing new.
    /// </summary>
    internal static string ItemAutomationId(PanelMenuRow row) => row.Action ?? "";

    /// <summary>`jas_panel_menu`'s array. Empty or unreadable is an empty menu,
    /// never a throw; the caller reports the count it drew.</summary>
    internal static List<PanelMenuRow> Parse(string? json)
    {
        var rows = new List<PanelMenuRow>();
        if (string.IsNullOrWhiteSpace(json)) return rows;
        try
        {
            using var doc = System.Text.Json.JsonDocument.Parse(json);
            if (doc.RootElement.ValueKind != System.Text.Json.JsonValueKind.Array) return rows;
            foreach (var r in doc.RootElement.EnumerateArray())
            {
                List<PanelMenuSubRow>? sub = null;
                if (r.TryGetProperty("rows", out var rs) && rs.ValueKind == System.Text.Json.JsonValueKind.Array)
                {
                    sub = new List<PanelMenuSubRow>();
                    foreach (var x in rs.EnumerateArray())
                    {
                        sub.Add(new PanelMenuSubRow(Index(x, sub.Count), Str(x, "label"), Str(x, "action"), Enabled(x), Checked(x)));
                    }
                }
                rows.Add(new PanelMenuRow(Index(r, rows.Count), Str(r, "kind"), Str(r, "label"), Str(r, "action"),
                                          Enabled(r), Checked(r), Str(r, "id"), sub));
            }
        }
        catch (System.Text.Json.JsonException) { rows.Clear(); }
        return rows;

        static string Str(System.Text.Json.JsonElement e, string k) =>
            e.TryGetProperty(k, out var v) && v.ValueKind == System.Text.Json.JsonValueKind.String ? v.GetString() ?? "" : "";
        static int Index(System.Text.Json.JsonElement e, int fallback) =>
            e.TryGetProperty("index", out var i) && i.TryGetInt32(out var iv) ? iv : fallback;
        static bool Enabled(System.Text.Json.JsonElement e) =>
            !e.TryGetProperty("enabled", out var v) || v.ValueKind != System.Text.Json.JsonValueKind.False;
        static bool? Checked(System.Text.Json.JsonElement e) =>
            e.TryGetProperty("checked", out var c) && (c.ValueKind == System.Text.Json.JsonValueKind.True || c.ValueKind == System.Text.Json.JsonValueKind.False)
                ? c.GetBoolean() : null;
    }

    /// <summary>The plan row whose `id` is <paramref name="id"/> (an act reply's
    /// `menu`, jas §915), or null; an empty id finds nothing.</summary>
    internal static PanelMenuRow? ById(IEnumerable<PanelMenuRow> rows, string id) =>
        id.Length == 0 ? null : rows.FirstOrDefault(r => string.Equals(r.Id, id, StringComparison.Ordinal));

    /// <summary>The dispatch for a menu click: `{"panel", "menu_index"}`, plus
    /// `"row"` for a submenu row (jas §915) when <paramref name="row"/> is 0 or more.</summary>
    internal static string RunJson(string panelId, int index, int row)
    {
        var d = new Dictionary<string, object> { ["panel"] = panelId, ["menu_index"] = index };
        if (row >= 0) { d["row"] = row; }
        return System.Text.Json.JsonSerializer.Serialize(d);
    }

    /// <summary>`SB_PANEL_MENU_SYNTH=&lt;group key&gt;:&lt;index&gt;`, or null for
    /// anything else (the caller refuses a set knob it cannot read, by name).</summary>
    internal static (string Group, int Index)? SynthKnob(string? knob)
    {
        if (string.IsNullOrWhiteSpace(knob)) return null;
        var at = knob.IndexOf(':');
        if (at <= 0) return null;
        var group = knob[..at].Trim();
        var idx = knob[(at + 1)..].Trim();
        if (group.Length == 0 || idx.Length == 0 || !idx.All(char.IsAsciiDigit)) return null;
        return int.TryParse(idx, out var n) ? (group, n) : null;
    }
}

/// <summary>
/// S2: one reading of `jas_dialog_plan` (#419). `Depth` is how many dialogs
/// the engine holds (2 when the Color Picker sits over Layer Options); the
/// shell draws only the TOP one, whose plan this is.
/// </summary>
internal sealed record DialogReading(bool Open, string Id, string Summary, bool Modal, int Depth, string? PlanJson,
                                     long? Width = null, string Title = "");

/// <summary>
/// S2, the dialog door's shell half: the two replies the overlay host reads.
/// ⛔ A REPLY THIS CANNOT READ IS NULL, NEVER "CLOSED": reading it as closed
/// would hide a dialog the engine still holds, and every later click would go
/// to panels under a modal the person cannot see.
/// </summary>
internal static class DialogWire
{
    /// <summary>
    /// Whether an act reply's `dialog` opens a dialog. `dialog` is STATE (the
    /// dialog open after the act), so a reply that names the dialog already
    /// shown, such as a `mouse_up` after the tool flyout opened, shows nothing
    /// new. The comparison is with what the shell SHOWS, never the last reply,
    /// so a dialog closed by another door opens again when named.
    /// </summary>
    internal static bool Reopens(string? replyDialog, bool shownOpen, string? shownId) =>
        !string.IsNullOrEmpty(replyDialog) && !(shownOpen && shownId == replyDialog);

    /// <summary>`{"open": false}`, or `{"open": true, "id", "summary", "modal",
    /// "depth", "plan"}`; null when the bytes are not that.</summary>
    internal static DialogReading? Read(string json)
    {
        try
        {
            using var doc = System.Text.Json.JsonDocument.Parse(json);
            var root = doc.RootElement;
            if (!root.TryGetProperty("open", out var open)
                || open.ValueKind is not (System.Text.Json.JsonValueKind.True or System.Text.Json.JsonValueKind.False))
            {
                return null;
            }
            if (!open.GetBoolean()) { return new DialogReading(false, "", "", false, 0, null); }
            if (!root.TryGetProperty("id", out var id) || id.ValueKind != System.Text.Json.JsonValueKind.String
                || !root.TryGetProperty("plan", out var plan) || plan.ValueKind != System.Text.Json.JsonValueKind.Object)
            {
                return null;
            }
            var name = id.GetString() ?? "";
            var summary = root.TryGetProperty("summary", out var s) && s.ValueKind == System.Text.Json.JsonValueKind.String
                ? s.GetString() ?? name
                : name;
            var modal = root.TryGetProperty("modal", out var m) && m.ValueKind == System.Text.Json.JsonValueKind.True;
            var depth = root.TryGetProperty("depth", out var d) && d.TryGetInt32(out var n) ? n : 1;
            // §271: the declared width, or null. Null, a missing key (an older
            // engine), or anything but a positive integer is "none declared".
            long? width = root.TryGetProperty("width", out var w) && w.ValueKind == System.Text.Json.JsonValueKind.Number
                          && w.TryGetInt64(out var wv) && wv > 0 ? wv : null;
            // What the title bar says: the dialog's `title`, which the engine works
            // out, or its summary.
            var title = PanelWire.Str(root, "title") is { Length: > 0 } said ? said : summary;
            return new DialogReading(true, name, summary, modal, depth, plan.GetRawText(), width, title);
        }
        catch (System.Text.Json.JsonException)
        {
            return null;
        }
    }

    /// <summary>The width a dialog is planned at: its declared one, else the
    /// shell's default (jas §271: the engine invents none).</summary>
    internal static long PlanWidth(long? declared, long fallback) => declared ?? fallback;

    /// <summary>
    /// jas §284 (a): a tool's pointer gesture has no reply to name a dialog, so
    /// the plan is read after every release. Publish when the reading differs
    /// from the dialog shown (null: none), or cannot be read at all; an
    /// unchanged reading publishes nothing, so a plain click adds no row.
    /// </summary>
    internal static bool AfterRelease(string? shown, DialogReading? read) =>
        read is null || (read.Open ? read.Id : null) != shown;

    /// <summary>The dialog an act's reply names as open after it (#414's
    /// `"dialog": <id> | null`); null when it names none or cannot be read.</summary>
    internal static string? Named(string reply)
    {
        try
        {
            using var doc = System.Text.Json.JsonDocument.Parse(reply);
            return doc.RootElement.ValueKind == System.Text.Json.JsonValueKind.Object
                   && doc.RootElement.TryGetProperty("dialog", out var d)
                   && d.ValueKind == System.Text.Json.JsonValueKind.String
                ? d.GetString()
                : null;
        }
        catch (System.Text.Json.JsonException)
        {
            return null;
        }
    }

    /// <summary>How the open dialog is drawn: dimmed or clear smoke, with or
    /// without its title bar, centred (null Left/Top) or at a point in the
    /// dialog layer (DIPs).</summary>
    internal readonly record struct DialogLook(bool Dim, bool TitleBar, double? Left, double? Top);

    /// <summary>
    /// #783: a `modal: false` dialog is a POPOVER beside the control that
    /// opened it, with no backdrop and no title bar; its top-left is the
    /// opener's right edge and top. A modal dialog is dimmed, titled and
    /// centred whatever opened it. A non-modal one with no opener the shell can
    /// place is centred, as the web centres one with no anchor. No fit rule:
    /// the web has none, and every shipped flyout fits beside its slot.
    /// </summary>
    internal static DialogLook Look(bool modal, (double X, double Y, double W, double H)? anchor) =>
        modal ? new DialogLook(Dim: true, TitleBar: true, null, null)
        : anchor is { } a ? new DialogLook(Dim: false, TitleBar: false, a.X + a.W, a.Y)
        : new DialogLook(Dim: false, TitleBar: false, null, null);
}

/// <summary>
/// #783's second door, a press OUTSIDE a flyout: it closes the flyout and does
/// NOTHING else, so neither the press nor its release reaches what lies
/// beneath (a dismissing click never draws or selects). The dialog layer's
/// smoke takes the press and asks the engine to dismiss; when the engine's
/// close arrives first, the smoke stays up, clear, until that press's release,
/// and goes with it. A modal dialog's smoke only swallows, as it always has.
/// Pure, so `sb_winui_tests` drives it.
/// </summary>
internal sealed class OutsidePress
{
    private bool _held;
    private bool _closed;

    /// <summary>A press on the smoke, which dismisses what is open.</summary>
    internal void Pressed()
    {
        _held = true;
        _closed = false;
    }

    /// <summary>The engine closed the dialog; true when the layer goes now,
    /// false when a dismissing press still holds the smoke.</summary>
    internal bool HideOnClose()
    {
        if (!_held) { return true; }
        _closed = true;
        return false;
    }

    /// <summary>A dialog was drawn open. After the held press's close it is a
    /// NEW dialog (a key shortcut with the button down), so that press's
    /// release must not hide it and the gate forgets the press (#786's review).
    /// Before the close it is the same dialog redrawn, and the press holds.</summary>
    internal void Opened()
    {
        if (!_closed) { return; }
        _held = false;
        _closed = false;
    }

    /// <summary>The press was released (or its capture lost); true when the
    /// layer the close left up goes now.</summary>
    internal bool Released()
    {
        var go = _held && _closed;
        _held = false;
        _closed = false;
        return go;
    }
}

/// <summary>
/// jas §314: a key reaches the engine as `jas_dispatch_action({"key": <name>,
/// "mods": {"shift", "alt", "ctrl"}})`. The ENGINE resolves it (the active
/// tool's claim, then `shortcuts.yaml`) and answers with the act reply, so the
/// shell holds no binding and reads a dialog or a close from a key as from any
/// act.
/// </summary>
internal static class KeyWire
{
    /// <summary>
    /// Whether the control with the focus keeps a key for itself (APP.md, "Who gets
    /// a key"): a field, a list, a slider and a radio button every key without Ctrl, a
    /// button only Enter and the space bar. `key` is the virtual key or the
    /// character, which are one and the same for these two. With Ctrl a field keeps
    /// what edits its text: A, C, X without Shift, V, Z, Backspace, Delete, Home,
    /// End, the arrows; and the bare modifiers, which are no chord yet.
    /// </summary>
    internal static bool KeptBy(Focused focused, int key, bool ctrl, bool shift = false) => focused switch
    {
        Focused.Field when ctrl => key is 'V' or 'Z' or 0x08 or 0x2E or (>= 0x23 and <= 0x28) or (>= 0x10 and <= 0x12)
                                   || (!shift && key is 'A' or 'C' or 'X'),
        Focused.Field or Focused.Chooser => !ctrl,
        Focused.Button => !ctrl && key is 0x0D or 0x20,
        _ => false,
    };

    internal enum Focused { Other, Button, Chooser, Field }

    /// <summary>What is held with a typed character: AltGr, which Windows says as
    /// Ctrl and Alt, has done its work in the character and is no chord.</summary>
    internal static uint TypedMods(uint mods)
    {
        const uint AltGr = (1u << 1) | (1u << 3);   // `JasCore.ModAlt`, `ModCmd`
        return (mods & AltGr) == AltGr ? mods & ~AltGr : mods;
    }

    /// <summary>Whether `ToUnicodeEx` found a character: a dead key counts (-1), a control character does not.</summary>
    internal static bool IsTyped(int found, char first) => found < 0 || (found > 0 && first >= ' ' && first != 0x7F);

    /// <summary>The request for a key named <paramref name="name"/> (`Delete`,
    /// `Backspace`, `Enter`, `Escape`, or one character), or null for no name.
    /// Every flag is written; `ctrl` is the command modifier. jas §644/#753: a
    /// key pressed in a focused panel also names that panel's content id, and
    /// the engine resolves it against the panel's own `keyboard:` rows. `repeat`
    /// is written for a key <paramref name="held"/> down, and only then.</summary>
    internal static string? Request(string name, bool shift, bool alt, bool ctrl, string? panel = null,
                                    bool held = false)
    {
        if (name.Length == 0) { return null; }
        using var buffer = new System.IO.MemoryStream();
        using (var w = new System.Text.Json.Utf8JsonWriter(buffer, new System.Text.Json.JsonWriterOptions
               { Encoder = System.Text.Encodings.Web.JavaScriptEncoder.UnsafeRelaxedJsonEscaping }))
        {
            w.WriteStartObject();
            if (panel is not null) { w.WriteString("panel", panel); }
            w.WriteString("key", name);
            w.WriteStartObject("mods");
            w.WriteBoolean("shift", shift);
            w.WriteBoolean("alt", alt);
            w.WriteBoolean("ctrl", ctrl);
            if (held) { w.WriteBoolean("repeat", true); }
            w.WriteEndObject();
            w.WriteEndObject();
        }
        return System.Text.Encoding.UTF8.GetString(buffer.ToArray());
    }

    /// <summary>
    /// The name `jas_key_held` takes for a key that counts while it is held, or
    /// null. Space lends the Hand from the app's own surface only: on a button it
    /// presses, and in a field it is a character.
    /// </summary>
    internal static string? HeldName(int virtualKey, bool onSurface) => virtualKey switch
    {
        0x10 => "Shift",
        0x11 => "Control",
        0x12 => "Alt",
        0x5A => "Z",
        0x20 when onSurface => "Space",
        _ => null,
    };

    /// <summary>
    /// The wheel's way in pixels of the page, right and down positive, from
    /// Windows' delta (120 a notch; up and right positive). A notch is 100
    /// pixels, as in a browser on Windows, and Shift turns the wheel sideways.
    /// </summary>
    internal static (double Dx, double Dy) WheelWay(int delta, bool sideways, bool shift)
    {
        var way = delta * 100.0 / 120.0;
        if (sideways) { return (way, 0); }
        return shift ? (-way, 0) : (0, -way);
    }

    /// <summary>jas §644/#753: the panel door's refusal for a key the focused
    /// panel does not bind. The shell then sends the same key to the document
    /// door, so a panel with focus keeps every key it does not claim.</summary>
    internal static bool UnboundPanelKey(string channel) =>
        channel.Contains("\"UnboundPanelKey\"", StringComparison.Ordinal);

    /// <summary>The key name for a code `OnKeyDown` or `OnCharacterReceived`
    /// sent (`JasCore.Key*`): a named key by its table, else the character.
    /// Tab (0x09) is a control character, so only the table names it.</summary>
    internal static string? Name(uint code) => code switch
    {
        0x08 => "Backspace",
        0x09 => "Tab",
        0x0D => "Enter",
        0x1B => "Escape",
        0x7F => "Delete",
        0xF700 => "ArrowUp",
        0xF701 => "ArrowDown",
        0xF702 => "ArrowLeft",
        0xF703 => "ArrowRight",
        0xF705 => "F2",
        0xF729 => "Home",
        0xF72B => "End",
        _ => CharName(code),
    };

    /// <summary>Whether the shell sends Tab to the engine and keeps it from
    /// the platform's focus traversal: only from the canvas's own focus. The
    /// engine decides (a tool capturing the keyboard takes it, so a text
    /// session keeps focus); a Tab it leaves unhandled goes on as the
    /// platform's traversal (<see cref="TabTraversal"/>, flask §1146).</summary>
    internal static bool TakesTab(bool fromCanvas) => fromCanvas;

    /// <summary>flask §1150 (jas §1147): whether a key goes on to the document's
    /// key door from where it was pressed. A CARET key (an arrow, Home, End)
    /// goes only from the app's own surface: the canvas's focus, or the
    /// window's root with nothing focused, as on the web
    /// (`arrows_reach_the_canvas`). A focused control (a toolbar button, a dock
    /// tab) keeps its caret keys: measured before this, an arrow there nudged
    /// the selection. A panel host's forward (<see cref="PanelKeys"/>) is
    /// decided before this and is unchanged. Every other key goes on as before.</summary>
    internal static bool CaretToDocument(uint code, bool fromCanvas, bool fromRoot) =>
        !IsCaret(code) || fromCanvas || fromRoot;

    /// <summary>The caret keys' codes (`JasCore.Key*`): the four arrows, Home, End.</summary>
    internal static bool IsCaret(uint code) => code is 0xF700 or 0xF701 or 0xF702 or 0xF703 or 0xF729 or 0xF72B;

    /// <summary>flask §1146 (spec #1241): the direction an unhandled canvas Tab
    /// goes on in as the platform's focus traversal: "next", or "previous" for
    /// Shift+Tab. Null when a tool took the key (no refusal), when a tool that
    /// captures the keyboard declined it (`"captured": true`: a text session's
    /// Tab, which the Type tool declines and which is still the tool's), for any
    /// other refusal class, for Ctrl+Tab or Alt+Tab, and for any other key. The
    /// engine stays the one place that decides who owns Tab (`route_key`), as on
    /// the web and the Mac.</summary>
    internal static string? TabTraversal(string keyName, bool shift, bool alt, bool ctrl, string channel)
    {
        if (keyName != "Tab" || alt || ctrl || channel.Length == 0) { return null; }
        try
        {
            using var doc = System.Text.Json.JsonDocument.Parse(channel);
            var root = doc.RootElement;
            if (root.ValueKind != System.Text.Json.JsonValueKind.Object
                || !root.TryGetProperty("panel_event", out var ev) || ev.ValueKind != System.Text.Json.JsonValueKind.String
                || ev.GetString() != "KeyUnhandled") { return null; }
            if (root.TryGetProperty("captured", out var cap) && cap.ValueKind == System.Text.Json.JsonValueKind.True) { return null; }
            return shift ? "previous" : "next";
        }
        catch (System.Text.Json.JsonException) { return null; }
    }

    /// <summary>flask §556 finding H: the menu action a refused COMMAND chord
    /// names (`{"panel_event":"KeyUnhandled",...,"menu_action":<action>}`), or
    /// null when the refusal names none, is another class, or is unreadable.
    /// `OnKeyDown` kept that chord from the menu's accelerator, so the shell
    /// runs the item itself.</summary>
    internal static string? MenuAction(string channel)
    {
        try
        {
            using var doc = System.Text.Json.JsonDocument.Parse(channel);
            var root = doc.RootElement;
            if (root.ValueKind != System.Text.Json.JsonValueKind.Object) { return null; }
            if (!root.TryGetProperty("panel_event", out var cls)
                || cls.ValueKind != System.Text.Json.JsonValueKind.String
                || cls.GetString() != "KeyUnhandled") { return null; }
            if (!root.TryGetProperty("menu_action", out var action)
                || action.ValueKind != System.Text.Json.JsonValueKind.String) { return null; }
            var name = action.GetString();
            return string.IsNullOrEmpty(name) ? null : name;
        }
        catch (System.Text.Json.JsonException) { return null; }
    }

    /// <summary>`CharacterReceived` gives UTF-16 units one at a time, so a
    /// character above U+FFFF (an emoji from the system's emoji panel) comes as
    /// two halves. The first half waits in <paramref name="waiting"/> and gives
    /// null; the second gives the whole character. A half with no partner
    /// gives nothing, and never spoils the character after it.</summary>
    internal static uint? Joined(ref char waiting, char unit)
    {
        var first = waiting;
        waiting = char.IsHighSurrogate(unit) ? unit : '\0';
        if (!char.IsSurrogate(unit)) { return unit; }
        return char.IsLowSurrogate(unit) && first != '\0' ? (uint)char.ConvertToUtf32(first, unit) : null;
    }

    /// <summary>A typed character's key name: the character itself, or null
    /// for a control character (the named keys arrive by their own codes).</summary>
    internal static string? CharName(uint c) =>
        c < 0x20 || c == 0x7F || c > 0x10FFFF || (c >= 0xD800 && c <= 0xDFFF) ? null : char.ConvertFromUtf32((int)c);
}

/// <summary>
/// Press-and-hold (the 10-30 sitting, finding 1; the engine half is #771). A
/// `mouse_down` / `mouse_up` reply carries `"timers"`: `{"start": id,
/// "delay_ms": n, "seq": k}` (start, or restart, that timer) or `{"cancel": id}`,
/// and no key at all when no timer act happened. The shell only runs the clock:
/// the engine keeps the effects and, on the tick `{"event": "timer", "value": id,
/// "seq": k}`, runs them only if THAT start is still pending (jas 864 item 4: a
/// later press of the same slot re-arms the same id with a new seq). Pure, so `sb_winui_tests`
/// drives it. A start with no delay, or a negative one, is refused, never
/// defaulted. A malformed act (no id, no whole delay, both `start` and
/// `cancel`, not an object) is REFUSED BY NAME: its own JSON text goes in
/// `Refused` for the caller to report, never dropped silently (#778's review).
/// </summary>
internal static class TimerWire
{
    /// <summary>One timer act. `Seq` is a start's sequence number (jas 864
    /// item 4), echoed on its tick so the engine runs only that start; null
    /// on a cancel.</summary>
    internal readonly record struct Act(string Id, int DelayMs, bool Cancel, long? Seq = null);

    internal readonly record struct Reading(IReadOnlyList<Act> Acts, IReadOnlyList<string> Refused);

    internal static Reading Parse(string? reply)
    {
        var acts = new List<Act>();
        var refused = new List<string>();
        if (string.IsNullOrEmpty(reply)) { return new Reading(acts, refused); }
        try
        {
            using var doc = System.Text.Json.JsonDocument.Parse(reply);
            if (doc.RootElement.ValueKind != System.Text.Json.JsonValueKind.Object
                || !doc.RootElement.TryGetProperty("timers", out var list)) { return new Reading(acts, refused); }
            if (list.ValueKind != System.Text.Json.JsonValueKind.Array)
            {
                refused.Add(list.GetRawText());
                return new Reading(acts, refused);
            }
            foreach (var e in list.EnumerateArray())
            {
                if (ReadAct(e) is { } act) { acts.Add(act); }
                else { refused.Add(e.GetRawText()); }
            }
        }
        catch (System.Text.Json.JsonException) { }
        return new Reading(acts, refused);
    }

    /// <summary>One act, or null when it is malformed.</summary>
    private static Act? ReadAct(System.Text.Json.JsonElement e)
    {
        if (e.ValueKind != System.Text.Json.JsonValueKind.Object) { return null; }
        var hasCancel = e.TryGetProperty("cancel", out var c);
        var hasStart = e.TryGetProperty("start", out var s);
        if (hasCancel == hasStart) { return null; }
        if (hasCancel)
        {
            return c.ValueKind == System.Text.Json.JsonValueKind.String && c.GetString() is { Length: > 0 } cancelId
                ? new Act(cancelId, 0, Cancel: true)
                : null;
        }
        // A start's `seq` is optional to read (an older engine names none) but
        // never guessed: one that is present and not a whole number refuses the act.
        long? seq = null;
        if (e.TryGetProperty("seq", out var q))
        {
            if (q.ValueKind != System.Text.Json.JsonValueKind.Number || !q.TryGetInt64(out var n)) { return null; }
            seq = n;
        }
        return s.ValueKind == System.Text.Json.JsonValueKind.String && s.GetString() is { Length: > 0 } startId
            && e.TryGetProperty("delay_ms", out var d) && d.ValueKind == System.Text.Json.JsonValueKind.Number
            && d.TryGetInt32(out var ms) && ms >= 0
            ? new Act(startId, ms, Cancel: false, seq)
            : null;
    }
}

/// <summary>
/// The clocks the shell runs for the engine's timers, keyed as the engine
/// keys its pending set: by (panel, timer id) (#778's review). Two panels may
/// pend the same id, and a cancel or a restart on one never stops the other's
/// clock. Generic so `sb_winui_tests` drives it with no dispatcher.
/// </summary>
internal sealed class PendingTimers<T> where T : class
{
    private readonly Dictionary<(string Panel, string Id), T> _clocks = new();

    internal int Count => _clocks.Count;

    /// <summary>Takes out the clock pending for (panel, id), or null.</summary>
    internal T? Take(string panel, string id) => _clocks.Remove((panel, id), out var clock) ? clock : null;

    /// <summary>Records the clock now pending for (panel, id).</summary>
    internal void Put(string panel, string id, T clock) => _clocks[(panel, id)] = clock;
}

/// <summary>
/// Whether a press-and-hold slot's CLICK goes (jas's ruling on finding 1,
/// point 4). The web, the port of record, fires no click once the flyout has
/// opened. So a press whose tick got a NON-EMPTY reply drops its click; a tick
/// answered `StaleTimer` (cancelled, or raced by the release) leaves it; and a
/// click that arrives before the tick's answer waits for it, then goes or drops
/// once. The ENGINE's reply decides, never the shell's clock. One per button.
/// </summary>
internal sealed class LongPressGate
{
    internal enum Fate { Sent, Dropped, Held }

    private bool _tickSent;
    private bool? _opened;
    private Action? _held;

    internal void Pressed() { _tickSent = false; _opened = null; _held = null; }

    internal void TickSent() => _tickSent = true;

    /// <summary>The tick's answer; returns whether a held click was sent.</summary>
    internal bool Answered(bool nonEmpty)
    {
        _opened = nonEmpty;
        var held = _held;
        _held = null;
        if (held is null || nonEmpty) { return false; }
        held();
        return true;
    }

    internal Fate Click(Action send)
    {
        if (!_tickSent || _opened == false) { send(); return Fate.Sent; }
        if (_opened == true) { return Fate.Dropped; }
        _held = send;
        return Fate.Held;
    }
}

/// <summary>
/// What the appearance in use looks like, a layout's `"look"`: its name, whether
/// its window is dark, and the theme's colours by name. The shell chooses none.
/// </summary>
internal sealed record Look(string Name, bool Dark, IReadOnlyDictionary<string, (byte R, byte G, byte B)> Colors)
{
    /// <summary>Null for a layout without one. A colour that is no `#rrggbb` is not in the list.</summary>
    internal static Look? Read(string layout)
    {
        try
        {
            using var doc = System.Text.Json.JsonDocument.Parse(layout);
            if (doc.RootElement.ValueKind != System.Text.Json.JsonValueKind.Object
                || !doc.RootElement.TryGetProperty("look", out var look)
                || look.ValueKind != System.Text.Json.JsonValueKind.Object
                || !look.TryGetProperty("name", out var name)
                || name.ValueKind != System.Text.Json.JsonValueKind.String
                || !look.TryGetProperty("dark", out var dark)
                || !look.TryGetProperty("colors", out var all)
                || all.ValueKind != System.Text.Json.JsonValueKind.Object) { return null; }
            var colors = new Dictionary<string, (byte R, byte G, byte B)>(StringComparer.Ordinal);
            foreach (var c in all.EnumerateObject())
            {
                if (c.Value.ValueKind == System.Text.Json.JsonValueKind.String
                    && PanelWire.SurfaceFill(c.Value.GetString()) is { } rgb) { colors[c.Name] = rgb; }
            }
            return new Look(name.GetString() ?? "", dark.ValueKind == System.Text.Json.JsonValueKind.True, colors);
        }
        catch (System.Text.Json.JsonException)
        {
            return null;
        }
    }
}

/// <summary>
/// The engine's dock layout (`jas_layout_state`, floating panels FP-3): the
/// shell draws the dock from it and sends `layout_apply` verbs back, holding
/// no dock state of its own. Read strictly: a reply the engine would never
/// send (an `active` outside its group, an empty group, a missing flag) is
/// refused whole, never repaired, so the shell is never handed a value to clamp.
/// </summary>
internal static class LayoutWire
{
    /// <summary>
    /// Row 312's splitter: the verb that asks the engine for a dock width, by the
    /// pane's KIND with no height (jas STATUS-flask 1080). The engine clamps it
    /// (150-500) and answers the width in `pane_widths.dock`, which the shell draws.
    /// </summary>
    internal static string ResizeDock(double width) =>
        Op(new() { ["op"] = "resize_pane", ["kind"] = "dock", ["width"] = width });

    /// <summary>
    /// Row 312: the dock pane's width as the engine clamped it, a layout's
    /// `"pane_widths": {"dock": w}` (jas STATUS-flask 1076). Null when the key is
    /// missing (no pane layout, or an older engine), the member is not a number,
    /// or the bytes are unreadable: never a guessed width.
    /// </summary>
    internal static double? DockPaneWidth(string layout)
    {
        try
        {
            using var doc = System.Text.Json.JsonDocument.Parse(layout);
            var root = doc.RootElement;
            return root.ValueKind == System.Text.Json.JsonValueKind.Object
                && root.TryGetProperty("pane_widths", out var pw) && pw.ValueKind == System.Text.Json.JsonValueKind.Object
                && pw.TryGetProperty("dock", out var d) && d.ValueKind == System.Text.Json.JsonValueKind.Number
                ? d.GetDouble()
                : null;
        }
        catch (System.Text.Json.JsonException)
        {
            return null;
        }
    }

    /// <summary>
    /// jas §642 (#738): the pane state a layout carries, `"panes": {"toolbar",
    /// "canvas", "dock"}` (bools) and `"canvas_maximized"` (bool). Null when a
    /// key is missing (an older engine), a member is not a bool, or the bytes
    /// are unreadable: never read as "every pane hidden".
    /// </summary>
    internal static PaneState? Panes(string layout)
    {
        try
        {
            using var doc = System.Text.Json.JsonDocument.Parse(layout);
            var root = doc.RootElement;
            if (root.ValueKind != System.Text.Json.JsonValueKind.Object
                || !root.TryGetProperty("panes", out var p) || p.ValueKind != System.Text.Json.JsonValueKind.Object
                || !root.TryGetProperty("canvas_maximized", out var m))
            {
                return null;
            }
            static bool? B(System.Text.Json.JsonElement e) => e.ValueKind switch
            {
                System.Text.Json.JsonValueKind.True => true,
                System.Text.Json.JsonValueKind.False => false,
                _ => null,
            };
            bool? Member(string k) => p.TryGetProperty(k, out var v) ? B(v) : null;
            return (Member("toolbar"), Member("canvas"), Member("dock"), B(m)) is ({ } t, { } c, { } d, { } x)
                ? new PaneState(t, c, d, x)
                : null;
        }
        catch (System.Text.Json.JsonException)
        {
            return null;
        }
    }

    internal sealed record Group(IReadOnlyList<string> Panels, int Active, bool Collapsed);
    internal sealed record Anchored(int DockId, IReadOnlyList<Group> Groups);

    /// <summary>
    /// jas row 111 (spec #912): the anchored group a layout ACT left a panel
    /// newly on screen in: the first group whose active panel was not the active
    /// panel of any group before (a raised background tab, or a panel appended),
    /// or null. A CLOSE (any panel present before is gone after) names none, so
    /// the group a close leaves behind is never scrolled to.
    /// </summary>
    internal static int? ShownGroup(Anchored? before, Anchored after)
    {
        if (before is null) { return null; }
        var was = before.Groups.SelectMany(g => g.Panels).ToHashSet(StringComparer.Ordinal);
        var now = after.Groups.SelectMany(g => g.Panels).ToHashSet(StringComparer.Ordinal);
        if (!was.IsSubsetOf(now)) { return null; }
        var wasActive = before.Groups.Select(g => g.Panels[g.Active]).ToHashSet(StringComparer.Ordinal);
        for (var i = 0; i < after.Groups.Count; i++)
        {
            var g = after.Groups[i];
            if (!wasActive.Contains(g.Panels[g.Active])) { return i; }
        }
        return null;
    }

    /// <summary>
    /// jas row 111: the vertical offset that brings a group (its top and height
    /// in the dock's content, DIPs) inside a viewport at <paramref name="offset"/>
    /// of <paramref name="viewport"/> height, or null when it is inside already.
    /// The smallest scroll: a group below the fold aligns its bottom to the
    /// viewport's bottom, one above aligns its top, and one taller than the
    /// viewport aligns its top.
    /// </summary>
    internal static double? ScrollToShow(double top, double height, double offset, double viewport)
    {
        var bottom = top + height;
        if (top >= offset && bottom <= offset + viewport) { return null; }
        if (height > viewport || top < offset) { return top; }
        return bottom - viewport;
    }
    internal sealed record Floated(int DockId, double X, double Y, double Width, int Z, IReadOnlyList<Group> Groups);

    /// <summary>A dock's groups, or null for any group the engine would never send.</summary>
    private static List<Group>? Groups(System.Text.Json.JsonElement dock)
    {
        var groups = new List<Group>();
        foreach (var g in dock.GetProperty("groups").EnumerateArray())
        {
            var panels = g.GetProperty("panels").EnumerateArray().Select(p => p.GetString() ?? "").ToList();
            var active = g.GetProperty("active").GetInt32();
            var collapsed = g.GetProperty("collapsed").GetBoolean();
            if (panels.Count == 0 || panels.Any(p => p.Length == 0) || active < 0 || active >= panels.Count) { return null; }
            groups.Add(new Group(panels, active, collapsed));
        }
        return groups;
    }

    private static T? Read<T>(string stateJson, Func<System.Text.Json.JsonElement, T?> read) where T : class
    {
        try
        {
            using var doc = System.Text.Json.JsonDocument.Parse(stateJson);
            return read(doc.RootElement);
        }
        catch (Exception ex) when (ex is System.Text.Json.JsonException or KeyNotFoundException
                                     or InvalidOperationException or FormatException or IndexOutOfRangeException)
        {
            return null;
        }
    }

    /// <summary>
    /// The RIGHT anchored dock of a layout state, or null. Found by its `edge`,
    /// never as `anchored[0]`: a snap can put a Left dock first in the engine's
    /// list (R1-4a). `dock{i}` pane keys are this dock's.
    /// </summary>
    internal static Anchored? Dock(string stateJson) => Read(stateJson, root =>
    {
        foreach (var d in root.GetProperty("anchored").EnumerateArray())
        {
            if (d.GetProperty("edge").GetString() != "right") { continue; }
            var groups = Groups(d);
            return groups is null ? null : new Anchored(d.GetProperty("id").GetInt32(), groups);
        }
        return null;
    });

    /// <summary>An anchored dock and the edge it is anchored at (`left`, `right` or `bottom`).</summary>
    internal sealed record EdgeDock(string Edge, Anchored Dock);

    /// <summary>
    /// R1-4a: EVERY anchored dock, with its edge, in the engine's list order.
    /// Null when any dock names an edge the engine never sends, or carries a
    /// group the engine would never send: a refused read, never a partial one.
    /// </summary>
    internal static IReadOnlyList<EdgeDock>? AnchoredDocks(string stateJson) => Read(stateJson, root =>
    {
        var docks = new List<EdgeDock>();
        foreach (var d in root.GetProperty("anchored").EnumerateArray())
        {
            var edge = d.GetProperty("edge").GetString();
            if (edge is not ("left" or "right" or "bottom")) { return null; }
            var groups = Groups(d);
            if (groups is null) { return null; }
            docks.Add(new EdgeDock(edge, new Anchored(d.GetProperty("id").GetInt32(), groups)));
        }
        return (IReadOnlyList<EdgeDock>)docks;
    });

    /// <summary>
    /// A Left or Bottom dock group's pane key: `edgeL{d}g{i}` or `edgeB{d}g{i}`.
    /// Never `dock…`, which four sites parse back to the RIGHT dock's group
    /// index; null for any other edge (the Right dock keeps `dock{i}`).
    /// </summary>
    internal static string? EdgeKey(string edge, int dockId, int groupIdx) => edge switch
    {
        "left" => string.Create(System.Globalization.CultureInfo.InvariantCulture, $"edgeL{dockId}g{groupIdx}"),
        "bottom" => string.Create(System.Globalization.CultureInfo.InvariantCulture, $"edgeB{dockId}g{groupIdx}"),
        _ => null,
    };

    /// <summary>One of the engine's edge-dock rectangles, in DIPs.</summary>
    internal sealed record EdgeRect(double X, double Y, double W, double H);

    /// <summary>The engine's Left and Bottom dock rectangles (null when that edge has no dock) and the canvas's.</summary>
    internal sealed record EdgeRectSet(EdgeRect? Left, EdgeRect? Bottom, EdgeRect Canvas);

    /// <summary>
    /// R1-4a: the engine's `edge_rects` (`edge_dock_rects`, WORKSPACE.md
    /// "Anchored Docks by Edge"), read as sent. The shell derives none of them
    /// (jas 752). Since jas 823 they are the answer of `jas_layout_edge_rects`,
    /// asked with <see cref="EdgeCell"/>, never a field of the layout reply,
    /// whose pane geometry is nominal. Null when the field is absent or `null`,
    /// or any rect lacks a side; an edge sent as `null` reads as no rect.
    /// </summary>
    internal static EdgeRectSet? EdgeRects(string stateJson) => Read(stateJson, root =>
    {
        if (!root.TryGetProperty("edge_rects", out var r) || r.ValueKind != System.Text.Json.JsonValueKind.Object) { return null; }
        static EdgeRect Rect(System.Text.Json.JsonElement e) =>
            new(e.GetProperty("x").GetDouble(), e.GetProperty("y").GetDouble(), e.GetProperty("w").GetDouble(), e.GetProperty("h").GetDouble());
        EdgeRect? Edge(string k) => r.GetProperty(k).ValueKind == System.Text.Json.JsonValueKind.Null ? null : Rect(r.GetProperty(k));
        return new EdgeRectSet(Edge("left"), Edge("bottom"), Rect(r.GetProperty("canvas")));
    });

    /// <summary>
    /// R1-4b S2: the rects a draw is made by, as one row's fields: each rect
    /// `x,y,w,h` at two decimals, culture-invariant; an absent edge is `-`.
    /// </summary>
    internal static string EdgeRectsRow(EdgeRectSet r)
    {
        static string N(double v) => v.ToString("0.##", System.Globalization.CultureInfo.InvariantCulture);
        static string R(EdgeRect? e) => e is null ? "-" : $"{N(e.X)},{N(e.Y)},{N(e.W)},{N(e.H)}";
        return $"left={R(r.Left)} bottom={R(r.Bottom)} canvas={R(r.Canvas)}";
    }

    /// <summary>
    /// R1-4b S5: the (dock id, group index) a group's pane key addresses, the
    /// pair every layout verb takes. `dock{i}` is the Right dock's group i;
    /// `edgeL{d}g{i}`, `edgeB{d}g{i}` and `float{d}g{i}` name dock d's group i.
    /// Null for any other key.
    /// </summary>
    internal static (int DockId, int GroupIdx)? GroupAddress(string key, int rightDockId)
    {
        var inv = System.Globalization.CultureInfo.InvariantCulture;
        const System.Globalization.NumberStyles Digits = System.Globalization.NumberStyles.None;
        if (key.StartsWith("dock", StringComparison.Ordinal))
        {
            return int.TryParse(key.AsSpan(4), Digits, inv, out var i) ? (rightDockId, i) : null;
        }
        if (!key.StartsWith("edgeL", StringComparison.Ordinal) && !key.StartsWith("edgeB", StringComparison.Ordinal)
            && !key.StartsWith("float", StringComparison.Ordinal)) { return null; }
        var rest = key.AsSpan(5);
        var g = rest.IndexOf('g');
        return g > 0
            && int.TryParse(rest[..g], Digits, inv, out var d)
            && int.TryParse(rest[(g + 1)..], Digits, inv, out var gi) ? (d, gi) : null;
    }

    /// <summary>
    /// R1-4b S5: the collapse of the group a key names, read from a layout
    /// answer: the Right dock's for `dock{i}`, the named dock's for an edge key,
    /// which must sit on the key's edge. Null when there is no such group.
    /// </summary>
    internal static bool? GroupCollapsed(string stateJson, string key)
    {
        if (key.StartsWith("dock", StringComparison.Ordinal))
        {
            return Dock(stateJson) is { } right && GroupAddress(key, right.DockId) is { } a && a.GroupIdx < right.Groups.Count
                ? right.Groups[a.GroupIdx].Collapsed : null;
        }
        if (GroupAddress(key, -1) is not { } at) { return null; }
        if (key.StartsWith("float", StringComparison.Ordinal))
        {
            var groups = Floating(stateJson)?.FirstOrDefault(f => f.DockId == at.DockId)?.Groups;
            return groups is not null && at.GroupIdx < groups.Count ? groups[at.GroupIdx].Collapsed : null;
        }
        if (AnchoredDocks(stateJson) is not { } docks) { return null; }
        var edge = key.StartsWith("edgeL", StringComparison.Ordinal) ? "left" : "bottom";
        var dock = docks.FirstOrDefault(x => x.Dock.DockId == at.DockId && x.Edge == edge);
        return dock is not null && at.GroupIdx < dock.Dock.Groups.Count ? dock.Dock.Groups[at.GroupIdx].Collapsed : null;
    }

    /// <summary>
    /// R1-4b S3: every Left and Bottom dock group as a pane, under its edge key
    /// (<see cref="EdgeKey"/>), with its panels and active panel, in the engine's
    /// order. The Right dock is not here: it keeps `dock{i}`.
    /// </summary>
    internal static IReadOnlyList<(string Key, List<string> Panels, string Active)> EdgeKeyed(IReadOnlyList<EdgeDock> anchored)
    {
        var keyed = new List<(string, List<string>, string)>();
        foreach (var a in anchored)
        {
            for (var i = 0; i < a.Dock.Groups.Count; i++)
            {
                if (EdgeKey(a.Edge, a.Dock.DockId, i) is not { } key) { break; }
                var g = a.Dock.Groups[i];
                keyed.Add((key, g.Panels.ToList(), g.Panels[g.Active]));
            }
        }
        return keyed;
    }

    /// <summary>
    /// Q-flask-2: the width each Left or Bottom group's panel is planned at, by
    /// pane key: its frame's width less the frame's vertical border and the
    /// pane's padding each side, in whole DIPs. A Left dock's groups all take
    /// the column (its frame has a right border); a Bottom dock's group i takes
    /// its share of the row (every share but the first has a left border). An
    /// edge with no rect plans nothing; a width under one DIP is left out.
    /// </summary>
    internal static IReadOnlyList<KeyValuePair<string, long>> EdgePaneWidths(IReadOnlyList<EdgeDock> anchored, EdgeRectSet rects, double pad, double border)
    {
        var widths = new List<KeyValuePair<string, long>>();
        void Add(string key, double frameW, double leftRightBorder)
        {
            var w = (long)Math.Floor(frameW - leftRightBorder - 2 * pad);
            if (w >= 1) { widths.Add(new(key, w)); }
        }
        foreach (var a in anchored)
        {
            var n = a.Dock.Groups.Count;
            if (a.Edge == "left" && rects.Left is { } l)
            {
                for (var i = 0; i < n; i++) { Add(EdgeKey("left", a.Dock.DockId, i)!, l.W, border); }
            }
            else if (a.Edge == "bottom" && rects.Bottom is { } b)
            {
                var shares = RowShares(b, n);
                for (var i = 0; i < shares.Count; i++) { Add(EdgeKey("bottom", a.Dock.DockId, i)!, shares[i].W, i == 0 ? 0 : border); }
            }
        }
        return widths;
    }

    /// <summary>The same of the floating docks: a frame's width less its border on both sides and the pane's padding.</summary>
    internal static IReadOnlyList<KeyValuePair<string, long>> FloatPaneWidths(IReadOnlyList<Floated> floating, double pad, double border) =>
        floating.SelectMany(f => Enumerable.Range(0, f.Groups.Count)
                .Select(gi => new KeyValuePair<string, long>(FloatKey(f.DockId, gi), (long)Math.Floor(f.Width - 2 * border - 2 * pad))))
            .Where(w => w.Value >= 1).ToList();

    /// <summary>
    /// Rule 6 (WORKSPACE.md "Where each edge dock is drawn"): a Bottom dock lays
    /// its <paramref name="n"/> groups out left to right in equal shares of its row.
    /// </summary>
    internal static IReadOnlyList<EdgeRect> RowShares(EdgeRect row, int n) => n <= 0
        ? Array.Empty<EdgeRect>()
        : Enumerable.Range(0, n).Select(i => new EdgeRect(row.X + i * row.W / n, row.Y, row.W / n, row.H)).ToList();

    /// <summary>
    /// R1-4b S4: the margin that cuts the canvas surface down to the engine's
    /// canvas rect (rule 4), left, top, right and bottom, in DIPs. No rects cut
    /// nothing. Null when the canvas rect reaches outside the cell, which only a
    /// rect asked for over a different cell can do: refused, never drawn.
    /// </summary>
    internal static (double L, double T, double R, double B)? CanvasCut(EdgeRectSet? rects, double cellW, double cellH)
    {
        if (rects is null) { return (0, 0, 0, 0); }
        var c = rects.Canvas;
        double l = c.X, t = c.Y, r = cellW - (c.X + c.W), b = cellH - (c.Y + c.H);
        // Half a DIP of round-off (the engine's f32 against the shell's double) is none.
        const double Slack = 0.5;
        if (l < -Slack || t < -Slack || r < -Slack || b < -Slack) { return null; }
        static double None(double v) => v < 0 ? 0 : v;
        return (None(l), None(t), None(r), None(b));
    }

    /// <summary>
    /// R1-4b S3+S4: what was drawn, as one row: each edge's dock id and group
    /// count at its rect (`-` for an edge with no dock), then the canvas cut.
    /// </summary>
    internal static string EdgeDockDrawnRow(IReadOnlyList<EdgeDock> anchored, EdgeRectSet rects, (double L, double T, double R, double B) cut, string cause)
    {
        static string N(double v) => v.ToString("0.##", System.Globalization.CultureInfo.InvariantCulture);
        string Edge(string edge, EdgeRect? r) => anchored.FirstOrDefault(a => a.Edge == edge) is { } a && r is not null
            ? $"dock{a.Dock.DockId.ToString(System.Globalization.CultureInfo.InvariantCulture)}:{a.Dock.Groups.Count.ToString(System.Globalization.CultureInfo.InvariantCulture)}@{N(r.X)},{N(r.Y)},{N(r.W)},{N(r.H)}"
            : "-";
        return $"EDGE DOCK DRAWN left={Edge("left", rects.Left)} bottom={Edge("bottom", rects.Bottom)} "
             + $"cut={N(cut.L)},{N(cut.T)},{N(cut.R)},{N(cut.B)} cause={cause}";
    }

    /// <summary>
    /// R1-4b S2 (jas 815): why the edge docks cannot be drawn, or null when they
    /// can. Rects that did not arrive while a Left or Bottom dock exists, or an
    /// edge dock whose rect is null, is named, never drawn as nothing.
    /// </summary>
    internal static string? EdgeRectsMissing(IEnumerable<EdgeDock> anchored, EdgeRectSet? rects)
    {
        var edges = anchored.Select(a => a.Edge).Where(e => e is "left" or "bottom").ToList();
        if (edges.Count == 0) { return null; }
        if (rects is null) { return "no rects for " + string.Join(",", edges); }
        var missing = edges.Where(e => (e == "left" ? rects.Left : rects.Bottom) is null).ToList();
        return missing.Count == 0 ? null : "no rect for " + string.Join(",", missing);
    }

    /// <summary>
    /// jas 823: the shell's own canvas cell and viewport, in DIPs, as
    /// `jas_layout_edge_rects` reads them. Passed on every call and never
    /// stored, so a missed resize cannot leave a stale copy in the engine.
    /// </summary>
    internal static string EdgeCell(double x, double y, double w, double h, double viewportW, double viewportH) =>
        Op(new() { ["x"] = x, ["y"] = y, ["w"] = w, ["h"] = h, ["viewport_w"] = viewportW, ["viewport_h"] = viewportH });

    /// <summary>
    /// The floating docks, back to front: ascending `z` (the engine's
    /// `z_index_for`), ties in the engine's list order. Empty when there are
    /// none; null when any dock is one the engine would never send.
    /// </summary>
    internal static IReadOnlyList<Floated>? Floating(string stateJson) => Read(stateJson, root =>
    {
        var docks = new List<Floated>();
        foreach (var f in root.GetProperty("floating").EnumerateArray())
        {
            var groups = Groups(f);
            if (groups is null) { return null; }
            docks.Add(new Floated(f.GetProperty("id").GetInt32(), f.GetProperty("x").GetDouble(),
                                  f.GetProperty("y").GetDouble(), f.GetProperty("width").GetDouble(),
                                  f.GetProperty("z").GetInt32(), groups));
        }
        return (IReadOnlyList<Floated>)docks.OrderBy(d => d.Z).ToList();
    });

    /// <summary>A floating group's pane key. Never `dock…`: four sites parse a
    /// `dock{i}` key back to an anchored group's index.</summary>
    internal static string FloatKey(int dockId, int groupIdx) =>
        string.Create(System.Globalization.CultureInfo.InvariantCulture, $"float{dockId}g{groupIdx}");

    private static string Op(Dictionary<string, object> op) => System.Text.Json.JsonSerializer.Serialize(op);

    /// <summary>The chevron's verb: toggle a group's collapse in the engine.</summary>
    internal static string ToggleCollapsed(int dockId, int groupIdx) =>
        Op(new() { ["op"] = "toggle_group_collapsed", ["dock_id"] = dockId, ["group_idx"] = groupIdx });

    internal static string BringToFront(int dockId) => Op(new() { ["op"] = "bring_to_front", ["dock_id"] = dockId });

    internal static string SetFloatingPosition(int dockId, double x, double y) =>
        Op(new() { ["op"] = "set_floating_position", ["dock_id"] = dockId, ["x"] = x, ["y"] = y });

    internal static string Redock(int dockId) => Op(new() { ["op"] = "redock", ["dock_id"] = dockId });

    internal static string DetachPanel(int dockId, int groupIdx, int panelIdx, double x, double y) =>
        Op(new() { ["op"] = "detach_panel", ["dock_id"] = dockId, ["group_idx"] = groupIdx, ["panel_idx"] = panelIdx, ["x"] = x, ["y"] = y });

    /// <summary>A tab of the group becomes its active one (`set_active_panel`).</summary>
    internal static string SetActive(int dockId, int groupIdx, int panelIdx) =>
        Op(new() { ["op"] = "set_active_panel", ["dock_id"] = dockId, ["group_idx"] = groupIdx, ["panel_idx"] = panelIdx });

    /// <summary>The × of a tab (`close_panel`).</summary>
    internal static string ClosePanel(int dockId, int groupIdx, int panelIdx) =>
        Op(new() { ["op"] = "close_panel", ["dock_id"] = dockId, ["group_idx"] = groupIdx, ["panel_idx"] = panelIdx });

    /// <summary>The × of a pane's title bar.</summary>
    internal static string HidePane(string kind) => Op(new() { ["op"] = "hide_pane", ["kind"] = kind });

    /// <summary>The chevron of the dock's title bar.</summary>
    internal static string ToggleDock { get; } = Op(new() { ["op"] = "toggle_dock_collapsed", ["edge"] = "right" });

    /// <summary>A double click on the canvas's title bar, and Restore.</summary>
    internal static string ToggleMaximized { get; } = Op(new() { ["op"] = "toggle_canvas_maximized" });

    /// <summary>A tab, or the group when <paramref name="panel"/> is null, let go over a dock: at the gap
    /// <paramref name="tab"/> among the tabs of that group, or at the gap of that number between the groups.</summary>
    internal static string DropOnDock((int DockId, int GroupIdx) from, int? panel, (int DockId, int GroupIdx) to, int? tab)
    {
        var op = new Dictionary<string, object> { ["op"] = "drop_on_dock", ["dock_id"] = from.DockId, ["group_idx"] = from.GroupIdx };
        if (panel is { } p) { op["panel_idx"] = p; }
        (op["to_dock_id"], op["to_group_idx"]) = (to.DockId, to.GroupIdx);
        if (tab is { } t) { op["to_index"] = t; }
        return Op(op);
    }

    /// <summary>The same let go elsewhere in the window, <paramref name="w"/> by <paramref name="h"/>: it floats
    /// there, or goes to the edge of the window that it is near to.</summary>
    internal static string LetGo((int DockId, int GroupIdx) from, int? panel, double x, double y, double w, double h)
    {
        var op = new Dictionary<string, object> { ["op"] = panel is null ? "detach_group" : "detach_panel", ["dock_id"] = from.DockId, ["group_idx"] = from.GroupIdx };
        if (panel is { } p) { op["panel_idx"] = p; }
        (op["x"], op["y"], op["viewport_w"], op["viewport_h"]) = (x, y, w, h);
        return Op(op);
    }

    /// <summary>The distance in DIPs a press must travel before it is a drag, not a click.</summary>
    internal const double TearOutThreshold = 8;

    /// <summary>
    /// Whether a drag out of the dock tears its tab or group out (FP-5): it moved
    /// past <see cref="TearOutThreshold"/> and was released INSIDE the canvas cell
    /// (`x`, `y` relative to it, `w` by `h`). A release back over the dock, or
    /// anywhere outside the cell, is no drop.
    /// </summary>
    internal static bool TearsOut(double dx, double dy, double x, double y, double w, double h) =>
        Math.Sqrt(dx * dx + dy * dy) >= TearOutThreshold && x >= 0 && y >= 0 && x <= w && y <= h;

    /// <summary>The engine keeps every floating dock reachable in a resized canvas cell (FP-6).</summary>
    internal static string ClampFloatingDocks(double w, double h) =>
        Op(new() { ["op"] = "clamp_floating_docks", ["viewport_w"] = w, ["viewport_h"] = h });

    internal static string DetachGroup(int dockId, int groupIdx, double x, double y) =>
        Op(new() { ["op"] = "detach_group", ["dock_id"] = dockId, ["group_idx"] = groupIdx, ["x"] = x, ["y"] = y });

    /// <summary>
    /// R1-4b S1 (flask 829): `SB_DOCK_SNAP=<dock key>:<left|bottom>` read as the
    /// anchored group's index and the edge, or null. `right` is refused: the
    /// Right dock is the group's own dock, and `redock` already reaches it.
    /// </summary>
    internal static (int Idx, string Edge)? ParseDockSnap(string? knob, int anchoredCount)
    {
        if (string.IsNullOrWhiteSpace(knob)) { return null; }
        var parts = knob.Trim().Split(':');
        if (parts.Length != 2 || parts[1] is not ("left" or "bottom")) { return null; }
        var k = parts[0];
        if (!k.StartsWith("dock", StringComparison.Ordinal) || k.Length == 4 || !k[4..].All(char.IsAsciiDigit)
            || !int.TryParse(k.AsSpan(4), System.Globalization.NumberStyles.None,
                             System.Globalization.CultureInfo.InvariantCulture, out var idx)
            || idx >= anchoredCount)
        {
            return null;
        }
        return (idx, parts[1]);
    }

    /// <summary>
    /// A `detach_group` dropped ON a window edge of the canvas cell (w x h), with
    /// the cell as the viewport, so the engine's own drop-snap
    /// (`snap_if_dropped_near_an_edge`) makes the edge dock: left at (0, h/2),
    /// bottom at (w/2, h).
    /// </summary>
    internal static string DetachGroupToEdge(int dockId, int groupIdx, string edge, double w, double h)
    {
        var (x, y) = edge == "left" ? (0.0, h / 2) : (w / 2, h);
        return Op(new() { ["op"] = "detach_group", ["dock_id"] = dockId, ["group_idx"] = groupIdx,
                          ["x"] = x, ["y"] = y, ["viewport_w"] = w, ["viewport_h"] = h });
    }

    /// <summary>
    /// Whether a layout answer kept the dock's STRUCTURE: the same pane keys, each
    /// showing the same panels in the same order. Compared as a map from key to
    /// panels, never in list order: the floating docks arrive sorted by `z`, so a
    /// raise reorders the list and keeps every key (jas STATUS-flask 750). A panel
    /// moving between groups keeps the keys and changes the map, so it is a change.
    /// An unreadable answer (null) is never the same.
    /// </summary>
    internal static bool SameStructure(IReadOnlyList<(string Key, List<string> Panels)> before,
                                       IReadOnlyList<(string Key, List<string> Panels)>? after)
    {
        if (after is null || after.Count != before.Count) { return false; }
        var map = new Dictionary<string, List<string>>(StringComparer.Ordinal);
        foreach (var (key, panels) in before) { map[key] = panels; }
        return map.Count == before.Count
            && after.All(a => map.TryGetValue(a.Key, out var p) && p.SequenceEqual(a.Panels));
    }
}

/// <summary>
/// FP-6's scene, `SB_DOCK_FLOAT_TOUR=&lt;key&gt;,&lt;key&gt;`: two anchored groups
/// float, the first moves and is raised over the second, then both redock.
/// This class decides every op and writes every row; the shell sends the op
/// through the method the gesture uses and hands back each placement. One op
/// is in flight at a time, so each step acts on the engine's previous answer.
/// Q6.FL (`Get-SbDockFloatTourVerdict`) judges the rows.
/// </summary>
internal sealed class FloatTour
{
    internal const int Steps = 6;

    /// <summary>The higher anchored index (detached first, so the lower key stays valid) and the lower.</summary>
    internal int Hi { get; }
    internal int Lo { get; }
    internal bool Finished { get; private set; }

    private int _issued;
    private bool _awaiting;
    /// <summary>The pane group the step in flight was sent under (`dock{i}` or `float{id}`).</summary>
    private string _awaitGroup = "";
    private int? _a, _b;
    private int _count1, _count2;

    private FloatTour(int hi, int lo) { Hi = hi; Lo = lo; }

    /// <summary>Two distinct `dock{i}` keys of the anchored dock, or null.</summary>
    internal static FloatTour? Parse(string? knob, int anchoredCount)
    {
        if (string.IsNullOrWhiteSpace(knob)) { return null; }
        var keys = knob.Split(',');
        if (keys.Length != 2) { return null; }
        var idx = new int[2];
        for (var i = 0; i < 2; i++)
        {
            var k = keys[i].Trim();
            if (!k.StartsWith("dock", StringComparison.Ordinal) || k.Length == 4 || !k[4..].All(char.IsAsciiDigit)
                || !int.TryParse(k.AsSpan(4), System.Globalization.NumberStyles.None,
                                 System.Globalization.CultureInfo.InvariantCulture, out idx[i])
                || idx[i] >= anchoredCount)
            {
                return null;
            }
        }
        if (idx[0] == idx[1]) { return null; }
        return idx[0] > idx[1] ? new FloatTour(idx[0], idx[1]) : new FloatTour(idx[1], idx[0]);
    }

    /// <summary>
    /// Q-flask-4 (jas 844): whether <paramref name="key"/> is one of the tour's two
    /// `dock{i}` keys. The tour reads answers by group, so a collapse of one of
    /// its own keys would carry a step's group and race it; the shell refuses
    /// that pair by name instead.
    /// </summary>
    internal bool Names(string key) =>
        key == FormattableString.Invariant($"dock{Hi}") || key == FormattableString.Invariant($"dock{Lo}");

    /// <summary>One step: the op to send (null when refused), the pane group it names, and its row.</summary>
    internal sealed record Step(string? Op, string Group, string Row);

    /// <summary>The next step, or null while an op is in flight or the tour is over.</summary>
    internal Step? Next(int anchoredDockId)
    {
        if (Finished || _awaiting || _issued >= Steps) { return null; }
        var n = _issued + 1;
        if (n == 2 && _a is null) { return Refuse(n, $"step 1 left {_count1} floating dock(s), not 1"); }
        if (n == 3 && _b is null) { return Refuse(n, $"step 2 left {_count2} floating dock(s), not 2"); }
        _issued = n;
        _awaiting = true;
        var a = _a ?? 0;
        var b = _b ?? 0;
        var step = n switch
        {
            1 => Detach(n, anchoredDockId, Hi, 300, 40),
            2 => Detach(n, anchoredDockId, Lo, 520, 40),
            3 => new Step(LayoutWire.SetFloatingPosition(a, 300, 260), Float(a),
                          Inv($"FLOAT TOUR STEP n={n} op=set_floating_position dock={a} x=300 y=260 via=synth")),
            4 => new Step(LayoutWire.BringToFront(a), Float(a), Inv($"FLOAT TOUR STEP n={n} op=bring_to_front dock={a} via=synth")),
            5 => new Step(LayoutWire.Redock(a), Float(a), Inv($"FLOAT TOUR STEP n={n} op=redock dock={a} via=synth")),
            _ => new Step(LayoutWire.Redock(b), Float(b), Inv($"FLOAT TOUR STEP n={n} op=redock dock={b} via=synth")),
        };
        _awaitGroup = step.Group;
        return step;
    }

    /// <summary>
    /// The READ row for the step in flight, or null when no step awaits (a
    /// placement nobody asked for). <paramref name="answeredGroup"/> is the group
    /// a verb's in-place answer names, or null for a DRAW (a republish, which is
    /// how a detach or redock answers). Q-flask-1: an answer under any other
    /// group (a collapse sent beside the tour) is not this step's, and the step
    /// stays in flight.
    /// </summary>
    internal string? Observe(IReadOnlyList<LayoutWire.Floated> floating, string? answeredGroup = null)
    {
        if (!_awaiting) { return null; }
        if (answeredGroup is not null && !string.Equals(answeredGroup, _awaitGroup, StringComparison.Ordinal)) { return null; }
        _awaiting = false;
        var n = _issued;
        if (n == 1)
        {
            _count1 = floating.Count;
            if (floating.Count == 1) { _a = floating[0].DockId; }
        }
        else if (n == 2)
        {
            _count2 = floating.Count;
            var others = floating.Where(f => f.DockId != _a).ToList();
            if (floating.Count == 2 && others.Count == 1) { _b = others[0].DockId; }
        }
        if (n == Steps) { Finished = true; }
        return Inv($"FLOAT TOUR READ n={n} docks={floating.Count} at={At(floating)}");
    }

    /// <summary>The engine's floating docks as one row field: `[id@x,yzZ;…]`, in the order given.</summary>
    internal static string At(IReadOnlyList<LayoutWire.Floated> floating) =>
        "[" + string.Join(";", floating.Select(f => Inv($"{f.DockId}@{f.X},{f.Y}z{f.Z}"))) + "]";

    private Step Refuse(int n, string why)
    {
        Finished = true;
        return new Step(null, "float", Inv($"RUSTFAIL FLOAT TOUR REFUSED step={n} -- {why}"));
    }

    private static Step Detach(int n, int dockId, int idx, double x, double y) =>
        new(LayoutWire.DetachGroup(dockId, idx, x, y), Inv($"dock{idx}"),
            Inv($"FLOAT TOUR STEP n={n} op=detach_group group=dock{idx} x={x} y={y} via=synth"));

    private static string Float(int dockId) => Inv($"float{dockId}");

    private static string Inv(FormattableString s) => FormattableString.Invariant(s);
}

/// <summary>The keys an action reply carries for the shell to act on.</summary>
internal static class ActWire
{
    /// <summary>`jas_document_close`'s byte, read: 1 closed, 0 none was open,
    /// 255 no engine; any other byte is no answer, never a guess.</summary>
    internal static string CloseReading(byte rc) => rc switch
    {
        1 => "closed",
        0 => "none-open",
        255 => "no-engine",
        _ => $"unknown({rc})",
    };

    /// <summary>
    /// jas §300: `"close_window": <bool>`, in every act reply. True for `quit`
    /// with nothing edited and for Save Changes' Don't Save. Only a named
    /// `true` closes. An older engine with no key, a non-boolean, a refusal's
    /// empty reply, or unreadable bytes all keep the window.
    /// </summary>
    internal static bool CloseWindow(string reply) => NamedTrue(reply, "close_window");

    /// <summary>
    /// jas §305: `"save_all_then_close": <bool>`, in every act reply. True when
    /// Save Changes' Save All runs, and never with `close_window`: the engine
    /// cannot save, so the SHELL saves every modified document and closes only
    /// if every save succeeded. Only a named `true` acts.
    /// </summary>
    internal static bool SaveAllThenClose(string reply) => NamedTrue(reply, "save_all_then_close");

    /// <summary>
    /// Save All's next step, by `jas_document_show_modified`'s byte: `save` the
    /// document that came to the front, `close` the window when none is left to
    /// save, and `keep` it for any other answer.
    /// </summary>
    internal static string SaveAllStep(byte shown) => shown switch { 1 => "save", 0 => "close", _ => "keep" };

    /// <summary>
    /// `"save_then_close_tab": true`, in the reply of Save in the question at a
    /// tab's closing: the shell saves the document in front, then runs the
    /// engine's `close_saved_tab`, which closes it only if it was saved.
    /// </summary>
    internal static bool SaveThenCloseTab(string reply) => NamedTrue(reply, "save_then_close_tab");

    /// <summary>`"pick_screen_color": true`, in the reply of Pick from Screen: the
    /// shell shows its picker (<c>ScreenPicker</c>).</summary>
    internal static bool PickScreenColor(string reply) => NamedTrue(reply, "pick_screen_color");

    /// <summary>
    /// jas §364 (plan § 5 slice 8): `"clipboard_write": <text> | null`, in every
    /// act reply. Copy and Cut carry it; the shell puts the string on the system
    /// clipboard as plain text, UNCHANGED, and never parses it. Null when the
    /// reply names none, an older engine sent no key, the value is not a
    /// string, or the bytes are unreadable. An empty string is a string.
    /// </summary>
    internal static string? ClipboardWrite(string reply)
    {
        try
        {
            using var doc = System.Text.Json.JsonDocument.Parse(reply);
            return doc.RootElement.ValueKind == System.Text.Json.JsonValueKind.Object
                   && doc.RootElement.TryGetProperty("clipboard_write", out var t)
                   && t.ValueKind == System.Text.Json.JsonValueKind.String
                ? t.GetString()
                : null;
        }
        catch (System.Text.Json.JsonException)
        {
            return null;
        }
    }

    /// <summary>
    /// jas §637 (#733): `"export_pdf": <file name> | null`, in every act reply.
    /// Print > Print names one: the shell saves the document's PDF
    /// (`jas_document_pdf`) under that SUGGESTED name. Null when the reply names
    /// none, an older engine sent no key, the value is not a string, or the
    /// bytes are unreadable.
    /// </summary>
    internal static string? ExportPdf(string reply)
    {
        try
        {
            using var doc = System.Text.Json.JsonDocument.Parse(reply);
            return doc.RootElement.ValueKind == System.Text.Json.JsonValueKind.Object
                   && doc.RootElement.TryGetProperty("export_pdf", out var t)
                   && t.ValueKind == System.Text.Json.JsonValueKind.String
                ? t.GetString()
                : null;
        }
        catch (System.Text.Json.JsonException)
        {
            return null;
        }
    }

    /// <summary>
    /// jas §915: the panel-menu item an act reply names in `menu`, whose rows
    /// the shell pops up at the act's control; null for null, absent, a
    /// non-string or an unreadable reply.
    /// </summary>
    internal static string? Menu(string reply)
    {
        try
        {
            using var doc = System.Text.Json.JsonDocument.Parse(reply);
            return doc.RootElement.ValueKind == System.Text.Json.JsonValueKind.Object
                   && doc.RootElement.TryGetProperty("menu", out var t)
                   && t.ValueKind == System.Text.Json.JsonValueKind.String
                ? t.GetString()
                : null;
        }
        catch (System.Text.Json.JsonException)
        {
            return null;
        }
    }

    /// <summary>
    /// jas §916: the file writes an act reply names in `writes`, in order, each
    /// `{kind, slug, manifest}`. `Manifest` is the library JSON verbatim, or
    /// null when the write carries none. No key, `[]` or unreadable is none.
    /// </summary>
    internal static List<LibraryWrite> Writes(string reply)
    {
        var list = new List<LibraryWrite>();
        try
        {
            using var doc = System.Text.Json.JsonDocument.Parse(reply);
            if (doc.RootElement.ValueKind != System.Text.Json.JsonValueKind.Object
                || !doc.RootElement.TryGetProperty("writes", out var ws)
                || ws.ValueKind != System.Text.Json.JsonValueKind.Array) { return list; }
            foreach (var w in ws.EnumerateArray())
            {
                var manifest = w.ValueKind == System.Text.Json.JsonValueKind.Object && w.TryGetProperty("manifest", out var m)
                               && m.ValueKind == System.Text.Json.JsonValueKind.Object ? m.GetRawText() : null;
                list.Add(new LibraryWrite(Str(w, "kind"), Str(w, "slug"), manifest));
            }
        }
        catch (System.Text.Json.JsonException)
        {
            list.Clear();
        }
        return list;

        static string Str(System.Text.Json.JsonElement e, string k) =>
            e.ValueKind == System.Text.Json.JsonValueKind.Object && e.TryGetProperty(k, out var v)
            && v.ValueKind == System.Text.Json.JsonValueKind.String ? v.GetString() ?? "" : "";
    }

    /// <summary>
    /// jas §637: whether bytes from `jas_document_pdf` are a PDF (they open
    /// `%PDF-`). Anything else is never written to disk as one.
    /// </summary>
    internal static bool IsPdf(byte[] bytes) =>
        bytes.Length >= 5 && bytes[0] == (byte)'%' && bytes[1] == (byte)'P' && bytes[2] == (byte)'D'
        && bytes[3] == (byte)'F' && bytes[4] == (byte)'-';

    /// <summary>
    /// jas §637: the engine's suggested name, usable as a FILE NAME only, or
    /// null. A name carrying any directory part (a separator, a drive, `..`) is
    /// refused rather than trimmed: the suggestion must never steer a write
    /// out of the folder a person (or `SB_EXPORT_PDF_DIR`) chose.
    /// </summary>
    internal static string? PdfFileName(string? name)
    {
        if (string.IsNullOrWhiteSpace(name)) { return null; }
        if (name.IndexOfAny(new[] { '/', '\\', ':' }) >= 0 || name == "." || name == "..") { return null; }
        if (name.IndexOfAny(System.IO.Path.GetInvalidFileNameChars()) >= 0) { return null; }
        return name;
    }
    /// <summary>
    /// jas §642 (#738): `"layout": <the whole layout> | null`, in every act
    /// reply. A layout effect ran (Window ▸ Toolbar / Panels, the canvas
    /// maximize) when it is an object; the shell publishes it as it publishes
    /// `jas_layout_apply`'s answer. Null for null, a missing key, a non-object
    /// or unreadable bytes. Returned as the object's raw text, unchanged.
    /// </summary>
    internal static string? Layout(string reply)
    {
        try
        {
            using var doc = System.Text.Json.JsonDocument.Parse(reply);
            return doc.RootElement.ValueKind == System.Text.Json.JsonValueKind.Object
                   && doc.RootElement.TryGetProperty("layout", out var l)
                   && l.ValueKind == System.Text.Json.JsonValueKind.Object
                ? l.GetRawText()
                : null;
        }
        catch (System.Text.Json.JsonException)
        {
            return null;
        }
    }

    /// <summary>
    /// A paste sent with no `clipboard` field is refused with nothing run, and
    /// the error channel reads `{"panel_event":"NeedsClipboard","detail":
    /// "<action>"}`. The action it names (empty when it names none), or null
    /// for any other channel, a clear one, or unreadable bytes.
    /// </summary>
    internal static string? NeedsClipboard(string channel)
    {
        try
        {
            using var doc = System.Text.Json.JsonDocument.Parse(channel);
            var root = doc.RootElement;
            if (root.ValueKind != System.Text.Json.JsonValueKind.Object
                || !root.TryGetProperty("panel_event", out var e)
                || e.ValueKind != System.Text.Json.JsonValueKind.String
                || e.GetString() != "NeedsClipboard")
            {
                return null;
            }
            return root.TryGetProperty("detail", out var d) && d.ValueKind == System.Text.Json.JsonValueKind.String
                ? d.GetString()
                : "";
        }
        catch (System.Text.Json.JsonException)
        {
            return null;
        }
    }

    /// <summary>
    /// The resend: THE SAME request object, with `"clipboard"` set to the
    /// clipboard's text, or a JSON null when it holds no text or the read
    /// threw. A `clipboard` already there is replaced, never written twice.
    /// </summary>
    internal static string WithClipboard(string request, string? text)
    {
        using var doc = System.Text.Json.JsonDocument.Parse(request);
        using var buffer = new System.IO.MemoryStream();
        using (var w = new System.Text.Json.Utf8JsonWriter(buffer, new System.Text.Json.JsonWriterOptions
               { Encoder = System.Text.Encodings.Web.JavaScriptEncoder.UnsafeRelaxedJsonEscaping }))
        {
            w.WriteStartObject();
            foreach (var p in doc.RootElement.EnumerateObject())
            {
                if (p.NameEquals("clipboard")) { continue; }
                p.WriteTo(w);
            }
            if (text is null) { w.WriteNull("clipboard"); }
            else { w.WriteString("clipboard", text); }
            w.WriteEndObject();
        }
        return System.Text.Encoding.UTF8.GetString(buffer.ToArray());
    }

    /// <summary>
    /// What a refusal asks of the shell. `read`: it was refused for the
    /// clipboard, so read it and resend. `refused-again`: the request already
    /// carried it and was refused for it again, a failure, never a second
    /// retry. `none`: any other refusal.
    /// </summary>
    internal static string ClipboardStep(string? needs, bool carried) =>
        needs is null ? "none" : carried ? "refused-again" : "read";

    /// <summary>Whether a reply names <paramref name="key"/> as a JSON `true`.</summary>
    private static bool NamedTrue(string reply, string key)
    {
        try
        {
            using var doc = System.Text.Json.JsonDocument.Parse(reply);
            return doc.RootElement.ValueKind == System.Text.Json.JsonValueKind.Object
                   && doc.RootElement.TryGetProperty(key, out var v)
                   && v.ValueKind == System.Text.Json.JsonValueKind.True;
        }
        catch (System.Text.Json.JsonException)
        {
            return false;
        }
    }

    /// <summary>
    /// #422: `"remove_tab": <index> | null`. The engine owns no tabs, so an
    /// unedited `close_tab`, or Save Changes' Discard, NAMES the tab and the
    /// shell removes it. Null when the reply names none, an older engine sent
    /// no key, or the value is not a non-negative integer.
    /// </summary>
    internal static int? RemoveTab(string reply)
    {
        try
        {
            using var doc = System.Text.Json.JsonDocument.Parse(reply);
            return doc.RootElement.ValueKind == System.Text.Json.JsonValueKind.Object
                   && doc.RootElement.TryGetProperty("remove_tab", out var t)
                   && t.ValueKind == System.Text.Json.JsonValueKind.Number
                   && t.TryGetInt32(out var i) && i >= 0
                ? i
                : null;
        }
        catch (System.Text.Json.JsonException)
        {
            return null;
        }
    }
}

/// <summary>
/// jas row 149: the launch row for the saved libraries the engine took
/// (<c>jas_engine_load_user_libraries</c>). Every count is read, never
/// defaulted: a reply without one, an empty span or a non-JSON reply is a
/// RUSTFAIL row that names what was wrong.
/// </summary>
internal static class UserLibrariesWire
{
    /// <summary>
    /// jas §932 item 1: the data root. <c>SB_LIBRARY_ROOT</c> when set and not
    /// blank (a proving run's fresh, empty root), else
    /// <c>&lt;LocalApplicationData&gt;\Jas</c>, the Mac's <c>Application Support/Jas</c>.
    /// </summary>
    internal static string RootFor(string? knob, string localAppData) =>
        string.IsNullOrWhiteSpace(knob) ? System.IO.Path.Combine(localAppData, "Jas") : knob;

    /// <summary>The root as the entry takes it: its UTF-8 bytes, no terminator.</summary>
    internal static byte[] RootBytes(string root) => System.Text.Encoding.UTF8.GetBytes(root);

    /// <summary>The row for the entry's <paramref name="reply"/>.</summary>
    internal static string Row(string reply)
    {
        const string Refused = "RUSTFAIL USER LIBRARIES refused: ";
        if (string.IsNullOrEmpty(reply))
        {
            return Refused + "the core answered nothing (a NULL engine or a root that is not UTF-8)";
        }
        try
        {
            using var doc = System.Text.Json.JsonDocument.Parse(reply);
            var counts = new List<long>();
            foreach (var key in new[] { "brush_libraries", "swatch_libraries", "gradient_libraries" })
            {
                if (doc.RootElement.ValueKind != System.Text.Json.JsonValueKind.Object
                    || !doc.RootElement.TryGetProperty(key, out var v)
                    || v.ValueKind != System.Text.Json.JsonValueKind.Number
                    || !v.TryGetInt64(out var n))
                {
                    return Refused + $"no {key} count in {reply}";
                }
                counts.Add(n);
            }
            return $"USER LIBRARIES brush={counts[0]} swatch={counts[1]} gradient={counts[2]}";
        }
        catch (System.Text.Json.JsonException)
        {
            return Refused + $"not JSON: {reply}";
        }
    }
}

/// <summary>
/// A `gradient_tile` (gradient.yaml `grad_tiles_row`, the preset strip): one
/// library gradient, `bind.gradient`, drawn as the web draws it
/// (`renderer.rs` `gradient_css_background`): its stops as a ramp, radial for
/// a `radial` gradient and linear at its `angle` otherwise. Pure, so
/// `sb_winui_tests` drives it; a click is the leaf's, sent by plan path.
/// </summary>
internal static class GradientTileWire
{
    /// <summary>A tile's gradient: `type` (`linear` when absent), `angle` in
    /// degrees (0 when absent) and its stops.</summary>
    internal readonly record struct Tile(string Type, double Angle, IReadOnlyList<GradientSliderWire.Stop> Stops);

    /// <summary>`bind.gradient` as a tile, or null (the muted tile) when it is
    /// not a JSON object whose `stops` read as at least two stops by
    /// <see cref="GradientSliderWire.Stops"/>, the slider's own reading.</summary>
    internal static Tile? Read(string? json)
    {
        if (string.IsNullOrWhiteSpace(json)) { return null; }
        try
        {
            using var doc = System.Text.Json.JsonDocument.Parse(json);
            var g = doc.RootElement;
            if (g.ValueKind != System.Text.Json.JsonValueKind.Object || !g.TryGetProperty("stops", out var st)) { return null; }
            if (GradientSliderWire.Stops(st.GetRawText()) is not { Count: >= 2 } stops) { return null; }
            var type = g.TryGetProperty("type", out var t) && t.ValueKind == System.Text.Json.JsonValueKind.String ? t.GetString()! : "linear";
            var angle = g.TryGetProperty("angle", out var a) && a.TryGetDouble(out var ad) ? ad : 0;
            return new Tile(type, angle, stops);
        }
        catch (System.Text.Json.JsonException) { return null; }
    }

    /// <summary>A linear ramp's start and end on a <paramref name="w"/> x
    /// <paramref name="h"/> tile, in the tile's unit square (y down): angle 0
    /// runs left to right and 90 bottom to top, as the web's CSS `90 - angle`
    /// does. The line runs corner to corner as CSS's does, length
    /// |w cos a| + |h sin a| through the centre (jas, 11-18: a radius-0.5
    /// line was 1/sqrt 2 of the web's at 45 degrees). A tile with no extent is
    /// the unit square's.</summary>
    internal static (double Sx, double Sy, double Ex, double Ey) Ends(double angle, double w, double h)
    {
        if (!(w > 0) || !(h > 0)) { w = 1; h = 1; }
        var r = angle * Math.PI / 180;
        var half = (Math.Abs(w * Math.Cos(r)) + Math.Abs(h * Math.Sin(r))) / 2;
        double dx = Math.Cos(r) * half / w, dy = -Math.Sin(r) * half / h;
        static double Snap(double v) => Math.Abs(v) < 1e-9 ? 0 : v;
        return (Snap(0.5 - dx), Snap(0.5 - dy), Snap(0.5 + dx), Snap(0.5 + dy));
    }
}

/// <summary>
/// The `gradient_slider`'s picture (gradient.yaml `grad_slider`), as the web
/// draws it (`renderer.rs` `render_gradient_slider`): a bar previewing the
/// stops, a circle per stop at its `location`, and a diamond per pair at its
/// `midpoint_to_next`. Its gestures (council 10-21 ⑤, node 3b) cross as raw
/// parameters through <see cref="PanelWire.GestureJson"/>: this class turns a
/// pointer's DIPs into a `location` and a `dy` (<see cref="Point"/>) and
/// nothing more; the slider law is the engine's.
/// </summary>
internal static class GradientSliderWire
{
    /// <summary>One stop: `#rrggbb`, opacity and location in 0..100, and the
    /// midpoint to the next stop in 0..100 (50 when the stop names none).</summary>
    internal readonly record struct Stop(string Color, double Opacity, double Location, double Midpoint);

    /// <summary>`bind.stops` (the plan's JSON text) as stops, or null when it
    /// is not an array of objects that each name a `color` and a `location`, or
    /// when any percentage lies outside 0..100: refused, never clamped, as the
    /// shell refuses every value it was not given (check_shell_interaction_path).</summary>
    internal static IReadOnlyList<Stop>? Stops(string? json)
    {
        if (string.IsNullOrWhiteSpace(json)) { return null; }
        try
        {
            using var doc = System.Text.Json.JsonDocument.Parse(json);
            if (doc.RootElement.ValueKind != System.Text.Json.JsonValueKind.Array) { return null; }
            var stops = new List<Stop>();
            foreach (var s in doc.RootElement.EnumerateArray())
            {
                if (s.ValueKind != System.Text.Json.JsonValueKind.Object) { return null; }
                if (!s.TryGetProperty("color", out var c) || c.ValueKind != System.Text.Json.JsonValueKind.String) { return null; }
                if (!s.TryGetProperty("location", out var l) || !l.TryGetDouble(out var loc)) { return null; }
                double Num(string key, double fallback) =>
                    s.TryGetProperty(key, out var v) && v.TryGetDouble(out var d) ? d : fallback;
                var (opacity, midpoint) = (Num("opacity", 100), Num("midpoint_to_next", 50));
                if (new[] { loc, opacity, midpoint }.Any(p => p < 0 || p > 100)) { return null; }
                stops.Add(new Stop(c.GetString()!, opacity, loc, midpoint));
            }
            return stops;
        }
        catch (System.Text.Json.JsonException) { return null; }
    }

    /// <summary>Where the diamond between `a` and the next stop `b` sits, in 0..100.</summary>
    internal static double MidpointLocation(Stop a, Stop b) => a.Location + (b.Location - a.Location) * a.Midpoint / 100;

    /// <summary>A bound index (`bind.selected_stop_index`, `…midpoint_index`): -1, none, unless an integer.</summary>
    internal static int Index(string? shown) => int.TryParse(shown, out var i) ? i : -1;

    /// <summary>
    /// The slider's geometry in the plan's rect, in DIPs: a stop's radius `R`
    /// (also the inset that keeps an end stop inside), a diamond's side `D`, and
    /// the bar's top, width and height. Null when the rect is too small to hold
    /// a bar, which then draws nothing and takes no gesture. The ONE layout the
    /// drawing and the pointer share, so a press lands where its marker is drawn.
    /// </summary>
    internal readonly record struct Layout(double R, double D, double BarTop, double BarW, double BarH);

    internal static Layout? LayoutOf(double w, double h)
    {
        var (r, d) = (h * 0.2, h * 0.25);
        var barTop = d + 1;
        var (barW, barH) = (w - 2 * r, h - barTop - 2 * r);
        return barW <= 0 || barH <= 0 ? null : new Layout(r, d, barTop, barW, barH);
    }

    /// <summary>Where a `location` (0..100) is drawn along the bar, in DIPs from the surface's left.</summary>
    internal static double At(Layout l, double location) => l.R + l.BarW * location / 100;

    /// <summary>
    /// A point on the surface (DIPs) as a gesture's raw parameters: its
    /// `location` in percent along the bar (the inverse of <see cref="At"/>)
    /// and `dy`, its distance from the bar's centre line. Neither is clamped: a
    /// drag past an end or off the bar is the law's to read (`drag_stop`), and
    /// the shell decides nothing about it.
    /// </summary>
    internal static (double Location, double Dy) Point(Layout l, double x, double y) =>
        ((x - l.R) / l.BarW * 100, y - (l.BarTop + l.BarH / 2));

    /// <summary>
    /// A diamond's press target's width, in DIPs: a slider thumb's, not the
    /// diamond's drawn 6 (desk AED, flask §520: a press 3 DIP right of a
    /// diamond's centre missed it). 18 is WinUI's horizontal slider thumb
    /// width, measured on the box (flask §527: `SliderHorizontalThumbWidth`).
    /// </summary>
    internal const double MidpointTarget = 18;

    /// <summary>
    /// How far the drawn diamond's top corner reaches above the slider's rect:
    /// a <see cref="Layout.D"/>-wide square rotated 45° about its centre at
    /// y = D/2 spans D·√2, so its corner sits D(√2 − 1)/2 above y 0 (flask
    /// §527). The target reaches up with it, so every drawn pixel takes a press.
    /// </summary>
    internal static double DiamondOverhang(Layout l) => l.D * (Math.Sqrt(2) - 1) / 2;

    /// <summary>
    /// The pair whose diamond a press at (x, y) takes, or null. The target is
    /// the band above the bar (y in −<see cref="DiamondOverhang"/>..BarTop, from
    /// the drawn corner down to the bar, so the bar's own rows stay the bar's
    /// `add`), <see cref="MidpointTarget"/> wide and centred on the
    /// diamond; where two targets overlap the nearer diamond takes it, the
    /// lower pair on a tie. Only the shell's hit test: the press it starts
    /// carries the pointer's own location, as a press on the drawn diamond did.
    /// </summary>
    internal static int? MidpointAt(Layout l, IReadOnlyList<Stop> stops, double x, double y)
    {
        if (y < -DiamondOverhang(l) || y >= l.BarTop) { return null; }
        int? best = null;
        var bestDistance = MidpointTarget / 2;
        for (var i = 0; i + 1 < stops.Count; i++)
        {
            var distance = Math.Abs(x - At(l, MidpointLocation(stops[i], stops[i + 1])));
            if (distance < bestDistance || (best is null && distance == bestDistance)) { (best, bestDistance) = (i, distance); }
        }
        return best;
    }

    /// <summary>
    /// jas STATUS-flask 974 (WIDGET_EVENTS.md, the stops kind): the parameters of
    /// the `double_press` a double click sends, or null when it sends none. Only a
    /// STOP answers a double (the engine selects it and runs the slider's
    /// `double_click` behaviors); a midpoint, no held marker, or a stop with no
    /// index sends nothing.
    /// </summary>
    internal static Dictionary<string, object>? DoublePress(string? held, int index) =>
        held == "stop" && index >= 0 ? new Dictionary<string, object> { ["index"] = index } : null;

    /// <summary>A press on a stop: its index, the pointer's timestamp in
    /// microseconds, and where it fell in DIPs.</summary>
    internal readonly record struct Press(int Index, ulong TimeUs, double X, double Y);

    /// <summary>
    /// Whether <paramref name="now"/> is the second press of a double click after
    /// <paramref name="prev"/>: the same stop, no later than the system's
    /// double-click time, and inside its double-click rectangle (half-widths in
    /// DIPs). WinUI raised no `DoubleTapped` on the slider on the box (its marker
    /// press is handled and captured), so the shell decides it from the presses,
    /// by the system's own two numbers.
    /// </summary>
    internal static bool IsDouble(Press? prev, Press now, uint limitMs, double slopX, double slopY) =>
        prev is { } p && p.Index == now.Index && now.TimeUs >= p.TimeUs
        && now.TimeUs - p.TimeUs <= (ulong)limitMs * 1000
        && Math.Abs(now.X - p.X) <= slopX && Math.Abs(now.Y - p.Y) <= slopY;

    /// <summary>
    /// A key on the focused slider in GRADIENT.md's keyboard table's names, from
    /// the `VirtualKey`'s name (`Left`, `Back`, ...); null for a key the table
    /// does not name, which the slider leaves to the window. Mirrors the web's
    /// `slider_key`: Back is Backspace.
    /// </summary>
    internal static string? KeyName(string virtualKey) => virtualKey switch
    {
        "Left" or "Right" or "Home" or "End" or "Delete" => virtualKey,
        "Back" => "Backspace",
        _ => null,
    };
}

/// <summary>
/// jas §642 (#738): the engine's pane state, as a layout reply carries it.
/// Geometry is not in it; the columns are the shell's.
/// </summary>
internal sealed record PaneState(bool Toolbar, bool Canvas, bool Dock, bool CanvasMaximized);

/// <summary>
/// jas §642: which side columns show for a <see cref="PaneState"/>. A pane shows
/// when the engine says so and the canvas is not maximized (a maximized canvas
/// takes the window's whole width). The shell applies this and decides nothing
/// else.
/// </summary>
internal static class PaneRule
{
    internal static (bool Toolbar, bool Dock) Shown(PaneState p) =>
        (p.Toolbar && !p.CanvasMaximized, p.Dock && !p.CanvasMaximized);
}

/// <summary>
/// jas §644/#753: which keys pressed in a focused panel go to the panel door.
/// They are the named keys a panel's `keyboard:` rows bind (the tree's
/// arrows, F2, Enter, Escape, Delete and Backspace) and EVERY command chord
/// (row 119, #934): the door runs a chord a row binds (Ctrl+A, the tree's
/// select-all) and sends one no row binds on to the menubar's route
/// (Ctrl+Z's Undo), so the engine, not the shell, decides who owns it. The
/// plain letters stay on the document's route: they are the canvas's tool
/// letters, which the door refuses (`UnboundPanelKey`). Which ACTION a
/// forwarded key runs is the engine's.
/// </summary>
internal static class PanelKeys
{
    internal static bool Forwards(uint code, bool ctrl) => code switch
    {
        0 => false,
        0xF700 or 0xF701 or 0xF702 or 0xF703 or 0xF705 => true,
        0x0D or 0x1B or 0x7F or 0x08 => true,
        _ => ctrl,
    };

    /// <summary>
    /// jas §644: whether an element's AutomationId names the panel a focused
    /// element sits in, i.e. its `PanelHost` (`*_panel_content`). A dock tab's
    /// own id ends the same way (`{group}_tab_{panel}`, row 284, see
    /// <see cref="DockWire.TabAutomationId"/>) but the tab is not inside its
    /// panel, so it is not a host: a key on a focused tab goes to the document,
    /// as the web's does (flask §1145: Escape there was refused as UnknownPanel).
    /// No panel id carries `_tab_`; a test holds the bundle to that.
    /// </summary>
    internal static bool IsPanelHost(string automationId) =>
        automationId.EndsWith("_panel_content", StringComparison.Ordinal)
        && !automationId.Contains("_tab_", StringComparison.Ordinal);

    /// <summary>
    /// flask §656: the keys routed from a pane's focus BEFORE they bubble: the
    /// arrows, Home and End. A dock column that overflows is a ScrollViewer,
    /// which takes exactly these on their way up to scroll itself, so a row
    /// press that gave the panel the keyboard still lost Up and Down while F2
    /// and Ctrl+A arrived. Every other key bubbles as before.
    /// </summary>
    internal static bool BeforeScroller(uint code) => code is 0xF700 or 0xF701 or 0xF702 or 0xF703 or 0xF729 or 0xF72B;
}

/// <summary>
/// jas §916: one library file an act reply names (the engine owns no file
/// system). <see cref="RelativePath"/> says where it goes under the app's
/// data root, or refuses it.
/// </summary>
internal sealed record LibraryWrite(string Kind, string Slug, string? Manifest)
{
    /// <summary>
    /// The write's path under the data root, `/`-separated: a `brush_library`
    /// at `brushes/&lt;slug&gt;/library.json`, a `swatch_library` at
    /// `swatches/&lt;slug&gt;.json`, a `gradient_library` at
    /// `gradients/&lt;slug&gt;.json`. Null (refused) for any other kind, or a
    /// slug outside `[a-z0-9_]+`, so no slug can name a path outside its folder.
    /// </summary>
    internal static string? RelativePath(string kind, string slug)
    {
        if (slug.Length == 0 || !slug.All(c => c is (>= 'a' and <= 'z') or (>= '0' and <= '9') or '_')) { return null; }
        return kind switch
        {
            "brush_library" => $"brushes/{slug}/library.json",
            "swatch_library" => $"swatches/{slug}.json",
            "gradient_library" => $"gradients/{slug}.json",
            _ => null,
        };
    }
}

/// <summary>
/// SB_PROBE (jas 1006 A): which command kinds the render drain
/// (<c>Canvas.ApplyBatch</c>) re-reads the probe after, and why each other
/// kind does not. A probe is the reading of the document after an ACT: a
/// release, a key, a panel step, a menu item, a dialog event (OK included), a
/// dialog dismiss (a preview is restored), a panel-menu item run, and a panel
/// value synth. Before this table the drain armed only the first four, so a
/// probe read after a dialog's OK described the moment before it.
///
/// ⛔ A CENSUS, NOT A LIST TO REMEMBER: <c>sb_winui_tests</c> reads every
/// <c>case</c> of the drain from <c>Canvas.cs</c> and refuses a kind missing
/// here, and refuses a case that arms the probe when this table says it does
/// not (or the reverse). A new command kind is classified here or the suite
/// is red.
/// </summary>
internal static class ProbeWire
{
    /// <summary>
    /// Whether the drain ends its batch after this command (flask STATUS-flask
    /// 1124): under SB_PROBE, once a command has armed the probe. One probe is
    /// written per drain, after the plan re-read and the repaint, so two acts
    /// in one drain shared one probe: the 11-28 nightly's two nudge keys did,
    /// and `PROBE seq=3` never came. Ending the batch there gives each act its
    /// own re-read, repaint and probe; the rest of the batch runs next. Without
    /// SB_PROBE a batch is never split.
    /// </summary>
    internal static bool EndsBatch(bool probing, bool armed) => probing && armed;

    /// <summary>
    /// Every command kind the drain switches on: <c>true</c> when the drain
    /// re-reads SB_PROBE after it (its own condition aside: a release, an
    /// undeferred key or menu item, a panel-menu RUN rather than a read), and
    /// the reason in either case.
    /// </summary>
    internal static readonly IReadOnlyDictionary<string, (bool Probes, string Why)> Kinds =
        new Dictionary<string, (bool, string)>(StringComparer.Ordinal)
        {
            ["PointerCmd"] = (true, "a release lands a gesture on the document"),
            ["KeyCmd"] = (true, "a shortcut lands on the document as a release does"),
            ["PanelClickCmd"] = (true, "a panel step, run or refused (jas 373)"),
            ["MenuActionCmd"] = (true, "a menu step, unless deferred for the clipboard (jas 389)"),
            ["DialogEventCmd"] = (true, "a dialog event, OK included, can write the document"),
            ["DialogDismissCmd"] = (true, "a dismiss restores a previewed document"),
            ["PanelMenuCmd"] = (true, "a panel-menu item run; a read of the menu moves nothing"),
            ["PanelValueSynthCmd"] = (true, "a synthesised panel value commits as a click does"),
            ["QuitCmd"] = (false, "the shell is ending"),
            ["QuitRequestCmd"] = (false, "asks the UI; moves nothing"),
            ["AttachCmd"] = (false, "the surface, not the document"),
            ["ResizeCmd"] = (false, "the surface, not the document"),
            ["RepaintCmd"] = (false, "a frame, not the document"),
            ["PointerReportCmd"] = (false, "a read for an attached client"),
            ["DialogOpenCmd"] = (false, "opening a dialog writes no document; its events probe"),
            ["LoadCmd"] = (false, "the launch document; the first act's probe reads it"),
            ["SceneCmd"] = (false, "a scene's own steps report their own rows"),
            ["DumpCmd"] = (false, "a read"),
            ["HashCmd"] = (false, "a frame label"),
            ["DpiCmd"] = (false, "the surface's scale"),
            ["UiStallDoneCmd"] = (false, "a timing receipt"),
            ["MenuRefreshCmd"] = (false, "a read of enablement"),
            ["SaveCmd"] = (false, "writes a file, not the document"),
            ["KeepCmd"] = (false, "stores the open drawings and changes none"),
            ["KeyHeldCmd"] = (false, "a tool lent, or a drag's next look; the release probes"),
            ["WheelCmd"] = (false, "the view, not the document"),
            ["SaveRequestCmd"] = (false, "writes a file, not the document"),
            ["OpenCmd"] = (false, "a new document, not an act on one (not yet asked of a probe)"),
            ["PanelOpenCmd"] = (false, "a panel's plan, not the document"),
            ["PaneOpenCmd"] = (false, "a pane's plan, not the document"),
            ["DockOpenCmd"] = (false, "the dock's layout, not the document"),
            ["LayoutOpCmd"] = (false, "the dock's layout, not the document"),
            ["EdgeRectsCmd"] = (false, "a geometry read"),
            ["PanesCmd"] = (false, "the panes, not the document"),
            ["PaneWidthCmd"] = (false, "the dock's layout, not the document"),
            ["DockWidthCmd"] = (false, "the dock's layout, not the document"),
            ["McpAttachCmd"] = (false, "a client attaching"),
            ["McpLineCmd"] = (false, "a client's preview; the client reads by observe, not SB_PROBE"),
            ["McpDecideCmd"] = (false, "a client's accept or reject; the client reads by observe, not SB_PROBE"),
            ["RowDragCmd"] = (true, "rows let go at another place"),
            ["RowMenuCmd"] = (false, "a read of a row's context menu"),
            ["PanelSynthCmd"] = (false, "it hashes at each of its own steps"),
        };

    /// <summary>
    /// Row 275 C2: the PROBE row's <c>dialog=</c> field, which prove_e2e reads for
    /// a script's <c>{"read": "dialog"}</c>. The open dialog's id; <c>none</c> when
    /// none is open, or when no dialog plan was ever read; <c>UNREADABLE</c> when
    /// the newest plan did not parse, which no script can expect.
    /// </summary>
    internal static string DialogField(bool read, DialogReading? reading) =>
        !read ? "none" : reading is null ? "UNREADABLE" : reading.Open ? reading.Id : "none";

    /// <summary>
    /// jas STATUS-flask 1042 item 3: the PROBE row's <c>doc=</c> field and the
    /// document bytes it reads, from <c>jas_document_is_open</c>'s answer and
    /// <c>jas_document_json</c>'s bytes. After the last tab closes the engine
    /// still answers with the closed document, so 0 (closed) is <c>none</c> with
    /// NO bytes, and the probe reads no document; 1 is <c>open</c>; 255 (a null
    /// engine) or any other value is <c>unknown</c> and keeps the bytes, as the
    /// probe read them before it asked.
    /// </summary>
    internal static (string State, string Doc) Doc(byte openRc, string engineDoc) =>
        DocumentWire.OpenOf(openRc) switch
        {
            true => ("open", engineDoc),
            false => ("none", ""),
            null => ("unknown", engineDoc),
        };

    /// <summary>
    /// The PROBE row's <c>doc-sha=</c>: <c>NONE</c> when no document is open,
    /// written as the sha and never hashed (as plan_sha and tab_sha are), so a
    /// closed document cannot pass for a reading; <c>EMPTY</c> for an empty
    /// read of an open one; otherwise the digest of the bytes.
    /// </summary>
    internal static string DocSha(string state, string doc, Func<string, string> sha) =>
        state == "none" ? "NONE" : doc.Length == 0 ? "EMPTY" : sha(doc);
}

/// <summary>
/// Row 284 (jas STATUS-flask 1027): the dock's per-panel identities a driver
/// reaches a panel menu by. A tab is `<group key>_tab_<panel content id>`, so
/// the tab names its group, whose menu button is `<group key>_menu`.
/// </summary>
internal static class DockWire
{
    /// <summary>The AutomationId of a dock tab: its group key and its panel content id.</summary>
    internal static string TabAutomationId(string groupKey, string panelId) => $"{groupKey}_tab_{panelId}";

    /// <summary>
    /// Row 194 (WORKSPACE.md "A Group's Tab Bar"): each tab's width in a row
    /// with <paramref name="available"/> DIPs of room. Tabs that fit keep their
    /// <paramref name="natural"/> widths. When they do not, each LABEL shrinks,
    /// by the web's law (`dock_panel.rs` `tab_style`: flex-shrink 1, min-width
    /// 0, a fixed padding): a tab's <paramref name="fixedPart"/> (padding,
    /// border, margin) never shrinks, and its label (natural less fixed)
    /// shrinks in proportion to its own width, so one overflow is shared by
    /// every label. A label never goes below zero; when even the fixed parts do
    /// not fit, the row keeps them and the bar clips (it never scrolls). An
    /// unbounded room keeps natural widths; an unusable one (NaN, negative) is
    /// no room at all.
    /// </summary>
    internal static double[] TabWidths(IReadOnlyList<double> natural, IReadOnlyList<double> fixedPart, double available)
    {
        var n = natural.Count;
        var widths = natural.ToArray();
        if (n == 0 || double.IsPositiveInfinity(available)) { return widths; }
        var room = double.IsNaN(available) || available < 0 ? 0 : available;
        var total = widths.Sum();
        if (total <= room) { return widths; }
        var fixeds = new double[n];
        var labels = new double[n];
        for (var i = 0; i < n; i++)
        {
            // An `if`, not a clamp call: the shell bans those as whole
            // identifiers (check_shell_interaction_path.py, F-6).
            var fixedHere = i < fixedPart.Count ? fixedPart[i] : 0;
            if (fixedHere < 0) { fixedHere = 0; }
            fixeds[i] = Math.Min(fixedHere, widths[i]);
            labels[i] = widths[i] - fixeds[i];
        }
        var overflow = total - room;
        var shrinkable = labels.Sum();
        for (var i = 0; i < n; i++)
        {
            widths[i] = overflow >= shrinkable || shrinkable <= 0
                ? fixeds[i]
                : widths[i] - overflow * labels[i] / shrinkable;
        }
        return widths;
    }

    /// <summary>
    /// The width a pane's published snapshot names, so its view draws the plan at
    /// the width it was planned at: an edge group's (Q-flask-2) and, since row
    /// 312 made the right dock resizable, a right-dock group's (`dock{i}`). Zero
    /// (the view keeps its own width) for any other pane. Measured on Windows: a
    /// right-dock group widened to 500 drew its 491 plan in a 228-wide host.
    /// </summary>
    internal static long SnapshotWidth(string key, long availW) =>
        key.StartsWith("edge", StringComparison.Ordinal) || key.StartsWith("dock", StringComparison.Ordinal) ? availW : 0;

    /// <summary>
    /// Row 313 (jas STATUS-flask 1083): the width a pane is planned at when it
    /// opens. A key's own remembered width wins (an edge group's, a widened
    /// group's). A right-dock key (`dock{i}`) with none, a group that has just
    /// entered the dock (a redock after a tear-out), takes the right dock's
    /// current plan width, not the width the dock opened with. Any other key (a
    /// floating group) keeps the width it was asked at, as before.
    /// </summary>
    internal static long OpenWidth(string key, long? own, long rightDock, long asked) =>
        own ?? (key.StartsWith("dock", StringComparison.Ordinal) ? rightDock : asked);

    /// <summary>The pane padding on each side of a dock's plan (DIPs): MainWindow's PanePad.</summary>
    internal const double PanePad = 4;

    /// <summary>
    /// Row 312's splitter: the width a right-edge dock ASKS for while its left
    /// edge is dragged from <paramref name="startX"/> to <paramref name="x"/>
    /// (DIPs): it widens as the pointer moves left, by the pointer's travel. The
    /// engine clamps the ask (`resize_pane`, 150-500) and the shell draws the
    /// engine's answer, never this number.
    /// </summary>
    internal static double DockWidthForDrag(double startWidth, double startX, double x) => startWidth + (startX - x);

    /// <summary>
    /// The width a dock's panels are planned at, for a drawn dock
    /// <paramref name="dockWidth"/> DIPs wide: less the two pane pads and the
    /// column's <paramref name="border"/> (PaneHost's BorderThickness.Left, read
    /// from the XAML, never restated here). The inverse of MainWindow's
    /// `PaneHost.Width`, so today's 237 with its 1-DIP border is 228.
    /// </summary>
    internal static double PaneAvailFor(double dockWidth, double border) => dockWidth - 2 * PanePad - border;
}

/// <summary>
/// Row 284 (jas STATUS-flask 1027 item 2): `SB_PANEL_SEED`, a script's `app_state`
/// for the launch's document, read in its RULED form only:
/// `{"panels": {<content id>: {<key>: <value>}}}`, which Rust's replay and the
/// Mac's ScriptPanelSeeds apply. Any other shape is refused by name, never
/// dropped. Whether a key is declared is the engine's to answer, at the door
/// (`jas_script_seed_panel`), which refuses an undeclared key by name.
/// </summary>
internal static class SeedWire
{
    /// <summary>
    /// The knob's seeds in order, each `(panel, key, value as written)`, or the
    /// refusal. Unset or empty is no seed and no refusal.
    /// </summary>
    internal static (IReadOnlyList<(string Panel, string Key, string ValueJson)> Seeds, string? Refusal) Seeds(string? knob)
    {
        var seeds = new List<(string, string, string)>();
        if (string.IsNullOrEmpty(knob)) { return (seeds, null); }
        // The knob crosses into session 1 on a scheduled task's command line,
        // which strips a JSON's double quotes, so a driver sends `b64:<base64>`.
        if (knob.StartsWith("b64:", StringComparison.Ordinal))
        {
            try { knob = System.Text.Encoding.UTF8.GetString(Convert.FromBase64String(knob[4..])); }
            catch (FormatException) { return (seeds, "SB_PANEL_SEED's b64: payload does not decode"); }
        }
        try
        {
            using var doc = System.Text.Json.JsonDocument.Parse(knob);
            if (doc.RootElement.ValueKind != System.Text.Json.JsonValueKind.Object) { return (seeds, "SB_PANEL_SEED is not an object"); }
            foreach (var top in doc.RootElement.EnumerateObject())
            {
                if (top.Name != "panels")
                {
                    return (seeds, $"app_state.{top.Name} is not a ruled form: seed a panel's declared state as app_state.panels.<content id>.<key>");
                }
                if (top.Value.ValueKind != System.Text.Json.JsonValueKind.Object) { return (seeds, "app_state.panels is not an object"); }
                foreach (var panel in top.Value.EnumerateObject())
                {
                    if (panel.Value.ValueKind != System.Text.Json.JsonValueKind.Object) { return (seeds, $"app_state.panels.{panel.Name} is not an object"); }
                    foreach (var key in panel.Value.EnumerateObject()) { seeds.Add((panel.Name, key.Name, key.Value.GetRawText())); }
                }
            }
            return (seeds, null);
        }
        catch (System.Text.Json.JsonException)
        {
            return (new List<(string, string, string)>(), "SB_PANEL_SEED does not parse as JSON");
        }
    }

    /// <summary>The seed door's envelope: `{"panel", "key", "value"}`, the value's JSON as written.</summary>
    internal static string Envelope(string panel, string key, string valueJson) =>
        "{\"panel\":" + System.Text.Json.JsonSerializer.Serialize(panel) + ",\"key\":" + System.Text.Json.JsonSerializer.Serialize(key) + ",\"value\":" + valueJson + "}";
}

/// <summary>
/// jas STATUS-flask 1031: the engine's answer to "is a document open?"
/// (`jas_document_is_open`). The shell asks after a menu act, because an act
/// can open one (File &gt; New after the last tab closed), so the no-document
/// cover follows the engine and never a guess from a changed document.
/// </summary>
internal static class DocumentWire
{
    /// <summary>1 is open, 0 is closed; 255 (a null engine) or any other value is unknown (null).</summary>
    internal static bool? OpenOf(byte rc) => rc switch { 1 => true, 0 => false, _ => null };
}
