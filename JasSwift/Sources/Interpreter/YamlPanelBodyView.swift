/// SwiftUI view that renders a panel body from its YAML content spec.
///
/// Maps YAML element types to SwiftUI views: container → VStack/HStack,
/// text → Text, slider → Slider, color_swatch → colored Rectangle, etc.

import SwiftUI
import AppKit

struct PickerEntry: Identifiable {
    let id: Int
    let val: String
    let displayLabel: String
    /// A divider between groups (SCHEMA.md `options`): drawn as a rule,
    /// never a pickable value.
    var isDivider: Bool = false
    /// Shown grey; the commit parse takes it no more than a divider.
    var disabled: Bool = false
}

/// A menu with a choice that is shown grey and cannot be picked. SwiftUI's
/// `Picker` has no such choice on the Mac (`selectionDisabled` is for the rows
/// of a list), so AppKit's own button draws it.
struct PopUpWithGreyChoices: NSViewRepresentable {
    let entries: [PickerEntry]
    let current: String
    let small: Bool
    let pick: (String) -> Void

    func makeCoordinator() -> Target { Target() }

    func makeNSView(context: Context) -> NSPopUpButton {
        let button = NSPopUpButton(frame: .zero, pullsDown: false)
        button.target = context.coordinator
        button.action = #selector(Target.picked(_:))
        return button
    }

    func updateNSView(_ button: NSPopUpButton, context: Context) {
        context.coordinator.owner = self
        fill(button)
        button.isEnabled = context.environment.isEnabled
    }

    /// The choices, the grey ones not to be picked, and the current one shown.
    func fill(_ button: NSPopUpButton) {
        button.controlSize = small ? .small : .regular
        button.font = .systemFont(ofSize: NSFont.systemFontSize(for: button.controlSize))
        let menu = NSMenu()
        menu.autoenablesItems = false
        for e in entries {
            if e.isDivider { menu.addItem(.separator()); continue }
            let item = NSMenuItem(title: e.displayLabel, action: nil, keyEquivalent: "")
            item.representedObject = e.val
            item.isEnabled = !e.disabled
            menu.addItem(item)
        }
        button.autoenablesItems = false
        button.menu = menu
        show(button)
    }

    private func show(_ button: NSPopUpButton) {
        button.select(button.itemArray.first { $0.representedObject as? String == current })
    }

    final class Target: NSObject {
        var owner: PopUpWithGreyChoices?
        /// The button shows the stored choice; a pick that is taken is stored
        /// and drawn again from there.
        @objc func picked(_ button: NSPopUpButton) {
            guard let owner, let val = button.selectedItem?.representedObject as? String else { return }
            owner.show(button)
            owner.pick(val)
        }
    }
}

/// A literal `options` list as picker entries, read by
/// `WidgetEvent.optionRows` (a bare item is an option, a bare `separator` is
/// a divider). `val` is the text the commit parse matches.
func pickerEntries(_ options: Any?) -> [PickerEntry] {
    (WidgetEvent.optionRows(options) ?? []).enumerated().map { i, row in
        row.isDivider
            ? PickerEntry(id: i, val: "", displayLabel: "", isDivider: true)
            : PickerEntry(id: i, val: row.value.map { WidgetEvent.optionText($0) } ?? "",
                          displayLabel: row.label, disabled: row.disabled)
    }
}

/// Does a NULL from this colour bind mean "explicitly no paint", or "no such
/// entry"?
///
/// The value cannot tell them apart, and they must render differently:
/// `state.fill_color` is null because the user set the attribute to None (draw
/// the red-diagonal indicator), while `active_document.recent_colors.3` is null because
/// that slot has never been filled (draw a hollow placeholder). So decide from
/// the bind's own DECLARATION instead: a global `state.<key>` read whose
/// `workspace/state.yaml` schema entry is a NULLABLE COLOUR carries the "none"
/// meaning; every other bind keeps the placeholder.
///
/// Mirrors Rust's `null_color_means_none` (jas_dioxus interpreter/renderer.rs)
/// key-for-key, reading the same schema table.
func nullColorMeansNone(_ bindExpr: String) -> Bool {
    let key = bindExpr.hasPrefix("state.")
        ? String(bindExpr.dropFirst("state.".count))
        : bindExpr
    guard let entry = getSchemaEntry(key) else { return false }
    return entry.nullable && entry.fieldType == .color
}

/// Lower-right corner triangle marking a toolbar slot that carries
/// long-press ``alternates`` (so the user knows a long-press reveals more
/// tools). Mirrors jas_dioxus ``render_icon_button``'s 5x5 SVG
/// `M 5 5 L 0 5 L 5 0 Z` — a right triangle filling the lower-right half of
/// the box, filled with the theme text color (Rust's `var(--jas-text)`).
private struct FlyoutAlternatesTriangle: Shape {
    func path(in rect: CGRect) -> SwiftUI.Path {
        var p = SwiftUI.Path()
        p.move(to: CGPoint(x: rect.maxX, y: rect.maxY))   // bottom-right
        p.addLine(to: CGPoint(x: rect.minX, y: rect.maxY)) // bottom-left
        p.addLine(to: CGPoint(x: rect.maxX, y: rect.minY)) // top-right
        p.closeSubpath()
        return p
    }
}

/// Resolve an icon_button glyph size (points) from its ``style`` map,
/// the eval ``context``, and an optional flyout-scoped default.
///
/// Three scopes, matching the OCaml app:
///   * TOOLBAR slots set ``style.size: "{{theme.sizes.tool_button}}"``;
///     the ``{{...}}`` template resolves through ``context`` to the
///     literal theme size (32). A bare numeric / "px"-suffixed string
///     also resolves here (panel dialogs that hard-code a size).
///   * FLYOUT (tool-alternates) items declare NO size; with
///     ``flyoutDefault == 28`` (set only by the non-modal dialog body)
///     they render at 28 — OCaml's ``nonmodal_icon_size := Some 28``.
///   * PANEL icon_buttons declare no size and get no flyout default, so
///     they fall through to the 20pt panel default — UNCHANGED.
///
/// An explicit ``style.size`` always wins over ``flyoutDefault``, so
/// hard-coded sizes (and any future ``size:`` added to shared YAML)
/// stay authoritative.
func resolveIconButtonSize(
    style: [String: Any], context: [String: Any], flyoutDefault: CGFloat?
) -> CGFloat {
    if let raw = style["size"] {
        if let n = jsonNumber(raw) { return CGFloat(n) }
        if let s = raw as? String {
            // ``{{theme.sizes.tool_button}}`` and friends: resolve the
            // template against the eval context (the toolbar context
            // carries ``theme.sizes``), then parse the numeric result.
            let resolved = s.contains("{{") ? evaluateText(s, context: context) : s
            if let n = Double(
                resolved.trimmingCharacters(in: CharacterSet(charactersIn: "px "))) {
                return CGFloat(n)
            }
        }
    }
    return flyoutDefault ?? 20
}

/// Where a click hands a menu its action asked the HOST for (`open_menu`,
/// ``StateStore/pendingMenu``, STATUS-jas row 8). The dock installs it with
/// its layout and model; it is nil outside a dock, where nothing pops up.
/// It is handed the requesting widget's own view when the widget carries one
/// (``WidgetEvent/clickRequestsMenu(_:actions:)``, row 282), so the menu
/// drops below the widget however it was pressed.
private struct MenuRequestKey: EnvironmentKey {
    static let defaultValue: ((String, NSView?) -> Void)? = nil
}

extension EnvironmentValues {
    var onMenuRequest: ((String, NSView?) -> Void)? {
        get { self[MenuRequestKey.self] }
        set { self[MenuRequestKey.self] = newValue }
    }
}

/// Row 648: the width of the place that the shared plan gave a widget
/// (`pathBLayer`); nil in a panel or dialog that SwiftUI lays out.
private struct PlannedWidthKey: EnvironmentKey {
    static let defaultValue: CGFloat? = nil
}

extension EnvironmentValues {
    var plannedWidth: CGFloat? {
        get { self[PlannedWidthKey.self] }
        set { self[PlannedWidthKey.self] = newValue }
    }
}

/// Row 648: a text field's border and type. The system's rounded border takes 12
/// points of a field's width, which a place of 35 (a dash) or 45 (an indent)
/// has not got: the value is drawn past the edge and reads as cut or blank. A
/// field in so narrow a place has the combo's thin border, and smaller type.
private struct PanelFieldLook: ViewModifier {
    @Environment(\.plannedWidth) private var plannedWidth

    @ViewBuilder
    func body(content: Content) -> some View {
        if let w = plannedWidth, w < 60 {
            content
                .textFieldStyle(.plain)
                .font(.system(size: 11))
                .padding(.horizontal, 2)
                .padding(.vertical, 3)
                .overlay(RoundedRectangle(cornerRadius: 3)
                    .stroke(SwiftUI.Color(white: 0.33), lineWidth: 1))
        } else {
            content.textFieldStyle(.roundedBorder)
        }
    }
}

/// Renders a YAML element tree as a SwiftUI view.
struct YamlElementView: View {
    @Environment(\.onMenuRequest) private var onMenuRequest
    @Environment(\.plannedWidth) private var plannedWidth
    let element: [String: Any]
    let context: [String: Any]
    var model: Model?
    /// ID of the enclosing panel — widget write-backs (onChange) route
    /// through `model.stateStore.setPanel(panelId, key, value)` when
    /// non-nil. `nil` in dialog / non-panel contexts; writes fall back
    /// to the legacy no-op for now.
    var panelId: String? = nil
    /// Called for widget-level ``action:`` dispatches (button / icon
    /// button clicks with an ``action:`` key rather than a
    /// ``behavior: [{event: click, effects: ...}]`` block). Receives
    /// the action name and the resolved param dict (param expressions
    /// already evaluated against ``context``).
    /// YAML dialogs set this to a closure that special-cases
    /// ``dismiss_dialog`` and otherwise routes through
    /// ``LayersPanel.dispatchYamlAction``. Nil elsewhere (panel
    /// content has no widget-level ``action:`` today).
    var onWidgetAction: ((String, [String: Any]) -> Void)? = nil
    /// Active theme, threaded for ``icon_button`` SVG rendering
    /// (``WorkspaceIcon`` tints ``currentColor`` with ``theme.text``).
    /// Nil call sites (e.g. early init) fall back to the text-stub
    /// rendering of ``icon_button``.
    var theme: Theme? = nil
    /// Flyout-scoped default icon size, in points. Set to 28 only by the
    /// non-modal tool-alternates flyout (``YamlDialogView.dialogBody``
    /// when ``!isModal``); nil everywhere else, so panel icon_buttons
    /// keep their 20pt default. Mirrors OCaml's
    /// ``Yaml_panel_view.nonmodal_icon_size := Some 28`` scoped around
    /// the non-modal dialog render. Propagated to child
    /// ``YamlElementView``s so nested flyout items inherit it.
    var flyoutIconDefault: CGFloat? = nil
    /// Set by YAML dialogs to receive widget write-backs whose
    /// ``bind.value`` / ``bind.checked`` expression starts with
    /// ``dialog.``. Without it, dialog widgets are read-only — typing
    /// into a number_input bound to ``dialog.bleed_top`` would resolve
    /// to a no-op and the rendered value would snap back to whatever
    /// the dialog state held when the field rendered. Mirrors the Rust
    /// dialog-signal write path (``dialog_signal.set(Some(ds))``).
    var onDialogWrite: ((String, Any?) -> Void)? = nil
    /// Called after dispatchYamlAction when a widget effect opens
    /// a dialog in the store; the closure is responsible for
    /// surfacing the dialog as a SwiftUI modal (DockPanelView
    /// supplies a closure that bridges to its yamlDialogState
    /// binding). Mirrors the menu-dispatch dialog bridge.
    ///
    /// The optional ``CGPoint`` is the popover anchor in window
    /// `.global` coords, supplied only by the toolbar long-press path
    /// (the press location captured at mouse_down). All other open
    /// paths pass nil → the bridge stamps no anchor → the overlay
    /// centers the dialog (matching Rust's anchor:None branch).
    var onStoreDialogOpened: ((CGPoint?) -> Void)? = nil
    /// Called after the click chain closes the dialog in the store
    /// (e.g. the color picker's OK / Cancel buttons). The closure
    /// owner clears its SwiftUI dialogState binding so the modal
    /// overlay dismisses too.
    var onStoreDialogClosed: (() -> Void)? = nil
    /// Double-clicking a TOOLBAR tool button opens the ACTIVE tool's
    /// options. Set only by the bundle toolbar pane; the closure reads
    /// ``state.active_tool``, looks the entry up in the bundle ``tools``
    /// map, and dispatches its options (panel / action / dialog). Nil
    /// everywhere else, so panel / dialog icon_buttons get no dblclick.
    /// The gesture is attached only on elements for which
    /// ``isToolButtonElement`` is true, so even inside the toolbar grid
    /// only the tool slots respond. Propagated through grid / container /
    /// repeat so the grid's icon_button children inherit it.
    var onToolOptionsRequest: (() -> Void)? = nil

    /// GUIEYES Swift lane: expose every YAML widget's `id` to the Accessibility
    /// API, so an out-of-process probe can ask "where is `lp_filter_button`, and
    /// is it checked?" without a screenshot.
    ///
    /// GUI_EYES.md §"Swift lane — partial, and the blocker" names this as THE
    /// unblock: *"one line per widget site ... after which the already-granted
    /// Accessibility API gives Swift the same id-addressed reflection CDP gives
    /// Rust."* It also records why it was not done then — *"that file is owned
    /// by a parallel wave, so it is deliberately untouched here"* — a
    /// precondition that expired when that wave landed.
    ///
    /// ATTACHED AT THE ONE SEAM, not at the twenty `render*` arms the note
    /// suggested. Every widget kind passes through this `body`, so a kind added
    /// tomorrow is addressable without anyone remembering to tag it. Tagging
    /// per-arm is the dispatch-ledger shape this repository keeps paying for.
    ///
    /// Anonymous widgets get `""`, which is the default anyway — the id is the
    /// YAML's own, so it is exactly the name a scenario file would use.
    var body: some View {
        // Row 316 (309d): a container's label, decided by its TYPE as the
        // web's dispatch decides (`render_container`), never by whether it
        // has children: a Path B chrome entry is a container stripped of them.
        let axLabel = Self.containerAxLabel(element, context)
        if element["children"] != nil {
            // A container is its own accessibility element CONTAINING its
            // children, so each child keeps its own identifier. Without this
            // the container's identifier spread down onto every descendant on
            // the flex path: in the Color panel all 32 elements read
            // `cp_content` and `cp_hex` could not be found (level-2 script
            // `color.hex`, docs/TESTING.md section 6).
            // Row 302 slice 2: the identifier the engine's plan carries (a
            // row's own template resolved, any other withheld), never a raw
            // template shared by every row.
            // Row 316 (309d): and its label, from its summary by the same
            // rule (`yamlAxLabel`), the twin of the web's named group and the
            // Windows hit surface's Name; none when it gives none.
            bodyContent
                .accessibilityElement(children: .contain)
                .accessibilityIdentifier(yamlAxIdentifier(element, context))
                .modifier(YamlAxLabelModifier(label: axLabel))
                .fifoTarget(yamlAxIdentifier(element, context))
        } else if axLabel != nil {
            // Row 316 (309d): a labelled container with no children is a Path
            // B chrome entry (`chromeBoxNode`): the row's own element,
            // named by its summary, the twin of the Windows hit surface.
            bodyContent
                .accessibilityElement(children: .ignore)
                .accessibilityIdentifier(yamlAxIdentifier(element, context))
                .modifier(YamlAxLabelModifier(label: axLabel))
                .fifoTarget(yamlAxIdentifier(element, context))
        } else if Self.hidesStrippedChrome(element, context) {
            // Row 339: an unlabelled, unidentified Path B chrome entry is not
            // an accessibility element (`hidesStrippedChrome`).
            bodyContent
                .accessibilityHidden(true)
        } else if let groupLabel = Self.leafGroupAxLabel(element, context) {
            // Row 318: a group leaf (radio_group, icon_button_group, the
            // reference point) is a NAMED GROUP containing its options, as a
            // container is, so each option keeps its own name; a bare label
            // here would spread the group's summary onto every option.
            bodyContent
                .accessibilityElement(children: .contain)
                .accessibilityIdentifier(yamlAxIdentifier(element, context))
                .modifier(YamlAxLabelModifier(label: groupLabel))
                .fifoTarget(yamlAxIdentifier(element, context))
        } else {
            // Row 318: any other leaf is named by its summary when its kind
            // takes one (`leafAxLabel`, the fixture's table), the twin of the
            // Windows `LeafName` and the web's `aria-label`; none leaves it as
            // it was (a labelled checkbox reads its label).
            bodyContent
                .accessibilityIdentifier(yamlAxIdentifier(element, context))
                .modifier(YamlAxLabelModifier(label: leafAxLabel(element, context)))
                .fifoTarget(yamlAxIdentifier(element, context))
        }
    }

    /// Row 318: the group leaf kinds, which contain their options.
    static let leafGroupKinds: Set<String> = ["radio_group", "icon_button_group", "reference_point_widget"]

    /// Row 318: a group leaf's label (`leafAxLabel`), or none for any other
    /// element or a group whose summary gives none.
    static func leafGroupAxLabel(_ el: [String: Any], _ context: [String: Any]) -> String? {
        guard leafGroupKinds.contains(el["type"] as? String ?? "") else { return nil }
        return leafAxLabel(el, context)
    }

    /// Row 316 (309d): the element types the web renders as a container
    /// (`render_el_settled`'s `"container" | "row" | "col"` arm), whose
    /// summary is their accessible label.
    static func isContainerType(_ el: [String: Any]) -> Bool {
        ["container", "row", "col"].contains(el["type"] as? String ?? "")
    }

    /// Row 316 (309d): whether a container's content scrolls, by its declared
    /// `style` (`overflow`, `overflow_x` or `overflow_y` of `auto` or
    /// `scroll`). Twin of Rust `container_scrolls` (renderer.rs).
    static func containerScrolls(_ el: [String: Any]) -> Bool {
        let style = el["style"] as? [String: Any] ?? [:]
        return ["overflow", "overflow_x", "overflow_y"].contains {
            ["auto", "scroll"].contains(style[$0] as? String ?? "")
        }
    }

    /// Row 316 (309d): a container's accessible label, the twin of Rust
    /// `container_ax`'s: `yamlAxLabel` for a container that does not scroll,
    /// none for a leaf or a scrolling container. A label on a scrolling
    /// container hides its whole subtree from the accessibility tree (measured
    /// on a slot 11-28: `bp_brush_tiles` read as a leaf, its 9 tiles gone).
    static func containerAxLabel(_ el: [String: Any], _ context: [String: Any]) -> String? {
        guard isContainerType(el), !containerScrolls(el) else { return nil }
        return yamlAxLabel(el, context)
    }

    /// Row 339: the key `markedAsChrome` sets on the chrome copy of a node.
    static let chromeMarkKey = "_path_b_chrome"

    /// The chrome copy of a node (Path B, via `chromeBoxNode`): its content
    /// keys (`children`, `do`, `foreach`) removed, so the single-node renderer
    /// draws only the container's own border and background, and MARKED, so
    /// `hidesStrippedChrome` knows it by construction. An absent `children`
    /// key is not evidence: a `foreach` container has none either, and the
    /// first version of row 339 hid Swatches' 164 and Brushes' 9 named tiles
    /// that way (caught by the census diff, never pushed).
    static func markedAsChrome(_ node: [String: Any]) -> [String: Any] {
        var cn = node
        cn.removeValue(forKey: "children")
        cn.removeValue(forKey: "do")
        cn.removeValue(forKey: "foreach")
        cn[chromeMarkKey] = true
        return cn
    }

    /// Row 341: the chrome copy of a node AT ITS PLAN SIZE, for the Path B
    /// ForEach: `markedAsChrome`, with the plan's `w` x `h` written into its
    /// style. A container paints its background on its own content, and a
    /// chrome copy is childless, so with no numeric width its highlight drew 0
    /// wide inside the box's frame (slot `ax333`: Artboards' chrome at
    /// (1286.5, 1227, 0, 24)). `containerNumericDim` frames a numeric width
    /// BEFORE the background, so the highlight now fills the box, as the web's
    /// sized box does. LIMIT: a chrome node with a `border` and numeric
    /// `padding` would still draw its border outside the box (padding is
    /// applied outside the frame); no Path B panel has one (the three
    /// chrome-able nodes are the Artboards, Concepts and Symbols row highlights).
    static func chromeBoxNode(_ node: [String: Any], w: Int, h: Int) -> [String: Any] {
        var cn = markedAsChrome(node)
        var style = cn["style"] as? [String: Any] ?? [:]
        style["width"] = w
        style["height"] = h
        cn["style"] = style
        return cn
    }

    /// Row 339: whether this node is an UNLABELLED Path B chrome entry: a
    /// container's chrome copy (`markedAsChrome`, e.g. a `foreach` row's hit
    /// surface) that has no summary and no identifier. Such a node reached
    /// VoiceOver as a childless, unnamed AXUnknown under the panel root
    /// (Concepts' 4 rows, row 333's census), a stop with nothing in it. It is
    /// hidden; the row's own content names what is read, as on the web, where
    /// the same row is a container with its children and Chrome ignores an
    /// unnamed one. A labelled node is the row's element (the branch before
    /// this one) and an identified one is a driver's target, so neither is
    /// hidden.
    static func hidesStrippedChrome(_ el: [String: Any], _ context: [String: Any]) -> Bool {
        jsonBool(el[chromeMarkKey]) == true && containerAxLabel(el, context) == nil
            && yamlAxIdentifier(el, context).isEmpty
    }

    /// Row 316 (309d): a container's accessible label when `yamlAxLabel` gives
    /// one; with none, the container is left as it was, so VoiceOver reads it
    /// as it did before.
    struct YamlAxLabelModifier: ViewModifier {
        let label: String?
        @ViewBuilder func body(content: Content) -> some View {
            if let label { content.accessibilityLabel(SwiftUI.Text(label)) } else { content }
        }
    }

    /// Whether this node renders by expanding its `foreach` + `do`.
    ///
    /// NOT a `tree_view`: the Mac's Layers tree is `TreeViewContent`, which
    /// builds its rows from the live document and carries the tree's own law
    /// (the row context menu, the right-click that selects its row, the Delete
    /// orphan gate, keyboard rows, drag-and-drop). `lp_tree` gained `foreach` +
    /// `do` on 10-27 (567b4031) for the PLAN a native shell expands, and this
    /// branch, which runs before the type dispatch, then took it first, so
    /// none of that ran on the live Mac panel (row 117 (Mac), measured 11-22).
    /// The web's twin is `expands_as_foreach` (renderer.rs, #923).
    static func expandsAsForeach(_ el: [String: Any]) -> Bool {
        el["foreach"] != nil && el["do"] != nil && el["type"] as? String != "tree_view"
    }

    @ViewBuilder
    private var bodyContent: some View {
        // Check bind.visible — if the expression evaluates to false, hide the element.
        if !isVisible() {
            EmptyView()
        } else if Self.expandsAsForeach(element) {
            // Repeat directive: expand template for each item in source list.
            renderRepeat()
        } else if let tmpl = element["_template"] as? String,
                  tmpl == "fill_stroke_widget" {
            // Substitute the native FillStrokeWidget for the YAML
            // expansion so the Color panel and the toolbar render
            // the same geometry (overlapping squares + L-bend swap
            // arrow). When there's no open document, fall back to a
            // throwaway model with default white-fill / black-stroke
            // so the panel visualization stays consistent. Edits
            // disappear with the throwaway, which is fine — there's
            // no document to commit them to anyway.
            //
            // Double-click opens the color picker dialog for the
            // clicked attribute (fill or stroke), matching the YAML
            // template's `action: open_color_picker` behaviour.
            // Without this, the bypass shipped an empty closure and
            // double-click was a silent no-op.
            //
            // Row 648: the squares alone; the three mode buttons below them are
            // the template's own, drawn and pressed as any button is.
            VStack(alignment: .leading, spacing: 2) {
              FillStrokeWidget(
                model: model ?? Model(),
                onDoubleClick: { [weak storeRef = model?.stateStore] forFill in
                    guard let m = model, let store = storeRef else { return }
                    let ws = WorkspaceData.load()
                    let actions = ws?.data["actions"] as? [String: Any]
                    dispatchYamlAction(
                        "open_color_picker",
                        params: ["target": forFill ? "fill" : "stroke"],
                        actions: actions,
                        ctx: colorPickerSeedContext(context, model: m),
                        store: store, model: m
                    )
                }
              )
              if let modes = Self.modeButtons(element) {
                YamlElementView(
                    element: modes, context: context, model: model,
                    panelId: panelId, onWidgetAction: onWidgetAction,
                    theme: theme, flyoutIconDefault: flyoutIconDefault,
                    onDialogWrite: onDialogWrite,
                    onStoreDialogOpened: onStoreDialogOpened,
                    onStoreDialogClosed: onStoreDialogClosed,
                    onToolOptionsRequest: onToolOptionsRequest
                )
              }
            }
        } else {
            let etype = element["type"] as? String ?? "placeholder"
            // Row 332: ONE rule for every decoration kind, read from the
            // fixture's `decoration` column (`decorationKinds`): drawn for the
            // eye only, so hidden from VoiceOver with all it draws. The control
            // beside it carries the name. Before this, `renderIcon` hid its own
            // icon (row 331) and a separator reached the tree as an unnamed
            // AXUnknown (Character's two, 220 x 1).
            if decorationKinds.contains(etype) {
                renderLeaf(etype).accessibilityHidden(true)
            } else {
                renderLeaf(etype)
            }
        }
    }

    /// The `fill_stroke_widget` template's row of mode buttons (Color, Gradient,
    /// None), or nil when the template has none.
    static func modeButtons(_ template: [String: Any]) -> [String: Any]? {
        (template["children"] as? [[String: Any]])?
            .first { ($0["id"] as? String)?.hasSuffix("mode_btns") ?? false }
    }

    /// The leaf and container dispatch: the view for an element of kind
    /// `etype`. `bodyContent` decides visibility, `foreach` and decoration
    /// before it.
    @ViewBuilder
    private func renderLeaf(_ etype: String) -> some View {
        switch etype {
        case "container", "row", "col":
            renderContainer()
        case "grid":
            renderGrid()
        case "text":
            renderText()
        case "button":
            renderButton().background(menuAnchorBackground)
        case "icon_button":
            renderIconButton().background(menuAnchorBackground)
        case "slider":
            renderSlider()
        case "number_input":
            renderNumberInput()
        case "text_input":
            renderTextInput()
        case "length_input":
            renderLengthInput()
        case "select":
            renderSelect()
        case "icon_select":
            renderIconSelect()
        case "toggle", "checkbox":
            renderToggle()
        case "combo_box":
            renderComboBox()
        case "color_swatch":
            renderColorSwatch()
        case "color_bar":
            renderColorBar()
        case "radio_group":
            renderRadioGroup()
        case "radio":
            renderRadio()
        case "color_gradient":
            renderColorGradient()
        case "color_hue_bar":
            renderColorHueBar()
        case "gradient_tile":
            renderGradientTile()
        case "gradient_slider":
            renderGradientSlider()
        case "separator":
            renderSeparator()
        case "spacer":
            renderSpacer()
        case "disclosure":
            renderDisclosure()
        case "panel":
            renderPanel()
        case "tree_view":
            renderTreeView()
        case "element_preview":
            renderElementPreview()
        case "brush_preview":
            renderBrushPreview()
        case "tabs":
            renderTabs()
        case "page_preview":
            if let model {
                let target = writeBackTarget((element["bind"] as? [String: Any])?["value"] as? String)
                PagePreviewView(model: model, element: element, context: context) { n in
                    if let target { commitWidgetWrite(target: target, value: n) }
                }
            }
        case "icon":
            renderIcon()
        // The Layers element-type filter is `lp_filter_button`, a YAML
        // `dropdown` that `renderDropdown` draws from its declared `items`
        // and whose picks take the declared routes (council Q3.2, commit
        // 53340b690). `renderTreeView` draws no search field or filter of
        // its own, so each control appears once, as in jas_dioxus.
        //
        // TWO EARLIER VERSIONS OF THIS COMMENT WERE WRONG, and how is
        // worth keeping. The first said the filter "needs native state and
        // tree filtering", a clause copied from an exemption row; the port
        // had both, and a seat set out to build what already shipped. The
        // second described a duplicate native pair beside an inert YAML
        // placeholder, and outlived its own fix by four months. A comment
        // that describes a gap has no test, so it goes stale on the day
        // the gap closes. Consensus among copies is not evidence.
        case "dropdown":
            renderDropdown()
        case "icon_button_group":
            renderIconButtonGroup()
        case "reference_point_widget":
            renderReferencePointWidget()
        default:
            renderPlaceholder()
        }
    }

    /// Evaluate bind.visible expression. Returns true if no binding or if expression is truthy.
    private func isVisible() -> Bool {
        guard let bind = element["bind"] as? [String: Any],
              let visExpr = bind["visible"] as? String else {
            return true
        }
        return evaluate(visExpr, context: context).toBool()
    }

    /// Extract the write-back key from a `bind.value` / `bind.checked`
    /// expression. Returns the bare panel-scoped key when the expression
    /// is the simple lookup form `panel.some_key`; returns `nil` for
    /// computed expressions (they are treated as read-only for widgets).
    private func writeBackKey(_ expr: String?) -> String? {
        guard let e = expr?.trimmingCharacters(in: .whitespaces),
              e.hasPrefix("panel.") else { return nil }
        let rest = String(e.dropFirst("panel.".count))
        guard !rest.isEmpty,
              rest.allSatisfy({ $0.isLetter || $0.isNumber || $0 == "_" }) else {
            return nil
        }
        return rest
    }

    /// Classify a `bind.value` / `bind.checked` expression as either a
    /// panel-scoped write or a dialog-scoped write. Used by widget
    /// renderers to route edits into the right state container —
    /// without this, dialog widgets bound to ``dialog.X`` would resolve
    /// the writeBackKey panel-only fast path to nil and the field would
    /// behave read-only. Mirrors Rust's ``classify_bind`` /
    /// ``BindTarget``.
    private enum WriteScope { case panel, dialog }
    private struct WriteTarget {
        let scope: WriteScope
        let key: String
    }
    private func writeBackTarget(_ expr: String?) -> WriteTarget? {
        guard let e = expr?.trimmingCharacters(in: .whitespaces) else { return nil }
        if let rest = stripIdentifierPrefix(e, prefix: "panel.") {
            return WriteTarget(scope: .panel, key: rest)
        }
        if let rest = stripIdentifierPrefix(e, prefix: "dialog.") {
            return WriteTarget(scope: .dialog, key: rest)
        }
        return nil
    }
    private func stripIdentifierPrefix(_ e: String, prefix: String) -> String? {
        guard e.hasPrefix(prefix) else { return nil }
        let rest = String(e.dropFirst(prefix.count))
        guard !rest.isEmpty,
              rest.allSatisfy({ $0.isLetter || $0.isNumber || $0 == "_" }) else {
            return nil
        }
        return rest
    }

    /// This widget's commit and press route: ``PanelWidgetEvents``, which
    /// holds the value widgets to WIDGET_EVENTS.md. Nil without a model,
    /// where there is nothing to commit to.
    private var widgetEvents: PanelWidgetEvents? {
        guard let model = model else { return nil }
        return PanelWidgetEvents(
            model: model, panelId: panelId, scope: context,
            onDialogWrite: onDialogWrite,
            // No anchor: a dialog a widget event opens is modal and centered.
            onDialogOpened: { onStoreDialogOpened?(nil) },
            onDialogClosed: onStoreDialogClosed)
    }

    /// Commit a write to the panel state (``commitPanelField``). No-op when
    /// the panelId or model isn't available.
    private func commitPanelWrite(
        key: String, value: Any?, terminal: Bool = false
    ) {
        guard let model = model, let pid = panelId else { return }
        commitPanelField(model: model, panelId: pid, key: key, value: value,
                         terminal: terminal)
    }

    /// Dispatch a widget edit to the right state container based on the
    /// classified bind target. Panel writes go through
    /// ``commitPanelWidgetValue``; dialog writes route to the YAML dialog
    /// overlay's onDialogWrite closure (which updates the SwiftUI
    /// binding so the dialog re-renders with the typed value, and
    /// pushes through to ``StateStore.setDialog`` so any setter prop
    /// or on_change hook fires).
    private func commitWidgetWrite(target: WriteTarget, value: Any?) {
        switch target.scope {
        case .panel:
            guard let model = model, let pid = panelId else { return }
            commitPanelWidgetValue(model: model, panelId: pid, key: target.key,
                                   value: value)
        case .dialog:
            onDialogWrite?(target.key, value)
        }
    }

    // MARK: - Repeat

    /// Expand a repeat directive: evaluate the source expression to get a list,
    /// then render the template element once per item with the loop variable
    /// injected via Scope for proper static scoping.
    @ViewBuilder
    private func renderRepeat() -> some View {
        let repeatSpec = element["foreach"] as? [String: Any] ?? [:]
        let template = element["do"] as? [String: Any] ?? [:]
        let sourceExpr = repeatSpec["source"] as? String ?? ""
        let varName = repeatSpec["as"] as? String ?? "item"

        // Build scope from context and evaluate source
        let scope = Scope(context)
        let items = evaluateToList(sourceExpr, context: context)

        let layout = element["layout"] as? String ?? "column"
        let gap = jsonNumber((element["style"] as? [String: Any])?["gap"]).map { CGFloat($0) } ?? 0

        if layout == "wrap" {
            // Read the template's intrinsic width (e.g. swatch
            // tile size) so the adaptive grid packs cells tightly
            // — the previous fixed minimum of 20pt left a ~4pt
            // horizontal gap when cells were the default 16pt
            // swatch size, which read as a wide horizontal seam.
            // Row 645: a tile's named size first, so four tiles of 64 do not
            // stand 18 apart; and a column is as wide as its tile, no wider,
            // so tiles pack from the left as they do on the web.
            let side = wrapTileWidth(template, context)
            LazyVGrid(
                columns: [GridItem(.adaptive(minimum: side, maximum: side), spacing: gap, alignment: .topLeading)],
                alignment: .leading,
                spacing: gap
            ) {
                ForEach(0..<items.count, id: \.self) { i in
                    let childScope = scope.extend(itemBindings(varName, item: items[i], index: i))
                    YamlElementView(element: template, context: childScope.toDict(), model: model, panelId: panelId, onWidgetAction: onWidgetAction, theme: theme, flyoutIconDefault: flyoutIconDefault, onDialogWrite: onDialogWrite, onStoreDialogOpened: onStoreDialogOpened, onStoreDialogClosed: onStoreDialogClosed)
                        .modifier(RepeatIterationAx(id: repeatIterationAxId(foreachId: element["id"] as? String, index: i)))
                }
            }
        } else if layout == "row" {
            HStack(spacing: gap) {
                ForEach(0..<items.count, id: \.self) { i in
                    let childScope = scope.extend(itemBindings(varName, item: items[i], index: i))
                    YamlElementView(element: template, context: childScope.toDict(), model: model, panelId: panelId, onWidgetAction: onWidgetAction, theme: theme, flyoutIconDefault: flyoutIconDefault, onDialogWrite: onDialogWrite, onStoreDialogOpened: onStoreDialogOpened, onStoreDialogClosed: onStoreDialogClosed)
                        .modifier(RepeatIterationAx(id: repeatIterationAxId(foreachId: element["id"] as? String, index: i)))
                }
            }
        } else {
            // LEADING, as `containerBody`'s column is: rows of different
            // widths (the Layers tree's indented rows) must share a left
            // edge, or a deeper row's indent is partly cancelled by
            // centring (row 189).
            VStack(alignment: .leading, spacing: gap) {
                ForEach(0..<items.count, id: \.self) { i in
                    let childScope = scope.extend(itemBindings(varName, item: items[i], index: i))
                    YamlElementView(element: template, context: childScope.toDict(), model: model, panelId: panelId, onWidgetAction: onWidgetAction, theme: theme, flyoutIconDefault: flyoutIconDefault, onDialogWrite: onDialogWrite, onStoreDialogOpened: onStoreDialogOpened, onStoreDialogClosed: onStoreDialogClosed)
                        .modifier(RepeatIterationAx(id: repeatIterationAxId(foreachId: element["id"] as? String, index: i)))
                }
            }
        }
    }

    private func itemBindings(_ varName: String, item: [String: Any], index: Int) -> [String: Any] {
        repeatItemBindings(varName, item: item, index: index)
    }

    /// Evaluate a source expression and return the result as a list of dictionaries.
    /// Handles both direct array values and JSON-serialized results from the evaluator.
    private func evaluateToList(_ expr: String, context: [String: Any]) -> [[String: Any]] {
        let result = evaluate(expr, context: context)
        switch result {
        case .list(let arr):
            // Convert AnyJSON items to [String: Any] dicts
            return arr.map { item in
                if let dict = item.value as? [String: Any] {
                    return dict
                } else {
                    // Wrap scalar values so they can be used in the context
                    return ["value": item.value]
                }
            }
        case .string(let s):
            // The evaluator serializes dicts/arrays to JSON strings;
            // try parsing it back as an array of objects.
            if let data = s.data(using: .utf8),
               let parsed = try? JSONSerialization.jsonObject(with: data) as? [[String: Any]] {
                return parsed
            }
            // Try as array of any
            if let data = s.data(using: .utf8),
               let parsed = try? JSONSerialization.jsonObject(with: data) as? [Any] {
                return parsed.map { item in
                    if let dict = item as? [String: Any] { return dict }
                    return ["value": item]
                }
            }
            return []
        default:
            return []
        }
    }

    /// Extend the eval context with the loop variable and its index.
    private func extendContext(_ ctx: [String: Any], varName: String, item: [String: Any], index: Int) -> [String: Any] {
        var extended = ctx
        var itemWithIndex = item
        itemWithIndex["_index"] = index
        extended[varName] = itemWithIndex
        return extended
    }

    // MARK: - Container

    /// True when this element declares a behavior for `target`. When `target`
    /// is `double_click` it additionally matches `click_and_wait` (its alias —
    /// mirrors jas_dioxus build_mouse_event_handler, where click_and_wait
    /// routes through the double-click handler). Used by renderContainer /
    /// renderText to decide which pointer gestures to attach.
    private func behaviorHasEvent(_ target: String) -> Bool {
        guard let behaviors = element["behavior"] as? [[String: Any]] else { return false }
        return behaviors.contains { behaviorEntryMatches($0, target) }
    }

    /// Whether a single behavior `entry` fires for `eventName`.
    /// `click_and_wait` is an alias for `double_click` (mirrors jas_dioxus
    /// build_mouse_event_handler), so a double-tap dispatches it too.
    private func behaviorEntryMatches(_ entry: [String: Any], _ eventName: String) -> Bool {
        let ev = (entry["event"] as? String) ?? "click"
        if ev == eventName { return true }
        return eventName == "double_click" && ev == "click_and_wait"
    }

    @ViewBuilder
    private func renderContainer() -> some View {
        // A container with `style.border` is a group box (the Scale / Shear
        // option dialogs frame their fields this way). Draw a 1px border with
        // the resolved color, inset by the container's padding. Borderless
        // containers render unchanged (the common panel case).
        //
        // Explicit numeric width/height are applied as a fixed frame BEFORE
        // the border so a childless styled box (e.g. a Brushes-panel brush
        // tile: 48x16 + border) draws at its declared size instead of
        // collapsing to zero and rendering an invisible border. Layout
        // containers (no numeric size, or width:"100%") get nil dimensions,
        // which SwiftUI treats as "inherit" — a no-op.
        let style = element["style"] as? [String: Any] ?? [:]
        let w = containerNumericDim(style["width"])
        let h = containerNumericDim(style["height"])

        // A container may carry its own `behavior` list — the Brushes-panel
        // brush tile is a `type: container` with click (select + set
        // stroke_brush + apply) and double_click (open options). Wire those
        // the same way icon_button / color_swatch do; without this the tile
        // rendered as an inert box and clicks did nothing at all (the
        // BRUSHDEAD bug). Gate on widgetHasPointerBehavior (plus any
        // mouse_down/up press behaviors) so plain layout containers — the
        // vast majority — keep the no-listener fast path. Mirrors jas_dioxus
        // render_container.
        let hasClick = behaviorHasEvent("click")
        let hasDouble = behaviorHasEvent("double_click")
        let hasMouseDown = behaviorHasEvent("mouse_down")
        let hasMouseUp = behaviorHasEvent("mouse_up")
        let hasPress = hasMouseDown || hasMouseUp
        let interactive = widgetHasPointerBehavior(element) || hasPress
        // bind.selected_in: draw the 2px accent outline when this tile's
        // identity is a member of the bound list (shared with color_swatch
        // via widgetSelectedIn). Overrides the base 1px group-box border,
        // matching render_container where selected_border is appended last.
        let selected = widgetSelectedIn(element, context: context)

        let styled = containerStyledBody(
            width: w, height: h, style: style, selected: selected)
        if interactive {
            styled
                .contentShape(Rectangle())
                .modifier(PointerBehaviorModifier(
                    hasClick: hasClick, hasDouble: hasDouble, hasPress: hasPress,
                    onSingle: { handleWidgetClick() },
                    onDouble: { handleBehaviorClick(eventName: "double_click") },
                    onPress: { loc in
                        handleBehaviorClick(eventName: "mouse_down", pressLocation: loc)
                    },
                    onRelease: { handleBehaviorClick(eventName: "mouse_up") }
                ))
        } else {
            styled
        }
    }

    /// Apply a container's frame + border. `bind.selected_in` membership
    /// (`selected`) draws a 2px accent outline that replaces the base 1px
    /// group-box border (the brush-tile highlight), matching
    /// renderColorSwatch's selected cue and jas_dioxus render_container's
    /// selected_border. Non-selected styled boxes keep the group-box border;
    /// borderless layout containers render unchanged.
    @ViewBuilder
    private func containerStyledBody(width w: CGFloat?, height h: CGFloat?,
                                     style: [String: Any], selected: Bool) -> some View {
        containerChrome(width: w, height: h, style: style, selected: selected)
            .background(containerBackgroundColor(style) ?? SwiftUI.Color.clear)
    }

    /// A container's background (row 190), as `render_container` resolves it:
    /// `bind.background` is template-substituted (`{{...}}`) and then evaluated
    /// as an expression (the panel-selection highlights, e.g. layers.yaml's
    /// `if node.panel_selected then theme.colors.selection else 'transparent'`).
    /// A non-empty string or color from it WINS, `transparent` included (on the
    /// web it is the later CSS declaration); when it yields nothing,
    /// `style.background` (evaluated as text) applies. Only a `#hex` paints.
    /// This path drew the border and never the background, so a selected
    /// Layers, Artboards, Symbols or Concepts row showed no highlight.
    private func containerBackgroundColor(_ style: [String: Any]) -> SwiftUI.Color? {
        var raw: String? = nil
        if let bind = element["bind"] as? [String: Any],
           let expr = bind["background"] as? String {
            switch evaluate(evaluateText(expr, context: context), context: context) {
            case .string(let v), .color(let v): raw = v.isEmpty ? nil : v
            default: raw = nil
            }
        }
        if raw == nil, let t = style["background"] as? String {
            raw = evaluateText(t, context: context)
        }
        guard let r = raw?.trimmingCharacters(in: .whitespaces), r.hasPrefix("#") else {
            return nil
        }
        return cssHexColor(r)
    }

    @ViewBuilder
    private func containerChrome(width w: CGFloat?, height h: CGFloat?,
                                 style: [String: Any], selected: Bool) -> some View {
        let hasBorder = style["border"] != nil
        if selected {
            if hasBorder {
                containerBody()
                    .frame(width: w, height: h)
                    .padding(containerPadding(style))
                    .border(SwiftUI.Color.accentColor, width: 2)
            } else {
                containerBody()
                    .frame(width: w, height: h)
                    .border(SwiftUI.Color.accentColor, width: 2)
            }
        } else if hasBorder {
            containerBody()
                .frame(width: w, height: h)
                .padding(containerPadding(style))
                .border(containerBorderColor(style), width: 1)
        } else {
            containerBody()
                .frame(width: w, height: h)
                .padding(declaredInsets(style))
        }
    }

    /// Whether this element is drawn in a dialog's body, by SwiftUI's own
    /// stacks. A panel's widgets stand where the shared plan puts them, and the
    /// plan has read their `padding` and `width` already.
    private var inDialog: Bool { panelId == nil && onDialogWrite != nil }

    /// The insets a borderless box declares, in a dialog (row 670): 16 around
    /// its content, an indent of 24. The same words the plan reads.
    private func declaredInsets(_ style: [String: Any]) -> EdgeInsets {
        inDialog ? containerPadding(style) : EdgeInsets()
    }

    /// A container style dimension as points, or nil when absent or
    /// non-numeric (e.g. "100%"). Used to fixed-size styled boxes.
    private func containerNumericDim(_ v: Any?) -> CGFloat? { styleDimension(v, context) }

    /// Padding (points) declared on a container's style, used to inset content
    /// from a group-box border. 0 when absent.
    private func containerPadding(_ style: [String: Any]) -> EdgeInsets {
        let (t, r, b, l) = PanelLayout.parsePadding(style["padding"])
        return EdgeInsets(top: CGFloat(t), leading: CGFloat(l), bottom: CGFloat(b), trailing: CGFloat(r))
    }

    /// Resolve a container's `style.border` ("1px solid {{theme.colors.border}}")
    /// to a color. Falls back to #555555 (the theme.colors.border value, matching
    /// the OCaml group-box border) when the template does not resolve to a hex,
    /// so the box always draws.
    private func containerBorderColor(_ style: [String: Any]) -> SwiftUI.Color {
        if let b = style["border"] as? String {
            let resolved = evaluateText(b, context: context)
            if let last = resolved.split(separator: " ").last.map(String.init),
               last.hasPrefix("#") {
                return cssHexColor(last)
            }
        }
        return cssHexColor("#555555")
    }

    @ViewBuilder
    private func containerBody() -> some View {
        let layout = element["layout"] as? String ?? "column"
        let etype = element["type"] as? String ?? "container"
        let isRow = layout == "row" || etype == "row"
        let gap = jsonNumber((element["style"] as? [String: Any])?["gap"]).map { CGFloat($0) } ?? 0

        if isRow {
            // Bootstrap-style: when row children declare `col: N`,
            // honor those weights as 12-track proportional widths
            // (LAYOUT.md §Bootstrap 12-column semantics). Children
            // without `col:` take their intrinsic width and don't
            // consume budget. The custom Layout (Bootstrap12Layout)
            // sizes the row to its tallest child instead of clamping
            // to a fixed line height — without that, panels with a
            // 60-pt fill/stroke widget or a 64-pt color gradient
            // collapsed and overflowed.
            let children = (element["children"] as? [[String: Any]]) ?? []
            let weights = children.map { jsonInt($0["col"]) ?? 0 }
            let hasWeights = weights.contains { $0 > 0 }
            if hasWeights {
                bootstrapRow(children: children, weights: weights, gap: gap)
            } else {
                HStack(alignment: .center, spacing: gap) {
                    renderChildElements()
                }
            }
        } else {
            // Column / col container: VStack defaults to .center
            // horizontal alignment, which centers each child
            // horizontally within the column. Bootstrap-style YAML
            // expects left-justified content (label sits at the
            // leading edge of its col, the input next to it sits at
            // the leading edge of its col), so override to .leading.
            VStack(alignment: .leading, spacing: gap) {
                renderChildElements()
            }
        }
    }

    /// Lay out a row whose children declare `col: N` weights via the
    /// Bootstrap-12 custom Layout. Each `col: N` child claims N/12 of
    /// the row's content width minus gaps; children without `col:`
    /// take their intrinsic width and don't consume the 12-track
    /// budget. See `transcripts/LAYOUT.md` §Bootstrap 12-column
    /// semantics and §Edge cases for the exact rules.
    @ViewBuilder
    private func bootstrapRow(children: [[String: Any]], weights: [Int],
                              gap: CGFloat) -> some View {
        Bootstrap12Layout(weights: weights, gap: gap) {
            ForEach(0..<children.count, id: \.self) { i in
                YamlElementView(
                    element: children[i], context: context, model: model,
                    panelId: panelId, onWidgetAction: onWidgetAction,
                    theme: theme, flyoutIconDefault: flyoutIconDefault,
                    onDialogWrite: onDialogWrite,
                    onStoreDialogOpened: onStoreDialogOpened,
                    onStoreDialogClosed: onStoreDialogClosed,
                    onToolOptionsRequest: onToolOptionsRequest
                )
            }
        }
    }

    // MARK: - Grid

    @ViewBuilder
    private func renderGrid() -> some View {
        let cols = jsonInt(element["cols"]) ?? 2
        let gap = jsonNumber(element["gap"]).map { CGFloat($0) } ?? 0
        let children = element["children"] as? [[String: Any]] ?? []

        LazyVGrid(
            columns: Array(repeating: GridItem(.flexible(), spacing: gap), count: cols),
            spacing: gap
        ) {
            ForEach(0..<children.count, id: \.self) { i in
                YamlElementView(element: children[i], context: context, model: model, panelId: panelId, onWidgetAction: onWidgetAction, theme: theme, flyoutIconDefault: flyoutIconDefault, onDialogWrite: onDialogWrite, onStoreDialogOpened: onStoreDialogOpened, onStoreDialogClosed: onStoreDialogClosed, onToolOptionsRequest: onToolOptionsRequest)
            }
        }
    }

    /// Whether a planned leaf is only looked at: a label or a picture without
    /// a behaviour of its own. It does not take the click of the container it
    /// is drawn over, which is its sibling there and not its parent. Mirrors
    /// Rust `lets_the_pointer_through`.
    static func letsThePointerThrough(_ node: [String: Any]) -> Bool {
        ["text", "element_preview"].contains(node["type"] as? String) && node["behavior"] == nil
    }

    // MARK: - Text

    @ViewBuilder
    private func renderText() -> some View {
        let content = element["content"] as? String ?? ""
        let text = content.contains("{{")
            ? evaluateText(content, context: context)
            : content
        let style = element["style"] as? [String: Any]
        let fontSize = jsonNumber(style?["font_size"]).map { CGFloat($0) } ?? 12
        // Resolve style.color: hex literal, or `{{theme.colors.X}}`
        // template — without this, panel labels render with SwiftUI's
        // default Text color which is too dark for the dark gray
        // theme. Falls back to the panel's theme.text NSColor when
        // unset; if even that is missing, SwiftUI default applies.
        let resolvedColor: SwiftUI.Color? = {
            guard let raw = style?["color"] as? String else {
                if let t = theme { return SwiftUI.Color(nsColor: t.text) }
                return nil
            }
            let resolved = raw.contains("{{")
                ? evaluateText(raw, context: context)
                : raw
            if let nsc = parseHexColor(resolved) {
                return SwiftUI.Color(nsColor: nsc)
            }
            if let t = theme { return SwiftUI.Color(nsColor: t.text) }
            return nil
        }()
        // A `text` widget can carry its own `behavior` list — the
        // Artboards / Symbols / Concepts list rows put their
        // `*_panel_select` click (and ap_name's `click_and_wait` rename) on
        // the label itself. Wire click / double_click the same way
        // color_swatch does; without this the label rendered as an inert
        // span and the row-select click was silently dropped (the
        // BRUSHDEAD disease). Gate on widgetHasPointerBehavior so the vast
        // majority (static labels) stay listener-free. Mirrors jas_dioxus
        // render_text, which gates its span's onclick/ondoubleclick the
        // same way.
        let hasClick = behaviorHasEvent("click")
        let hasDouble = behaviorHasEvent("double_click")
        if hasClick || hasDouble {
            styledText(text, fontSize: fontSize, color: resolvedColor)
                .contentShape(Rectangle())
                .modifier(PointerBehaviorModifier(
                    hasClick: hasClick, hasDouble: hasDouble, hasPress: false,
                    onSingle: { handleWidgetClick() },
                    onDouble: { handleBehaviorClick(eventName: "double_click") },
                    onPress: { _ in }, onRelease: {}
                ))
        } else {
            // A label's declared width lines up the fields after it (a brush's
            // Angle, Roundness and Size); in a panel the plan has read it.
            styledText(text, fontSize: fontSize, color: resolvedColor)
                .frame(width: inDialog ? styleDimension(style?["width"], context) : nil, alignment: .leading)
        }
    }

    /// The styled label body (theme color when resolved, else the SwiftUI
    /// default) shared by renderText's inert and interactive branches.
    @ViewBuilder
    private func styledText(_ text: String, fontSize: CGFloat,
                            color: SwiftUI.Color?) -> some View {
        if let c = color {
            SwiftUI.Text(text)
                .font(.system(size: fontSize))
                .foregroundColor(c)
        } else {
            SwiftUI.Text(text)
                .font(.system(size: fontSize))
        }
    }

    /// Parse a `#rrggbb` (or `#rgb`) hex string into NSColor; nil on
    /// invalid input. Used by renderText's style.color resolution.
    private func parseHexColor(_ s: String) -> NSColor? {
        var hex = s.trimmingCharacters(in: .whitespaces)
        if hex.hasPrefix("#") { hex.removeFirst() }
        if hex.count == 3 {
            hex = hex.map { "\($0)\($0)" }.joined()
        }
        guard hex.count == 6, isAsciiHex(hex), let v = UInt32(hex, radix: 16) else {
            return nil
        }
        let r = CGFloat((v >> 16) & 0xff) / 255.0
        let g = CGFloat((v >> 8) & 0xff) / 255.0
        let b = CGFloat(v & 0xff) / 255.0
        return NSColor(srgbRed: r, green: g, blue: b, alpha: 1.0)
    }

    // MARK: - Button

    @ViewBuilder
    private func renderButton() -> some View {
        let staticLabel = element["label"] as? String ?? ""
        // bind.label: expression whose evaluated string replaces the
        // static label. op_make_mask uses this to flip between
        // "Make Mask" and "Release" based on selection_has_mask per
        // OPACITY.md § States.
        let label: String = {
            if let bind = element["bind"] as? [String: Any],
               let expr = bind["label"] as? String {
                if case .string(let s) = evaluate(expr, context: context) {
                    return s
                }
            }
            return staticLabel
        }()
        let isDisabled = evalBindDisabled()
        return Button(label) { handleWidgetClick() }
            .disabled(isDisabled)
    }

    // MARK: - Icon Button

    /// Static icon (no click). Used as a row label in panels like
    /// Character / Paragraph where each control gets a small glyph
    /// instead of a text label. Renders the SVG via WorkspaceIcon
    /// when the theme + icon catalog resolve, else falls back to a
    /// small empty rectangle (sized like the icon would be) so the
    /// row layout doesn't shift.
    ///
    /// Row 331: a plain icon is DECORATION (`leaf_name_kinds.yaml`: it takes
    /// no summary; the control beside it carries the name), so it is hidden
    /// from the accessibility tree. Without that each one was an unnamed
    /// AXUnknown carrying image data in its parent's children (the slot read
    /// counted 1 in the Layers search bar and 12 under Character). Row 332:
    /// the hiding is `bodyContent`'s one rule for every decoration kind, so
    /// this view carries no accessibility modifier of its own.
    private func renderIcon() -> some View {
        // A plain icon's `bind.icon` when it has one (the Brushes panel's rows,
        // whose icon is their brush's type), else its `name`.
        let name: String = {
            if let e = (element["bind"] as? [String: Any])?["icon"] as? String,
               case .string(let s) = evaluate(e, context: context) { return s }
            return element["name"] as? String ?? ""
        }()
        let style = element["style"] as? [String: Any] ?? [:]
        let w: CGFloat = jsonNumber(style["width"]).map { CGFloat($0) } ?? 20
        return SwiftUI.Group {
            if let theme = theme, !name.isEmpty,
               WorkspaceIconCache.shared.lookup(name) != nil {
                WorkspaceIcon(name: name, size: w, tint: theme.text)
            } else {
                SwiftUI.Color.clear.frame(width: w, height: w)
            }
        }
    }

    @ViewBuilder
    private func renderIconButton() -> some View {
        let summary = element["summary"] as? String ?? ""
        let isDisabled = evalBindDisabled()
        let isChecked = evalBindChecked()
        let iconName = resolvedIconName()
        let iconSize = resolvedIconSize()
        // The Align panel's "Align To" toggles, the Stroke panel's
        // dashed/cap radio rows, etc. set bind.checked so the
        // currently active option carries a highlight. Render the
        // checked state as a tinted rounded background — matches the
        // toolbar's selected-tool affordance.
        let checkedBg: SwiftUI.Color = {
            if let raw = (element["style"] as? [String: Any])?["checked_bg"] as? String {
                let resolved = raw.contains("{{")
                    ? evaluateText(raw, context: context)
                    : raw
                if let nsc = parseHexColor(resolved) {
                    return SwiftUI.Color(nsColor: nsc)
                }
            }
            return theme.map {
                SwiftUI.Color(nsColor: $0.buttonChecked)
            } ?? SwiftUI.Color.gray.opacity(0.3)
        }()
        // When a theme is in scope and the icon resolves through
        // WorkspaceIcon's parser (rect/line/circle/ellipse/poly/path
        // subset), render the SVG glyph; otherwise fall back to a
        // text button using the summary so the click target stays
        // accessible. Mirrors jas_dioxus's render_icon_button which
        // embeds the SVG inline.
        // Long-press alternates: the toolbar's multi-tool slots carry
        // mouse_down / mouse_up behaviors (start_timer → open_dialog /
        // cancel_timer). Layer a press-and-hold gesture over the Button
        // so those fire; a plain Button is click-only. No-op for the
        // common case (panel buttons have only `click`).
        let behaviors = element["behavior"] as? [[String: Any]] ?? []
        let hasMouseDown = behaviors.contains { ($0["event"] as? String) == "mouse_down" }
        let hasMouseUp = behaviors.contains { ($0["event"] as? String) == "mouse_up" }
        let hasPress = hasMouseDown || hasMouseUp
        // WIDGET_EVENTS.md, "A press-and-hold consumes its click".
        let holdIds = PressHoldGate.holdTimerIds(element)
        // Double-click a TOOLBAR tool slot → open the active tool's
        // options. Scoped to tool slots only: ``isToolButtonElement``
        // keys on a ``click`` event dispatching ``select_tool`` (the same
        // discriminator the toolbar icon-size path uses), and the
        // dispatch closure is only non-nil inside the bundle toolbar. The
        // dblclick rides a ``simultaneousGesture`` so the single-click
        // select_tool still fires, mirroring the prior native toolbar's
        // ``TapGesture(count: 2)`` over the same buttons.
        let wantsToolOptionsDblClick = isToolButtonElement(element) && onToolOptionsRequest != nil
        let toolOptionsAction = onToolOptionsRequest
        if let theme = theme, !iconName.isEmpty,
           WorkspaceIconCache.shared.lookup(iconName) != nil {
            Button(action: { handleWidgetClick() }) {
                WorkspaceIcon(name: iconName, size: iconSize, tint: theme.text)
                    .padding(2)
                    .background(
                        RoundedRectangle(cornerRadius: 3)
                            .fill(isChecked ? checkedBg : .clear)
                    )
                    .overlay(alignment: .bottomTrailing) {
                        alternatesFlyoutMarker(tint: SwiftUI.Color(nsColor: theme.text))
                    }
            }
            .buttonStyle(.plain)
            .help(summary)
            .disabled(isDisabled)
            .modifier(PressDispatchModifier(
                onPress: { loc in if hasPress { PressHoldGate.shared.pressed(holdIds); handleBehaviorClick(eventName: "mouse_down", pressLocation: loc) } },
                onRelease: { if hasPress { PressHoldGate.shared.released(holdIds); handleBehaviorClick(eventName: "mouse_up") } }
            ))
            .modifier(ToolOptionsDblClickModifier(
                enabled: wantsToolOptionsDblClick, onDoubleClick: toolOptionsAction))
        } else {
            Button(summary) { handleWidgetClick() }
                .buttonStyle(.plain)
                .padding(2)
                .background(
                    RoundedRectangle(cornerRadius: 3)
                        .fill(isChecked ? checkedBg : .clear)
                )
                .overlay(alignment: .bottomTrailing) {
                    alternatesFlyoutMarker(
                        tint: theme.map { SwiftUI.Color(nsColor: $0.text) }
                            ?? SwiftUI.Color(white: 0.8))
                }
                .disabled(isDisabled)
                .modifier(PressDispatchModifier(
                    onPress: { loc in if hasPress { PressHoldGate.shared.pressed(holdIds); handleBehaviorClick(eventName: "mouse_down", pressLocation: loc) } },
                    onRelease: { if hasPress { PressHoldGate.shared.released(holdIds); handleBehaviorClick(eventName: "mouse_up") } }
                ))
                .modifier(ToolOptionsDblClickModifier(
                    enabled: wantsToolOptionsDblClick, onDoubleClick: toolOptionsAction))
        }
    }

    /// Overlay content for an icon_button: the lower-right flyout triangle,
    /// shown only when this element declares long-press ``alternates:`` (the
    /// same data-driven predicate Rust's ``render_icon_button`` keys on).
    /// `tint` is the theme text color, matching Rust's `var(--jas-text)`.
    @ViewBuilder
    private func alternatesFlyoutMarker(tint: SwiftUI.Color) -> some View {
        if iconButtonHasAlternates(element) {
            FlyoutAlternatesTriangle()
                .fill(tint)
                .frame(width: 5, height: 5)
                .allowsHitTesting(false)
        }
    }

    /// Evaluate `bind.checked` if present; returns false when absent.
    /// Used to drive the "selected" highlight on icon buttons that
    /// behave as radio toggles (e.g. Align panel's Align To row).
    private func evalBindChecked() -> Bool {
        guard let bind = element["bind"] as? [String: Any],
              let expr = bind["checked"] as? String else { return false }
        return evaluate(expr, context: context).toBool()
    }

    /// Resolve the icon_button glyph size for this element, honoring the
    /// flyout-scoped default. Delegates to the free
    /// ``resolveIconButtonSize`` so the three scopes (toolbar / flyout /
    /// panel) share one resolution path and the logic is unit-testable.
    private func resolvedIconSize() -> CGFloat {
        let style = element["style"] as? [String: Any] ?? [:]
        return resolveIconButtonSize(
            style: style, context: context, flyoutDefault: flyoutIconDefault)
    }

    /// Resolve the icon name. Resolution order mirrors jas_dioxus
    /// ``render_icon_button``:
    ///   1. ``bind.icon`` (yaml expression returning a string).
    ///   2. ``alternates.items`` lookup by ``state.active_tool`` — a
    ///      multi-tool toolbar slot (pen / pencil / shape / arrow / text
    ///      / hand) shows the glyph of the ACTIVE alternate, so the slot
    ///      icon follows the live tool. Without this the slot stays stuck
    ///      on its default glyph after picking a different alternate from
    ///      the long-press menu or via a keyboard shortcut.
    ///   3. The static ``icon`` field (fallback).
    private func resolvedIconName() -> String {
        let staticIcon = element["icon"] as? String ?? ""
        if let bind = element["bind"] as? [String: Any],
           let expr = bind["icon"] as? String {
            if case .string(let s) = evaluate(expr, context: context) {
                return s
            }
            return staticIcon
        }
        if let alternates = element["alternates"] as? [String: Any],
           let items = alternates["items"] as? [Any] {
            var active = ""
            if case .string(let s) = evaluate("state.active_tool", context: context) {
                active = s
            }
            for itemAny in items {
                guard let item = itemAny as? [String: Any],
                      let id = item["id"] as? String,
                      let icon = item["icon"] as? String else { continue }
                if id == active {
                    return icon
                }
            }
            return staticIcon
        }
        return staticIcon
    }

    /// What a field that fills its column leaves free at its right: nothing in a
    /// planned place.
    private var columnGap: CGFloat { plannedWidth == nil ? 24 : 0 }

    /// Evaluate `bind.disabled` if present; returns `false` when
    /// absent so click remains wired.
    private func evalBindDisabled() -> Bool {
        guard let bind = element["bind"] as? [String: Any],
              let expr = bind["disabled"] as? String else { return false }
        return evaluate(expr, context: context).toBool()
    }

    /// Handle a click on a button / icon_button. Two YAML widget
    /// shapes are supported:
    ///
    /// 1. ``action: <action_name>`` with optional ``params: {...}`` —
    ///    widget-level action dispatch. Param expressions are
    ///    evaluated against the current ``context`` (so ``dialog.*``
    ///    / ``param.*`` / ``active_document.*`` refs resolve), then
    ///    the caller-supplied ``onWidgetAction`` closure runs the
    ///    action. Used by dialog OK / Cancel / Delete buttons.
    ///
    /// 2. ``behavior: [{event: click, effects: [...]}]`` — inline
    ///    effects dispatched through ``runEffects`` with the current
    ///    platform-effect registry. Pre-existing path; kept for
    ///    buttons whose behavior is a short effect list rather than
    ///    a named action.
    /// Press this widget from the keyboard (a dialog's default button).
    func press() { handleWidgetClick() }

    private func handleWidgetClick() {
        // WIDGET_EVENTS.md, "A press-and-hold consumes its click": the
        // release of a press whose hold timer fired (the flyout opened) is
        // not a click.
        if PressHoldGate.shared.consumesClick(PressHoldGate.holdTimerIds(element)) { return }
        // WIDGET_EVENTS.md, "Clicking a button": a declared `click` behavior
        // IS the click, so the node's `action` runs only when none is declared.
        if WidgetEvent.clickRunsNodeAction(element),
           let actionName = element["action"] as? String {
            let rawParams = (element["params"] as? [String: Any]) ?? [:]
            onWidgetAction?(actionName,
                            DialogWidgetActions.resolveParams(rawParams, context: context))
            return
        }
        handleClickBehavior()
    }

    /// Build an `event` dict capturing the current keyboard modifier
    /// flags so click effects (e.g. `select` with `mode: auto`) can
    /// dispatch shift-extend / cmd-toggle behaviors. Mirrors the
    /// `event.shift` / `event.ctrl` / `event.meta` keys read by
    /// applySelectEffect in Effects.swift.
    private func currentEventModifiers() -> [String: Any] {
        let flags = NSEvent.modifierFlags
        return [
            "shift": flags.contains(.shift),
            "ctrl": flags.contains(.control),
            "meta": flags.contains(.command),
            "alt": flags.contains(.option),
        ]
    }

    /// Run the widget's `behavior: [{event: click, effects: [...]}]`
    /// effects through the shared `runEffects` pipeline. The
    /// platform-effects registry is scoped to Align for now; other
    /// panels can extend this when they wire up their own handlers.
    /// The view a menu this widget's click requests is dropped below (row
    /// 282): an empty AppKit view behind the button, present only when its
    /// click can request one, so the other buttons carry nothing.
    @State private var menuAnchor = MenuAnchorBox()

    @ViewBuilder private var menuAnchorBackground: some View {
        if WidgetEvent.clickRequestsMenu(element, actions: WorkspaceData.load()?.actions() ?? [:]) {
            MenuAnchorView(anchor: menuAnchor)
        }
    }

    private func handleClickBehavior() {
        guard let model = model else {
            if DialogWidgetActions.clickBehaviorClosesDialog(element) {
                onStoreDialogClosed?()
            }
            return
        }
        // A CLICK KIND (`button`, `icon_button`) runs the contract's click
        // through the app's widget route (``PanelWidgetEvents/click``), the
        // same route the level-1 input scripts drive, so what a script pins
        // is what this button does. Other kinds that carry a `click`
        // behavior (a container row, a text row, a colour swatch) are not
        // click kinds in WIDGET_EVENTS.md and keep the path below.
        if let kind = element["type"] as? String, WidgetEvent.clickKinds.contains(kind),
           let route = widgetEvents {
            route.click(element, modifiers: currentEventModifiers())
            // A menu the click asked the host for: taken once, here, and
            // handed to the dock, which pops it up at the click.
            if let id = model.stateStore.pendingMenu {
                model.stateStore.pendingMenu = nil
                onMenuRequest?(id, menuAnchor.view)
            }
            return
        }
        guard let behavior = element["behavior"] as? [[String: Any]] else { return }
        let ws = WorkspaceData.load()
        let actions = ws?.data["actions"] as? [String: Any]
        let dialogs = ws?.data["dialogs"] as? [String: Any]
        let platformEffects = alignPlatformEffects(model: model)
        var ctxWithEvent = context
        ctxWithEvent["event"] = currentEventModifiers()
        // Pin the active panel id before running effects so
        // panel-scoped writes (e.g. `select`) target this widget's
        // panel rather than whichever panel rendered most recently.
        // Without this, clicking a Swatches-panel swatch wrote
        // selected_swatches to (whatever panel rendered last —
        // typically the Layers panel below it).
        if let pid = panelId {
            model.stateStore.setActivePanel(pid)
        }
        // Capture the pre-effect dialog id so a `close_dialog`
        // effect inside the click chain (color picker OK button)
        // can be bridged back to whichever overlay binding owns
        // the modal — without this the store closes the dialog
        // but the SwiftUI overlay stays visible because nothing
        // tells the dialogState binding to clear.
        let beforeDlg = model.stateStore.getDialogId()
        for entry in behavior where (entry["event"] as? String) == "click" {
            // Honor `condition:` so behavior entries can branch on
            // modifier state (e.g. Boolean panel's "alt-click =
            // make compound shape" pattern). When the condition
            // evaluates to false against the click ctx, skip this
            // entry — without this every modifier-conditional pair
            // fired both branches and the second-listed one
            // unconditionally won.
            if let cond = entry["condition"] as? String,
               !evaluate(cond, context: ctxWithEvent).toBool() {
                continue
            }
            // A click behavior may carry `effects:` (a list run
            // through runEffects), or `action:` (an action name in
            // the YAML actions catalog). The Color panel's None /
            // Black / White swatches use the latter — without
            // dispatching it here those clicks were silent.
            let effects = (entry["effects"] as? [Any]) ?? []
            if !effects.isEmpty {
                runEffects(effects, ctx: ctxWithEvent, store: model.stateStore,
                           actions: actions, dialogs: dialogs, platformEffects: platformEffects)
                // Effects like `select` write via store.setPanel,
                // which bypasses the commitPanelWrite version bump.
                // Without this, the swatch's `selected_in` binding
                // wouldn't refresh after a click and the accent
                // border would never appear.
                model.panelStateVersion &+= 1
            }
            if let actionName = entry["action"] as? String {
                let rawParams = (entry["params"] as? [String: Any]) ?? [:]
                var resolved: [String: Any] = [:]
                for (k, v) in rawParams {
                    if let exprStr = v as? String {
                        let result = evaluate(exprStr, context: context)
                        if let any = result.toAny() {
                            resolved[k] = any
                        } else {
                            // Bare-identifier convention used by params
                            // like `{ color: "#000000" }`: when the
                            // expression evaluates to null, treat a
                            // simple alphanumeric string as a literal.
                            resolved[k] = exprStr
                        }
                    } else {
                        resolved[k] = v
                    }
                }
                dispatchYamlAction(
                    actionName, params: resolved,
                    actions: actions, ctx: context,
                    store: model.stateStore, model: model
                )
                // An action writes the panel's state too: a row's
                // `symbols_panel_select` chose the master, and neither the
                // row nor the buttons under it were drawn again.
                model.panelStateVersion &+= 1
            }
        }
        // Bridge: if the click chain closed the dialog (e.g. OK or
        // Cancel button), notify the overlay so it dismisses too.
        // Mirrors the open-side bridge in dispatchYamlAction. Without
        // this, color picker OK / Cancel updated the store but the
        // SwiftUI modal stayed up.
        if beforeDlg != nil, model.stateStore.getDialogId() == nil {
            onStoreDialogClosed?()
        }
    }

    /// Dispatch a YAML action (``dispatchPanelAction``), bridging a dialog it
    /// opens to this view's overlay.
    private func dispatchYamlAction(
        _ name: String, params: [String: Any],
        actions: [String: Any]?, ctx: [String: Any],
        store: StateStore, model: Model
    ) {
        dispatchPanelAction(name, params: params, actions: actions, ctx: ctx,
                            store: store, model: model,
                            onDialogOpened: { onStoreDialogOpened?(nil) })
    }

    // MARK: - Slider

    @ViewBuilder
    private func renderSlider() -> some View {
        let minVal = WidgetEvent.resolvedBound(element, "min", context: context) ?? 0
        let maxVal = WidgetEvent.resolvedBound(element, "max", context: context) ?? 100
        // step: snap stride; 0/absent = continuous. Web Safe RGB
        // sliders pass step: 51 so values snap to the web-safe palette.
        let stepVal = WidgetEvent.resolvedBound(element, "step", context: context) ?? 0
        let bind = element["bind"] as? [String: Any]
        let valueExpr: String? = (element["bind"] as? String)
            ?? bind?["value"] as? String

        // Get initial value from bind expression
        let initialValue: Double = {
            if let valueExpr {
                let result = evaluate(valueExpr, context: context)
                if case .number(let n) = result { return n }
            }
            return minVal
        }()

        let isDisabled: Bool = {
            if let disExpr = bind?["disabled"] as? String {
                return evaluate(disExpr, context: context).toBool()
            }
            return false
        }()

        // Resolve the panel-state field this slider writes to and
        // capture the model so the live drag / commit callbacks can
        // mutate state without going through the dialog write path.
        let writeTarget = writeBackTarget(valueExpr)
        let panelIdLocal = panelId
        let modelLocal = model

        HStack(spacing: 4) {
            SliderView(
                value: initialValue,
                range: minVal...maxVal,
                step: stepVal,
                onChange: { newValue in
                    handleSliderWrite(
                        target: writeTarget, value: newValue,
                        panelId: panelIdLocal, model: modelLocal,
                        commit: false
                    )
                },
                onCommit: { newValue in
                    handleSliderWrite(
                        target: writeTarget, value: newValue,
                        panelId: panelIdLocal, model: modelLocal,
                        commit: true
                    )
                }
            )
            .disabled(isDisabled)
        }
    }

    /// Apply a slider write to the panel state. On a Color panel slider the
    /// stored value IS the colour edit: ``commitPanelWrite`` fires
    /// ``notifyPanelStateChanged``, whose Color branch recomputes the paint
    /// through the one overlaid reader and applies it — live on a drag tick,
    /// committed on release (`commit`). There is no colour arithmetic here; the
    /// slider knows only which field it writes.
    private func handleSliderWrite(
        target: WriteTarget?, value: Double,
        panelId: String?, model: Model?, commit: Bool
    ) {
        guard let target = target, model != nil else { return }
        switch target.scope {
        case .panel:
            // commitPanelWrite stores the value, bumps panelStateVersion (so
            // SwiftUI re-renders bound widgets like the matching number_input
            // next to the slider), and fires the notify hook. Skipping it left
            // the slider's value invisible to its sibling input.
            commitPanelWrite(key: target.key, value: value, terminal: commit)
        case .dialog:
            onDialogWrite?(target.key, value)
        }
    }

    // MARK: - Number Input

    @ViewBuilder
    private func renderNumberInput() -> some View {
        // The declared min is the display fallback below. (The commit's clamp
        // to the declared bounds is WidgetEvent's; an UNDECLARED bound does
        // not clamp.) Read as Double: YAML gives an integer literal as Int and
        // a fractional one as Double, and jas_dioxus reads both as f64.
        let minClamp = WidgetEvent.resolvedBound(element, "min", context: context)
        // Bind may be a bare string ("dialog.h") or an object form
        // ({value: "panel.x"}). Color picker fields use the bare-string
        // form via the radio_field_row template, and WidgetEvent writes
        // through either form.
        let valueExpr: String? = (element["bind"] as? String)
            ?? (element["bind"] as? [String: Any])?["value"] as? String
        // Kept as a Double, like jas_dioxus's `value: f64`: this used to be
        // `saturatingInt(n)`, so a bound 12.5 DISPLAYED as 12 here and as 12.5
        // there (transcripts/CORPUS_CENSUS.md §7.1 item 2). The fallback for a
        // non-number binding is the declared min, or 0 when none is declared —
        // jas_dioxus's `min` with its `unwrap_or(0.0)`.
        let currentValue = numberInputValue(valueExpr, least: minClamp ?? 0, context: context)
        // YAML style.width: "100%" → fill the parent column, so inputs
        // align with neighboring dropdowns sharing the same col cell.
        // Numeric/missing → fixed-width 45pt (legacy default for align /
        // opacity panels that don't declare a width).
        let fillsParent = (element["style"] as? [String: Any])?["width"] as? String == "100%"
        // Use BufferedTextField (not TextField+Binding<Int>+format)
        // because the Binding<Int>+format pair fires `set` whenever
        // the bound value changes externally (e.g. color picker hex
        // commit causes K to re-derive from the new color), which
        // re-runs the channel setter and round-trips the color
        // through cmyk()/hsb()/rgb() — losing precision and visibly
        // shifting the color. Buffering commits only on actual
        // user input (Enter / blur after typing).
        withPanelLook(BufferedTextField(
            placeholder: "",
            // Same number → string rule the expression language uses (and so
            // the same string jas_dioxus's `value: "{value}"` renders from an
            // f64): 12 shows as "12", 12.5 as "12.5".
            externalValue: numberInputText(currentValue),
            commit: { newVal in
                // WIDGET_EVENTS.md: the number grammar and the declared bounds
                // decide the value (anything else writes nothing), the bind
                // write comes first, then every `commit` / `change` behavior
                // runs (Magic Wand's tolerances). A field bound to a
                // non-writable expression (a foreach `p.value` in the Concepts
                // param editor) has only its behavior.
                widgetEvents?.commit(element, text: newVal)
            }
        ))
            .frame(maxWidth: fillsParent || plannedWidth != nil ? .infinity
                   : inDialog ? styleDimension((element["style"] as? [String: Any])?["width"], context) ?? 60 : 45)
            .disabled(evalBindDisabled())
            // Let the typed text follow the window color scheme, which now
            // tracks the active appearance (JasApp .preferredColorScheme): the
            // rounded-border field background is light under a light theme and
            // dark under a dark theme, so the inherited theme.text stays
            // legible in both. (Previously this forced .black, which became
            // dark-on-dark once the field background turned dark.)
            // When filling the parent column, leave a trailing gap so
            // the input doesn't crowd the next col-2 icon to its right. A
            // planned field's neighbours have places of their own (row 648).
            .padding(.trailing, fillsParent ? columnGap : 0)
    }

    // MARK: - Text Input

    @ViewBuilder
    private func renderTextInput() -> some View {
        let placeholder = element["placeholder"] as? String ?? ""
        // Bind may be bare string or {value: ...} (see renderNumberInput).
        let valueExpr: String? = (element["bind"] as? String)
            ?? (element["bind"] as? [String: Any])?["value"] as? String
        let currentValue: String = {
            if let e = valueExpr {
                let result = evaluate(e, context: context)
                if case .string(let s) = result { return s }
            }
            return ""
        }()

        // Buffered text-input: a direct Binding<String> commits on
        // every keystroke, which makes the panel re-render and snap
        // the field back to the previous panel-state value — the user
        // sees their typed characters disappear. Buffer in a local
        // @State and commit only on Enter / blur so the typed text
        // survives the round-trip.
        // A field that DECLARES `keydown` or `blur` behaviors gets them
        // through the text-entry door (WIDGET_EVENTS.md, "Typing in a text
        // field"; `event.key` names the key). Row 179: the Artboards rename
        // field declares Enter, Escape and blur, and until this the view sent
        // only a commit, so a rename could be neither confirmed nor cancelled.
        let declared = Set(((element["behavior"] as? [[String: Any]]) ?? [])
            .compactMap { $0["event"] as? String })
        let entry = widgetEvents
        let el = element
        BufferedTextField(
            placeholder: placeholder,
            externalValue: currentValue,
            // The text is the value, verbatim (WIDGET_EVENTS.md).
            commit: { newVal in widgetEvents?.commit(element, text: newVal) },
            keydown: declared.contains("keydown")
                ? { text, key in entry?.textEntry(el, event: "keydown", text: text, key: key) }
                : nil,
            blur: declared.contains("blur")
                ? { text in entry?.textEntry(el, event: "blur", text: text) }
                : nil,
            autofocus: jsonBool(element["autofocus"]) ?? false
        )
            .modifier(PanelFieldLook())
            .disabled(evalBindDisabled())
            // Text follows the window color scheme (see renderNumberInput):
            // legible on the light field under a light theme and the dark field
            // under a dark theme.
    }

    // MARK: - Length Input

    /// Unit-aware text input for length-valued fields. Display goes
    /// through `Length.format`; a commit is WidgetEvent's (`Length.parse`,
    /// the `min` / `max` clamps, the `nullable` flag, and Character
    /// `leading`'s Auto in the app's write host). The bound state and
    /// committed value are pt-valued; conversion happens at the widget edge.
    @ViewBuilder
    private func renderLengthInput() -> some View {
        let unit = element["unit"] as? String ?? "pt"
        let precision = jsonInt(element["precision"]) ?? 2
        let placeholder = element["placeholder"] as? String ?? ""

        let bind = element["bind"] as? [String: Any]
        let valueExpr = bind?["value"] as? String
        let ptValue: Double? = {
            guard let e = valueExpr else { return nil }
            let result = evaluate(e, context: context)
            switch result {
            case .number(let n): return n
            case .null: return nil
            default: return nil
            }
        }()
        let displayValue = WidgetEvent.automaticText(
            element, Length.format(ptValue, unit: unit, precision: precision), context: context)

        // Identity-coupled key forces remount when the bound pt value
        // changes (clamp-on-commit, external writes), pulling the
        // displayed string back in lockstep.
        let keyValue = ptValue.map { String(format: "%.6f", $0) } ?? "null"
        let stableId = "\(element["id"] as? String ?? "")-\(keyValue)"

        // Buffered: the text commits on Enter or blur, never per keystroke.
        // A `Binding.set` here committed EVERY keystroke, and the commit's new
        // value changed `stableId`, so the remount took focus away after one
        // character: typing "50" into X committed 5 (found by the level-2
        // script `properties.x`, docs/TESTING.md section 6). number_input
        // buffers for the same reason.
        // A blank entry clears a nullable field and is refused otherwise;
        // a refused entry writes nothing, and the remount on the next
        // write redisplays the prior value.
        withPanelLook(BufferedTextField(
            placeholder: placeholder,
            externalValue: displayValue,
            commit: { newVal in widgetEvents?.commit(element, text: newVal) }
        )
            .id(stableId))
            .disabled(evalBindDisabled())
            // Text follows the window color scheme (see renderNumberInput):
            // legible on the light field under a light theme and the dark field
            // under a dark theme.
    }

    // MARK: - Color Bar

    /// HSB color picker bar (Color panel cp_color_bar). Hue varies
    /// along x; saturation/brightness along y per the spec in
    /// `transcripts/COLOR.md`. Click or drag updates the active
    /// color live; pointer-up commits it to the recent strip.
    @ViewBuilder
    private func renderColorBar() -> some View {
        // Resolve bind.disabled — when fill_color/stroke_color is
        // null the bar disables along with the sliders / hex.
        let disabled: Bool = {
            if let bind = element["bind"] as? [String: Any],
               let expr = bind["disabled"] as? String {
                return evaluate(expr, context: context).toBool()
            }
            return false
        }()
        if let model = model {
            ColorBarView(model: model, isDisabled: disabled)
        } else {
            // Without a model the bar can't commit anything, but
            // keep the visual chrome so the panel layout stays
            // consistent. A throwaway model lets the user "pick"
            // colors that nothing acts on.
            ColorBarView(model: Model(), isDisabled: true)
        }
    }

    // MARK: - Radio Group / Color Picker widgets

    /// One-or-many radio buttons sharing a single bound value.
    /// Color picker uses one option per row (channel selector).
    @ViewBuilder
    private func renderRadioGroup() -> some View {
        // Bind may be a bare string ("dialog.radio_channel") or
        // an object {value: "..."} — the color picker uses bare.
        let bindExpr: String? = (element["bind"] as? String)
            ?? (element["bind"] as? [String: Any])?["value"] as? String
        let current: String = {
            guard let e = bindExpr else { return "" }
            let result = evaluate(e, context: context)
            if case .string(let s) = result { return s }
            return ""
        }()
        let options = (element["options"] as? [[String: Any]]) ?? []
        let writeTarget = bindExpr.flatMap { writeBackTarget($0) }

        HStack(spacing: 6) {
            ForEach(0..<options.count, id: \.self) { i in
                let opt = options[i]
                let oid = (opt["id"] as? String) ?? ""
                let label = (opt["label"] as? String) ?? ""
                let checked = oid == current
                Button(action: {
                    if let t = writeTarget {
                        commitWidgetWrite(target: t, value: oid)
                    }
                }) {
                    HStack(spacing: 4) {
                        SwiftUI.Image(systemName: checked ? "circle.inset.filled" : "circle")
                            .font(.system(size: 12))
                        if !label.isEmpty {
                            SwiftUI.Text(label).font(.system(size: 11))
                        }
                    }
                }
                .buttonStyle(.plain)
                // Row 318: the option's label, or the group's summary when it
                // has none (the Color Picker's one-option channel radios).
                .modifier(YamlAxLabelModifier(label: optionAxName(label, leafAxLabel(element, context))))
            }
        }
    }

    /// Single radio button: a circular indicator filled when
    /// ``bind.checked`` is truthy, followed by a label. Clicking runs the
    /// element's ``on_check`` effects (e.g. ``set: { dialog.uniform }``)
    /// through the shared ``runEffects`` pipeline — so a
    /// ``set: { dialog.X }`` routes via ``setByScopedTarget``'s dialog
    /// arm into the open dialog's scope. Honors ``bind.disabled``. The
    /// Scale / Shear option dialogs use it for the Uniform / Non-Uniform
    /// / axis mode selector. Mirrors the Python ``_render_radio`` and the
    /// reactive circle drawing of ``renderRadioGroup``.
    @ViewBuilder
    private func renderRadio() -> some View {
        let bind = element["bind"] as? [String: Any]
        let checkedExpr = bind?["checked"] as? String
        let disabledExpr = bind?["disabled"] as? String
        let label = (element["label"] as? String) ?? ""
        let onCheck = (element["on_check"] as? [Any]) ?? []

        let checked: Bool = {
            guard let e = checkedExpr else { return false }
            return evaluate(e, context: context).toBool()
        }()
        let disabled: Bool = {
            guard let e = disabledExpr else { return false }
            return evaluate(e, context: context).toBool()
        }()

        // Mirror renderRadioGroup's circle glyph + the disabled-muting
        // used by toggle. The whole row is one tap target; the tap runs
        // on_check through runEffects (so dialog.* set targets reach the
        // dialog scope) and then re-syncs the SwiftUI dialog binding so
        // both radios repaint.
        Button(action: { runRadioOnCheck(onCheck) }) {
            HStack(spacing: 6) {
                SwiftUI.Image(systemName: checked ? "circle.inset.filled" : "circle")
                    .font(.system(size: 12))
                if !label.isEmpty {
                    SwiftUI.Text(label).font(.system(size: 11))
                }
            }
        }
        .buttonStyle(.plain)
        .disabled(disabled)
        .opacity(disabled ? 0.5 : 1.0)
    }

    /// Run a radio's ``on_check`` effects through the shared
    /// ``runEffects`` pipeline, then re-sync the SwiftUI dialog binding.
    ///
    /// The effects (``set: { dialog.X: "<expr>" }``) write the open
    /// dialog's scope via ``setByScopedTarget``'s dialog arm — values
    /// are EXPRESSION STRINGS ("true"/"false"/"'horizontal'") that the
    /// set-path evaluates like every other set value. Because the dialog
    /// body renders from the ``dialogState`` SwiftUI binding (a snapshot
    /// of the store's dialog map), the bound circle won't repaint until
    /// that binding is refreshed — so after running the effects we replay
    /// the now-committed value of each written ``dialog.X`` key through
    /// ``onDialogWrite`` (idempotent for ``set``), which re-syncs the
    /// binding. No-op when there's no model / no open dialog.
    private func runRadioOnCheck(_ onCheck: [Any]) {
        guard let model = model else { return }
        let ws = WorkspaceData.load()
        let actions = ws?.data["actions"] as? [String: Any]
        let dialogs = ws?.data["dialogs"] as? [String: Any]
        runEffects(onCheck, ctx: context, store: model.stateStore,
                   actions: actions, dialogs: dialogs)
        // Re-sync the dialog binding for each dialog.<key> the on_check
        // set: targets, reading back the value the effects just wrote.
        for key in dialogSetKeys(in: onCheck) {
            onDialogWrite?(key, model.stateStore.getDialog(key))
        }
    }

    /// Collect the dialog-scoped keys written by a radio's ``on_check``
    /// effect list (the ``dialog.<key>`` targets of any ``set:`` map).
    /// Used to drive the post-effect dialog-binding re-sync.
    private func dialogSetKeys(in effects: [Any]) -> [String] {
        var keys: [String] = []
        for e in effects {
            guard let dict = e as? [String: Any],
                  let setMap = dict["set"] as? [String: Any] else { continue }
            for rawTarget in setMap.keys {
                let t = rawTarget.hasPrefix("$")
                    ? String(rawTarget.dropFirst()) : rawTarget
                if t.hasPrefix("dialog.") {
                    keys.append(String(t.dropFirst("dialog.".count)))
                }
            }
        }
        return keys
    }

    /// Square 2D gradient — saturation along x, brightness along y,
    /// tinted by the current dialog.h. Click / drag updates dialog.s
    /// and dialog.b.
    @ViewBuilder
    private func renderColorGradient() -> some View {
        let size: CGFloat = 180
        let hue: Double = {
            guard let bind = element["bind"] as? [String: Any],
                  let expr = bind["hue"] as? String else { return 0 }
            if case .number(let n) = evaluate(expr, context: context) { return n }
            return 0
        }()
        let sat: Double = {
            guard let bind = element["bind"] as? [String: Any],
                  let expr = bind["saturation"] as? String else { return 0 }
            if case .number(let n) = evaluate(expr, context: context) { return n }
            return 0
        }()
        let bri: Double = {
            guard let bind = element["bind"] as? [String: Any],
                  let expr = bind["brightness"] as? String else { return 100 }
            if case .number(let n) = evaluate(expr, context: context) { return n }
            return 100
        }()
        let onDialogWriteCb = onDialogWrite
        let writeAt: (CGFloat, CGFloat) -> Void = { x, y in
            let (s, b) = gradientSB(u: Double(x) / Double(size), v: Double(y) / Double(size))
            onDialogWriteCb?("s", s.rounded())
            onDialogWriteCb?("b", b.rounded())
        }
        let (rH, gH, bH) = hsbToRgb(hue, 100, 100)
        let hueColor = SwiftUI.Color(
            red: Double(rH) / 255.0,
            green: Double(gH) / 255.0,
            blue: Double(bH) / 255.0)
        ZStack {
            // White → hue along x
            LinearGradient(
                gradient: SwiftUI.Gradient(colors: [.white, hueColor]),
                startPoint: .leading, endPoint: .trailing)
            // Transparent → black along y (overlay darkens bottom)
            LinearGradient(
                gradient: SwiftUI.Gradient(colors: [.clear, .black]),
                startPoint: .top, endPoint: .bottom)
            // Cursor circle
            SwiftUI.Circle()
                .strokeBorder(SwiftUI.Color.white, lineWidth: 2)
                .frame(width: 10, height: 10)
                .position(x: CGFloat(sat / 100.0) * size,
                          y: CGFloat((100.0 - bri) / 100.0) * size)
        }
        .frame(width: size, height: size)
        .border(SwiftUI.Color.gray.opacity(0.5))
        .contentShape(Rectangle())
        .gesture(
            DragGesture(minimumDistance: 0)
                .onChanged { value in writeAt(value.location.x, value.location.y) }
        )
    }

    /// Vertical channel bar; click/drag updates the channel selected
    /// by `dialog.radio_channel`. Default H = rainbow hue; the other
    /// channels (S / B / R / G / B) ramp the chosen channel from 0 to
    /// max while holding the others at their current values.
    private func renderColorHueBar() -> some View {
        let height: CGFloat = 180
        let width: CGFloat = 32
        // Active channel determines bar appearance + value. Defaults
        // to "h" when no radio_channel set.
        let channel: String = {
            if case .string(let s) = evaluate("dialog.radio_channel",
                                              context: context) {
                return s
            }
            return "h"
        }()
        // Read every channel so the inactive ones stay fixed in the
        // ramp.
        func dnum(_ key: String, _ def: Double) -> Double {
            if case .number(let n) = evaluate("dialog.\(key)",
                                              context: context) {
                return n
            }
            return def
        }
        let h = dnum("h", 0)
        let s = dnum("s", 100)
        let b = dnum("b", 100)
        let r = Int(dnum("r", 255))
        let g = Int(dnum("g", 0))
        let bl = Int(dnum("bl", 0))

        func sui(_ rH: Int, _ gH: Int, _ bH: Int) -> SwiftUI.Color {
            SwiftUI.Color(red: Double(rH) / 255.0,
                          green: Double(gH) / 255.0,
                          blue: Double(bH) / 255.0)
        }
        func hsbCss(_ hh: Double, _ ss: Double, _ bb: Double) -> SwiftUI.Color {
            let (rH, gH, bH) = hsbToRgb(hh, ss, bb)
            return sui(Int(rH), Int(gH), Int(bH))
        }

        let stops: [SwiftUI.Color]
        let value: Double
        let maxValue: Double
        switch channel {
        case "s":
            stops = [hsbCss(h, 100, b), hsbCss(h, 0, b)]
            value = s; maxValue = 100
        case "b":
            stops = [hsbCss(h, s, 100), hsbCss(h, s, 0)]
            value = b; maxValue = 100
        case "r":
            stops = [sui(255, g, bl), sui(0, g, bl)]
            value = Double(r); maxValue = 255
        case "g":
            stops = [sui(r, 255, bl), sui(r, 0, bl)]
            value = Double(g); maxValue = 255
        case "bl":
            stops = [sui(r, g, 255), sui(r, g, 0)]
            value = Double(bl); maxValue = 255
        default:  // h: rainbow, TOP = MAX like every channel above
            stops = hueBarHStops.map { sui($0.0, $0.1, $0.2) }
            value = h; maxValue = 359
        }

        let onDialogWriteCb = onDialogWrite
        let channelKey = channel
        let max = maxValue
        let writeAt: (CGFloat) -> Void = { y in
            onDialogWriteCb?(channelKey, hueBarValue(y: Double(y), height: Double(height), max: max).rounded())
        }
        // Indicator y from current channel value (top = max).
        let indicatorY = (maxValue - value) / maxValue * Double(height)
        return ZStack(alignment: .top) {
            LinearGradient(
                gradient: SwiftUI.Gradient(colors: stops),
                startPoint: .top, endPoint: .bottom)
            Rectangle()
                .fill(SwiftUI.Color.white)
                .frame(width: width + 4, height: 3)
                .border(SwiftUI.Color.black, width: 1)
                .offset(y: CGFloat(indicatorY) - 1)
        }
        .frame(width: width, height: height)
        .border(SwiftUI.Color.gray.opacity(0.5))
        .contentShape(Rectangle())
        .gesture(
            DragGesture(minimumDistance: 0)
                .onChanged { value in writeAt(value.location.y) }
        )
    }

    // MARK: - Color Swatch

    /// The red-diagonal "no paint" indicator, drawn corner-to-corner across a
    /// swatch. Matches Rust's `NONE_DIAG_SVG` (bottom-left to top-right, red,
    /// 8% of the swatch) and the native ``FillStrokeWidget`` squares.
    /// `visible: false` renders nothing, so callers can overlay
    /// unconditionally.
    @ViewBuilder
    private func noneDiagonal(size: CGFloat, visible: Bool) -> some View {
        if visible {
            swatchNoneDiagonalPath(size: size)
                .stroke(SwiftUI.Color.red,
                        lineWidth: swatchNoneDiagonalLineWidth(size: size))
                .frame(width: size, height: size)
                .allowsHitTesting(false)
        }
    }

    /// The border for a swatch, drawn as an inset stroke so a dashed pattern is
    /// possible (SwiftUI's `.border` cannot dash). Rust's equivalents:
    /// `2px solid #007aff` (accentColor is #007aff on macOS in both
    /// appearances), `1px dashed var(--jas-border,#555)`, and
    /// `1px solid var(--jas-border,#666)`.
    @ViewBuilder
    private func swatchBorderOverlay(_ kind: SwatchBorder) -> some View {
        switch kind {
        case .selected:
            Rectangle().strokeBorder(SwiftUI.Color.accentColor, lineWidth: 2)
        case .placeholder:
            Rectangle().strokeBorder(
                SwiftUI.Color.gray,
                style: StrokeStyle(lineWidth: 1, dash: [2, 2]))
        case .solid:
            Rectangle().strokeBorder(SwiftUI.Color.gray, lineWidth: 1)
        }
    }

    @ViewBuilder
    private func renderColorSwatch() -> some View {
        let size = swatchSide(element, context)
        let hollow = jsonBool(element["hollow"]) ?? false

        // The colour and the "is this an explicit none" answer, decided by
        // ``swatchColorBind`` — a free function so it is testable without a
        // view, and so it can be read side by side with Rust's
        // `swatch_color_bind` (this panel is Path-B-excluded, so no widget_tree
        // golden covers this widget).
        let (color, explicitNone) = swatchColorBind(
            (element["bind"] as? [String: Any])?["color"] as? String,
            context: context)

        let selected = isSelectedInList()
        // Honor click / double_click behavior blocks (Color panel's
        // Black/White/recent swatches use click; Swatches panel's
        // library swatches use both — click selects + sets active
        // color, double_click opens the Swatch Options dialog).
        // Without these gestures the swatch is a static rectangle.
        let behaviors = element["behavior"] as? [[String: Any]] ?? []
        let hasClick = behaviors.contains { ($0["event"] as? String ?? "click") == "click" }
        let hasDouble = behaviors.contains { ($0["event"] as? String) == "double_click" }
        // Row 752: a swatch with a click of its own is a button, for the keys
        // and for VoiceOver as for the mouse; one that is disabled now (an
        // empty slot of recent colours) is no Tab stop and does nothing.
        let button = swatchIsButton(element)
        let dead = button && !swatchIsStop(element, context: context)
        // A no-paint swatch draws WHITE so the red diagonal reads against a
        // clean background — ``swatchFaceColor``, Rust's `swatch_face_color`.
        // `nil` means paint nothing (an empty slot's transparent face).
        let face = SwiftUI.Color(nsColor: swatchFaceColor(color, explicitNone: explicitNone)
                                    ?? .clear)
        // Three border kinds, decided by ``swatchBorder``. An EXPLICIT none is a
        // real swatch and takes the solid border, not the empty slot's dashed
        // one: Rust keyed that off `color.is_empty()` alone (true for an
        // explicit none too) and so wore the dashed placeholder border where
        // this port wore a solid one. Converged both ways in the COLORTIERS
        // repair — Rust's explicit none went solid, and the dashed PLACEHOLDER,
        // which this port did not draw at all, is drawn here.
        let borderKind = swatchBorder(color, explicitNone: explicitNone, selected: selected)
        let swatch: AnyView = {
            if hollow {
                return AnyView(
                    Rectangle()
                        .stroke(face, lineWidth: 3)
                        .frame(width: size, height: size)
                        .overlay(noneDiagonal(size: size, visible: explicitNone))
                )
            } else {
                return AnyView(
                    Rectangle()
                        .fill(face)
                        .frame(width: size, height: size)
                        .overlay(noneDiagonal(size: size, visible: explicitNone))
                        .overlay(swatchBorderOverlay(borderKind))
                )
            }
        }()
        if hasDouble && hasClick {
            // `exclusively(before:)` works in isolation but breaks down
            // here because `handleWidgetClick` (set_active_color)
            // mutates the doc on selection, which re-renders the
            // panel mid-gesture; the new view tree's tap-counter
            // resets and the second click registers as a fresh
            // single-tap. ClickDisambiguator defers the single-click
            // work via a DispatchWorkItem stored in @State so it
            // survives re-renders, and the count:2 handler cancels
            // the pending item before it fires.
            swatch
                .contentShape(Rectangle())
                .modifier(ClickDisambiguator(
                    onSingle: { handleWidgetClick() },
                    onDouble: { handleBehaviorClick(eventName: "double_click") }
                ))
                .swatchButton(button, dead: dead) { handleWidgetClick() }
        } else if hasDouble {
            swatch
                .contentShape(Rectangle())
                .onTapGesture(count: 2) { handleBehaviorClick(eventName: "double_click") }
        } else if hasClick {
            swatch
                .contentShape(Rectangle())
                .onTapGesture { handleWidgetClick() }
                .swatchButton(button, dead: dead) { handleWidgetClick() }
        } else {
            swatch
        }
    }

    /// Dispatch behavior entries matching `eventName` — generic
    /// version of handleClickBehavior for non-click events such as
    /// `double_click`. Routes `effects:` through runEffects and
    /// `action:` through dispatchYamlAction.
    private func handleBehaviorClick(eventName: String, pressLocation: CGPoint? = nil) {
        guard let model = model else { return }
        guard let behavior = element["behavior"] as? [[String: Any]] else { return }
        let ws = WorkspaceData.load()
        let actions = ws?.data["actions"] as? [String: Any]
        let dialogs = ws?.data["dialogs"] as? [String: Any]
        let platformEffects = alignPlatformEffects(model: model)
        var ctxWithEvent = context
        ctxWithEvent["event"] = currentEventModifiers()
        if let pid = panelId {
            model.stateStore.setActivePanel(pid)
        }
        // Capture the bridge + pre-effect dialog id so a long-press
        // mouse_down → start_timer → open_dialog (the toolbar's tool-
        // alternates flyout) surfaces in the SwiftUI overlay. The
        // open happens asynchronously inside TimerManager, so we
        // schedule a main-queue bridge after the timer's delay rather
        // than checking synchronously (the store id hasn't changed yet
        // when runEffects returns).
        //
        // The press location (window `.global` coords, captured by the
        // PressDispatchModifier at mouse_down) is the popover anchor —
        // the Swift analogue of Rust threading the mouse event's page
        // coords through start_timer into open_dialog_at. It is forwarded
        // to the bridge so the overlay can place a non-modal flyout at
        // the press instead of centering it.
        let bridge = onStoreDialogOpened
        let anchor = pressLocation
        let beforeDlg = model.stateStore.getDialogId()
        for entry in behavior where behaviorEntryMatches(entry, eventName) {
            let effects = (entry["effects"] as? [Any]) ?? []
            if !effects.isEmpty {
                runEffects(effects, ctx: ctxWithEvent, store: model.stateStore,
                           actions: actions, dialogs: dialogs, platformEffects: platformEffects)
                // Synchronous open (no timer): bridge immediately.
                if let bridge = bridge,
                   model.stateStore.getDialogId() != beforeDlg,
                   model.stateStore.getDialogId() != nil {
                    bridge(anchor)
                }
                // Deferred open via start_timer: schedule a bridge
                // check after the timer fires. Find the longest delay
                // among any start_timer effects in this entry.
                if let bridge = bridge,
                   let delayMs = maxStartTimerDelay(in: effects) {
                    let capturedStore = model.stateStore
                    DispatchQueue.main.asyncAfter(
                        deadline: .now() + Double(delayMs) / 1000.0 + 0.03
                    ) {
                        if capturedStore.getDialogId() != beforeDlg,
                           capturedStore.getDialogId() != nil {
                            bridge(anchor)
                        }
                    }
                }
            }
            if let actionName = entry["action"] as? String {
                let rawParams = (entry["params"] as? [String: Any]) ?? [:]
                var resolved: [String: Any] = [:]
                for (k, v) in rawParams {
                    if let exprStr = v as? String {
                        let result = evaluate(exprStr, context: context)
                        if let any = result.toAny() {
                            resolved[k] = any
                        } else {
                            resolved[k] = exprStr
                        }
                    } else {
                        resolved[k] = v
                    }
                }
                dispatchYamlAction(
                    actionName, params: resolved,
                    actions: actions, ctx: context,
                    store: model.stateStore, model: model
                )
            }
        }
    }

    /// Scan an effect list for `start_timer` entries and return the
    /// longest `delay_ms` found (nil if none). Used by
    /// ``handleBehaviorClick`` to schedule the dialog-open bridge after
    /// a long-press timer fires its deferred `open_dialog`.
    private func maxStartTimerDelay(in effects: [Any]) -> Int? {
        var maxDelay: Int? = nil
        for e in effects {
            guard let dict = e as? [String: Any],
                  let st = dict["start_timer"] as? [String: Any] else { continue }
            let delay = jsonInt(st["delay_ms"]) ?? 250
            maxDelay = max(maxDelay ?? 0, delay)
        }
        return maxDelay
    }

    /// Dispatch a widget's `behavior: [{event: change, action: …, params: …}]`
    /// with a STRING `event.value`, for `icon_button_group` (an input kind of
    /// the widget event contract since 2026-10-15) and `reference_point_widget`
    /// (outside it): an orientation, a 3×3 anchor name. A behavior whose
    /// `condition` is false does not run (``behaviorConditionHolds``): Artboard
    /// Options' orientation is guarded by one. The value widgets' events are
    /// `PanelWidgetEvents`'.
    private func handleChangeBehavior(stringValue: String) {
        handleChangeBehavior(eventValue: stringValue)
    }

    private func handleChangeBehavior(eventValue value: Any) {
        guard let model = model else { return }
        guard let behavior = element["behavior"] as? [[String: Any]] else { return }
        let ws = WorkspaceData.load()
        let actions = ws?.data["actions"] as? [String: Any]
        let platformEffects = alignPlatformEffects(model: model)
        var ctxWithEvent = context
        ctxWithEvent["event"] = ["value": value] as [String: Any]
        if let pid = panelId { model.stateStore.setActivePanel(pid) }
        for entry in behavior where (entry["event"] as? String) == "change"
            && behaviorConditionHolds(entry, context: ctxWithEvent) {
            let effects = (entry["effects"] as? [Any]) ?? []
            if !effects.isEmpty {
                runEffects(effects, ctx: ctxWithEvent, store: model.stateStore,
                           actions: actions, platformEffects: platformEffects)
            }
            if let actionName = entry["action"] as? String {
                let rawParams = (entry["params"] as? [String: Any]) ?? [:]
                var resolved: [String: Any] = [:]
                for (k, v) in rawParams {
                    if let exprStr = v as? String {
                        let result = evaluate(exprStr, context: ctxWithEvent)
                        resolved[k] = result.toAny() ?? exprStr
                    } else {
                        resolved[k] = v
                    }
                }
                dispatchYamlAction(
                    actionName, params: resolved,
                    actions: actions, ctx: ctxWithEvent,
                    store: model.stateStore, model: model
                )
            }
        }
    }

    /// Evaluate `bind.selected_in` for this element. Thin wrapper over the
    /// shared free function `widgetSelectedIn`, which both color_swatch and
    /// the brush-tile container use so the accent-outline selection cue is
    /// computed identically. Mirrors the Rust implementation in renderer.rs.
    private func isSelectedInList() -> Bool {
        widgetSelectedIn(element, context: context)
    }

    // MARK: - Gradient primitives

    /// Parse a bind expression that resolves to an object value.
    /// Object values are serialized to JSON strings by the expression
    /// language (see ExprTypes.swift fromJson:object branch).
    private func evaluateBindObject(_ expr: String) -> Any? {
        let result = evaluate(expr, context: context)
        switch result {
        case .string(let s):
            guard let data = s.data(using: .utf8) else { return nil }
            return try? JSONSerialization.jsonObject(with: data)
        case .list(let arr):
            return arr.map { $0.value }
        default:
            return nil
        }
    }

    /// Parse a hex color like "#ff6600" into a SwiftUI Color.
    private func cssHexColor(_ hex: String, opacity: Double = 1.0) -> SwiftUI.Color {
        let (r, g, b) = parseHex(hex)
        return SwiftUI.Color(
            red: Double(r) / 255.0,
            green: Double(g) / 255.0,
            blue: Double(b) / 255.0,
            opacity: opacity
        )
    }

    /// Build the list of (color, location) pairs for a gradient's stops.
    private func extractStops(_ stops: [[String: Any]]) -> [(SwiftUI.Color, Double)] {
        stops.compactMap { s in
            guard let color = s["color"] as? String else { return nil }
            let loc = jsonNumber(s["location"]) ?? 0.0
            let opacity = jsonNumber(s["opacity"]) ?? 100.0
            return (cssHexColor(color, opacity: opacity / 100.0), loc / 100.0)
        }
    }

    /// gradient_tile — click-to-apply gradient preview.
    @ViewBuilder
    private func renderGradientTile() -> some View {
        let sz = gradientTileSide(element, context)
        let bind = element["bind"] as? [String: Any]
        let gradientExpr = bind?["gradient"] as? String
        let gradientObj = gradientExpr.flatMap { evaluateBindObject($0) } as? [String: Any]
        let gtype = (gradientObj?["type"] as? String) ?? "linear"
        let stopsArr = (gradientObj?["stops"] as? [[String: Any]]) ?? []
        let stops = extractStops(stopsArr)
        let angle = jsonNumber(gradientObj?["angle"]) ?? 0

        gradientTileBody(
            sz: sz, stops: stops, gtype: gtype, angle: angle
        )
        .onTapGesture { handleWidgetClick() }
        .opacity(evalBindDisabled() ? 0.4 : 1)
        .disabled(evalBindDisabled())
    }

    @ViewBuilder
    private func gradientTileBody(
        sz: CGFloat,
        stops: [(SwiftUI.Color, Double)],
        gtype: String,
        angle: Double
    ) -> some View {
        if stops.count >= 2 {
            if gtype == "radial" {
                Rectangle().fill(
                    RadialGradient(
                        gradient: SwiftUI.Gradient(stops: stops.map {
                            .init(color: $0.0, location: $0.1)
                        }),
                        center: .center,
                        startRadius: 0,
                        endRadius: sz / 2
                    )
                )
                .frame(width: sz, height: sz)
                .border(SwiftUI.Color.gray, width: 1)
            } else {
                // Angle convention: 0° = left-to-right; positive rotates CCW.
                let rad = angle * (Double.pi / 180)
                let start = UnitPoint(x: 0.5 - 0.5 * cos(rad), y: 0.5 + 0.5 * sin(rad))
                let end = UnitPoint(x: 0.5 + 0.5 * cos(rad), y: 0.5 - 0.5 * sin(rad))
                Rectangle().fill(
                    LinearGradient(
                        gradient: SwiftUI.Gradient(stops: stops.map {
                            .init(color: $0.0, location: $0.1)
                        }),
                        startPoint: start,
                        endPoint: end
                    )
                )
                .frame(width: sz, height: sz)
                .border(SwiftUI.Color.gray, width: 1)
            }
        } else {
            Rectangle().fill(SwiftUI.Color.gray)
                .frame(width: sz, height: sz)
                .border(SwiftUI.Color.gray, width: 1)
        }
    }

    /// gradient_slider — 1-D stops editor.
    ///
    /// Its pointer reports slider gestures (WIDGET_EVENTS.md §The stops kind)
    /// through ``PanelWidgetEvents/gesture(_:name:params:)``: a drag on a stop
    /// or midpoint marker is press, drags, release, and a tap on the bar is
    /// an add, each with the raw location and `dy` from
    /// ``gradientSliderPoint(_:width:)``. A key on the focused slider is a
    /// `key` gesture named by ``gradientSliderKey(_:)``, on macOS 14 and later
    /// only (`onKeyPress`; this package targets 13, where keys do nothing).
    @ViewBuilder
    private func renderGradientSlider() -> some View {
        let bind = element["bind"] as? [String: Any]
        let stopsExpr = bind?["stops"] as? String
        let selStopExpr = bind?["selected_stop_index"] as? String
        let selMidExpr = bind?["selected_midpoint_index"] as? String

        let stopsRaw: [[String: Any]] = (stopsExpr.flatMap { evaluateBindObject($0) } as? [[String: Any]]) ?? []

        // saturatingInt mirrors Rust's `n as i64` (risk R9).
        let selStop: Int = selStopExpr.map {
            if case .number(let n) = evaluate($0, context: context) { return saturatingInt(n) }
            else { return -1 }
        } ?? -1
        let selMid: Int = selMidExpr.map {
            if case .number(let n) = evaluate($0, context: context) { return saturatingInt(n) }
            else { return -1 }
        } ?? -1

        let stops = extractStops(stopsRaw)

        GeometryReader { geo in
            ZStack(alignment: .topLeading) {
                // Bar
                if stops.count >= 2 {
                    Rectangle().fill(
                        LinearGradient(
                            gradient: SwiftUI.Gradient(stops: stops.map {
                                .init(color: $0.0, location: $0.1)
                            }),
                            startPoint: .leading,
                            endPoint: .trailing
                        )
                    )
                    .frame(width: geo.size.width, height: 16)
                    .border(SwiftUI.Color.gray, width: 1)
                    .offset(x: 0, y: 14)
                    .onTapGesture(count: 1, coordinateSpace: .named(gradientSliderSpace)) { p in
                        let (location, _) = gradientSliderPoint(p, width: geo.size.width)
                        widgetEvents?.gesture(element, name: "add", params: ["location": location])
                    }
                } else {
                    Rectangle().fill(SwiftUI.Color.gray)
                        .frame(width: geo.size.width, height: 16)
                        .offset(x: 0, y: 14)
                }

                // Midpoint markers (diamonds, above bar)
                ForEach(0..<max(stopsRaw.count - 1, 0), id: \.self) { i in
                    let left = jsonNumber(stopsRaw[i]["location"]) ?? 0.0
                    let right = jsonNumber(stopsRaw[i + 1]["location"]) ?? 100.0
                    let pct = jsonNumber(stopsRaw[i]["midpoint_to_next"]) ?? 50.0
                    let midLoc = left + (right - left) * (pct / 100.0)
                    let x = CGFloat(midLoc / 100.0) * geo.size.width - 5
                    Rectangle()
                        .fill(SwiftUI.Color(white: 0.55))
                        .border(SwiftUI.Color.black, width: 1)
                        .frame(width: 10, height: 10)
                        .rotationEffect(.degrees(45))
                        .offset(x: x, y: 2)
                        .overlay(
                            Rectangle()
                                .stroke(selMid == i ? SwiftUI.Color.accentColor : SwiftUI.Color.clear, lineWidth: 2)
                                .frame(width: 10, height: 10)
                                .rotationEffect(.degrees(45))
                                .offset(x: x, y: 2)
                        )
                        .allowsHitTesting(false)
                }

                // The band above the bar takes the diamonds' press
                // (``gradientSliderMidpointAt``), so a press near a diamond
                // need not land on its drawn square.
                Rectangle().fill(SwiftUI.Color.clear)
                    .contentShape(Rectangle())
                    .frame(width: geo.size.width, height: 14)
                    .gesture(sliderDrag(midpoint: true, width: geo.size.width) { [midpoints = sliderMidpoints(stopsRaw), width = geo.size.width] p in
                        gradientSliderMidpointAt(p, width: width, midpoints: midpoints)
                    })

                // Stop markers (circles, below bar)
                ForEach(0..<stopsRaw.count, id: \.self) { i in
                    stopMarker(
                        index: i,
                        stop: stopsRaw[i],
                        width: geo.size.width,
                        selected: selStop == i
                    )
                }
            }
            .coordinateSpace(name: gradientSliderSpace)
        }
        .frame(height: 44)
        // No element has this gradient yet (WIDGET_EVENTS.md, `gradient_slider`).
        .opacity((bind?["pale"] as? String).map { evaluate($0, context: context).toBool() } == true ? 0.5 : 1)
        .focusable()
        .modifier(GradientSliderKeys { key, shift in
            widgetEvents?.gesture(element, name: "key", params: ["key": key, "shift": shift])
        })
    }

    /// A marker's drag as slider gestures: its first change is the press (no
    /// snapshot stands yet), later changes are drags, and its end the release.
    /// `index` names the marker a press at the drag's start takes; a press it
    /// names none for reports nothing.
    private func sliderDrag(midpoint: Bool, width: CGFloat,
                            index: @escaping (CGPoint) -> Int?) -> some Gesture {
        DragGesture(minimumDistance: 0, coordinateSpace: .named(gradientSliderSpace))
            .onChanged { value in
                guard let index = index(value.startLocation) else { return }
                let (location, dy) = gradientSliderPoint(value.location, width: width)
                let held = model?.stateStore.getPanel(panelId ?? "", "stops__press")
                if held == nil || held is NSNull {
                    // The press carries where the pointer went down, so the
                    // marker moves by how far it moved, never to it.
                    let (start, _) = gradientSliderPoint(value.startLocation, width: width)
                    widgetEvents?.gesture(element, name: midpoint ? "press_midpoint" : "press",
                                          params: midpoint ? ["pair": index, "location": start]
                                                           : ["index": index, "location": start])
                } else {
                    widgetEvents?.gesture(element, name: midpoint ? "drag_midpoint" : "drag",
                                          params: midpoint ? ["location": location]
                                                           : ["location": location, "dy": dy])
                }
            }
            .onEnded { value in
                guard index(value.startLocation) != nil else { return }
                let (location, dy) = gradientSliderPoint(value.location, width: width)
                widgetEvents?.gesture(element, name: midpoint ? "release_midpoint" : "release",
                                      params: midpoint ? ["location": location]
                                                       : ["location": location, "dy": dy])
            }
    }

    /// Each diamond's location in percent along the bar.
    private func sliderMidpoints(_ stopsRaw: [[String: Any]]) -> [Double] {
        (0..<max(stopsRaw.count - 1, 0)).map { i in
            let left = jsonNumber(stopsRaw[i]["location"]) ?? 0.0
            let right = jsonNumber(stopsRaw[i + 1]["location"]) ?? 100.0
            let pct = jsonNumber(stopsRaw[i]["midpoint_to_next"]) ?? 50.0
            return left + (right - left) * (pct / 100.0)
        }
    }

    @ViewBuilder
    private func stopMarker(
        index: Int,
        stop: [String: Any],
        width: CGFloat,
        selected: Bool
    ) -> some View {
        let loc = jsonNumber(stop["location"]) ?? 0.0
        let colorHex = (stop["color"] as? String) ?? "#000000"
        let opacity = jsonNumber(stop["opacity"]) ?? 100.0
        let x = CGFloat(loc / 100.0) * width - 7
        SwiftUI.Circle()
            .fill(cssHexColor(colorHex, opacity: opacity / 100.0))
            .frame(width: 14, height: 14)
            .overlay(
                SwiftUI.Circle().stroke(
                    selected ? SwiftUI.Color.accentColor : SwiftUI.Color.black,
                    lineWidth: selected ? 2 : 1
                )
            )
            .offset(x: x, y: 30)
            // Row 198: a double click on a stop is the stops kind's
            // `double_press` gesture (WIDGET_EVENTS.md), which selects it and
            // runs the slider's double_click behaviors: the colour picker
            // seeded with the stop's colour. It replaces an onWidgetAction
            // signal nothing in the Swift app handled.
            .simultaneousGesture(TapGesture(count: 2).onEnded {
                widgetEvents?.gesture(element, name: "double_press", params: ["index": index])
            })
            .gesture(sliderDrag(midpoint: false, width: width) { _ in index })
    }

    // MARK: - Separator

    @ViewBuilder
    private func renderSeparator() -> some View {
        let orientation = element["orientation"] as? String ?? "horizontal"
        let style = element["style"] as? [String: Any]
        // Honor explicit height/width — without this a vertical
        // separator grows to fill the parent height (the Color
        // panel's swatch divider was blowing the row up to the
        // full panel height), and a horizontal one stretches across
        // its parent, which is fine but worth being explicit.
        let explicitHeight = jsonNumber(style?["height"]).map { CGFloat($0) }
        let explicitWidth = jsonNumber(style?["width"]).map { CGFloat($0) }
        if orientation == "vertical" {
            Rectangle()
                .fill(SwiftUI.Color.gray.opacity(0.5))
                .frame(width: 1, height: explicitHeight)
        } else {
            Rectangle()
                .fill(SwiftUI.Color.gray.opacity(0.5))
                .frame(width: explicitWidth, height: 1)
        }
    }

    // MARK: - Disclosure

    @ViewBuilder
    private func renderDisclosure() -> some View {
        let label = element["label"] as? String ?? ""
        let labelText = label.contains("{{")
            ? evaluateText(label, context: context)
            : label
        let labelColor: SwiftUI.Color = theme.map {
            SwiftUI.Color(nsColor: $0.text)
        } ?? .primary

        // Custom disclosure: SwiftUI's DisclosureGroup ignores tint
        // for the chevron on macOS, leaving it dark on dark themes.
        // Roll our own header so the chevron picks up theme.text.
        // The fold is the panel's state (`bind.collapsed`), read at every draw;
        // a press on the header runs the node's declared `click` behavior.
        DisclosureSection(
            label: labelText,
            labelColor: labelColor,
            collapsed: PanelLayout.folded(element, context),
            onToggle: { handleWidgetClick() }
        ) {
            renderChildElements()
        }
    }

    // MARK: - Panel

    @ViewBuilder
    private func renderPanel() -> some View {
        if let content = element["content"] as? [String: Any] {
            YamlElementView(element: content, context: context, model: model, panelId: panelId, onWidgetAction: onWidgetAction, theme: theme, flyoutIconDefault: flyoutIconDefault, onDialogWrite: onDialogWrite, onStoreDialogOpened: onStoreDialogOpened, onStoreDialogClosed: onStoreDialogClosed)
        } else {
            renderPlaceholder()
        }
    }

    // MARK: - Tree View

    @ViewBuilder
    private func renderTreeView() -> some View {
        if let model = model {
            TreeViewContent(model: model, onDialogWrite: onDialogWrite,
                            onStoreDialogOpened: onStoreDialogOpened, onStoreDialogClosed: onStoreDialogClosed,
                            treeSpec: element)
        } else {
            SwiftUI.Text("[Element hierarchy]")
                .foregroundColor(.gray)
                .frame(minHeight: 30)
        }
    }

    // MARK: - Spacer

    /// A `spacer` that declares `style.width` is exactly that wide; only a
    /// spacer with no width grows. The width may be a template (the Layers
    /// indent is `{{node.depth * 16}}`). This is the planner's law
    /// (`PanelLayout.flexWeight`); drawing every spacer flexible made the
    /// Layers indent and the leaf's twirl gap stretch, pushing the icons
    /// right (the Captain's Mac reading, 11-20; row 189).
    @ViewBuilder
    private func renderSpacer() -> some View {
        if let w = YamlElementView.spacerWidth(element, context: context) {
            SwiftUI.Color.clear.frame(width: w, height: 0)
        } else {
            Spacer()
        }
    }

    /// The declared width of a spacer, or nil when it declares none (then it
    /// is flexible). A number is taken as is; a string is evaluated as text
    /// (`{{...}}`) and parsed. A width that does not resolve to a number is
    /// 0, not flexible: the author declared a width.
    static func spacerWidth(_ element: [String: Any], context: [String: Any]) -> CGFloat? {
        guard let style = element["style"] as? [String: Any],
              let raw = style["width"], !(raw is NSNull) else { return nil }
        if let n = jsonNumber(raw) { return CGFloat(max(n, 0)) }
        if let t = raw as? String {
            let resolved = evaluateText(t, context: context)
                .trimmingCharacters(in: .whitespaces)
            let digits = resolved.hasSuffix("px") ? String(resolved.dropLast(2)) : resolved
            return CGFloat(max(Double(digits) ?? 0, 0))
        }
        return 0
    }

    // MARK: - Element Preview

    @ViewBuilder
    private func renderElementPreview() -> some View {
        let sz = CGFloat(jsonInt((element["style"] as? [String: Any])?["size"]) ?? 32)
        // The master that `bind.symbol` names (the Layers tree draws its own).
        if let model, let expr = (element["bind"] as? [String: Any])?["symbol"] as? String,
           case .string(let symbol) = evaluate(expr, context: context),
           let master = SymbolsPanel.pictureElement(model.document, symbol) {
            ElementThumbnail(elem: master, size: sz)
        } else {
            Rectangle()
                .fill(SwiftUI.Color.white)
                .overlay(Rectangle().stroke(SwiftUI.Color.gray, lineWidth: 1))
                .frame(width: sz, height: sz)
        }
    }

    /// The enclosing tile's `brush` on a short demo stroke, at the leaf's own
    /// size (``BrushPreview``; a brush with no drawing leaves the tile empty).
    @ViewBuilder
    private func renderBrushPreview() -> some View {
        let style = element["style"] as? [String: Any] ?? [:]
        BrushPreviewView(brush: context["brush"] as? [String: Any] ?? [:],
                         color: theme.map { SwiftUI.Color(nsColor: $0.text) } ?? .primary)
            .frame(width: containerNumericDim(style["width"]), height: containerNumericDim(style["height"]))
    }

    // MARK: - icon_button_group / reference_point_widget (added 2026-07-29)
    //
    // Both kinds were UNDISPATCHED and fell through to `renderPlaceholder()`,
    // which renders the widget's `summary` text. Found by the jas/windows seat
    // counting dispatch arms against the 38 canonical kinds in
    // `workspace_interpreter/widget_tree.py`.
    //
    // BOTH ARE WIDGET-ONLY GAPS, which took tracing to establish and contradicted
    // this seat's first reading:
    //   * `set_artboard_reference_point` is PURE YAML — a generic
    //     `set_panel_state` effect, already handled here. Nothing native was ever
    //     missing; the claim that it was "absent from Swift" came from grepping a
    //     name that is not supposed to appear in either port's source.
    //   * `toggle_artboard_orientation` is YAML effects too (2026-10-15): the
    //     group's `change` runs it, and the two sides swap about the anchor.
    //
    // Written using only constructs this file already demonstrates. `Group` is
    // NOT among them: bare `Group` here resolves to jas's DOCUMENT Group
    // (`Element.group(Group(children:))`), so `Group { }` calls the model's
    // initialiser, the enclosing label fails to typecheck, and `ForEach` reports
    // a bogus `Binding` overload a dozen lines from the cause. `if`/`else` in a
    // ViewBuilder needs no wrapper.

    /// `icon_button_group` — a segmented row of icon buttons, exactly one active,
    /// dispatching `change` with the chosen option's `value`.
    ///
    /// Declared at `workspace/dialogs/artboard_options.yaml` (portrait /
    /// landscape). Twin: Rust `render_icon_button_group`.
    @ViewBuilder
    private func renderIconButtonGroup() -> some View {
        let options = (element["options"] as? [[String: Any]]) ?? []
        let bindMap = element["bind"] as? [String: Any]
        let valueExpr = bindMap?["value"] as? String
        let current = iconGroupCurrentValue(valueExpr)
        let isDisabled = evalBindDisabled()
        let writeTarget = valueExpr.flatMap { writeBackTarget($0) }

        HStack(spacing: 1) {
            ForEach(0..<options.count, id: \.self) { i in
                let opt = options[i]
                let value = (opt["value"] as? String) ?? ""
                let iconName = (opt["icon"] as? String) ?? ""
                let active = value == current
                Button(action: {
                    // Write the bound target when it is writable (the radio-row
                    // pattern above), THEN fire `change` — the YAML action is what
                    // applies (for orientation it swaps the two sides).
                    if let t = writeTarget {
                        commitWidgetWrite(target: t, value: value)
                    }
                    handleChangeBehavior(stringValue: value)
                }) {
                    HStack(spacing: 0) {
                        if let theme = theme, !iconName.isEmpty,
                           WorkspaceIconCache.shared.lookup(iconName) != nil {
                            WorkspaceIcon(name: iconName, size: 14, tint: theme.text)
                        } else {
                            SwiftUI.Color.clear.frame(width: 14, height: 14)
                        }
                    }
                    .frame(width: 26, height: 22)
                    .background(active ? iconButtonGroupActiveColor(theme) : SwiftUI.Color.clear)
                }
                .buttonStyle(.plain)
                .disabled(isDisabled)
                // Row 318: the option's label, or the group's summary when it has none.
                .modifier(YamlAxLabelModifier(label: optionAxName((opt["label"] as? String) ?? "",
                                                                  leafAxLabel(element, context))))
            }
        }
        .opacity(isDisabled ? 0.4 : 1.0)
    }

    /// The `icon_button_group`'s currently-active option value. Split out so the
    /// view body stays a chain of plain `let`s, which is what this file's other
    /// option-list widgets do.
    /// A `dropdown` widget: a menu of toggle items over one panel-state list,
    /// rendered from the YAML's own `items` (council Q3.2, 2026-07-30).
    ///
    /// GENERIC, and that is the point. This port drew the Layers type filter as
    /// a hardcoded eleven-pair SwiftUI `Menu` inside `renderTreeView`, while
    /// `layers.yaml` declared the same eleven as `lp_filter_button.items` and
    /// this dispatch fell through to a grey `[Filter by element type]`
    /// placeholder beside it. Adding a type to the YAML would have appeared in
    /// jas_dioxus and silently not here.
    ///
    /// CHECKED SEMANTICS: a ticked item means "list this type". Nothing ticked
    /// is the default and means everything, so the "All" row carries the tick
    /// instead of eleven meaningless ones. ALT-CLICK SOLOS, mirroring the
    /// Option-click solo on the eye button in this same panel.
    private func renderDropdown() -> AnyView {
        let items = (element["items"] as? [[String: Any]]) ?? []
        let panelId = "layers_panel_content"
        guard let model = model else { return AnyView(EmptyView()) }
        let actions = WorkspaceData.load()?.actions() ?? [:]
        // ONE LOOP, IN DECLARATION ORDER, each row rendered as the KIND its
        // `type` declares. The "All" row is the menu's own first item rather
        // than a hand-written twin of it, so its behaviour is the one
        // `layers.yaml` declares (`action: clear_layers_type_filter`) instead of
        // a literal that happens to agree.
        let rows = layersFilterMenuRows(items)
        // EVERY ROW TAKES THE DECLARED ROUTE (WIDGET_EVENTS.md, "Picking a
        // dropdown item"): the pick runs the item's action, or the behaviors
        // `layers.yaml` declares for `toggle` / `alt_toggle`. Until 2026-09-26
        // this menu computed the next set here and SORTED it, while the
        // declared `list_toggle` appends, so the two disagreed on the store.
        let route = PanelWidgetEvents(model: model, panelId: panelId, scope: context)
        let element = self.element

        return AnyView(Menu {
            ForEach(rows.indices, id: \.self) { i in
                let row = rows[i]
                switch row.kind {
                // AN ACTION IS NOT A TYPE. Its tick means "already in force",
                // not "checked": with an empty filter All is ticked, which is
                // what stops CHECKED semantics reading as twelve switched-off
                // boxes over a full tree.
                // The tick is the declared one too: a dry run of the item's
                // own action (WIDGET_EVENTS.md, "Showing an item's check").
                case .action:
                    Button(action: {
                        route.pick(element, value: row.value, alt: false)
                    }) {
                        SwiftUI.Text(WidgetEvent.itemInForce(
                                        item: items.first { $0["value"] as? String == row.value } ?? [:],
                                        panelId: panelId, actions: actions, scope: context) == true
                                     ? "✓ \(row.label)" : row.label)
                    }
                    SwiftUI.Divider()
                case .toggle:
                    Button(action: {
                        // Option held: SOLO (`alt_toggle`), a second one on a
                        // soloed type restores the full tree, as `layers.yaml`
                        // declares.
                        route.pick(element, value: row.value,
                                   alt: NSEvent.modifierFlags.contains(.option))
                    }) {
                        // The check is the declared one (`bind.checked_in`).
                        SwiftUI.Text(WidgetEvent.itemChecked(widget: element, value: row.value,
                                                             scope: context) == true
                                     ? "✓ \(row.label)" : row.label)
                    }
                }
            }
        } label: {
            SwiftUI.Text("▾").font(.system(size: 11))
        }
        .menuStyle(.borderlessButton)
        .frame(width: 20))
    }

    private func iconGroupCurrentValue(_ expr: String?) -> String {
        guard let e = expr else { return "" }
        if case .string(let v) = evaluate(e, context: context) { return v }
        return ""
    }

    /// `reference_point_widget` — a 3×3 anchor grid, exactly one cell active,
    /// dispatching `change` with the anchor name.
    ///
    /// Its own YAML description states the contract: "3×3 grid; exactly one
    /// anchor active. Changes X / Y display, not storage." Twin: Rust
    /// `render_reference_point_widget`.
    @ViewBuilder
    private func renderReferencePointWidget() -> some View {
        let bindMap = element["bind"] as? [String: Any]
        let valueExpr = bindMap?["value"] as? String
        // "center" is the widget's declared default anchor, matching Rust.
        let current = valueExpr == nil ? "center" : {
            let v = iconGroupCurrentValue(valueExpr)
            return v.isEmpty ? "center" : v
        }()
        let writeTarget = valueExpr.flatMap { writeBackTarget($0) }
        // Row-major, matching Rust's ordering so the ports agree on which cell
        // is which.
        let rows = referencePointAnchorRows

        VStack(spacing: 2) {
            ForEach(0..<rows.count, id: \.self) { r in
                HStack(spacing: 2) {
                    ForEach(rows[r], id: \.self) { anchor in
                        Button(action: {
                            if let t = writeTarget {
                                commitWidgetWrite(target: t, value: anchor)
                            }
                            handleChangeBehavior(stringValue: anchor)
                        }) {
                            SwiftUI.Rectangle()
                                .fill(anchor == current
                                      ? SwiftUI.Color.accentColor
                                      : SwiftUI.Color(white: 0.35))
                                .frame(width: 10, height: 10)
                        }
                        .buttonStyle(.plain)
                        // Rows 318 and 328: a cell is named by its anchor's
                        // human label.
                        .modifier(YamlAxLabelModifier(label: optionAxName(
                            WidgetEvent.referencePointAnchorLabel(anchor), leafAxLabel(element, context))))
                    }
                }
            }
        }
    }

    /// The 3×3 reference-point anchors, ROW-MAJOR, matching Rust's ordering so
    /// the two ports agree on which cell is which.
    private var referencePointAnchorRows: [[String]] { referencePointAnchorRowsForTest }

    // MARK: - Placeholder

    @ViewBuilder
    private func renderPlaceholder() -> some View {
        let summary = element["summary"] as? String
            ?? element["type"] as? String
            ?? "?"
        // A placeholder may carry `preview: content|mask` (live Opacity panel
        // thumbnail, row 664), `bind.checked` (drawn as a persistent
        // highlight: the Opacity previews mark the active editing target),
        // `bind.disabled`, and declared click behaviors, all generic. Until
        // row 169 slice 3 the previews' were a special case keyed on their ids.
        let bind = element["bind"] as? [String: Any]
        let flag = { (k: String) -> Bool in
            (bind?[k] as? String).map { evaluate($0, context: context).toBool() } ?? false
        }
        let checked = flag("checked")
        let disabled = flag("disabled")
        let clicks = (element["behavior"] as? [[String: Any]])?
            .contains { ($0["event"] as? String ?? "click") == "click" } ?? false
        let previewKey = element["preview"] as? String
        if previewKey == "content" || previewKey == "mask" {
            let doc = model?.document ?? Document()
            let (ground, svg) = opacityPreviewSvg(doc, key: previewKey!)
            ZStack {
                Rectangle().fill(ground == .black ? SwiftUI.Color.black : SwiftUI.Color.white)
                if let data = svg.data(using: .utf8),
                   let img = NSImage(data: data) {
                    Image(nsImage: img)
                        .resizable()
                        .aspectRatio(contentMode: .fit)
                }
            }
            .frame(maxWidth: .infinity)
            .frame(height: 40)
            .overlay(Rectangle().stroke(SwiftUI.Color.gray, lineWidth: 1))
            .compositingGroup()
            .opacity(disabled ? 0.5 : 1)
            .overlay(
                RoundedRectangle(cornerRadius: 2)
                    .stroke(checked
                            ? SwiftUI.Color(red: 74 / 255, green: 144 / 255, blue: 217 / 255)
                            : SwiftUI.Color.clear,
                            lineWidth: 2)
            )
            .contentShape(SwiftUI.Rectangle())
            .onTapGesture {
                guard clicks, !disabled else { return }
                widgetEvents?.behavior(element, event: "click", modifiers: currentEventModifiers())
            }
        } else {
            SwiftUI.Text("[\(summary)]")
                .foregroundColor(.gray)
                .frame(minHeight: 30)
                .opacity(disabled ? 0.5 : 1)
                .overlay(
                    RoundedRectangle(cornerRadius: 2)
                        .stroke(checked
                                ? SwiftUI.Color(red: 74 / 255, green: 144 / 255, blue: 217 / 255)
                                : SwiftUI.Color.clear,
                                lineWidth: 2)
                )
                .contentShape(SwiftUI.Rectangle())
                .onTapGesture {
                    guard clicks, !disabled else { return }
                    widgetEvents?.behavior(element, event: "click", modifiers: currentEventModifiers())
                }
        }
    }

    // MARK: - Select

    @ViewBuilder
    private func renderSelect() -> some View {
        let bind = element["bind"] as? [String: Any]
        let valueExpr = bind?["value"] as? String
        let currentValue: String = {
            if let e = valueExpr {
                let result = evaluate(e, context: context)
                if case .string(let s) = result { return s }
            }
            return ""
        }()

        // The reference's string form, so a pick commits text the parse
        // matches to its option by construction.
        let entries = pickerEntries(element["options"])
        // When YAML declares ``style.width: "100%"`` (the convention for
        // panel rows where the select shares a col cell with sibling
        // inputs — Character panel font / language / anti-aliasing), fill
        // the parent column so widths line up. Otherwise take intrinsic
        // width so the picker doesn't balloon into empty space (Print
        // dialog's enum dropdowns rely on this), but never more than its
        // place gives it (row 646, the web's rows 66 (3) and 193).
        let fillsParent = (element["style"] as? [String: Any])?["width"] as? String == "100%"
        let picker = selectButton(entries, currentValue)
        // Row 656: a panel's menu is the small one, 20 points high with words of
        // 11. That is the height the shared plan gives a menu, and the size of
        // the web's and Windows' words; the regular one is 24 and 13, and cut
        // "None" in the Stroke panel's row. A dialog keeps the regular one.
        .controlSize(panelId == nil ? .regular : .small)
        if fillsParent {
            picker.frame(maxWidth: .infinity).padding(.trailing, columnGap)
        } else {
            NaturalWidthInItsPlace { picker }
        }
    }

    /// The button of a `select`: AppKit's own where a choice is grey.
    @ViewBuilder
    private func selectButton(_ entries: [PickerEntry], _ currentValue: String) -> some View {
        if entries.contains(where: { $0.disabled }) {
            PopUpWithGreyChoices(entries: entries, current: currentValue, small: panelId != nil) {
                widgetEvents?.commit(element, text: $0)
            }
        } else {
            Picker("", selection: Binding<String>(
                get: { currentValue },
                set: { newVal in widgetEvents?.commit(element, text: newVal) }
            )) {
                ForEach(entries) { e in
                    if e.isDivider {
                        Divider()
                    } else {
                        SwiftUI.Text(e.displayLabel).tag(e.val)
                    }
                }
            }
            .labelsHidden()
        }
    }

    // MARK: - Icon Select

    /// `icon_select`: an icon-button-sized dropdown that shows either
    /// the per-option `glyph` (Unicode marker) of the selected option
    /// or, when the YAML supplies a workspace `icon:`, that SVG glyph
    /// as the button face. The native Menu surface handles popup
    /// rendering and keyboard nav. Used by Paragraph panel's Bullets
    /// and Numbered List rows. Mirrors `render_icon_select` in
    /// `jas_dioxus/src/interpreter/renderer.rs`.
    @ViewBuilder
    private func renderIconSelect() -> some View {
        // Read by `WidgetEvent.optionRows`, in the corpus's row form (the keys
        // below are `value`/`label`/`glyph`); a divider has no place in a
        // glyph flyout and is left out.
        let options: [[String: Any]] = (WidgetEvent.optionRows(element["options"]) ?? [])
            .filter { !$0.isDivider }.map { $0.asJSON() }
        let bind = element["bind"] as? [String: Any]
        let valueExpr = bind?["value"] as? String
        let currentValue: String = {
            if let e = valueExpr {
                if case .string(let s) = evaluate(e, context: context) { return s }
            }
            return ""
        }()
        let isDisabled: Bool = {
            if let disExpr = bind?["disabled"] as? String {
                return evaluate(disExpr, context: context).toBool()
            }
            return false
        }()
        let summary = element["summary"] as? String ?? ""
        let iconName = element["icon"] as? String ?? ""
        let style = element["style"] as? [String: Any] ?? [:]
        let w: CGFloat = jsonNumber(style["width"]).map { CGFloat($0) } ?? 48
        let h: CGFloat = jsonNumber(style["height"]).map { CGFloat($0) } ?? 26

        // Resolve the visible glyph (when no SVG icon is supplied).
        let visibleGlyph: String = {
            for opt in options {
                let v = opt["value"].map { WidgetEvent.optionText($0) } ?? ""
                if v == currentValue {
                    if let g = opt["glyph"] as? String, !g.isEmpty { return g }
                    if let l = opt["label"] as? String,
                       let first = l.split(separator: " ").first { return String(first) }
                }
            }
            return "—"
        }()

        // SwiftUI's `Menu { } label: { … }` on macOS wraps the label
        // in a Picker-style chrome that strips custom views like
        // SwiftUI Canvas (used by WorkspaceIcon) — the visible icon
        // collapses to a tiny indicator. Use a stateful inner View
        // that owns a `@State` popover-open binding and renders the
        // icon explicitly inside a `Button`.
        IconSelectButton(
            iconName: iconName,
            visibleGlyph: visibleGlyph,
            options: options.map { opt in
                IconSelectOption(
                    value: opt["value"].map { WidgetEvent.optionText($0) } ?? "",
                    glyph: opt["glyph"] as? String ?? "",
                    label: opt["label"] as? String
                        ?? (opt["value"].map { WidgetEvent.optionText($0) } ?? "")
                )
            },
            width: w,
            height: h,
            theme: theme,
            summary: summary,
            isDisabled: isDisabled,
            onPick: { v in widgetEvents?.commit(element, text: v) }
        )
    }

    // MARK: - Toggle / Checkbox

    @ViewBuilder
    private func renderToggle() -> some View {
        let label = element["label"] as? String ?? ""
        let iconName = element["icon"] as? String ?? ""
        let bind = element["bind"] as? [String: Any]
        // Accept bind.value, bind.checked, or a bare-string bind:
        // panels prefer ``value``, dialogs / align / stroke radios use
        // ``checked``, color picker uses bare-string ("dialog.web_only").
        // Without the bare-string fallback the toggle stays inert
        // — clicks fire writeTarget=nil and the visual state never
        // flips.
        let stateExpr = (bind?["value"] as? String)
            ?? (bind?["checked"] as? String)
            ?? (element["bind"] as? String)
        let bound = stateExpr.map { evaluate($0, context: context) }
        let isChecked = bound?.toBool() ?? false
        // Null is neither on nor off: what the box tells of differs (WIDGET_EVENTS.md).
        let isMixed: Bool = { if case .null? = bound { return true } else { return false } }()
        let isDisabled: Bool = {
            if let disExpr = bind?["disabled"] as? String {
                return evaluate(disExpr, context: context).toBool()
            }
            return false
        }()
        let onToggle: (Bool) -> Void = { newVal in
            // WIDGET_EVENTS.md: a declared `click` / `change` behavior IS the
            // press (Magic Wand's flips, Stroke's Dashed); otherwise the
            // negated value is written. The value negated is the one this
            // view shows (its scope), so the result is `newVal`.
            widgetEvents?.press(element)
        }

        if !iconName.isEmpty {
            // Icon-toggle: square button with the workspace icon glyph
            // and a highlighted background when checked. Matches the
            // Rust render_toggle icon-mode and CHARACTER.md "icon_toggle"
            // spec used by the 6 character-formatting toggles.
            let summary = element["summary"] as? String ?? ""
            let style = element["style"] as? [String: Any] ?? [:]
            let w: CGFloat = jsonNumber(style["width"]).map { CGFloat($0) } ?? 28
            let checkedBg: SwiftUI.Color = theme.map {
                SwiftUI.Color(nsColor: $0.buttonChecked)
            } ?? SwiftUI.Color.gray.opacity(0.3)
            if let theme = theme,
               WorkspaceIconCache.shared.lookup(iconName) != nil {
                Button(action: { onToggle(!isChecked) }) {
                    WorkspaceIcon(name: iconName, size: w - 4, tint: theme.text)
                        .padding(2)
                        .background(
                            RoundedRectangle(cornerRadius: 3)
                                .fill(isChecked ? checkedBg : .clear)
                        )
                }
                .buttonStyle(.plain)
                .help(summary)
                .disabled(isDisabled)
            } else {
                Button(summary.isEmpty ? label : summary) { onToggle(!isChecked) }
                    .buttonStyle(.plain)
                    .padding(2)
                    .background(
                        RoundedRectangle(cornerRadius: 3)
                            .fill(isChecked ? checkedBg : .clear)
                    )
                    .disabled(isDisabled)
            }
        } else {
            // Custom checkbox + text label. SwiftUI's stock
            // Toggle(label,…).toggleStyle(.checkbox) renders the label
            // with the system's default color (dark on dark themes),
            // and `Toggle(label:)` lets the label wrap when the
            // container is narrow — both wrong for the dock-panel
            // theme. Build it explicitly so the label uses theme.text
            // and stays on a single line.
            let labelColor: SwiftUI.Color = theme.map {
                SwiftUI.Color(nsColor: $0.text)
            } ?? .primary
            // A Toggle of several sources shows the system's dash while they
            // disagree, and a press then sets each of them on: the first tells.
            let sources = isMixed
                ? [Binding<Bool>(get: { false }, set: onToggle), Binding<Bool>(get: { true }, set: { _ in })]
                : [Binding<Bool>(get: { isChecked }, set: onToggle)]
            Toggle(sources: sources, isOn: \.self) {
                SwiftUI.Text(label)
                    .foregroundColor(labelColor)
                    // An explicit colour is not dimmed with its box.
                    .opacity(isDisabled ? 0.5 : 1)
                    .lineLimit(1)
                    .fixedSize(horizontal: true, vertical: false)
            }
                .toggleStyle(.checkbox)
                .disabled(isDisabled)
        }
    }

    // MARK: - Combo Box

    /// The menu of a field's proposals (WIDGET_EVENTS.md): a pick is committed
    /// as if its value were typed.
    @ViewBuilder
    private func optionMenu(_ entries: [PickerEntry], color: SwiftUI.Color) -> some View {
        if !entries.isEmpty {
            Menu {
                ForEach(entries) { e in
                    if e.isDivider {
                        Divider()
                    } else {
                        Button(e.displayLabel) {
                            widgetEvents?.commit(element, text: e.val)
                        }
                    }
                }
            } label: {
                SwiftUI.Text("\u{2304}").foregroundColor(color).opacity(0.6)
            }
            .menuStyle(.borderlessButton)
            .menuIndicator(.hidden)
            .fixedSize()
            // Row 357: a Tab stop titled only by its glyph. It takes the
            // field's name, so no string is invented.
            .modifier(YamlAxLabelModifier(label: leafAxLabel(element, context)))
        }
    }

    /// A number or length field as it looks in a panel. With `options` its menu of
    /// proposals stands beside it in the same border, both as one accessibility
    /// element, like the combo box.
    @ViewBuilder
    private func withPanelLook<Field: View>(_ field: Field) -> some View {
        let entries = pickerEntries(element["options"])
        if entries.isEmpty {
            field.modifier(PanelFieldLook())
        } else {
            HStack(spacing: 0) {
                field
                    .textFieldStyle(.plain)
                    .font(.system(size: 11))
                    .padding(.leading, 3)
                    .padding(.vertical, 3)
                    .modifier(YamlAxLabelModifier(label: leafAxLabel(element, context)))
                optionMenu(entries, color: theme.map { SwiftUI.Color(nsColor: $0.text) } ?? .primary)
            }
                .overlay(RoundedRectangle(cornerRadius: 3)
                    .stroke(SwiftUI.Color(white: 0.33), lineWidth: 1))
                .accessibilityElement(children: .contain)
        }
    }

    @ViewBuilder
    private func renderComboBox() -> some View {
        let bind = element["bind"] as? [String: Any]
        let valueExpr = bind?["value"] as? String
        let currentValue: String = {
            if let e = valueExpr {
                let result = evaluate(e, context: context)
                switch result {
                case .string(let s): return s
                // saturatingInt mirrors Rust's `as i64` (risk R9). Rust renders
                // this value with `n.to_string()`, so a FRACTIONAL bound value
                // reads differently here — banked in §7.1.
                case .number(let n): return String(saturatingInt(n))
                default: return ""
                }
            }
            return ""
        }()

        // A combo is free entry plus presets, as on the web: a text field the
        // person can type ANY value into, beside a menu of the declared options. Both commit
        // through the one door (WIDGET_EVENTS.md: a number by the number
        // grammar, clamped to the declared bounds, else the text; the bind
        // write first, then every `commit` / `change` behavior). The field
        // shows the RAW value ("100") and the menu lists the option LABELS
        // ("100%"). The field
        // commits on Enter or focus loss and only when the text changed, the
        // HTML `change` event's rule (BufferedTextField). Until 2026-11-09 this
        // was a menu alone, so a value that is not an option (or any value of
        // a combo with no options: the Gradient Location) could not be
        // committed in the Mac app at all.
        let entries = pickerEntries(element["options"])
        // When the YAML declares style.width: "100%" (the convention for
        // panel rows where the dropdown shares a col cell with sibling
        // inputs), fill the parent column so widths line up. Otherwise
        // take intrinsic width so the combo doesn't ballow into empty
        // space.
        let fillsParent = (element["style"] as? [String: Any])?["width"] as? String == "100%"
        let textColor: SwiftUI.Color = theme.map { SwiftUI.Color(nsColor: $0.text) } ?? .primary
        let combo = HStack(spacing: 0) {
            BufferedTextField(
                placeholder: "",
                externalValue: WidgetEvent.automaticText(element, currentValue, context: context),
                commit: { typed in widgetEvents?.commit(element, text: typed) }
            )
                .textFieldStyle(.plain)
                .foregroundColor(textColor)
                .frame(minWidth: 36)
                // Row 336: the combo is ONE accessibility element containing
                // this field and the menu (below), so the central label lands
                // on the container and the field VoiceOver focuses had no name
                // (6 of 6 combos, row 333's census). The field takes the same
                // name the web's `render_combo_box` puts on its input; the
                // identifier stays on the container alone.
                .modifier(YamlAxLabelModifier(label: leafAxLabel(element, context)))
            optionMenu(entries, color: textColor)
        }
            .padding(.horizontal, 4)
            .padding(.vertical, 1)
            .overlay(RoundedRectangle(cornerRadius: 3)
                .stroke(SwiftUI.Color(white: 0.33), lineWidth: 1))
            // One accessibility element CONTAINING the field and the menu, so
            // the widget's identifier (YamlElementView.body) names the combo
            // once and does not spread onto both children: the level-2 driver
            // requires a unique identifier and types into the one text field.
            .accessibilityElement(children: .contain)
            // `bind.disabled`, read as Rust's render_combo_box reads it. The
            // commit door refuses a disabled widget either way
            // (WidgetEvent.disabled); this makes the field say so, and the
            // level-2 driver reads AXEnabled.
            .disabled(evalBindDisabled())
        if fillsParent {
            combo.frame(maxWidth: .infinity).padding(.trailing, columnGap)
        } else {
            combo.frame(minWidth: 60).fixedSize(horizontal: true, vertical: false)
        }
    }

    // MARK: - Children

    @ViewBuilder
    private func renderChildElements() -> some View {
        let children = element["children"] as? [[String: Any]] ?? []
        ForEach(0..<children.count, id: \.self) { i in
            YamlElementView(element: children[i], context: context, model: model, panelId: panelId, onWidgetAction: onWidgetAction, theme: theme, flyoutIconDefault: flyoutIconDefault, onDialogWrite: onDialogWrite, onStoreDialogOpened: onStoreDialogOpened, onStoreDialogClosed: onStoreDialogClosed, onToolOptionsRequest: onToolOptionsRequest)
        }
    }

    // MARK: - Tabs (PRINT.md §1B; matches Rust render_tabs)

    /// Tabs widget — left-rail tab list plus a content area showing
    /// the active tab. Active tab is read from `bind.value` (typically
    /// `dialog.<field>`); falls back to the first tab id when no bind
    /// or empty value. Click writes the tab id back through
    /// commitWidgetWrite (panel store or dialog binding, depending on
    /// the bind prefix).
    @ViewBuilder
    private func renderTabs() -> some View {
        let tabs = element["tabs"] as? [[String: Any]] ?? []
        let bind = element["bind"] as? [String: Any]
        let valueExpr = bind?["value"] as? String
        let writeTarget = writeBackTarget(valueExpr)
        let firstId = (tabs.first?["id"] as? String) ?? ""
        let activeId: String = {
            if let e = valueExpr {
                let r = evaluate(e, context: context)
                if case .string(let s) = r, !s.isEmpty { return s }
            }
            return firstId
        }()
        let activeContent = tabs.first(where: { ($0["id"] as? String) == activeId })?["content"] as? [String: Any]

        HStack(alignment: .top, spacing: 0) {
            // Left rail
            VStack(alignment: .leading, spacing: 0) {
                ForEach(0..<tabs.count, id: \.self) { i in
                    let tab = tabs[i]
                    let tabId = tab["id"] as? String ?? ""
                    let label = tab["label"] as? String ?? ""
                    let isActive = tabId == activeId
                    Button(action: {
                        if let t = writeTarget {
                            commitWidgetWrite(target: t, value: tabId)
                        }
                    }) {
                        SwiftUI.Text(label)
                            .font(.system(size: 12, weight: isActive ? .semibold : .regular))
                            .padding(.horizontal, 12)
                            .padding(.vertical, 6)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .background(isActive ? SwiftUI.Color.gray.opacity(0.2) : SwiftUI.Color.clear)
                    }
                    .buttonStyle(.plain)
                }
                Spacer()
            }
            // Fixed left-rail width — `minWidth` lets the rail balloon
            // when the parent HStack hands it half the dialog. The
            // tab labels max out around 130pt; 160pt gives padding.
            .frame(width: 160)
            .background(SwiftUI.Color.gray.opacity(0.08))
            // Content
            VStack {
                if let content = activeContent {
                    YamlElementView(element: content, context: context, model: model, panelId: panelId, onWidgetAction: onWidgetAction, theme: theme, flyoutIconDefault: flyoutIconDefault, onDialogWrite: onDialogWrite, onStoreDialogOpened: onStoreDialogOpened, onStoreDialogClosed: onStoreDialogClosed)
                }
                Spacer()
            }
            .padding(12)
            .frame(maxWidth: .infinity, alignment: .topLeading)
        }
    }
}

// MARK: - Shared pointer-behavior helpers

/// True when `element` declares any click-family pointer behavior
/// (`click` / `double_click` / `click_and_wait`) — the events that
/// renderContainer / renderText turn into live tap gestures. Those render
/// arms host arbitrary widgets and gate their interactive branch on this so a
/// declared behavior is never silently dropped (the BRUSHDEAD brush-tile bug,
/// where a click-bearing container rendered as an inert box). Mirrors
/// jas_dioxus renderer.rs `has_pointer_behavior`.
func widgetHasPointerBehavior(_ element: [String: Any]) -> Bool {
    guard let behaviors = element["behavior"] as? [[String: Any]] else { return false }
    return behaviors.contains { b in
        let ev = (b["event"] as? String) ?? "click"
        return ev == "click" || ev == "double_click" || ev == "click_and_wait"
    }
}

/// Evaluate a tile widget's `bind.selected_in` membership. Its identity is
/// its click behaviour's first `select.target`, so authors do not repeat it.
/// The tile is selected when that identity is a member of the bound list,
/// AND, when that `select` names a `scope` (a panel key) with a
/// `scope_value`, when `panel.<scope>` equals the tile's `scope_value`: the
/// `select` effect resets the list whenever the scope changes, so the same
/// index in another library is a different swatch. Shared by tile-shaped
/// widgets (`color_swatch` and the Brushes-panel brush-tile `container`).
/// Mirrors jas_dioxus `interpreter::tile_selection::selected_in`; both are
/// pinned by `test_fixtures/algorithms/tile_selected_in.json`.
func widgetSelectedIn(_ element: [String: Any], context: [String: Any]) -> Bool {
    guard let bind = element["bind"] as? [String: Any],
          let listExpr = bind["selected_in"] as? String
    else { return false }
    let listVal = evaluate(listExpr, context: context)
    guard case .list(let items) = listVal else { return false }

    guard let behaviors = element["behavior"] as? [[String: Any]] else { return false }
    var select: [String: Any]? = nil
    outer: for b in behaviors {
        guard let effects = b["effects"] as? [[String: Any]] else { continue }
        for e in effects {
            if let sel = e["select"] as? [String: Any], sel["target"] is String {
                select = sel
                break outer
            }
        }
    }
    guard let sel = select, let expr = sel["target"] as? String else { return false }
    let idAny: Any? = evaluate(expr, context: context).toAny()
    guard items.contains(where: { widgetSelectedInIdEquals($0.value, idAny) }) else { return false }
    guard let scope = sel["scope"] as? String, !scope.isEmpty else { return true }
    let current: Any? = evaluate("panel.\(scope)", context: context).toAny()
    if current == nil || current is NSNull { return false }
    let mine: Any? = evaluate(sel["scope_value"] as? String ?? "", context: context).toAny()
    return widgetSelectedInIdEquals(current, mine)
}

/// Loose typed equality used by `selected_in` lookup. Compares numeric /
/// string / bool values from list members (stored as `Any`) against an
/// evaluated identity value. Mirrors the Rust `list_contains_value` compare.
func widgetSelectedInIdEquals(_ a: Any?, _ b: Any?) -> Bool {
    if a == nil && b == nil { return true }
    if a is NSNull && b is NSNull { return true }
    if let x = a as? String, let y = b as? String { return x == y }
    if let x = jsonBool(a), let y = jsonBool(b) { return x == y }
    if let x = jsonNumber(a), let y = jsonNumber(b) { return x == y }
    return false
}

/// Wire a click-bearing widget's declared pointer behaviors. Applies the same
/// gesture patterns color_swatch (ClickDisambiguator / tap) and icon_button
/// (PressDispatchModifier) use, so a declared behavior on a container or text
/// label is never silently dropped (the BRUSHDEAD bug). Mirrors jas_dioxus
/// render_container's onclick / ondoubleclick / onmousedown / onmouseup
/// wiring. Only attached on the interactive branch, so plain layout
/// containers and static labels never pay for a gesture.
private struct PointerBehaviorModifier: ViewModifier {
    let hasClick: Bool
    let hasDouble: Bool
    let hasPress: Bool
    let onSingle: () -> Void
    let onDouble: () -> Void
    let onPress: (CGPoint) -> Void
    let onRelease: () -> Void

    func body(content: Content) -> some View {
        // The press (mouse_down/up) gesture is only layered on when the
        // widget actually declares those behaviors, so a tap-only tile
        // (the brush tile) doesn't carry a spurious drag recognizer.
        if hasPress {
            tapWired(content)
                .modifier(PressDispatchModifier(
                    onPress: { loc in onPress(loc) },
                    onRelease: { onRelease() }
                ))
        } else {
            tapWired(content)
        }
    }

    @ViewBuilder
    private func tapWired(_ content: Content) -> some View {
        if hasClick && hasDouble {
            // A tile carrying both: disambiguate single vs double the same
            // way renderColorSwatch does. The single-click work re-renders
            // the panel, so ClickDisambiguator defers it via a
            // DispatchWorkItem that survives the re-render and the
            // double-tap cancels the pending single.
            content.modifier(ClickDisambiguator(onSingle: onSingle, onDouble: onDouble))
        } else if hasDouble {
            content.onTapGesture(count: 2) { onDouble() }
        } else if hasClick {
            content.onTapGesture { onSingle() }
        } else {
            content
        }
    }
}

/// Dispatch `mouse_down` / `mouse_up` behavior events for a press-and-
/// hold gesture (the toolbar's tool-alternates long-press: mouse_down
/// starts a 250ms timer whose effect opens the alternates flyout;
/// mouse_up cancels it). A plain SwiftUI Button only fires on click, so
/// icon_buttons that carry mouse_down/mouse_up behaviors layer this
/// simultaneous gesture on top. Owns a `pressed` @State so mouse_down
/// fires once per press (not on every drag-change tick). The recursive
/// YamlElementView can't hold @State itself, so this lives in a
/// dedicated modifier. Mirrors the Rust toolbar's onmousedown /
/// onmouseup handlers that drive start_timer / cancel_timer.
private struct PressDispatchModifier: ViewModifier {
    /// Receives the press location in the window's `.global` coordinate
    /// space — captured here at mouse_down so it can seed the
    /// tool-alternates popover anchor, mirroring Rust's
    /// `evt.data().page_coordinates()` capture in build_mousedown_handler.
    let onPress: (CGPoint) -> Void
    let onRelease: () -> Void
    @State private var pressed = false

    func body(content: Content) -> some View {
        content.simultaneousGesture(
            // Capture in the shared "jasRoot" coordinate space (defined
            // on ContentView's root, wrapping both the panes and the
            // dialog overlay) so the press location and the overlay's
            // popover positioning resolve in ONE explicit space. macOS
            // gesture `.global` and the overlay's layout space don't
            // reliably align, which put the flyout down-and-right of the
            // press; a shared named space is exact.
            DragGesture(minimumDistance: 0, coordinateSpace: .named("jasRoot"))
                .onChanged { value in
                    if !pressed {
                        pressed = true
                        onPress(value.location)
                    }
                }
                .onEnded { _ in
                    pressed = false
                    onRelease()
                }
        )
    }
}

/// Conditionally attach the toolbar tool-options double-click gesture.
/// Only the bundle toolbar's tool slots want it (``enabled``); every
/// other icon_button passes ``enabled: false`` and the view is returned
/// unchanged, so panel / dialog buttons keep their single-click-only
/// behavior. The gesture is `simultaneous`, so the slot's single-click
/// ``select_tool`` action still fires — the double-click only adds the
/// options dispatch on top. Mirrors the prior native toolbar's
/// ``TapGesture(count: 2)`` / ``.onTapGesture(count: 2)`` over the same
/// tool buttons.
private struct ToolOptionsDblClickModifier: ViewModifier {
    let enabled: Bool
    let onDoubleClick: (() -> Void)?

    func body(content: Content) -> some View {
        if enabled, let action = onDoubleClick {
            content.simultaneousGesture(
                TapGesture(count: 2).onEnded { action() }
            )
        } else {
            content
        }
    }
}

/// A simple slider wrapper to avoid @State in the recursive view.
/// Text input that buffers keystrokes locally and only fires `commit`
/// on Enter or blur. Mirrors the controlled-but-uncommitted pattern
/// from renderNumberInput's TextField/.number binding (which only
/// fires on Enter / Tab) for plain-string inputs like the Color
/// panel hex field. Without this, every keystroke went through
/// commitWidgetWrite → commitPanelWrite → re-render, and the field
/// snapped back to the previous panel-state value mid-typing.
private struct BufferedTextField: View {
    let placeholder: String
    let externalValue: String
    let commit: (String) -> Void
    /// The declared `keydown` behaviors, given the text and the key's name
    /// ("Enter", "Escape"); nil when the widget declares none.
    var keydown: ((String, String) -> Void)? = nil
    /// The declared `blur` behaviors, given the text; nil when none.
    var blur: ((String) -> Void)? = nil
    /// The widget's declared `autofocus`: take focus when it appears.
    var autofocus: Bool = false
    @State private var text: String = ""
    @State private var written = Written()
    @FocusState private var focused: Bool

    /// What the app gives the box, as it is now: its value and what is told of a typed one.
    private struct Given {
        let value: String
        let commit: (String) -> Void
        let keydown: ((String, String) -> Void)?
        let blur: ((String) -> Void)?
    }

    /// A class, for the view does not show it.
    private final class Written {
        /// The words the app has given to the box and that have not reached it yet, the oldest first.
        var words: [String] = []
        /// SwiftUI calls the `onSubmit` of an older body when the app's value changed
        /// while a word was typed: Enter put the value of before into the box, and
        /// leaving the box then wrote it over the typed one (row 720).
        var given: Given?
    }

    private var given: Given { written.given ?? Given(value: externalValue, commit: commit, keydown: keydown, blur: blur) }

    /// With the caret elsewhere the box takes the last of them and tells nobody.
    private func show(_ value: String) {
        if focused { written.words.append(value) } else { written.words = [value] }
        text = value
    }

    var body: some View {
        let _ = written.given = Given(value: externalValue, commit: commit, keydown: keydown, blur: blur)
        TextField(placeholder, text: $text)
            .focused($focused)
            // SwiftUI puts a new value into the box that has the caret as an edit
            // that can be undone, as if it were typed, and Cmd+Z would take back
            // that and not the drawing's last step (``TextBoxCommands``). A word is
            // the app's once: the same word typed later is typing.
            .onReceive(NotificationCenter.default.publisher(for: NSControl.textDidChangeNotification)) { note in
                guard focused, let editor = note.userInfo?["NSFieldEditor"] as? NSTextView else { return }
                if let i = written.words.lastIndex(of: editor.string) {
                    written.words.removeSubrange(0...i)
                    editor.undoManager?.removeAllActions()
                } else {
                    written.words = []
                }
            }
            .onAppear {
                show(externalValue)
                if autofocus { DispatchQueue.main.async { focused = true } }
            }
            .onSubmit { given.keydown?(text, "Enter") }
            .onExitCommand { given.keydown?(text, "Escape") }
            .onChange(of: focused) { isFocused in
                if !isFocused { given.blur?(text) }
            }
            .onChange(of: externalValue) { [externalValue] newValue in
                // A field that a person is typing in keeps their words; one that
                // is left, or shows the value as it was (a commit put it back
                // even if focus stayed), takes the new value, which may not be
                // the typed one (Web Safe RGB snaps it).
                if !focused || text == externalValue { show(newValue) }
            }
            // Tab fires onSubmit AND focused→false; Enter fires only
            // onSubmit. The guard in commitIfChanged makes the Tab
            // double-call a no-op.
            .onSubmit {
                commitIfChanged()
                // Enter ends the typing: the keys are the drawing's again. In a
                // dialog it is the default button's too, and a box with a
                // `keydown` of its own says itself what Enter does. Tab goes on to
                // the next box of the panel.
                guard keydown == nil, DialogKeyView.liveCount == 0, !AnsweredEvent.isTab else { return }
                let window = AnsweredEvent.now?.window ?? NSApp.keyWindow
                focused = false
                // A turn later: SwiftUI takes the caret out of the box first.
                RunLoop.main.perform { MainActor.assumeIsolated { if let window { giveTheKeysToTheCanvas(in: window) } } }
            }
            .onChange(of: focused) { isFocused in
                if !isFocused { commitIfChanged() }
            }
    }

    private func commitIfChanged() {
        let now = given
        guard text != now.value else { return }
        let typed = text
        // The commit ends the typing: the value as it is comes back, and what the
        // commit makes of it arrives as a change of it. A refused word, which
        // changes nothing, stayed in the box until row 692. A field with a
        // behavior of its own is read again by it, on Enter or `blur`.
        if now.keydown == nil, now.blur == nil { show(now.value) }
        now.commit(typed)
    }
}

private struct SliderView: View {
    /// The value as the app has it, which the knob shows.
    let value: Double
    /// Where a person has put the knob, until they let go of it or, moved without
    /// being held (by a key, by VoiceOver), the app has a new value. Kept as the one
    /// value of the view, the first it was given stayed, whatever was selected later.
    @State private var moved: Double?
    @State private var held = false
    let range: ClosedRange<Double>
    /// Snap step. 0 = continuous (default). Web Safe RGB sliders use
    /// 51 to snap to 0 / 51 / 102 / 153 / 204 / 255.
    var step: Double = 0
    /// Live callback fired on every drag tick (passes the current
    /// value). Used by the Color panel's HSB / RGB / CMYK sliders
    /// to update the active fill or stroke color in real time
    /// without committing it to the recent strip.
    var onChange: ((Double) -> Void)? = nil
    /// Pointer-up callback. Commits the final value (e.g. pushes
    /// the resulting color onto the recent-colors strip).
    var onCommit: ((Double) -> Void)? = nil

    private func snap(_ v: Double) -> Double {
        guard step > 0 else { return v }
        let snapped = (v / step).rounded() * step
        return min(max(snapped, range.lowerBound), range.upperBound)
    }

    var body: some View {
        let binding = Binding<Double>(
            get: { moved ?? value },
            set: { newValue in
                let v = step > 0 ? snap(newValue) : newValue
                // Told at each move, the app's own value follows, held or not.
                if held || onChange == nil { moved = v }
                onChange?(v)
            }
        )
        let onEdit: (Bool) -> Void = { editing in
            held = editing
            guard !editing else { return }
            let last = moved ?? value
            moved = nil
            onCommit?(last)
        }
        SwiftUI.Group {
            if step > 0 {
                Slider(value: binding, in: range, step: step, onEditingChanged: onEdit)
            } else {
                Slider(value: binding, in: range, onEditingChanged: onEdit)
            }
        }
        .onChange(of: value) { _ in if !held { moved = nil } }
    }
}

// MARK: - Tree View Content (live document)

private let layerColors = [
    "#4a90d9", "#d94a4a", "#4ad94a", "#4a4ad9", "#d9d94a",
    "#d94ad9", "#4ad9d9", "#b0b0b0", "#2a7a2a",
]

/// The colour a native tree row draws for `elem` (STATUS-jas row 146): a
/// layer's STORED colour (#962) wins; a top-level layer with none takes the
/// nine-colour index cycle (`indexAtTop`), a nested one with none inherits;
/// anything else inherits. Only the fallback is synthesised, so a stored
/// colour is never drawn as a different one. Internal so a test reaches it
/// without rendering the view. Mirrors Rust's `native_layer_color`.
func rowLayerColor(_ elem: Element, indexAtTop: Int?, inherited: String) -> String {
    guard case .layer(let l) = elem else { return inherited }
    if let c = l.color { return c }
    if let i = indexAtTop { return layerColors[i % layerColors.count] }
    return inherited
}

private func elementTypeLabel(_ elem: Element) -> String { treeTypeLabel(elem) }

/// The Layers-panel row label: the artist's own name when the element has
/// one, else a `<Type>` bracket placeholder.
///
/// EVERY element's name counts, not only a Layer's. This used to pattern-match
/// `.layer` alone, so a named Rect / Group / Path / Text — and, once live
/// elements gained a name slot at all, a named Compound Shape — showed
/// `<Rect>` / `<Compound Shape>` in this port while jas_dioxus showed the
/// name: `tree_elem_display_name` there has always read `elem.common().name`
/// generically. The empty-string guard is kept, and it is load-bearing: an
/// empty name is not a name, and falling through to the bracket label is what
/// Rust does too.
/// Internal rather than `private` so `LayersRowLabelTests` can assert its
/// VALUE directly: the widget-tree panel goldens turned out to be vacuous
/// here — no golden contains a NAMED non-layer element, so flipping this
/// function's behaviour moved not one golden byte.
func elementDisplayName(_ elem: Element) -> (String, Bool) {
    if let n = elem.name, !n.isEmpty {
        return (n, true)
    }
    return ("<\(elementTypeLabel(elem))>", false)
}

/// The token the Layers type filter matches an element against, in the
/// spelling `workspace/panels/layers.yaml`'s `lp_filter_button` uses for its
/// `items` values.
///
/// DERIVED FROM THE ELEMENT, NEVER FROM ITS DISPLAY NAME. This port has always
/// matched on the element; jas_dioxus recovered the type by parsing the row
/// label until 2026-07-29, matching `<Rectangle>` apart and letting anything
/// else fall through to `""`, so over there NAMING AN ELEMENT EXEMPTED IT FROM
/// THE FILTER. `layers.yaml` says "Unchecking a type hides all elements of
/// that type" — all of them, whatever the artist has called them.
///
/// The general shape is worth more than the instance: a display name is a
/// PRESENTATION of an element and its type is a FACT about it, so recovering
/// the fact from the presentation is lossy the moment presentation gains a
/// second form — which is precisely what `elementDisplayName` above did when
/// every element became nameable.
///
/// `.live` answers "live", which no menu item offers, so a live element is
/// unfilterable in BOTH ports. Spelled identically on both sides so that
/// stays a shared gap by agreement rather than a divergence waiting on
/// whoever adds the option.
/// Internal rather than `private` so `LayersTypeFilterTests` can assert it.
func layersTypeValue(_ elem: Element) -> String {
    switch elem {
    case .line: return "line"
    case .rect: return "rectangle"
    // ONE ROUND KIND, so `circle` is DERIVED (JYH, 2026-07-30). Before that the
    // token was whichever SVG tag the element arrived as, which is PROVENANCE:
    // scaling composes a matrix onto `transform` and never touches radii, so a
    // `circle` stayed typed `circle` while being drawn as an egg. The Circle
    // checkbox answered "which tag was this" -- a question no artist asks.
    //
    // AS AUTHORED, DELIBERATELY: `transform` is not consulted. No other token
    // accounts for transforms either -- a sheared rect is still `rectangle` --
    // and making this the one token that reads the matrix would be a second
    // rule nobody could predict from the first.
    case .ellipse(let e): return e.rx == e.ry ? "circle" : "ellipse"
    case .polyline: return "polyline"
    case .polygon: return "polygon"
    case .path: return "path"
    case .text: return "text"
    case .textPath: return "text_path"
    case .group: return "group"
    case .layer: return "layer"
    case .live: return "live"
    }
}

/// Every type token the filter menu can offer, in `layers.yaml` order. The twin
/// of jas_dioxus's `ALL_TYPE_TOKENS`; `scripts/check_layers_type_filter.py`
/// asserts both against the shipping YAML in one run.
let layersAllTypeTokens: [String] = [
    "layer", "group", "path", "rectangle", "circle", "ellipse",
    "polyline", "polygon", "text", "text_path", "line", "live",
]

/// The hidden-type set implied by a CHECKED set.
///
/// JYH's ruling, council 2026-07-30: a checked type lists all its elements plus
/// their ancestors; nothing checked — the default — is the same as checking
/// everything. Checked and unchecked are complements over the menu, so the
/// keep-computation below did not move; only the state's MEANING did.
///
/// The empty case is load-bearing: `type_filter` defaults to `[]`, so without
/// it the panel would open showing nothing.
func layersHiddenFromChecked(_ checked: Set<String>) -> Set<String> {
    if checked.isEmpty { return [] }
    return Set(layersAllTypeTokens.filter { !checked.contains($0) })
}

/// Paths surviving the Layers type filter, given each row as its path and the
/// token `layersTypeValue` answered for it.
///
/// An ancestor of a surviving row is kept even when its own type is hidden: a
/// tree cannot draw a child without its parent row. That makes hiding a
/// CONTAINER type inoperative whenever any descendant survives, which is not
/// obviously what `layers.yaml`'s "hides all elements of that type" intends.
/// jas_dioxus's `tree_type_filter_keep` does the identical thing, so it is a
/// shared question for council rather than a divergence.
func layersTypeFilterKeep(_ rows: [(path: ElementPath, typeValue: String)],
                          hidden: Set<String>) -> Set<ElementPath> {
    let visible = Set(rows.filter { !hidden.contains($0.typeValue) }.map { $0.path })
    var keep = visible
    for p in visible {
        for i in 1..<max(p.count, 1) { keep.insert(Array(p.prefix(i))) }
    }
    return keep
}

/// Of the selected rows `selection`, those that the Layers panel shows while
/// `query` is in its search field and `checked` are the types checked in its
/// filter: a row that matches both, and one that a matching row stands in. The
/// panel's commands act on these alone (transcripts/LAYERS.md). It answers as
/// the tree draws (`TreeViewContent.applyFilters`): a row that is there only
/// for a row in it is never matched. The twin is jas_dioxus's
/// `layers_filter::selection_showing`.
func layersSelectionShowing(_ layers: [Layer], selection: [ElementPath],
                            query: String, checked: Set<String>) -> [ElementPath] {
    if selection.isEmpty || (query.isEmpty && checked.isEmpty) { return selection }
    let query = query.lowercased(), hidden = layersHiddenFromChecked(checked)
    var keep = Set<ElementPath>()
    func walk(_ elem: Element, _ path: ElementPath) {
        if !hidden.contains(layersTypeValue(elem)), query.isEmpty || elementDisplayName(elem).0.lowercased().contains(query) {
            for i in 1...path.count { keep.insert(Array(path.prefix(i))) }
        }
        for (i, child) in (elem.members ?? []).enumerated() { walk(child, path + [i]) }
    }
    for (i, layer) in layers.enumerated() { walk(.layer(layer), [i]) }
    return selection.filter { keep.contains($0) }
}

/// What a `lp_filter_button` item DOES when clicked, read from its declared
/// `type` and never inferred from the fields it happens to carry.
enum LayersMenuRowKind: Equatable {
    /// `type: toggle` — a type token that goes in or out of the CHECKED set.
    case toggle
    /// `type: action` — a named behaviour, carried verbatim from the item's
    /// `action` key. A click runs it by the declared pick
    /// (`PanelWidgetEvents.pick`); `layersCheckedAfterAction` answers only
    /// whether it is already in force, for the row's tick.
    case action(String)
}

/// One rendered row of the Layers filter menu.
struct LayersMenuRow: Equatable {
    let label: String
    let value: String
    let kind: LayersMenuRowKind
}

/// The menu rows a `lp_filter_button`-shaped `items` list declares, in
/// declaration order.
///
/// This port has dispatched on the declared `type` since `renderDropdown` was
/// written; jas_dioxus, written from it the same day, collected every item that
/// carried a `label` and a `value` — so its `All` row (an ACTION) rendered as a
/// thirteenth checkbox, clicking it checked the token `__all__`, and since
/// nothing answers `__all__` the complement over the menu was the whole
/// vocabulary and the tree went blank.
///
/// THE RULE MOVES OUT OF THE VIEW rather than being left correct-in-place,
/// because correct-in-place is what it already was and nothing could see it: the
/// menu was private render code in both ports, which is why they could disagree
/// for as long as it took someone to click All. Extracted, both ports answer the
/// `menu` block of `test_fixtures/view_state/layers_type_filter.json`.
///
/// AN UNRECOGNISED OR ABSENT `type` YIELDS NO ROW — reading `label` + `value` as
/// licence to render a checkbox is the defect itself. A missing menu item is a
/// loud, local failure; a blank tree is neither.
///
/// Twin: `menu_rows` in jas_dioxus/src/algorithms/layers_filter.rs.
func layersFilterMenuRows(_ items: [[String: Any]]) -> [LayersMenuRow] {
    items.compactMap { item in
        guard let label = item["label"] as? String,
              let value = item["value"] as? String else { return nil }
        let kind: LayersMenuRowKind
        switch item["type"] as? String {
        case "toggle":
            kind = .toggle
        case "action":
            guard let action = item["action"] as? String else { return nil }
            kind = .action(action)
        default:
            return nil
        }
        return LayersMenuRow(label: label, value: value, kind: kind)
    }
}

/// The CHECKED set after invoking a declared menu action, or `nil` when the
/// action is not one this port knows.
///
/// `nil` RATHER THAN A FALLBACK, deliberately. An unknown action answered with
/// the empty set would turn every future typo into *show everything*; answered
/// with the unchanged set it would make a real action silently inert. Refusing
/// lets the caller render the row without pretending it works — and guessing a
/// meaning for a token nobody defined is the move that made `__all__` a type in
/// the other port.
///
/// `checked` is unused today because the one declared action, `All`, does not
/// read the current set. It is a parameter because the next one will: solo,
/// invert and *check every type* are all functions of what is already checked.
func layersCheckedAfterAction(_ action: String, _ checked: Set<String>) -> Set<String>? {
    switch action {
    // `layers.yaml`: "The 'All' item at the top restores the default in one
    // click." The default is the empty set, which under the ruled semantics
    // means everything is listed.
    case "clear_layers_type_filter": return []
    default: return nil
    }
}

private func visIcon(_ vis: Visibility) -> String {
    switch vis {
    case .preview: return "\u{25C9}"
    case .outline: return "\u{25D0}"
    case .invisible: return "\u{25CB}"
    }
}

private func pathToString(_ path: ElementPath) -> String {
    path.map(String.init).joined(separator: ",")
}

private func cycleVisibility(_ vis: Visibility) -> Visibility {
    vis.cycled
}

/// The thumbnail's body with the gradients it paints with, in a `<defs>`
/// (flask STATUS-flask §911: without them a gradient fill drew blank). Each
/// gradient id is renamed `jt<FNV-1a of its own markup>-<n>`: the web inlines
/// every row into one page, where ids are global, and an id derived from the
/// gradient itself makes two thumbnails collide only when they define the same
/// gradient, which is harmless. Twin of Rust's `element_preview::body_with_defs`.
func thumbnailBodyAndDefs(_ elem: Element) -> (defs: String, body: String) {
    let (body0, defs0) = elementSvgWithDefs(elem, indent: "")
    if defs0.isEmpty { return ("", body0) }
    var body = body0
    var defs: [String] = []
    for (i, d) in defs0.enumerated() {
        var h: UInt32 = 0x811c9dc5
        for byte in d.utf8 { h = (h ^ UInt32(byte)) &* 0x01000193 }
        let old = "jas-g\(i + 1)"
        let new = "jt" + String(h, radix: 16) + "-\(i + 1)"
        defs.append(d.replacingOccurrences(of: "id=\"\(old)\"", with: "id=\"\(new)\""))
        body = body.replacingOccurrences(of: "url(#\(old))", with: "url(#\(new))")
    }
    return ("<defs>" + defs.joined() + "</defs>", body)
}

func thumbnailBodyWithDefs(_ elem: Element) -> String {
    let (defs, body) = thumbnailBodyAndDefs(elem)
    return defs + body
}

/// Build a fitted-viewBox SVG fragment for a single element.
/// Internal rather than `private` so `LayersThumbnailNamespaceTests` can
/// assert its output. Being unreachable is why the undeclared-prefix defect
/// shipped: nothing could look at what this function emitted.
func buildPreviewSvg(_ elem: Element) -> String {
    // Where the element is DRAWN: the body carries its own `transform`, so the
    // stored box alone frames a turned shape's unturned place (row 521).
    let b = boxInParent(elem, elem.bounds)
    if !b.width.isFinite || !b.height.isFinite || b.width <= 0 || b.height <= 0 {
        return ""
    }
    // `elementSvg` writes every coordinate in px (pt x 96/72), so the viewBox
    // takes the same scale or the content overruns it by a third (the twin of
    // jas_dioxus's `tree_preview_svg`; LayersThumbnailBoxTests).
    let ptToPx = 96.0 / 72.0
    let x = b.x * ptToPx, y = b.y * ptToPx, w = b.width * ptToPx, h = b.height * ptToPx
    let pad = max(max(w, h) * 0.02, 0.5)
    let vb = "\(x - pad) \(y - pad) \(w + 2 * pad) \(h + 2 * pad)"
    let inner = thumbnailBodyWithDefs(elem)
    // DECLARES xmlns:inkscape: the element serializer emits `inkscape:label`
    // for any NAMED element, and an undeclared prefix is invalid XML that a
    // strict parser rejects whole. Same lesson this codebase already recorded
    // for `jas:`; found by JYH when console noise appeared right after
    // renaming became possible on every element.
    return #"<svg xmlns="http://www.w3.org/2000/svg" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" xmlns:jas="urn:jas:1" viewBox=""# + vb + #"" preserveAspectRatio="xMidYMid meet">"# + inner + "</svg>"
}

/// SwiftUI view that renders an element as a fitted SVG thumbnail.
/// NSImage natively parses SVG data on recent macOS.
struct ElementThumbnail: View {
    let elem: Element
    let size: CGFloat

    var body: some View {
        let svg = buildPreviewSvg(elem)
        ZStack {
            Rectangle().fill(SwiftUI.Color.white)
            if let data = svg.data(using: .utf8),
               let img = NSImage(data: data) {
                Image(nsImage: img)
                    .resizable()
                    .aspectRatio(contentMode: .fit)
                    .padding(1)
            }
        }
        .frame(width: size, height: size)
        .overlay(Rectangle().stroke(SwiftUI.Color.gray, lineWidth: 1))
    }
}

/// Whether a row's lock is drawn: a closed one always, an open one under the
/// pointer or with the focus (LAYERS.md, A row).
func lockShows(locked: Bool, hovered: Bool, focused: Bool) -> Bool { locked || hovered || focused }

/// Flat row descriptor used when rendering the tree. Pre-computing this
/// list lets us apply filters (search, type, isolation) without recursive
/// SwiftUI views.
struct FlatRow: Identifiable {
    let id: String
    let path: ElementPath
    let elem: Element
    let depth: Int
    let isContainer: Bool
    let isCollapsed: Bool
    let layerColor: String
    /// True when this row survives only because a DESCENDANT needs it.
    ///
    /// Both filters carry ancestors of surviving rows, because a tree cannot
    /// draw a child without its parent. Those rows are scaffolding, not
    /// content: JYH ruled 2026-07-30 that they are CARRIED, NEVER MATCHED, and
    /// render dimmed. Twin of jas_dioxus's `TreeRow::ancestor_only`.
    ///
    /// layers.yaml has declared the convention since April and no port ever
    /// implemented it — the `opacity` bind lives in `lp_tree`'s row template
    /// (`do`), which this native tree does not read. (Since item 38 the panel
    /// plan expands it, but the first cut binds no search state.)
    var ancestorOnly: Bool = false
}

/// Row 343: a native Layers row's eye, lock or twirl glyph named as a BUTTON
/// by the spec (`treeRowButtonLabels`); with no name it stays as drawn.
/// Row 360: a button an assistive client can PRESS, too: AXPress performs
/// `action`, the glyph's tap, as the dock tab's `accessibilityAction` does.
/// The harness's `keyboard` verb (AXPRESS) is its arm.
extension View {
    @ViewBuilder
    func treeRowButton(_ name: String?, action: @escaping () -> Void) -> some View {
        if let name {
            self.accessibilityLabel(name).accessibilityAddTraits(.isButton)
                .accessibilityAction { action() }
        } else {
            self
        }
    }

    /// Row 752: a colour swatch that is a button (`swatchIsButton`): a Tab
    /// stop that Space presses, a button to an assistive client, which can
    /// press it too. A dead one (its `bind.disabled` is true) takes no focus,
    /// no key and no tap, and looks the same: a shape is not dimmed.
    @ViewBuilder
    func swatchButton(_ button: Bool, dead: Bool, press: @escaping () -> Void) -> some View {
        if button {
            self.buttonKeyPress(press)
                .accessibilityAddTraits(.isButton)
                .accessibilityAction { press() }
                .disabled(dead)
        } else {
            self
        }
    }

    /// A view drawn as a Text with a tap gesture, put in the keyboard focus
    /// order and pressed by Space, as a Mac button is, where `onKeyPress`
    /// exists (macOS 14; on 13 the view is as it was). `.activate` focus is
    /// the button kind: Tab reaches it only while keyboard navigation is on.
    /// Its users are Texts ON PURPOSE (a SwiftUI Button takes the mouse-down,
    /// so a drag that starts on it never begins): row 353's Layers row eye,
    /// lock and twirl, and row 358's dock tab (DockPanelView.tabButton).
    /// Return is not bound: it is the tree's rename key (layers.yaml), and a
    /// Mac button's key is Space.
    @ViewBuilder
    func buttonKeyPress(_ action: @escaping () -> Void) -> some View {
        if #available(macOS 14, *) {
            self.focusable(interactions: .activate)
                .onKeyPress(.space) { buttonKeyPressHandle(action); return .handled }
        } else {
            self
        }
    }
}

/// Row 358: what Space on a focused ``View/buttonKeyPress(_:)`` view does:
/// it schedules `action` (one main-queue turn by default) and never runs it
/// inside the key handler. Read live on the Mac test box (12-01): a dock
/// tab's `selectTab` writes the layout through a `@Binding`, and that write
/// made INSIDE `onKeyPress` did not take (read back unchanged in the same
/// call), while the same call from the tab's accessibility action did, and
/// the same write deferred one turn did. The Layers row buttons write the
/// Model, a reference, so they worked either way; every user defers, so a new
/// one cannot meet the binding case. Arms: `ButtonKeyPressTests`.
func buttonKeyPressHandle(_ action: @escaping () -> Void,
                          schedule: (@escaping () -> Void) -> Void = { DispatchQueue.main.async(execute: $0) }) {
    schedule(action)
}

struct TreeViewContent: View {
    @ObservedObject var model: Model
    /// The dock's dialog callbacks, so a row menu item that opens a dialog
    /// (Options for Layer...) opens the yaml dialog as the panel menu does.
    var onDialogWrite: ((String, Any?) -> Void)? = nil
    var onStoreDialogOpened: ((CGPoint?) -> Void)? = nil
    var onStoreDialogClosed: (() -> Void)? = nil
    /// Row 316 (309d) step 3: the spec's `lp_tree` node, whose templates name
    /// each row and its select square (`treeRowAxLabels`); empty names none.
    var treeSpec: [String: Any] = [:]
    /// Row 338: whether each row's thumbnail is hidden from VoiceOver, as the
    /// spec's `lp_preview` says (`treePreviewIsDecoration`).
    private var previewHidden: Bool { treePreviewIsDecoration(treeSpec) }
    /// The collapsed containers, the panel selection and the row being renamed
    /// are the Layers panel's STORE values (`panel.collapsed_paths`,
    /// `panel.layers_panel_selection`, `panel.renaming_element`), the ones
    /// layers.yaml's actions and keyboard rows read and write. They were
    /// view-lived `@State` until 2026-10-28, with only the selection mirrored
    /// out, so a YAML twirl, rename or arrow key changed state this tree never
    /// drew (STATUS-jas item 8 class L, step 2b). Each write bumps
    /// `panelStateVersion`, which redraws this view.
    private var collapsed: Set<ElementPath> {
        get { layersCollapsedPaths(model: model) }
        nonmutating set { setLayersCollapsedPaths(model: model, newValue) }
    }
    private var panelSelection: Set<ElementPath> {
        get { Set(layersPanelSelection(model: model)) }
        nonmutating set { setLayersPanelSelection(model: model, newValue) }
    }
    private var renamingPath: ElementPath? {
        get { layersRenamingPath(model: model) }
        nonmutating set { setLayersRenamingPath(model: model, newValue) }
    }
    /// The Shift-click range anchor stays view state: layers.yaml declares no
    /// key for it.
    @State private var panelSelectionAnchor: ElementPath? = nil
    /// The rename field must TAKE the keyboard when it appears. jas_dioxus sets
    /// `autofocus` on its rename input AND calls `.focus()` explicitly, with a
    /// comment noting the browser blocks autofocus when something else already
    /// holds focus. SwiftUI has the same problem and no default answer: without
    /// this the field appears, looks editable, and swallows every keystroke
    /// because focus is still on the tree.
    @FocusState private var renameFieldFocused: Bool
    /// The row whose lock has the keyboard's focus.
    @FocusState private var focusedLock: ElementPath?
    @State private var editingName: String = ""
    /// The row under a drag of rows of this tree, and where they would land.
    @State private var dropMark: LayersPanel.DropMark? = nil
    /// The rows that a drag took up from this tree, whatever is selected
    /// later. Empty when none began here, so that another one's is refused.
    @State private var dragged: Set<ElementPath> = []
    /// `panel.search_query` / `panel.type_filter`, read from the store rather
    /// than held in view-lived `@State`. lp_tree DECLARES both binds and this
    /// port honoured neither -- it drew its own search field and its own menu
    /// into a state no YAML write could reach (council Q3.1 / Q3.2).
    private var searchQuery: String {
        (model.stateStore.getPanel("layers_panel_content", "search_query") as? String) ?? ""
    }
    private var checkedTypes: Set<String> {
        Set((model.stateStore.getPanel("layers_panel_content", "type_filter")
             as? [String]) ?? [])
    }
    /// The Layers isolation stack is the DOCUMENT's (`Model.layersIsolationStack`),
    /// the same one the panel-menu actions write and the Partial Selection
    /// probe reads. It was a view-private `@State` until route 4 slice 3b, so
    /// entering isolation from this tree's context menu never reached the
    /// canvas, and entering from the panel menu never scoped this tree. Rust
    /// keeps one stack per tab's `Model` likewise.
    private var isolationStack: [ElementPath] {
        get { model.layersIsolationStack }
        nonmutating set { model.layersIsolationStack = newValue }
    }
    @FocusState private var treeFocused: Bool
    /// Whether the tree's Delete monitor holds the keys (row 208 R4). An
    /// `@State`, not `treeFocused`: the monitor is an escaping closure made in
    /// `onAppear`, and a build that set `treeFocused` from it on a row press
    /// still ignored Delete on the Mac test box (11-24); `hoveredRow`, an
    /// `@State`, reads live in the same closure.
    @State private var treeHasKeys = false
    /// The row under the pointer, so the event monitor can select it on a
    /// secondary press (row 142). Cleared when the pointer leaves that row.
    @State private var hoveredRow: ElementPath? = nil
    // Tracks current modifier keys from an NSEvent monitor (macOS).
    @State private var modifierFlags: NSEvent.ModifierFlags = []

    private func elementChildrenStatic(_ elem: Element) -> [Element]? {
        switch elem {
        case .group(let g): return g.children
        case .layer(let l): return l.children
        default: return nil
        }
    }

    private func isContainerElem(_ elem: Element) -> Bool {
        switch elem {
        case .group, .layer: return true
        default: return false
        }
    }

    // The type token and the keep-set both live at module scope now, beside
    // `elementDisplayName`, so `LayersTypeFilterTests` can assert them — see
    // `layersTypeValue`. A private method here could only be reached by
    // rendering the view.

    private func flatten(_ doc: Document) -> [FlatRow] {
        var out: [FlatRow] = []
        func walk(_ children: [Element], depth: Int, prefix: ElementPath, color: String) {
            for i in children.indices.reversed() {
                let elem = children[i]
                let path = prefix + [i]
                let isCont = isContainerElem(elem)
                let isColl = collapsed.contains(path)
                let myColor = rowLayerColor(elem, indexAtTop: path.count == 1 ? i : nil, inherited: color)
                let id = path.map(String.init).joined(separator: "_")
                out.append(FlatRow(id: id, path: path, elem: elem, depth: depth,
                                   isContainer: isCont, isCollapsed: isColl, layerColor: myColor))
                if isCont && !isColl, let kids = elementChildrenStatic(elem) {
                    walk(kids, depth: depth + 1, prefix: path, color: myColor)
                }
            }
        }
        // Top-level layers as Element.layer
        let topElements = doc.layers.map { Element.layer($0) }
        walk(topElements, depth: 0, prefix: [], color: "#4a90d9")
        return out
    }

    private func applyFilters(_ rows: [FlatRow]) -> [FlatRow] {
        var result = rows
        // Type filter
        // `panel.type_filter` holds the CHECKED types (JYH, council
        // 2026-07-30); the keep-computation wants their complement. Empty stays
        // empty -- nothing checked means everything shown, the ruling's one
        // exception and the declared default.
        let hidden = layersHiddenFromChecked(checkedTypes)
        if !hidden.isEmpty {
            let keep = layersTypeFilterKeep(
                result.map { (path: $0.path, typeValue: layersTypeValue($0.elem)) },
                hidden: hidden)
            // Present on its OWN account = its type is checked. Anything else
            // that survived is here only to reach a descendant.
            for i in result.indices where hidden.contains(layersTypeValue(result[i].elem)) {
                result[i].ancestorOnly = true
            }
            result = result.filter { keep.contains($0.path) }
        }
        // Isolation filter
        if let root = isolationStack.last {
            result = result.compactMap { r in
                guard r.path.count > root.count,
                      Array(r.path.prefix(root.count)) == root else { return nil }
                return FlatRow(id: r.id, path: r.path, elem: r.elem,
                               depth: r.depth - root.count,
                               isContainer: r.isContainer, isCollapsed: r.isCollapsed,
                               layerColor: r.layerColor)
            }
        }
        // Search filter
        let q = searchQuery.lowercased()
        if !q.isEmpty {
            // ANCESTORS ARE CARRIED, NEVER MATCHED. Scaffolding must not
            // answer a search, or a group named "sunset" satisfies a query for
            // "sun" while the type filter says containers are not content —
            // and an artist asking for circles named sun gets a group row and
            // no circles.
            let matching = Set(result.filter {
                let (n, _) = elementDisplayName($0.elem)
                return !$0.ancestorOnly && n.lowercased().contains(q)
            }.map { $0.path })
            var keep = matching
            for p in matching {
                for i in 1..<p.count { keep.insert(Array(p.prefix(i))) }
            }
            for i in result.indices where !matching.contains(result[i].path) {
                result[i].ancestorOnly = true
            }
            result = result.filter { keep.contains($0.path) }
        }
        return result
    }

    var body: some View {
        let doc = model.document
        let selectedPaths = doc.selectedPaths
        // The reveal (a selection inside a collapsed group opens its
        // ancestors) is NOT done here: the draw never writes the store. A
        // selection change runs actions.yaml's `scroll_to_selected` from
        // `Model.document`'s setter (row 78, `revealLayersSelection`).
        let rows = applyFilters(flatten(doc))
        let lineAt = dropMark?.lineAt(rows.map(\.path))
        // Row 316 (309d): each row's and square's accessible names, from the
        // spec's templates over the engine's own row for that path.
        var axLabels: [ElementPath: (row: String?, square: String?)] = [:]
        // Row 343: each row's eye, lock and twirl, named from the spec.
        var btnLabels: [ElementPath: [String?]] = [:]
        for r in elementTree(doc) {
            if let rawP = r["path"] as? [Any] {
                let p = rawP.compactMap { jsonInt($0) }
                if p.count == rawP.count {
                    axLabels[p] = treeRowAxLabels(treeSpec, row: r)
                    btnLabels[p] = treeRowButtonLabels(treeSpec, row: r)
                }
            }
        }
        let firstSelected = selectedPaths.sorted(by: { $0.lexicographicallyPrecedes($1) }).first
        return VStack(spacing: 0) {
            // NO SEARCH BAR HERE. `layers.yaml` declares `lp_search_bar` --
            // `lp_search_input` plus `lp_filter_button` -- as siblings of this
            // tree, and this view used to draw its OWN copies of both. The
            // artist saw the search box twice and two filter controls, one of
            // them the inert grey placeholder the YAML widget rendered as.
            // Council Q3.2: the declared widgets are the only ones now.
            //
            // NO BREADCRUMB HERE either (row 210): `lp_breadcrumb` is declared
            // above this tree, and with the native tree running again (#1056)
            // both drew. Its chevron's exit reaches the model-held stack since
            // row 210's dispatch fix (formsTheDeclaredBreadcrumbChevronExitsIsolation).
            ScrollViewReader { proxy in
                ScrollView {
                    VStack(spacing: 0) {
                        ForEach(rows) { row in
                            rowView(row: row, selectedPaths: selectedPaths, lineAt: lineAt,
                                    ax: axLabels[row.path] ?? (nil, nil),
                                    btn: btnLabels[row.path] ?? [nil, nil, nil])
                                .id(row.id)
                        }
                    }
                }
                .onChange(of: firstSelected) { newVal in
                    if let p = newVal {
                        let rowId = p.map(String.init).joined(separator: "_")
                        withAnimation { proxy.scrollTo(rowId, anchor: .center) }
                    }
                }
            }
        }
        .focusable()
        .focused($treeFocused)
        // layers.yaml's `keyboard:` rows (STATUS-jas item 8 class L, step 2b):
        // the arrows, F2, Enter, Escape and ⌘A resolve and dispatch through
        // `LayersPanel.treeKey`, writing the store this view draws from. Not
        // while the rename field holds the keyboard (the web's input guard).
        // Delete/Backspace stay in the monitor below (`keyboardDelete`, with the
        // last-layer rule); the orphan confirm is `delete_layer_selection`'s own
        // YAML since row 327, so either route asks.
        .modifier(LayersTreeKeys { chord in
            guard !renameFieldFocused else { return false }
            return LayersPanel.treeKey(chord, model: model)
        })
        .onAppear {
            // NSEvent local monitor to capture modifier keys during mouse events.
            // Also handles Delete when the tree is focused. Escape and Cmd-A are
            // layers.yaml's rows now (`LayersTreeKeys` above): Escape cancels a
            // rename or pops one isolation level exactly as this arm did, and
            // Cmd-A selects the visible rows within the isolation, where this
            // arm took every element path.
            NSEvent.addLocalMonitorForEvents(matching: [.flagsChanged, .leftMouseDown, .rightMouseDown, .keyDown]) { evt in
                modifierFlags = evt.modifierFlags
                // Row 142 / row 257 D3: a secondary press (right-click, or
                // Control-click) sends the row's `secondary_press` BEFORE
                // AppKit builds the row's context menu; layers.yaml decides
                // the selection the menu acts on.
                let secondary = evt.type == .rightMouseDown
                    || (evt.type == .leftMouseDown && evt.modifierFlags.contains(.control))
                if secondary, let row = hoveredRow {
                    LayersRowMenu.secondaryPress(row, model: model)
                }
                // Row 208 R4: a press on a row gives the tree the keys, a press
                // elsewhere takes them away, and a rename keeps them in its
                // field. `renamingPath` is the store's, so it reads live here.
                let keys = LayersTreeFocus.afterEvent(evt.type, onRow: hoveredRow != nil,
                                                      focused: treeHasKeys,
                                                      renaming: renamingPath != nil)
                if keys != treeHasKeys { treeHasKeys = keys }
                if evt.type == .keyDown && treeHasKeys {
                    if evt.keyCode == 51 || evt.keyCode == 117 {
                        // 51 = Delete (backspace), 117 = Forward Delete
                        performDeleteSelection()
                        return nil
                    }
                    // The layers.yaml keys (arrows, F2, Enter, Escape, ⌘A): a
                    // click gives the tree no SwiftUI focus, so `LayersTreeKeys`'
                    // `onKeyPress` never runs after one (row 208, read live).
                    // Sent here through the same table; consumed only when a
                    // row takes it.
                    if renamingPath == nil,
                       let chord = layersTreeKeyChord(characters: evt.charactersIgnoringModifiers ?? "",
                                                      flags: evt.modifierFlags),
                       LayersPanel.treeKey(chord, model: model) {
                        return nil
                    }
                }
                return evt
            }
        }
    }

    /// The rows `dragged` are over the row `path`, `at` of its height
    /// from its top: mark where they would land. Whether they may go there.
    private func dragOver(_ path: ElementPath, at: Double) -> Bool {
        let landing = dragged.isEmpty ? nil : LayersPanel.landing(
            model.document, dragged, over: path, at: at,
            filtering: !searchQuery.isEmpty || !checkedTypes.isEmpty)
        let next = landing.map { LayersPanel.DropMark(over: path, landing: $0) }
        if next != dropMark {
            dropMark = next
            // The middle of a collapsed container opens it after 500 ms, while
            // the pointer is still there.
            if landing?.zone == .into, collapsed.contains(path) {
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) {
                    if dropMark?.over == path, dropMark?.landing.zone == .into { collapsed.remove(path) }
                }
            }
        }
        return landing != nil && landing?.refused == nil
    }

    private func performDrop() -> Bool {
        defer { dropMark = nil; dragged = [] }
        guard let to = dropMark?.landing,
              let landed = LayersPanel.drop(dragged, to: to, model: model) else { return false }
        panelSelection = Set(landed)
        panelSelectionAnchor = nil
        return true
    }

    private func handleRowTap(path: ElementPath) {
        let shift = modifierFlags.contains(.shift)
        let cmd = modifierFlags.contains(.command)
        if shift, let anchor = panelSelectionAnchor {
            // Range selection in visual order (flat row list).
            let rows = applyFilters(flatten(model.document))
            let allPaths = rows.map { $0.path }
            if let a = allPaths.firstIndex(of: anchor),
               let c = allPaths.firstIndex(of: path) {
                let (lo, hi) = a <= c ? (a, c) : (c, a)
                panelSelection = Set(allPaths[lo...hi])
            } else {
                panelSelection = [path]
            }
        } else if cmd {
            if panelSelection.contains(path) { panelSelection.remove(path) }
            else { panelSelection.insert(path) }
            panelSelectionAnchor = path
        } else {
            panelSelection = [path]
            panelSelectionAnchor = path
        }
    }

    /// The square: this element alone; with Cmd or Ctrl it comes in or goes
    /// out; with Shift the rows shown from the one last selected to this one.
    private func handleSquareTap(path: ElementPath) {
        let keys = modifierFlags
        let had = model.document.selection
        let now: Selection
        if keys.contains(.shift) {
            now = layersSquareRange(applyFilters(flatten(model.document)).map(\.path),
                                    selected: had.map(\.path), clicked: path).map { ElementSelection.all($0) }
        } else if keys.contains(.command) || keys.contains(.control) {
            now = had.contains { $0.path == path } ? had.filter { $0.path != path } : had + [.all(path)]
        } else {
            now = [.all(path)]
        }
        Controller(model: model).setSelection(now)
    }

    private func handleEyeTap(path: ElementPath) {
        LayersPanel.eyeClick(path: path, option: modifierFlags.contains(.option), model: model)
    }

    /// Delete/Backspace in the tree: through the panel dispatch
    /// (``LayersPanel/keyboardDelete``, STATUS-jas row 141), which runs
    /// `delete_layer_selection`, whose YAML holds the orphan gate (row 327).
    private func performDeleteSelection() {
        LayersPanel.keyboardDelete(model: model, onDialogOpened: { onStoreDialogOpened?(nil) })
    }

    @ViewBuilder
    private func rowView(row: FlatRow, selectedPaths: Set<ElementPath>, lineAt: ElementPath?,
                         ax: (row: String?, square: String?) = (nil, nil),
                         btn: [String?] = [nil, nil, nil]) -> some View {
        let elem = row.elem
        let path = row.path
        // AT OR UNDER a selected path, not an exact match: selecting a group
        // marks its members' rows too (RULED 2026-07-29). The shorthand is
        // expanded here rather than in the stored selection.
        let isSelected = pathIsSelectedOrUnder(selectedPaths, path)
        let isPanelSelected = panelSelection.contains(path)
        let (name, isNamed) = elementDisplayName(elem)
        let vis = elem.visibility
        let locked = elem.isLocked
        HStack(spacing: 2) {
            // The eye and the lock stand before the indent, so that both are
            // straight columns whatever the depth (LAYERS.md, A row).
            // Row 353: the eye, lock and twirl take keyboard focus and Space
            // (`buttonKeyPress`), and stay Texts with a tap gesture. A
            // SwiftUI Button takes the mouse-down, so a row drag that starts
            // on one never begins (read live: main moves a row dragged by its
            // eye, a Button build did not); the dock tab is a Text for the
            // same reason (DockPanelView.tabButton). The harness's `keyboard`
            // verb is their arm.
            // Eye — supports Option-click for solo/unsolo
            let toggleLock = {
                // The save/restore dance that used to stand here went with
                // materialization (transcripts/LAYER_STRUCTURE.md §13): a
                // lock now writes ONE flag and reaches the contents by
                // inheritance, so there is nothing to remember — and the
                // `@State` table it lived in was VIEW-lived, so a later
                // unlock after the panel had been torn down silently failed
                // to restore anything anyway (D5b).
                // Undoable lock toggle: editDocument self-brackets one step.
                model.editDocument(model.document.togglingElementLock(at: path))
            }
            SwiftUI.Text(visIcon(vis))
                .frame(width: 16, height: 16)
                .onTapGesture { handleEyeTap(path: path) }
                .treeRowButton(btn[0]) { handleEyeTap(path: path) }
                .buttonKeyPress { handleEyeTap(path: path) }
                .fifoTarget("layers_eye_" + path.map(String.init).joined(separator: "_"))
            // Lock. The open one of an unlocked row is blank until the pointer
            // is over the row or the lock has the focus; its place takes the
            // press all the same.
            SwiftUI.Text(locked ? "\u{1F512}" : "\u{1F513}")
                .opacity(lockShows(locked: locked, hovered: hoveredRow == path, focused: focusedLock == path) ? 1 : 0)
                .frame(width: 16, height: 16)
                .contentShape(Rectangle())
                .onTapGesture { toggleLock() }
                .treeRowButton(btn[1]) { toggleLock() }
                .buttonKeyPress { toggleLock() }
                .focused($focusedLock, equals: path)
            if row.depth > 0 {
                Spacer().frame(width: CGFloat(row.depth * 16))
            }
            // Twirl or gap
            if row.isContainer {
                let isColl = collapsed.contains(path)
                let twirl = {
                    if collapsed.contains(path) { collapsed.remove(path) }
                    else { collapsed.insert(path) }
                }
                SwiftUI.Text(isColl ? "\u{25B6}" : "\u{25BC}")
                    .frame(width: 16, height: 16)
                    .onTapGesture { twirl() }
                    .treeRowButton(btn[2]) { twirl() }
                    .buttonKeyPress { twirl() }
            } else {
                Spacer().frame(width: 16)
            }
            // Preview thumbnail. Row 338: hidden from VoiceOver as the spec's
            // `lp_preview` says (`treePreviewIsDecoration`): the name text
            // beside it names the row.
            ElementThumbnail(elem: elem, size: 24)
                .accessibilityHidden(previewHidden)
            // Name — inline TextField when renaming, Text otherwise
            if renamingPath == path {
                TextField("", text: $editingName, onCommit: {
                    // ANY element kind, not just Layer (council O4, 2026-07-30).
                    // `Element.withName` is clone-then-mutate for every case and
                    // normalizes the empty string to nil, matching jas_dioxus's
                    // `elem.common_mut().name = if empty { None } else { Some }`.
                    // A rename speaks to the NAME and preserves the rest — the
                    // rebuild this pattern replaced named 6 of Layer's 11 stored
                    // fields and destroyed id, blend mode, mask and both opacity
                    // flags on every rename.
                    let e = model.document.getElement(path)
                    // Undoable rename: editDocument self-brackets one step.
                    model.editDocument(
                        model.document.replaceElement(path, with: e.withName(editingName)))
                    renamingPath = nil
                })
                .textFieldStyle(.plain)
                .font(.system(size: 11))
                .frame(maxWidth: .infinity, alignment: .leading)
                .focused($renameFieldFocused)
                // Deferred one turn: written inside onAppear the focus did not
                // take, so the field never had the keyboard (row 208, read live
                // 11-24: Escape did not cancel and Return did not commit).
                .onAppear { DispatchQueue.main.async { renameFieldFocused = true } }
                .onExitCommand { renamingPath = nil }
            } else {
                SwiftUI.Text(name)
                    .font(.system(size: 11))
                    .foregroundColor(isNamed ? SwiftUI.Color.white : SwiftUI.Color.gray)
                    // A row carried only to reach a descendant is SCAFFOLDING,
                    // not content. The convention layers.yaml has declared
                    // since April and no port has ever run:
                    // `opacity: if node.search_ancestor_only then 0.5 else 1.0`.
                    .opacity(row.ancestorOnly ? 0.5 : 1.0)
                    .lineLimit(1)
                    .truncationMode(.tail)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    // WITHOUT THIS the tap target is the glyphs alone: a Text
                    // stretched by `.frame(maxWidth: .infinity)` does not accept
                    // taps across the space it occupies, so double-clicking a
                    // short name -- or anywhere right of it -- did nothing.
                    // renderColorSwatch in this same file has carried
                    // `.contentShape(Rectangle())` for its double-tap all along;
                    // the tree row never got it.
                    .contentShape(Rectangle())
                    .onTapGesture(count: 2) {
                        // Double-click renames ANY row. `elementDisplayName`
                        // has always SHOWN every element's name, so gating the
                        // edit to Layers meant this port displayed a name it
                        // refused to let you change.
                        editingName = elem.name ?? ""
                        renamingPath = path
                    }
                    // The first click at once: the row's own tap, below, waits
                    // for a second one here, and by then a drag of another row
                    // or a Cmd-click has gone by the rows selected before.
                    .simultaneousGesture(TapGesture().onEnded { handleRowTap(path: path) })
            }
            // Select square
            Rectangle()
                .fill(isSelected ? SwiftUI.Color.blue : SwiftUI.Color.clear)
                .overlay(Rectangle().stroke(SwiftUI.Color.gray, lineWidth: 1))
                .frame(width: 12, height: 12)
                // Row 308 (M9 sitting, desk AIA): a CLEAR fill is not
                // hit-testable, so a click inside an unselected square fell
                // through to the row's own tap (panel selection) and only the
                // 1-pt border or a selected (filled) square took it. The whole
                // square is the target.
                .contentShape(Rectangle())
                // Row 316 (309d): the square's accessible name, the spec's
                // `lp_select` summary for this row ("Select Layer 1").
                .accessibilityElement(children: .ignore)
                .modifier(YamlElementView.YamlAxLabelModifier(label: ax.square))
                .onTapGesture {
                    handleSquareTap(path: path)
                }
        }
        .frame(height: 24)
        .padding(.horizontal, 4)
        .background(isPanelSelected ? SwiftUI.Color.blue.opacity(0.3) : SwiftUI.Color.clear)
        .overlay { dropMarkView(row: row, lineAt: lineAt) }
        .contentShape(Rectangle())
        // Row 316 (309d): the row is its own accessibility element CONTAINING
        // its controls, named by the spec's row summary for this row.
        .accessibilityElement(children: .contain)
        .modifier(YamlElementView.YamlAxLabelModifier(label: ax.row))
        // A harness finds a row by this (row 208: the FIFO's `events` posts a
        // right-click at its centre). Inert without `--test-fifo`.
        .fifoTarget("layers_row_" + path.map(String.init).joined(separator: "_"))
        .onTapGesture {
            handleRowTap(path: path)
        }
        .onHover { inside in
            if inside { hoveredRow = path } else if hoveredRow == path { hoveredRow = nil }
            FifoLive.layersHoveredRow = hoveredRow  // the FIFO's `hover` (row 208)
        }
        .contextMenu {
            // Row 141 part 3: layers.yaml's `context_menu:`, drawn in this
            // row's scope and run through the engine's door (LayersRowMenu).
            if let menu = LayersRowMenu.at(path, model: model) {
                ForEach(Array(menu.entries.enumerated()), id: \.offset) { _, entry in
                    switch entry {
                    case .separator:
                        Divider()
                    case .item(let label, let enabled, let index):
                        Button(label) {
                            menu.pick(index, model: model, onDialogWrite: onDialogWrite,
                                      onDialogOpened: { onStoreDialogOpened?(nil) },
                                      onDialogClosed: onStoreDialogClosed)
                        }
                        .disabled(!enabled)
                    }
                }
            }
        }
        .onDrag {
            if !panelSelection.contains(path) { panelSelection = [path] }
            dragged = panelSelection
            return NSItemProvider(object: pathToString(path) as NSString)
        }
        .onDrop(of: ["public.text"], delegate: LayersRowDropDelegate(
            over: { dragOver(path, at: $0.y / 24) },
            left: { if dropMark?.over == path { dropMark = nil } },
            drop: performDrop))
    }

    /// Where the dragged rows would land: a line at the edge of the row, from
    /// the depth they would have, or the outline of the container they would go
    /// into. Where they may not go, nothing but the pointer.
    @ViewBuilder
    private func dropMarkView(row: FlatRow, lineAt: ElementPath?) -> some View {
        if let mark = dropMark, mark.landing.refused == nil {
            if mark.landing.zone == .into {
                if mark.over == row.path { Rectangle().strokeBorder(SwiftUI.Color.blue, lineWidth: 2) }
            } else if lineAt == row.path {
                Rectangle().fill(SwiftUI.Color.blue).frame(height: 2)
                    .padding(.leading, CGFloat(40 + mark.landing.parent.count * 16 - isolationDepth * 16))
                    .frame(maxHeight: .infinity, alignment: mark.landing.zone == .before ? .top : .bottom)
            }
        }
    }

    private var isolationDepth: Int { isolationStack.last?.count ?? 0 }

    // MARK: - Context menu actions

}

/// Top-level view that renders a panel's YAML content.
struct YamlPanelBodyView: View {
    let contentSpec: [String: Any]
    let context: [String: Any]
    var model: Model?
    /// ID of the panel whose scope is active in `context["panel"]`.
    /// Widget write-backs inside this body route to
    /// `model.stateStore.setPanel(panelId, ...)`.
    var panelId: String?
    /// Active theme — passed down to ``icon_button`` so it can tint
    /// `currentColor` SVG fills/strokes via ``WorkspaceIcon``.
    var theme: Theme? = nil
    /// Flyout-scoped icon default (28) forwarded to the body's
    /// ``YamlElementView``. Nil for panels (they keep the 20pt default);
    /// the non-modal tool-alternates flyout sets it. See
    /// ``YamlElementView/flyoutIconDefault``.
    var flyoutIconDefault: CGFloat? = nil
    /// Dialog overlays supply this so dialog-bound widgets can write
    /// back to the SwiftUI dialog state. Panels leave it nil.
    var onDialogWrite: ((String, Any?) -> Void)? = nil
    /// Forwarded to ``YamlElementView/onStoreDialogOpened`` — fires
    /// after a widget effect transitions the store's dialog id, so
    /// DockPanelView can copy the new dialog state into its SwiftUI
    /// overlay binding (mirrors `dispatchWithDialogBridge` for the
    /// menu path). The optional ``CGPoint`` carries a popover anchor
    /// (only the toolbar long-press path supplies one; panels pass nil).
    var onStoreDialogOpened: ((CGPoint?) -> Void)? = nil
    /// Forwarded close-side bridge — fires when a widget click chain
    /// closes the store's dialog (e.g. color picker OK / Cancel).
    var onStoreDialogClosed: (() -> Void)? = nil

    // MARK: - Path B (shared canonical layout) preview

    /// Whether to render panels from the shared Path B layout pass
    /// (absolute rects) instead of SwiftUI flex. Opt-in via JAS_PATH_B=1 —
    /// the human-viewable reference of the cross-app byte-gated layout pass
    /// (PATH_B_DESIGN.md §5 Phase 2). Mirrors the Rust / Flask flag.
    private func pathBEnabled() -> Bool {
        // Default-ON after the five-app sign-off; opt OUT with JAS_PATH_B=0.
        ProcessInfo.processInfo.environment["JAS_PATH_B"] != "0"
    }

    /// Panels whose composite / data-driven widgets (foreach expansions,
    /// tree rows) the v1 absolute pass cannot size yet, so they stay on the
    /// normal flex path. Matches the Rust / Flask unsupported set.
    private static let pathBExcluded: Set<String> = [
        "color_panel_content", "gradient_panel_content", "layers_panel_content",
        "swatches_panel_content", "brushes_panel_content",
    ]

    /// A leaf widget placed at its absolute rect by the Path B pass, carrying
    /// the per-leaf eval scope (`foreach`-expanded rows carry their per-row
    /// child scope) so it renders with the right data.
    private struct PathBLeaf: Identifiable {
        let id: Int
        let node: [String: Any]
        let ctx: [String: Any]
        let x: Int
        let y: Int
        let w: Int
        let h: Int
        /// The identified foreach iterations this leaf is drawn in, outermost
        /// first (``iterationChain(leafPath:repeats:)``), e.g. `["ap_list#1"]`.
        var chain: [String] = []
    }

    /// The full Path B layout for this panel: the chrome boxes (layout-only
    /// containers carrying a border/background, drawn behind), the placed
    /// leaves, and the computed panel height. Containers without chrome
    /// contribute layout only.
    private struct PathBLayout {
        let chrome: [PathBLeaf]
        let leaves: [PathBLeaf]
        let panelH: Int
        /// The rows that can be dragged to another place (`RowDrag.swift`).
        let dragged: [DragRow]
    }

    /// Run the shared layout pass and project it into placeable leaves via
    /// ``PanelLayout/renderPlan``. The plan returns, for each renderable widget,
    /// the node + the (child) scope to render it with, so `foreach`-expanded
    /// rows — whose nodes come from the `do` template, not `children` — resolve
    /// correctly (the old `node_at_path` over `children` could not reach them).
    /// Mirrors Rust `render_panel_absolute` / Flask `_render_panel_absolute`.
    private func pathBLayout() -> PathBLayout {
        // Preview: pass the live eval scope `context` so foreach lists + text
        // bindings resolve to real data. availH=0 keeps the panel content-height.
        //
        // renderPlan expects a PANEL node and reads its `content`. In the dock,
        // `contentSpec` is already the content root (no `content` key), so wrap
        // it — otherwise renderPlan sees nil content and returns nothing (the
        // panel renders empty / looks collapsed). The cross-language gate feeds a
        // full panel node, which is why it stayed green and missed this.
        let panelNode: [String: Any] = contentSpec["content"] != nil
            ? contentSpec : ["content": contentSpec]
        let plan = PanelLayout.renderPlan(panelNode, availW: 228, availH: 0, ctx: context)
        let chrome = plan.chrome.enumerated().map { (idx, leaf) in
            PathBLeaf(id: idx, node: leaf.node, ctx: leaf.ctx,
                      x: leaf.x, y: leaf.y, w: leaf.w, h: leaf.h)
        }
        let leaves = plan.leaves.enumerated().map { (idx, leaf) in
            PathBLeaf(id: idx, node: leaf.node, ctx: leaf.ctx,
                      x: leaf.x, y: leaf.y, w: leaf.w, h: leaf.h,
                      chain: iterationChain(leafPath: leaf.path, repeats: plan.repeats))
        }
        return PathBLayout(chrome: chrome, leaves: leaves, panelH: plan.height, dragged: DragRow.rows(plan.chrome))
    }

    /// The top and the height of each row the panel repeats, for its keys.
    private func rowSpans(_ leaves: [PathBLeaf]) -> [(y: Int, h: Int)] {
        Dictionary(grouping: leaves.filter { !$0.chain.isEmpty }, by: { $0.chain[0] }).values.map { row in
            let top = row.map(\.y).min() ?? 0
            return (y: top, h: (row.map { $0.y + $0.h }.max() ?? top) - top)
        }
    }

    /// A panel whose rows are dragged to another place in it.
    @ViewBuilder
    private func withDraggedRows(_ body: some View, _ pid: String, _ layout: PathBLayout) -> some View {
        if let model, !layout.dragged.isEmpty {
            body.modifier(RowsDragged(panel: pid, rows: layout.dragged,
                                      size: CGSize(width: 228, height: layout.panelH), model: model))
        } else {
            body
        }
    }

    /// The panel's keys, for a panel that has some as a whole.
    @ViewBuilder
    private func withKeys(_ body: some View, _ pid: String, _ layout: PathBLayout) -> some View {
        if let model, PanelKeys.bindsAsAWhole(pid) {
            body.modifier(PanelKeysMonitor(contentId: pid, model: model, rows: rowSpans(layout.leaves)))
        } else {
            body
        }
    }

    /// The Path B leaves at one depth of iteration layers (row 281). Leaves
    /// in no further identified iteration render directly, as they always
    /// have; the rest are grouped by their next `<foreach id>#<k>` into a
    /// full-panel layer that is its own accessibility container with that
    /// identifier, so a level-2 driver finds `ap_list#1` and then the one
    /// `ap_name` inside it. Each layer keeps the panel's coordinates, so every
    /// leaf stays at its plan rect. A panel with no identified repeat draws
    /// exactly what it drew before.
    private func pathBLayer(_ leaves: [PathBLeaf], depth: Int, panelH: Int) -> AnyView {
        let direct = leaves.filter { $0.chain.count == depth }
        var order: [String] = []
        var groups: [String: [PathBLeaf]] = [:]
        for leaf in leaves where leaf.chain.count > depth {
            let key = leaf.chain[depth]
            if groups[key] == nil { order.append(key) }
            groups[key, default: []].append(leaf)
        }
        return AnyView(SwiftUI.Group {
            ForEach(direct) { leaf in
                YamlElementView(
                    element: leaf.node, context: leaf.ctx, model: model,
                    panelId: panelId, theme: theme,
                    flyoutIconDefault: flyoutIconDefault,
                    onDialogWrite: onDialogWrite,
                    onStoreDialogOpened: onStoreDialogOpened,
                    onStoreDialogClosed: onStoreDialogClosed
                )
                .environment(\.plannedWidth, CGFloat(leaf.w))
                // Row 656: a label stands beside the middle of its field, not at
                // the top of its place, above it.
                .frame(width: CGFloat(leaf.w), height: CGFloat(leaf.h),
                       alignment: leaf.node["type"] as? String == "text" ? .leading : .topLeading)
                .allowsHitTesting(!YamlElementView.letsThePointerThrough(leaf.node))
                .offset(x: CGFloat(leaf.x), y: CGFloat(leaf.y))
            }
            ForEach(order, id: \.self) { key in
                ZStack(alignment: .topLeading) {
                    pathBLayer(groups[key] ?? [], depth: depth + 1, panelH: panelH)
                }
                .frame(width: 228, height: CGFloat(panelH), alignment: .topLeading)
                .accessibilityElement(children: .contain)
                .accessibilityIdentifier(key)
            }
        })
    }

    var body: some View {
        if pathBEnabled(), let pid = panelId, !Self.pathBExcluded.contains(pid) {
            let layout = pathBLayout()
            withKeys(withDraggedRows(ZStack(alignment: .topLeading) {
                // Chrome boxes first (behind): a layout container's
                // border/background (incl. bind.background selection
                // highlights). The node is rendered with its content keys
                // stripped so the existing renderer resolves just its chrome,
                // and at the plan's size (row 341, `chromeBoxNode`), so the
                // background fills the box. Mirrors Python
                // `_render_panel_absolute`'s chrome-node dict comprehension.
                ForEach(layout.chrome) { box in
                    YamlElementView(
                        element: YamlElementView.chromeBoxNode(box.node, w: box.w, h: box.h), context: box.ctx,
                        model: model, panelId: panelId, theme: theme,
                        flyoutIconDefault: flyoutIconDefault,
                        onDialogWrite: onDialogWrite,
                        onStoreDialogOpened: onStoreDialogOpened,
                        onStoreDialogClosed: onStoreDialogClosed
                    )
                    .frame(width: CGFloat(box.w), height: CGFloat(box.h), alignment: .topLeading)
                    .offset(x: CGFloat(box.x), y: CGFloat(box.y))
                }
                pathBLayer(layout.leaves, depth: 0, panelH: layout.panelH)
            }
            .frame(width: 228, height: CGFloat(layout.panelH), alignment: .topLeading), pid, layout), pid, layout)
            // Default foreground = theme.text, cascaded to all leaves. The flat
            // Path B ZStack has no ancestor container to inherit it from (unlike
            // the normal nested render), so widgets that rely on the inherited
            // color — selects / inputs / labels in Character & Paragraph — would
            // otherwise fall back to SwiftUI's dark default (dark-on-dark).
            // Mirrors the Rust render swap's color:var(--jas-text) on its
            // container. Widgets that set their own color still override this.
            .foregroundColor(theme.map { SwiftUI.Color(nsColor: $0.text) })
        } else {
            YamlElementView(
                element: contentSpec, context: context, model: model,
                panelId: panelId, theme: theme,
                flyoutIconDefault: flyoutIconDefault,
                onDialogWrite: onDialogWrite,
                onStoreDialogOpened: onStoreDialogOpened,
                onStoreDialogClosed: onStoreDialogClosed
            )
            .padding(4)
        }
    }
}

// MARK: - Sizes (row 645)

/// A gradient tile's side: its named size (B.9, `PanelLayout.namedSize`), else
/// large. Twin of the web's `gradient_tile_px`.
func gradientTileSide(_ element: [String: Any], _ context: [String: Any]) -> CGFloat {
    CGFloat(PanelLayout.namedSize(element, context) ?? 64)
}

/// A swatch's side: its named size (B.9, as a library's swatches say it), else
/// its `style.size`, else 16. Twin of the web's `swatch_px`.
func swatchSide(_ element: [String: Any], _ context: [String: Any]) -> CGFloat {
    if let named = PanelLayout.namedSize(element, context) { return CGFloat(named) }
    return styleNumber(element, "size") ?? 16
}

/// A number of an element's `style`, or nil.
private func styleNumber(_ element: [String: Any], _ key: String) -> CGFloat? {
    jsonNumber((element["style"] as? [String: Any])?[key]).map { CGFloat($0) }
}

/// A style dimension in points: a number, or a template that yields one in this
/// scope (row 648: a brush tile's width and height follow its menu), as the
/// shared plan reads it. nil for anything else, `"100%"` included.
func styleDimension(_ v: Any?, _ context: [String: Any]) -> CGFloat? {
    if let n = jsonNumber(v) { return CGFloat(n) }
    if let s = PanelLayout.dim(v, context) as? String, (v as? String)?.contains("{{") == true {
        return Double(s.trimmingCharacters(in: .whitespaces)).flatMap { $0.isFinite ? CGFloat($0) : nil }
    }
    return nil
}

/// The width of one tile of a wrapping `foreach`, from its template.
func wrapTileWidth(_ template: [String: Any], _ context: [String: Any]) -> CGFloat {
    switch template["type"] as? String {
    case "gradient_tile": return gradientTileSide(template, context)
    case "color_swatch": return swatchSide(template, context)
    default:
        let style = template["style"] as? [String: Any]
        return styleDimension(style?["size"], context) ?? styleDimension(style?["width"], context) ?? 16
    }
}

/// A control at its natural width while its place is that wide, and at its
/// place's width when it is not (row 646). `fixedSize` keeps the natural width
/// whatever the place, so a menu lay over its neighbour or left the dock; and a
/// menu with neither fills any place it is given.
struct NaturalWidthInItsPlace: Layout {
    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        guard let control = subviews.first else { return .zero }
        let natural = control.sizeThatFits(.unspecified)
        let width = max(0, min(natural.width, proposal.width ?? natural.width))
        return CGSize(width: width, height: control.sizeThatFits(ProposedViewSize(width: width, height: nil)).height)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        subviews.first?.place(at: bounds.origin, anchor: .topLeading,
                              proposal: ProposedViewSize(width: bounds.width, height: bounds.height))
    }
}

/// Disambiguate single-click from double-click without losing the
/// double-click when the single-click handler causes a re-render.
///
/// SwiftUI's `TapGesture(count:2).exclusively(before: TapGesture(count:1))`
/// works in isolation but breaks down when the count:1 callback
/// mutates state that triggers a panel re-render mid-gesture: the
/// new view tree's tap counter starts fresh and the second click of
/// the user's double-click is treated as a new single-tap. By
/// deferring the count:1 work via a `DispatchWorkItem` stored in
/// `@State`, the pending item survives the re-render and a count:2
/// callback can still cancel it. The result is a small (250 ms)
/// delay on every single-click, but a reliable double-click.
struct ClickDisambiguator: ViewModifier {
    let onSingle: () -> Void
    let onDouble: () -> Void
    @State private var pendingSingle: DispatchWorkItem?

    func body(content: Content) -> some View {
        content
            .gesture(
                TapGesture(count: 2)
                    .onEnded {
                        pendingSingle?.cancel()
                        pendingSingle = nil
                        onDouble()
                    }
                    .exclusively(before:
                        TapGesture(count: 1)
                            .onEnded {
                                pendingSingle?.cancel()
                                let item = DispatchWorkItem { onSingle() }
                                pendingSingle = item
                                DispatchQueue.main.asyncAfter(
                                    deadline: .now() + 0.25, execute: item
                                )
                            }
                    )
            )
    }
}

/// Custom collapsible section used by ``YamlElementView/renderDisclosure``.
/// Built from scratch because SwiftUI's `DisclosureGroup` chevron stays
/// system-tinted on macOS regardless of `.tint(...)` / `.foregroundColor`,
/// which leaves it dark on dark themes. Rolling our own gives the
/// chevron the same theme.text color as the label.
struct DisclosureSection<Content: View>: View {
    let label: String
    let labelColor: SwiftUI.Color
    let collapsed: Bool
    let onToggle: () -> Void
    @ViewBuilder let content: () -> Content

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Button(action: onToggle) {
                HStack(spacing: 6) {
                    SwiftUI.Image(systemName: "chevron.right")
                        .font(.system(size: 10, weight: .medium))
                        .foregroundColor(labelColor)
                        .rotationEffect(.degrees(collapsed ? 0 : 90))
                    SwiftUI.Text(label)
                        .foregroundColor(labelColor)
                    Spacer()
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            if !collapsed {
                content()
            }
        }
    }
}

// MARK: - Icon-select popover button

/// One option entry shown in the IconSelectButton popover.
struct IconSelectOption: Identifiable {
    let id = UUID()
    let value: String
    let glyph: String
    let label: String
}

/// Custom popover-driven dropdown used by `icon_select` widgets in
/// the Paragraph panel (Bullets / Numbered List). SwiftUI's `Menu`
/// label rendering on macOS strips Canvas-based custom views like
/// WorkspaceIcon — the icon collapses to a tiny indicator. This
/// view explicitly draws the icon as the Button face and shows the
/// option list in a popover the user dismisses by selecting an entry
/// or clicking outside.
struct IconSelectButton: View {
    let iconName: String
    let visibleGlyph: String
    let options: [IconSelectOption]
    let width: CGFloat
    let height: CGFloat
    let theme: Theme?
    let summary: String
    let isDisabled: Bool
    let onPick: (String) -> Void
    @State private var isOpen: Bool = false

    var body: some View {
        Button(action: { isOpen.toggle() }) {
            HStack(spacing: 3) {
                if let theme = theme,
                   !iconName.isEmpty,
                   WorkspaceIconCache.shared.lookup(iconName) != nil
                {
                    WorkspaceIcon(name: iconName, size: min(width - 12, height - 4),
                                  tint: theme.text)
                } else {
                    SwiftUI.Text(visibleGlyph)
                        .font(.system(size: max(14, height - 8)))
                        .foregroundColor(theme.map { SwiftUI.Color(nsColor: $0.text) }
                                         ?? .primary)
                }
                SwiftUI.Text("\u{25BE}")
                    .font(.system(size: 9))
                    .opacity(0.65)
                    .foregroundColor(theme.map { SwiftUI.Color(nsColor: $0.text) }
                                     ?? .primary)
            }
            .frame(width: width, height: height)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help(summary)
        .disabled(isDisabled)
        .popover(isPresented: $isOpen, arrowEdge: .bottom) {
            VStack(alignment: .leading, spacing: 0) {
                ForEach(options) { opt in
                    Button(action: {
                        onPick(opt.value)
                        isOpen = false
                    }) {
                        HStack {
                            SwiftUI.Text(opt.glyph.isEmpty ? "—" : opt.glyph)
                                .frame(width: 24, alignment: .center)
                            SwiftUI.Text(opt.label)
                            Spacer()
                        }
                        .padding(.vertical, 4)
                        .padding(.horizontal, 8)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                }
            }
            .padding(.vertical, 4)
        }
    }
}

/// The gradient slider's coordinate space: the 44 pt widget, origin top-left.
let gradientSliderSpace = "gradient_slider"

/// A point in ``gradientSliderSpace`` as the slider law's raw parameters: the
/// location in percent along the bar (not clamped: the law clamps a drag and
/// refuses an add outside [0, 100]) and `dy` from the bar's centre line, which
/// is drawn at y 14…30. Mirrors `renderer.rs` `slider_point`.
func gradientSliderPoint(_ p: CGPoint, width: CGFloat) -> (Double, Double) {
    let location = width > 0 ? Double(p.x / width) * 100 : 0
    return (location, Double(p.y) - 22)
}

/// The midpoint diamond a press at `p` in ``gradientSliderSpace`` takes, given
/// each diamond's location in percent along a `width`-pt bar: the nearest one
/// within half the target (14 pt, a stop marker's width; the diamond is drawn
/// 10 pt rotated) in the band above the bar (y 0..<14); nil elsewhere, and the
/// first on an exact tie. Mirrors `renderer.rs` `slider_midpoint_at`.
func gradientSliderMidpointAt(_ p: CGPoint, width: CGFloat, midpoints: [Double]) -> Int? {
    guard width > 0, p.y >= 0, p.y < 14 else { return nil }
    var best: Int? = nil
    var bestDistance = 7.0
    for (i, m) in midpoints.enumerated() {
        let distance = abs(Double(p.x) - m / 100 * Double(width))
        if distance < bestDistance || (best == nil && distance == bestDistance) {
            (best, bestDistance) = (i, distance)
        }
    }
    return best
}

/// A key on the focused slider in GRADIENT.md's keyboard table's names; nil
/// for a key the table does not name. Mirrors `renderer.rs` `slider_key`: the
/// Mac's delete key is Backspace and its forward delete is Delete.
func gradientSliderKey(_ key: KeyEquivalent) -> String? {
    switch key {
    case .leftArrow: return "Left"
    case .rightArrow: return "Right"
    case .home: return "Home"
    case .end: return "End"
    case .delete: return "Backspace"
    case .deleteForward: return "Delete"
    default: return nil
    }
}

/// The Layers tree's key press as the chord `LayersPanel.treeKey` resolves, or
/// nil for a key the tree hook leaves alone. The names are the `keyboard:`
/// rows' tokens; ⌘ is `ctrl`, the command chord (`KeyMods.ctrl`'s rule).
/// Delete/Backspace are NOT named: the tree's native monitor keeps them (see
/// `TreeViewContent`).
/// The same table for an `NSEvent`'s `charactersIgnoringModifiers` and
/// modifier flags, so the tree's event monitor sends the keys a click on a row
/// gives it (row 208: the click gives no SwiftUI focus, so `onKeyPress` never
/// runs). AppKit's function-key characters are `KeyEquivalent`'s own values.
func layersTreeKeyChord(characters: String, flags: NSEvent.ModifierFlags) -> KeyChord? {
    guard let c = characters.first else { return nil }
    var mods: EventModifiers = []
    if flags.contains(.command) { mods.insert(.command) }
    if flags.contains(.shift) { mods.insert(.shift) }
    if flags.contains(.option) { mods.insert(.option) }
    return layersTreeKeyChord(KeyEquivalent(c), mods)
}

func layersTreeKeyChord(_ key: KeyEquivalent, _ modifiers: EventModifiers) -> KeyChord? {
    let name: String
    switch key {
    case .upArrow: name = "ArrowUp"
    case .downArrow: name = "ArrowDown"
    case .leftArrow: name = "ArrowLeft"
    case .rightArrow: name = "ArrowRight"
    case .return: name = "Enter"
    case .escape: name = "Escape"
    case KeyEquivalent(Character(UnicodeScalar(NSF2FunctionKey)!)): name = "F2"
    // ⌘A, the Ctrl+A row (`layers_select_all`). A plain letter is not the
    // tree's: it passes on.
    case "a" where modifiers.contains(.command): name = "A"
    default: return nil
    }
    return KeyChord(key: name, ctrl: modifiers.contains(.command),
                    shift: modifiers.contains(.shift), alt: modifiers.contains(.option))
}

/// The tree's keys, where `onKeyPress` exists (macOS 14); on 13 the view is
/// unchanged. `send` answers whether a row took the key: a chord no row binds
/// (or one the caller refuses) passes on.
struct LayersTreeKeys: ViewModifier {
    let send: (KeyChord) -> Bool

    func body(content: Content) -> some View {
        if #available(macOS 14, *) {
            content.onKeyPress { press in
                guard let chord = layersTreeKeyChord(press.key, press.modifiers) else { return .ignored }
                return send(chord) ? .handled : .ignored
            }
        } else {
            content
        }
    }
}

/// The slider's keys, where `onKeyPress` exists (macOS 14); on 13 the view is
/// unchanged. A key the table names is sent and handled; any other passes on.
struct GradientSliderKeys: ViewModifier {
    let send: (String, Bool) -> Void

    func body(content: Content) -> some View {
        if #available(macOS 14, *) {
            content.onKeyPress { press in
                guard let name = gradientSliderKey(press.key) else { return .ignored }
                send(name, press.modifiers.contains(.shift))
                return .handled
            }
        } else {
            content
        }
    }
}

/// The hue strip's H-mode picture, top to bottom, as RGB: red, magenta, blue,
/// cyan, green, yellow, red. TOP IS MAX, as the strip's pick reads every
/// channel (`hueBarValue`). Until 2026-10-30 it was drawn the other way up
/// (red, yellow, ...), so a click on the drawn yellow picked magenta; only
/// the two ends agreed, both being red. Twin of Rust's `HUE_BAR_H_GRADIENT`.
let hueBarHStops: [(Int, Int, Int)] = [
    (255, 0, 0), (255, 0, 255), (0, 0, 255), (0, 255, 255), (0, 255, 0), (255, 255, 0), (255, 0, 0),
]

/// A pointer `y` on the hue strip as its channel's value: top (`y = 0`) is
/// `max`, the bottom is 0, for every channel. Twin of Rust's `hue_bar_value`.
func hueBarValue(y: Double, height: Double, max: Double) -> Double {
    stripValue(v: y / height, max: max)
}


/// The background of the chosen option of an `icon_button_group`: the
/// appearance's `button_checked`, which its picture is legible on in all three
/// (row 700).
func iconButtonGroupActiveColor(_ theme: Theme?) -> SwiftUI.Color {
    theme.map { SwiftUI.Color(nsColor: $0.buttonChecked) } ?? SwiftUI.Color.gray.opacity(0.3)
}

// MARK: - Repeat iteration identity (row 281)

/// The accessibility identifier of one foreach iteration: `<foreach id>#<index>`,
/// or nil when the foreach has no id. Every iteration draws the same template,
/// so its widgets share one identifier; this per-iteration container is what a
/// level-2 driver addresses by `at` (the Artboards list: `ap_list#1`, then the
/// one `ap_name` inside it). Ordering by frame was rejected: it is a guess
/// about layout.
func repeatIterationAxId(foreachId: String?, index: Int) -> String? {
    guard let id = foreachId, !id.isEmpty else { return nil }
    return "\(id)#\(index)"
}

/// Wraps one iteration in an accessibility container carrying its identifier,
/// keeping the template's own elements (and their identifiers) inside it.
/// With no identifier it changes nothing.
struct RepeatIterationAx: ViewModifier {
    let id: String?
    func body(content: Content) -> some View {
        if let id {
            content
                .accessibilityElement(children: .contain)
                .accessibilityIdentifier(id)
        } else {
            content
        }
    }
}

/// A drag of Layers rows over one row: where the pointer is in it, that it has
/// left, and the release.
private struct LayersRowDropDelegate: DropDelegate {
    let over: (CGPoint) -> Bool
    let left: () -> Void
    let drop: () -> Bool

    func dropUpdated(info: DropInfo) -> DropProposal? {
        DropProposal(operation: over(info.location) ? .move : .forbidden)
    }

    func dropExited(info: DropInfo) { left() }

    func performDrop(info: DropInfo) -> Bool {
        _ = over(info.location)
        return drop()  // refused or not, the mark goes
    }
}
