import Foundation
import Testing
@testable import JasLib

// Row 302 / ruling 1054: `rowId` is the Swift twin of the ONE resolver of a
// foreach widget's id template, `interpreter::foreach::row_id`
// (jas_dioxus/src/interpreter/foreach.rs). Each row of this table is a row of
// the Rust table `row_id_resolves_only_plain_paths_from_the_rows_own_variable`,
// in the same order.

private func scope(_ v: String, _ row: [String: Any]) -> [String: Any] {
    ["state": ["q": "z"], "g": ["k": "G"], v: row, rowAsKey: v]
}

@Test func rowIdResolvesOnlyPlainPathsFromTheRowsOwnVariable() {
    let row: [String: Any] = ["k": "a", "n": 0, "f": 1.5, "e": "", "b": true, "o": ["p": "deep"], "_index": 3]
    let s = scope("it", row)
    let cases: [(String, String?)] = [
        ("b_{{it.k}}_{{it.n}}", "b_a_0"),   // a string and an integer
        ("x{{ it.k }}", "xa"),              // spaces inside the braces
        ("{{it.o.p}}", "deep"),             // a nested plain path
        ("t_{{it._index}}", "t_3"),         // the row's own index
        ("f_{{it.f}}", "f_1.5"),            // a float prints as serde prints it
        ("s_{{state.q}}", nil),             // state is not the row's variable
        ("o_{{g.k}}", nil),                 // nor is an outer loop's
        ("m_{{it.nope}}", nil),             // a missing key
        ("e_{{it.e}}", nil),                // an empty string
        ("b_{{it.b}}", nil),                // a boolean
        ("o_{{it.o}}", nil),                // an object
        ("v_{{it}}", nil),                  // the variable itself (depth 0)
        ("p_{{it.k|x}}", nil),              // anything but a plain path
        ("p_{{it.k + 1}}", nil),
        ("u_{{it.k", nil),                  // an unclosed brace
    ]
    for (t, want) in cases {
        #expect(rowId(t, s) == want, "template \(t)")
    }
    #expect(rowId("b_{{it.k}}", ["it": ["k": "a"]]) == nil, "no row variable recorded, no resolution")
}

// The Swift-only trap the Rust table cannot have: Foundation bridges an
// NSNumber 1 to `Bool` and a Swift `Bool` to NSNumber, so the integer 1 and
// `true` must still read as a number and as a boolean respectively.
@Test func rowIdTellsTheIntegerOneFromTrue() {
    let s = scope("it", ["one": 1, "yes": true, "two": 2.0, "n": NSNumber(value: 1)])
    #expect(rowId("{{it.one}}", s) == "1")
    #expect(rowId("{{it.n}}", s) == "1", "a Foundation integer")
    #expect(rowId("{{it.yes}}", s) == nil)
    #expect(rowId("{{it.two}}", s) == "2.0", "an integral float keeps its .0, as serde prints it")
}

// Ruling 1054 condition 3's population; twin of
// `duplicate_resolved_ids_names_only_collisions_a_resolution_took_part_in`.
@Test func duplicateResolvedIdsNamesOnlyCollisionsAResolutionTookPartIn() {
    let got = duplicateResolvedIds([
        ("d_x", false), ("d_x", true),   // static and resolved
        ("d_y", true), ("d_y", true),    // two rows
        ("s", false), ("s", false),      // two statics: not this rule's
        ("u", true),                     // resolved once
        ("", true), ("", true),          // a withheld id is no id
    ])
    #expect(got.sorted() == ["d_x", "d_y"])
}

// Row 302 slice 2: the Mac's generic renderer (`YamlElementView`) carries the
// identifier the engine's plan carries. Twin of the web's
// `a_dom_id_resolves_from_the_row_or_is_withheld_and_named` (renderer.rs).
@Test func yamlAxIdentifierResolvesFromTheRowOrIsWithheld() {
    let ctx: [String: Any] = ["it": ["k": "a"], "g": ["k": "G"], rowAsKey: "it"]
    #expect(yamlAxIdentifier(["id": "x_{{it.k}}"], ctx) == "x_a", "the row's own variable resolves")
    #expect(yamlAxIdentifier(["id": "y_{{g.k}}_{{it.k}}"], ctx) == "", "an outer loop's variable is withheld")
    #expect(yamlAxIdentifier(["id": "z"], ctx) == "z", "a static id is carried as is")
    #expect(yamlAxIdentifier(["type": "text"], ctx) == "", "no id")
}

// Twin of `a_web_repeat_row_records_its_own_variable`: the Mac's foreach
// expansion records the row's variable, innermost winning.
@Test func repeatItemBindingsRecordTheRowsOwnVariable() {
    let b = repeatItemBindings("brush", item: ["slug": "s"], index: 2)
    #expect(b[rowAsKey] as? String == "brush")
    #expect((b["brush"] as? [String: Any])?["_index"] as? Int == 2)
    var scope: [String: Any] = ["keep": 1, rowAsKey: "outer"]
    scope.merge(b) { _, new in new }
    #expect(scope[rowAsKey] as? String == "brush", "innermost wins")
    #expect(rowId("t_{{brush.slug}}_{{brush._index}}", scope) == "t_s_2")
}

/// Row 316 (309d): twin of Rust `ax_label` (foreach.rs), row for row: the
/// accessible label is the summary, a literal as itself, a template resolved
/// by the row rule or withheld; an absent, empty or non-string summary is none.
@Test func yamlAxLabelIsTheSummaryResolvedByTheRowRule() {
    let row = scope("node", ["name_or_type": "Rectangle", "name": ""])
    func label(_ summary: Any) -> String? { yamlAxLabel(["type": "container", "summary": summary], row) }
    #expect(label("Element hierarchy") == "Element hierarchy", "a literal is itself")
    #expect(label("Select {{node.name_or_type}}") == "Select Rectangle", "the row's own")
    #expect(label("{{g.k}}") == nil, "an outer loop's variable is withheld")
    #expect(label("{{node.name}}") == nil, "an empty value is withheld")
    #expect(label("") == nil, "an empty summary is no label")
    #expect(label(3) == nil, "a non-string is no label")
    #expect(yamlAxLabel(["type": "container"], row) == nil, "no summary, no label")
}

/// Row 316 (309d) step 2: the types whose summary is their label are the ones
/// the web renders as a container (`render_el_settled`'s `"container" | "row"
/// | "col"` arm), decided by type and never by children, since a Path B
/// chrome entry is a container stripped of them. A leaf is not one.
@Test func aContainerIsDecidedByTypeAsTheWebDispatches() {
    for t in ["container", "row", "col"] {
        #expect(YamlElementView.isContainerType(["type": t]), "\(t) is a container")
        #expect(YamlElementView.isContainerType(["type": t, "summary": "x"]), "\(t) with no children is still one")
    }
    for t in ["button", "icon_button", "text", "tree_view", "grid", "panel"] {
        #expect(!YamlElementView.isContainerType(["type": t, "children": [[String: Any]]()]), "\(t) is not")
    }
    #expect(!YamlElementView.isContainerType([:]), "no type is not")
}

/// Row 316 (309d) step 3: twin of Rust
/// `a_native_layers_row_and_its_square_are_named_by_the_specs_templates`
/// (renderer.rs), row for row. The Mac's Layers tree is native, so each row
/// and its select square are named from the SPEC's templates (read here from
/// the shipped bundle) over the engine's own row bound as `node`.
@Test func aNativeLayersRowAndItsSquareAreNamedByTheSpecsTemplates() throws {
    let layers = try #require(WorkspaceData.load()?.panel("layers_panel_content"), "the bundle loads")
    let tree = try #require(specNodeWithId(layers, "lp_tree"), "lp_tree is in the bundle")
    let unnamed: [String: Any] = ["name": "", "type_label": "Rectangle", "name_or_type": "Rectangle"]
    let a = treeRowAxLabels(tree, row: unnamed)
    #expect(a.row == "Rectangle", "an unnamed element's row reads its type")
    #expect(a.square == "Select Rectangle", "its square says what a click does")
    let named: [String: Any] = ["name": "Layer 1", "type_label": "Layer", "name_or_type": "Layer 1"]
    let b = treeRowAxLabels(tree, row: named)
    #expect(b.row == "Layer 1" && b.square == "Select Layer 1", "a named row")
    let none = treeRowAxLabels(tree, row: nil)
    #expect(none.row == nil && none.square == nil, "no engine row, no label")
    let bare: [String: Any] = ["type": "tree_view",
        "do": ["type": "container", "children": [["id": "lp_select", "type": "container"]]]]
    let c = treeRowAxLabels(bare, row: named)
    #expect(c.row == nil && c.square == nil, "no summary in the spec, no label")
}

/// Row 316 (309d): twin of the Rust arm in
/// `a_container_with_a_summary_is_a_named_group`: a SCROLLING container is not
/// named. Measured on a slot 11-28: a label on `bp_brush_tiles` ("Brush
/// libraries", `overflow_y: auto`) made it an AXUnknown leaf with 0 children,
/// so its library header and all 9 tiles left the accessibility tree.
@Test func aScrollingContainerIsNotNamed() {
    for key in ["overflow_y", "overflow", "overflow_x"] {
        for v in ["auto", "scroll"] {
            #expect(YamlElementView.containerScrolls(["type": "container", "style": [key: v]]), "\(key): \(v) scrolls")
            #expect(YamlElementView.containerAxLabel(["type": "container", "summary": "Brush libraries", "style": [key: v]], [:]) == nil,
                    "\(key): \(v): not named")
        }
    }
    #expect(!YamlElementView.containerScrolls(["type": "container", "style": ["overflow": "hidden"]]), "clipped is not scrolling")
    #expect(YamlElementView.containerAxLabel(["type": "container", "summary": "Brush libraries"], [:]) == "Brush libraries")
    #expect(YamlElementView.containerAxLabel(["type": "text", "summary": "x"], [:]) == nil, "a leaf is not a container")
}
