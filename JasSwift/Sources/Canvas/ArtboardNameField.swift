import AppKit

// The field over an artboard's name on the canvas, which the Artboard tool's
// double click on the name opens (TOOLS.md, "The Artboard tool"). The Artboards
// panel's state says whose name it is (`renaming_on_canvas`).

/// The artboard whose name is being changed on the canvas, with its place in the
/// list; none when no name is, or the artboard is gone.
func artboardRenamedOnCanvas(_ model: Model) -> (index: Int, artboard: Artboard)? {
    guard let id = model.stateStore.getPanel(artboardsPanelScope, "renaming_on_canvas") as? String,
          let i = model.document.artboards.firstIndex(where: { $0.id == id }) else { return nil }
    return (i, model.document.artboards[i])
}

/// The field is left: `text` becomes the name, or with none given all stays.
/// Nothing when the field was closed already.
func leaveArtboardNameField(_ model: Model, id: String, text: String?) {
    guard model.stateStore.getPanel(artboardsPanelScope, "renaming_on_canvas") as? String == id else { return }
    LayersPanel.dispatchYamlAction(text == nil ? "cancel_artboard_rename" : "confirm_artboard_rename", model: model,
                                   params: ["artboard_id": id, "new_name": text ?? ""])
}

final class ArtboardNameField: NSTextField, NSTextFieldDelegate {
    let artboardId: String
    /// The drawing it stands in: two drawings may hold artboards of one id.
    private(set) weak var model: Model?
    /// Called once, when the field is left: its text, or nil after Escape.
    private var onLeave: ((String?) -> Void)?

    init(model: Model, id: String, name: String, onLeave: @escaping (String?) -> Void) {
        artboardId = id
        self.model = model
        self.onLeave = onLeave
        super.init(frame: .zero)
        stringValue = name
        isBordered = true
        drawsBackground = true
        backgroundColor = .white
        textColor = .black
        usesSingleLineMode = true
        cell?.isScrollable = true
        delegate = self
        setAccessibilityLabel("Artboard name")
        setAccessibilityIdentifier("artboard_name_field")
    }

    required init?(coder: NSCoder) { fatalError("made in code only") }

    /// Lie over the artboard's name, in the canvas's coordinates.
    func lie(at p: ArtboardNameFieldPlace) {
        font = NSFont.systemFont(ofSize: p.size)
        let h = ceil(p.size * 1.2) + 6
        frame = NSRect(x: p.left - 4, y: p.bottom - h, width: p.width, height: h)
    }

    func leave(_ text: String?) {
        let done = onLeave
        onLeave = nil
        done?(text)
    }

    func controlTextDidEndEditing(_ obj: Notification) { leave(stringValue) }

    func control(_ control: NSControl, textView: NSTextView, doCommandBy selector: Selector) -> Bool {
        guard selector == #selector(NSResponder.cancelOperation(_:)) else { return false }
        leave(nil)
        return true
    }
}

extension CanvasNSView {
    /// Show, move or take away the field as the model says.
    func syncArtboardNameField() {
        let here = subviews.compactMap { $0 as? ArtboardNameField }.first
        // Another drawing came into the view: its name is taken, as by a click
        // elsewhere. Leaving asks for this again, so it is begun anew after it.
        if let here, here.model !== controller?.model {
            let hadKeys = here.currentEditor() != nil
            here.leave(here.stringValue)
            here.removeFromSuperview()
            if hadKeys { window?.makeFirstResponder(self) }
            return syncArtboardNameField()
        }
        guard let model = controller?.model, let (i, ab) = artboardRenamedOnCanvas(model) else {
            if let here {
                let hadKeys = here.currentEditor() != nil
                here.removeFromSuperview()
                if hadKeys { window?.makeFirstResponder(self) }
            }
            return
        }
        let place = artboardNameFieldPlace(i, ab, zoom: model.zoomLevel,
                                           offsetX: model.viewOffsetX, offsetY: model.viewOffsetY)
        if let here, here.artboardId == ab.id { return here.lie(at: place) }
        here?.removeFromSuperview()
        let field = ArtboardNameField(model: model, id: ab.id, name: ab.name) { [weak self] text in
            leaveArtboardNameField(model, id: ab.id, text: text)
            self?.syncArtboardNameField()
        }
        field.lie(at: place)
        addSubview(field)
        window?.makeFirstResponder(field)
        field.currentEditor()?.selectAll(nil)
    }
}
