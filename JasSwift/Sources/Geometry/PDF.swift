// PDF emitter (PRINT.md §Phase 1B). Uses Core Graphics' PDF context
// (no PDFKit dependency needed for emit — PDFKit's APIs are oriented
// around displaying / annotating existing PDFs).
//
// Walks the document, emitting one page per artboard (or a single
// page covering the artboard union when print_preferences.ignoreArtboards
// is set). Per-page MediaBox = artboard rect. Element types covered:
// path (cubic + quad-as-cubic + arc-as-line fallback), rect, line,
// circle, ellipse, polyline, polygon, basic text (single-tspan
// concatenation, system font), groups, layers (transforms only).
// PrintLayers filter applied at layer boundaries; visiblePrintable
// currently collapses to visible until Layer.print lands.

import Foundation
import CoreGraphics
import AppKit

/// Where Print > Print's PDF goes (`geometry.export_pdf`, PRINT.md §1B). The
/// default asks the user for a destination with an `NSSavePanel` and writes
/// the bytes there. It is a SEAM because a save panel throws under `swift test`,
/// which has no running application. The LIBRARY's default REFUSES: it records
/// `geometry.export_pdf` by name (``HostRequests/refused``) and saves nothing;
/// the app installs ``presentSavePanel`` at launch
/// (``HostRequests/installProduction()``, row 377). A test that wants the
/// request replaces `save` to record it, holding `hostSeamLock`, and restores
/// it. Rust's engine NAMES the same save for its shell (`export_pdf` in the
/// reply, bytes from `jas_document_pdf`).
public enum PdfExport {
    nonisolated(unsafe) public static var save: (Data, String) -> Void = { _, _ in
        HostRequests.refuse("geometry.export_pdf")
    }

    /// The production save: an `NSSavePanel` with the file name filled in.
    public static func presentSavePanel(_ bytes: Data, _ hint: String) {
        let panel = NSSavePanel()
        panel.title = "Export to PDF"
        panel.nameFieldStringValue = hint
        panel.allowedContentTypes = [.pdf]
        panel.allowsOtherFileTypes = false
        guard panel.runModal() == .OK, let url = panel.url else { return }
        do {
            try bytes.write(to: url)
        } catch {
            let alert = NSAlert(error: error)
            alert.runModal()
        }
    }
}

/// Strip a known filename extension and append `.pdf`. Falls back to
/// "Untitled.pdf" for empty / Untitled-N filenames.
public func pdfFilenameForModel(_ model: Model) -> String {
    let trimmed = model.filename.trimmingCharacters(in: .whitespaces)
    if trimmed.isEmpty || trimmed.hasPrefix("Untitled-") {
        return "Untitled.pdf"
    }
    let url = URL(fileURLWithPath: trimmed)
    let stem = url.deletingPathExtension().lastPathComponent
    return "\(stem).pdf"
}

/// Apply a single field update to PrintPreferences, returning a new
/// instance. Returns nil for unknown fields or value-type mismatches
/// — the caller then leaves the document unchanged (matches the
/// defensive contract of doc.set_artboard_options_field). Internal
/// because `Value` is internal to the JasLib module.
func applyPrintPrefField(_ p: PrintPreferences, field: String, val: Value) -> PrintPreferences? {
    func num() -> Double? {
        if case .number(let n) = val { return n }
        return nil
    }
    func bool() -> Bool? {
        if case .bool(let b) = val { return b }
        return nil
    }
    func str() -> String? {
        if case .string(let s) = val { return s }
        return nil
    }
    switch field {
    case "preset_name":
        guard let s = str() else { return nil }
        return _withPref(p, presetName: s)
    case "printer_name":
        guard let s = str() else { return nil }
        return _withPref(p, printerName: s.isEmpty ? .some(nil) : .some(.some(s)))
    case "copies":
        guard let n = num() else { return nil }
        // Rust stores `copies` as u32 via `(n as i64).max(0) as u32`. The old
        // `max(0, Int(n))` here had the right outer clamp over a trapping inner
        // cast, and no u32 ceiling — so a huge finite value also stored a
        // different NUMBER than Rust did. Risk R9.
        return _withPref(p, copies: saturatingUInt32AsInt(n))
    case "collate":
        guard let b = bool() else { return nil }
        return _withPref(p, collate: b)
    case "reverse_order":
        guard let b = bool() else { return nil }
        return _withPref(p, reverseOrder: b)
    case "artboard_range_mode":
        guard let s = str(), let m = ArtboardRangeMode(rawValue: s) else { return nil }
        return _withPref(p, artboardRangeMode: m)
    case "artboard_range":
        guard let s = str() else { return nil }
        return _withPref(p, artboardRange: s)
    case "ignore_artboards":
        guard let b = bool() else { return nil }
        return _withPref(p, ignoreArtboards: b)
    case "skip_blank_artboards":
        guard let b = bool() else { return nil }
        return _withPref(p, skipBlankArtboards: b)
    case "media_size":
        guard let s = str(), let m = MediaSize(rawValue: s) else { return nil }
        return _withPref(p, mediaSize: m)
    case "media_width":
        guard let n = num() else { return nil }
        return _withPref(p, mediaWidth: n)
    case "media_height":
        guard let n = num() else { return nil }
        return _withPref(p, mediaHeight: n)
    case "orientation":
        guard let s = str(), let o = Orientation(rawValue: s) else { return nil }
        return _withPref(p, orientation: o)
    case "auto_rotate":
        guard let b = bool() else { return nil }
        return _withPref(p, autoRotate: b)
    case "transverse":
        guard let b = bool() else { return nil }
        return _withPref(p, transverse: b)
    case "print_layers":
        guard let s = str(), let pl = PrintLayers(rawValue: s) else { return nil }
        return _withPref(p, printLayers: pl)
    case "placement_x":
        guard let n = num() else { return nil }
        return _withPref(p, placementX: n)
    case "placement_y":
        guard let n = num() else { return nil }
        return _withPref(p, placementY: n)
    case "scaling_mode":
        guard let s = str(), let m = ScalingMode(rawValue: s) else { return nil }
        return _withPref(p, scalingMode: m)
    case "custom_scale":
        guard let n = num() else { return nil }
        return _withPref(p, customScale: n)
    case "tile_overlap_h":
        guard let n = num() else { return nil }
        return _withPref(p, tileOverlapH: n)
    case "tile_overlap_v":
        guard let n = num() else { return nil }
        return _withPref(p, tileOverlapV: n)
    case "tile_range":
        guard let s = str() else { return nil }
        return _withPref(p, tileRange: s)
    default:
        return nil
    }
}

/// PrintPreferences is immutable (`let` fields), so per-field updates
/// build a fresh instance. Each labelled-arg override is optional;
/// nil means "keep current". `printerName` uses Optional<Optional<>>
/// to distinguish "no override" from "set to nil".
private func _withPref(
    _ p: PrintPreferences,
    presetName: String? = nil,
    printerName: String?? = nil,
    copies: Int? = nil,
    collate: Bool? = nil,
    reverseOrder: Bool? = nil,
    artboardRangeMode: ArtboardRangeMode? = nil,
    artboardRange: String? = nil,
    ignoreArtboards: Bool? = nil,
    skipBlankArtboards: Bool? = nil,
    mediaSize: MediaSize? = nil,
    mediaWidth: Double? = nil,
    mediaHeight: Double? = nil,
    orientation: Orientation? = nil,
    autoRotate: Bool? = nil,
    transverse: Bool? = nil,
    printLayers: PrintLayers? = nil,
    placementX: Double? = nil,
    placementY: Double? = nil,
    scalingMode: ScalingMode? = nil,
    customScale: Double? = nil,
    tileOverlapH: Double? = nil,
    tileOverlapV: Double? = nil,
    tileRange: String? = nil,
    marksAndBleed: MarksAndBleed? = nil,
    output: Output? = nil,
    graphics: Graphics? = nil,
    colorManagement: ColorManagement? = nil,
    advanced: Advanced? = nil
) -> PrintPreferences {
    return PrintPreferences(
        presetName: presetName ?? p.presetName,
        printerName: printerName ?? p.printerName,
        copies: copies ?? p.copies,
        collate: collate ?? p.collate,
        reverseOrder: reverseOrder ?? p.reverseOrder,
        artboardRangeMode: artboardRangeMode ?? p.artboardRangeMode,
        artboardRange: artboardRange ?? p.artboardRange,
        ignoreArtboards: ignoreArtboards ?? p.ignoreArtboards,
        skipBlankArtboards: skipBlankArtboards ?? p.skipBlankArtboards,
        mediaSize: mediaSize ?? p.mediaSize,
        mediaWidth: mediaWidth ?? p.mediaWidth,
        mediaHeight: mediaHeight ?? p.mediaHeight,
        orientation: orientation ?? p.orientation,
        autoRotate: autoRotate ?? p.autoRotate,
        transverse: transverse ?? p.transverse,
        printLayers: printLayers ?? p.printLayers,
        placementX: placementX ?? p.placementX,
        placementY: placementY ?? p.placementY,
        scalingMode: scalingMode ?? p.scalingMode,
        customScale: customScale ?? p.customScale,
        tileOverlapH: tileOverlapH ?? p.tileOverlapH,
        tileOverlapV: tileOverlapV ?? p.tileOverlapV,
        tileRange: tileRange ?? p.tileRange,
        marksAndBleed: marksAndBleed ?? p.marksAndBleed,
        output: output ?? p.output,
        graphics: graphics ?? p.graphics,
        colorManagement: colorManagement ?? p.colorManagement,
        advanced: advanced ?? p.advanced
    )
}

/// Apply a single field update to PrintPreferences's MarksAndBleed
/// sub-record (PRINT.md §Phase 2). Returns nil for unknown fields or
/// value-type mismatches — caller leaves PrintPreferences unchanged.
func applyMarksAndBleedField(_ p: PrintPreferences, field: String, val: Value) -> PrintPreferences? {
    func num() -> Double? {
        if case .number(let n) = val { return n }
        return nil
    }
    func bool() -> Bool? {
        if case .bool(let b) = val { return b }
        return nil
    }
    func str() -> String? {
        if case .string(let s) = val { return s }
        return nil
    }
    let m = p.marksAndBleed
    let updated: MarksAndBleed
    switch field {
    case "all_printer_marks":
        guard let b = bool() else { return nil }
        updated = _withMab(m, allPrinterMarks: b)
    case "trim_marks":
        guard let b = bool() else { return nil }
        updated = _withMab(m, trimMarks: b)
    case "registration_marks":
        guard let b = bool() else { return nil }
        updated = _withMab(m, registrationMarks: b)
    case "color_bars":
        guard let b = bool() else { return nil }
        updated = _withMab(m, colorBars: b)
    case "page_information":
        guard let b = bool() else { return nil }
        updated = _withMab(m, pageInformation: b)
    case "printer_mark_type":
        guard let s = str(), let t = PrinterMarkType(rawValue: s) else { return nil }
        updated = _withMab(m, printerMarkType: t)
    case "trim_mark_weight":
        guard let n = num() else { return nil }
        updated = _withMab(m, trimMarkWeight: n)
    case "mark_offset":
        guard let n = num() else { return nil }
        updated = _withMab(m, markOffset: n)
    case "use_document_bleed":
        guard let b = bool() else { return nil }
        updated = _withMab(m, useDocumentBleed: b)
    case "bleed_top":
        guard let n = num() else { return nil }
        updated = _withMab(m, bleedTop: n)
    case "bleed_right":
        guard let n = num() else { return nil }
        updated = _withMab(m, bleedRight: n)
    case "bleed_bottom":
        guard let n = num() else { return nil }
        updated = _withMab(m, bleedBottom: n)
    case "bleed_left":
        guard let n = num() else { return nil }
        updated = _withMab(m, bleedLeft: n)
    default:
        return nil
    }
    return _withPref(p, marksAndBleed: updated)
}

private func _withMab(
    _ m: MarksAndBleed,
    allPrinterMarks: Bool? = nil,
    trimMarks: Bool? = nil,
    registrationMarks: Bool? = nil,
    colorBars: Bool? = nil,
    pageInformation: Bool? = nil,
    printerMarkType: PrinterMarkType? = nil,
    trimMarkWeight: Double? = nil,
    markOffset: Double? = nil,
    useDocumentBleed: Bool? = nil,
    bleedTop: Double? = nil,
    bleedRight: Double? = nil,
    bleedBottom: Double? = nil,
    bleedLeft: Double? = nil
) -> MarksAndBleed {
    return MarksAndBleed(
        allPrinterMarks: allPrinterMarks ?? m.allPrinterMarks,
        trimMarks: trimMarks ?? m.trimMarks,
        registrationMarks: registrationMarks ?? m.registrationMarks,
        colorBars: colorBars ?? m.colorBars,
        pageInformation: pageInformation ?? m.pageInformation,
        printerMarkType: printerMarkType ?? m.printerMarkType,
        trimMarkWeight: trimMarkWeight ?? m.trimMarkWeight,
        markOffset: markOffset ?? m.markOffset,
        useDocumentBleed: useDocumentBleed ?? m.useDocumentBleed,
        bleedTop: bleedTop ?? m.bleedTop,
        bleedRight: bleedRight ?? m.bleedRight,
        bleedBottom: bleedBottom ?? m.bleedBottom,
        bleedLeft: bleedLeft ?? m.bleedLeft
    )
}

/// Apply a single field update to PrintPreferences's Output sub-record
/// (PRINT.md §Phase 3). Returns nil for unknown fields or value-type
/// mismatches — caller leaves PrintPreferences unchanged.
func applyOutputField(_ p: PrintPreferences, field: String, val: Value) -> PrintPreferences? {
    func num() -> Double? {
        if case .number(let n) = val { return n }
        return nil
    }
    func bool() -> Bool? {
        if case .bool(let b) = val { return b }
        return nil
    }
    func str() -> String? {
        if case .string(let s) = val { return s }
        return nil
    }
    let _ = num
    let o = p.output
    let updated: Output
    switch field {
    case "mode":
        guard let s = str(), let m = OutputMode(rawValue: s) else { return nil }
        updated = _withOut(o, mode: m)
    case "emulsion":
        guard let s = str(), let e = Emulsion(rawValue: s) else { return nil }
        updated = _withOut(o, emulsion: e)
    case "image_polarity":
        guard let s = str(), let ip = ImagePolarity(rawValue: s) else { return nil }
        updated = _withOut(o, imagePolarity: ip)
    case "printer_resolution":
        guard let s = str() else { return nil }
        updated = _withOut(o, printerResolution: s)
    case "convert_spot_to_process":
        guard let b = bool() else { return nil }
        updated = _withOut(o, convertSpotToProcess: b)
    case "overprint_black":
        guard let b = bool() else { return nil }
        updated = _withOut(o, overprintBlack: b)
    default:
        return nil
    }
    return _withPref(p, output: updated)
}

/// Apply a single field update to one InkOverride row of the Output
/// sub-record. Out-of-range indices and unknown / mistyped fields
/// return nil so the document stays unchanged.
func applyOutputInkField(_ p: PrintPreferences, index: Int, field: String, val: Value) -> PrintPreferences? {
    func num() -> Double? {
        if case .number(let n) = val { return n }
        return nil
    }
    func bool() -> Bool? {
        if case .bool(let b) = val { return b }
        return nil
    }
    func str() -> String? {
        if case .string(let s) = val { return s }
        return nil
    }
    let inks = p.output.inks
    guard index >= 0, index < inks.count else { return nil }
    let ink = inks[index]
    let newInk: InkOverride
    switch field {
    case "name":
        guard let s = str() else { return nil }
        newInk = InkOverride(name: s, print: ink.print, frequency: ink.frequency, angle: ink.angle, dotShape: ink.dotShape)
    case "print":
        guard let b = bool() else { return nil }
        newInk = InkOverride(name: ink.name, print: b, frequency: ink.frequency, angle: ink.angle, dotShape: ink.dotShape)
    case "frequency":
        guard let n = num() else { return nil }
        newInk = InkOverride(name: ink.name, print: ink.print, frequency: n, angle: ink.angle, dotShape: ink.dotShape)
    case "angle":
        guard let n = num() else { return nil }
        newInk = InkOverride(name: ink.name, print: ink.print, frequency: ink.frequency, angle: n, dotShape: ink.dotShape)
    case "dot_shape":
        guard let s = str(), let ds = DotShape(rawValue: s) else { return nil }
        newInk = InkOverride(name: ink.name, print: ink.print, frequency: ink.frequency, angle: ink.angle, dotShape: ds)
    default:
        return nil
    }
    var newInks = inks
    newInks[index] = newInk
    let newOutput = _withOut(p.output, inks: newInks)
    return _withPref(p, output: newOutput)
}

private func _withOut(
    _ o: Output,
    mode: OutputMode? = nil,
    emulsion: Emulsion? = nil,
    imagePolarity: ImagePolarity? = nil,
    printerResolution: String? = nil,
    convertSpotToProcess: Bool? = nil,
    overprintBlack: Bool? = nil,
    inks: [InkOverride]? = nil
) -> Output {
    return Output(
        mode: mode ?? o.mode,
        emulsion: emulsion ?? o.emulsion,
        imagePolarity: imagePolarity ?? o.imagePolarity,
        printerResolution: printerResolution ?? o.printerResolution,
        convertSpotToProcess: convertSpotToProcess ?? o.convertSpotToProcess,
        overprintBlack: overprintBlack ?? o.overprintBlack,
        inks: inks ?? o.inks
    )
}

/// Apply a single field update to PrintPreferences's Graphics
/// sub-record (PRINT.md §Phase 4). Returns nil for unknown fields or
/// value-type mismatches — caller leaves PrintPreferences unchanged.
func applyGraphicsField(_ p: PrintPreferences, field: String, val: Value) -> PrintPreferences? {
    func num() -> Double? {
        if case .number(let n) = val { return n }
        return nil
    }
    func bool() -> Bool? {
        if case .bool(let b) = val { return b }
        return nil
    }
    func str() -> String? {
        if case .string(let s) = val { return s }
        return nil
    }
    let g = p.graphics
    let updated: Graphics
    switch field {
    case "flatness":
        guard let n = num() else { return nil }
        updated = _withGfx(g, flatness: n)
    case "font_download":
        guard let s = str(), let f = FontDownload(rawValue: s) else { return nil }
        updated = _withGfx(g, fontDownload: f)
    case "postscript_level":
        guard let s = str(), let pl = PostScriptLevel(rawValue: s) else { return nil }
        updated = _withGfx(g, postscriptLevel: pl)
    case "data_format":
        guard let s = str(), let df = DataFormat(rawValue: s) else { return nil }
        updated = _withGfx(g, dataFormat: df)
    case "compatible_gradient_printing":
        guard let b = bool() else { return nil }
        updated = _withGfx(g, compatibleGradientPrinting: b)
    case "raster_effects_resolution":
        guard let n = num() else { return nil }
        updated = _withGfx(g, rasterEffectsResolution: n)
    default:
        return nil
    }
    return _withPref(p, graphics: updated)
}

private func _withGfx(
    _ g: Graphics,
    flatness: Double? = nil,
    fontDownload: FontDownload? = nil,
    postscriptLevel: PostScriptLevel? = nil,
    dataFormat: DataFormat? = nil,
    compatibleGradientPrinting: Bool? = nil,
    rasterEffectsResolution: Double? = nil
) -> Graphics {
    return Graphics(
        flatness: flatness ?? g.flatness,
        fontDownload: fontDownload ?? g.fontDownload,
        postscriptLevel: postscriptLevel ?? g.postscriptLevel,
        dataFormat: dataFormat ?? g.dataFormat,
        compatibleGradientPrinting: compatibleGradientPrinting ?? g.compatibleGradientPrinting,
        rasterEffectsResolution: rasterEffectsResolution ?? g.rasterEffectsResolution
    )
}

/// Apply a single field update to PrintPreferences's ColorManagement
/// sub-record (PRINT.md §Phase 5). Returns nil for unknown fields or
/// value-type mismatches — caller leaves PrintPreferences unchanged.
func applyColorManagementField(_ p: PrintPreferences, field: String, val: Value) -> PrintPreferences? {
    func bool() -> Bool? {
        if case .bool(let b) = val { return b }
        return nil
    }
    func str() -> String? {
        if case .string(let s) = val { return s }
        return nil
    }
    let c = p.colorManagement
    let updated: ColorManagement
    switch field {
    case "document_profile":
        guard let s = str() else { return nil }
        updated = _withCm(c, documentProfile: s)
    case "color_handling":
        guard let s = str(), let ch = ColorHandling(rawValue: s) else { return nil }
        updated = _withCm(c, colorHandling: ch)
    case "printer_profile":
        guard let s = str() else { return nil }
        updated = _withCm(c, printerProfile: s)
    case "rendering_intent":
        guard let s = str(), let ri = RenderingIntent(rawValue: s) else { return nil }
        updated = _withCm(c, renderingIntent: ri)
    case "preserve_rgb_numbers":
        guard let b = bool() else { return nil }
        updated = _withCm(c, preserveRgbNumbers: b)
    default:
        return nil
    }
    return _withPref(p, colorManagement: updated)
}

private func _withCm(
    _ c: ColorManagement,
    documentProfile: String? = nil,
    colorHandling: ColorHandling? = nil,
    printerProfile: String? = nil,
    renderingIntent: RenderingIntent? = nil,
    preserveRgbNumbers: Bool? = nil
) -> ColorManagement {
    return ColorManagement(
        documentProfile: documentProfile ?? c.documentProfile,
        colorHandling: colorHandling ?? c.colorHandling,
        printerProfile: printerProfile ?? c.printerProfile,
        renderingIntent: renderingIntent ?? c.renderingIntent,
        preserveRgbNumbers: preserveRgbNumbers ?? c.preserveRgbNumbers
    )
}

/// Apply a single field update to PrintPreferences's Advanced
/// sub-record (PRINT.md §Phase 6). Returns nil for unknown fields or
/// value-type mismatches.
func applyAdvancedField(_ p: PrintPreferences, field: String, val: Value) -> PrintPreferences? {
    func bool() -> Bool? {
        if case .bool(let b) = val { return b }
        return nil
    }
    func str() -> String? {
        if case .string(let s) = val { return s }
        return nil
    }
    let a = p.advanced
    let updated: Advanced
    switch field {
    case "print_as_bitmap":
        guard let b = bool() else { return nil }
        updated = Advanced(printAsBitmap: b, overprintFlattenerPreset: a.overprintFlattenerPreset)
    case "overprint_flattener_preset":
        guard let s = str(), let preset = FlattenerPreset(rawValue: s) else { return nil }
        updated = Advanced(printAsBitmap: a.printAsBitmap, overprintFlattenerPreset: preset)
    default:
        return nil
    }
    return _withPref(p, advanced: updated)
}

/// DocumentSetup is immutable (`let` fields), so per-field updates
/// build a fresh instance preserving everything else. Each labelled-
/// arg override is optional; nil means "keep current".
func _withDocSetup(
    _ s: DocumentSetup,
    bleedTop: Double? = nil,
    bleedRight: Double? = nil,
    bleedBottom: Double? = nil,
    bleedLeft: Double? = nil,
    bleedUniform: Bool? = nil,
    showImagesOutline: Bool? = nil,
    highlightSubstitutedGlyphs: Bool? = nil,
    gridSize: Double? = nil,
    gridColor: String? = nil,
    paperColor: String? = nil,
    simulateColoredPaper: Bool? = nil,
    transparencyFlattenerPreset: FlattenerPreset? = nil,
    discardWhiteOverprint: Bool? = nil,
    pageIsolatedBlending: Bool? = nil,
    pageKnockoutGroup: Bool? = nil
) -> DocumentSetup {
    return DocumentSetup(
        bleedTop: bleedTop ?? s.bleedTop,
        bleedRight: bleedRight ?? s.bleedRight,
        bleedBottom: bleedBottom ?? s.bleedBottom,
        bleedLeft: bleedLeft ?? s.bleedLeft,
        bleedUniform: bleedUniform ?? s.bleedUniform,
        showImagesOutline: showImagesOutline ?? s.showImagesOutline,
        highlightSubstitutedGlyphs: highlightSubstitutedGlyphs ?? s.highlightSubstitutedGlyphs,
        gridSize: gridSize ?? s.gridSize,
        gridColor: gridColor ?? s.gridColor,
        paperColor: paperColor ?? s.paperColor,
        simulateColoredPaper: simulateColoredPaper ?? s.simulateColoredPaper,
        transparencyFlattenerPreset: transparencyFlattenerPreset ?? s.transparencyFlattenerPreset,
        discardWhiteOverprint: discardWhiteOverprint ?? s.discardWhiteOverprint,
        pageIsolatedBlending: pageIsolatedBlending ?? s.pageIsolatedBlending,
        pageKnockoutGroup: pageKnockoutGroup ?? s.pageKnockoutGroup
    )
}

/// Convert a document to PDF bytes.
public func documentToPdf(_ doc: Document) -> Data {
    let pages = printPages(doc)
    let sheets = printSheets(doc, pages)
    let data = NSMutableData()
    guard let consumer = CGDataConsumer(data: data as CFMutableData) else {
        return Data()
    }
    // Use the first sheet's size as the default; each beginPDFPage call says its own.
    var defaultMediaBox = sheets.first?.box ?? CGRect(x: 0, y: 0, width: 612, height: 792)
    guard let ctx = CGContext(consumer: consumer, mediaBox: &defaultMediaBox, nil) else {
        return Data()
    }
    let printed = asPrinted(doc)
    for sheet in sheets {
        var box = sheet.box
        let pageInfo: CFDictionary = [
            kCGPDFContextMediaBox as String: NSData(bytes: &box, length: MemoryLayout<CGRect>.size)
        ] as CFDictionary
        ctx.beginPDFPage(pageInfo)
        drawPage(ctx, printed, pages[sheet.page], sheet)
        ctx.endPDFPage()
    }
    ctx.closePDF()
    return data as Data
}

// MARK: - Per-page draw

/// One sheet of the job, in points from its lower left corner: a page of the PDF, and
/// the Print dialog's picture of it. `doc` is the document as it is printed.
func drawPage(_ ctx: CGContext, _ doc: Document, _ page: PrintPage, _ sheet: PrintSheet) {
    // Only what is not the identity: a page on a paper of its own size starts as it is.
    let place = sheet.place(page)
    if !place.isIdentity { ctx.concatenate(place) }
    ctx.saveGState()
    // Phase 4: path-flattening tolerance. CGContext.setFlatness
    // matches the PDF ``i`` operator semantically, but stays inside
    // the saveGState scope so it doesn't leak between pages. Default
    // 1.0 = PDF default; setting it explicitly here is a no-op for
    // unchanged docs but propagates user choices on Composite + on
    // every separations page.
    let flatness = doc.printPreferences.graphics.flatness
    if abs(flatness - 1.0) > .ulpOfOne {
        ctx.setFlatness(CGFloat(min(max(flatness, 0.0), 100.0)))
    }
    // Phase 5: rendering intent. CGContext.setRenderingIntent
    // matches the PDF ``ri`` operator. Stays inside the saveGState
    // scope so it doesn't leak between pages. Default
    // RelativeColorimetric matches PDF 1.7 §11.6.5.8 default; emit
    // only when non-default to keep output byte-equivalent.
    let intent = doc.printPreferences.colorManagement.renderingIntent
    if intent != .relativeColorimetric {
        let cgIntent: CGColorRenderingIntent = {
            switch intent {
            case .perceptual: return .perceptual
            case .relativeColorimetric: return .relativeColorimetric
            case .saturation: return .saturation
            case .absoluteColorimetric: return .absoluteColorimetric
            }
        }()
        ctx.setRenderingIntent(cgIntent)
    }
    // The artwork, on its ground, as far as the bleed: the marks are beyond it.
    let (top, right, bottom, left) = activeBleed(doc)
    let paper = CGRect(x: page.trimXOff - left, y: page.trimYOff - bottom, width: page.srcW + left + right, height: page.srcH + top + bottom)
    ctx.clip(to: paper)
    // An artboard's colour is printed. Its white is the paper, which is drawn only
    // where something is blended with it: a page starts empty.
    if doc.layers.contains(where: { blends(.layer($0)) }) {
        ctx.setFillColor(CGColor(srgbRed: 1, green: 1, blue: 1, alpha: 1))
        ctx.fill(paper)
    }
    func ground(_ rect: CGRect, _ fill: ArtboardFill) {
        guard case .color(let hex) = fill, let (r, g, b, _) = Color.fromHex(hex)?.toRgba() else { return }
        ctx.setFillColor(CGColor(srgbRed: r, green: g, blue: b, alpha: 1))
        ctx.fill(rect)
    }
    if let board = page.board {
        ground(paper, board)
    } else {
        for ab in doc.artboards {
            ground(CGRect(x: page.trimXOff + ab.x - page.srcX, y: page.trimYOff + page.srcH - (ab.y - page.srcY) - ab.height,
                          width: ab.width, height: ab.height), ab.fill)
        }
    }
    // From the drawing, y down, to the page, y up; the artboard's corner, the
    // job's own scale and offset.
    let scale = artworkScale(doc)
    let (px, py) = (doc.printPreferences.placementX, doc.printPreferences.placementY)
    ctx.concatenate(CGAffineTransform(a: scale, b: 0, c: 0, d: -scale, tx: page.trimXOff + px - scale * page.srcX,
                                      ty: page.trimYOff + page.srcH - py + scale * page.srcY))
    drawPrinted(ctx, doc, page: sheet.box)
    ctx.restoreGState()

    // The marks, in the page's own space: y up, about the artboard.
    for mark in printMarks(doc, page) { drawMark(ctx, mark) }
}

private func drawMark(_ ctx: CGContext, _ mark: PrintMark) {
    ctx.saveGState()
    defer { ctx.restoreGState() }
    switch mark {
    case .lines(let width, let lines, let circle):
        ctx.setStrokeColor(CGColor(srgbRed: 0, green: 0, blue: 0, alpha: 1))
        ctx.setLineWidth(width)
        if let (x, y, r) = circle {
            ctx.strokeEllipse(in: CGRect(x: x - r, y: y - r, width: 2 * r, height: 2 * r))
        }
        for (x1, y1, x2, y2) in lines {
            ctx.move(to: CGPoint(x: x1, y: y1))
            ctx.addLine(to: CGPoint(x: x2, y: y2))
        }
        ctx.strokePath()
    case .square(let x, let y, let side, let (r, g, b)):
        ctx.setFillColor(CGColor(srgbRed: r, green: g, blue: b, alpha: 1))
        ctx.fill(CGRect(x: x, y: y, width: side, height: side))
    case .text(let x, let y, let text):
        let attrs: [NSAttributedString.Key: Any] = [
            .font: withFontLookup { NSFont(name: "Helvetica", size: 6) ?? NSFont.systemFont(ofSize: 6) },
            .foregroundColor: NSColor.black,
            .paragraphStyle: ltrParagraphStyle,
        ]
        ctx.textPosition = CGPoint(x: x, y: y)
        CTLineDraw(CTLineCreateWithAttributedString(NSAttributedString(string: text, attributes: attrs)), ctx)
    }
}

// MARK: - Element walk

/// Whether anything of `elem` is blended with what is under it.
private func blends(_ elem: Element) -> Bool {
    if elem.blendMode != .normal { return true }
    switch elem {
    case .live(.transformed(let t)): return blends(t.child)
    case .live(.reference): return true // Its original may; white under a page is no harm.
    default: return elemKids(elem).contains(where: blends)
    }
}

private func elemKids(_ elem: Element) -> [Element] {
    switch elem {
    case .layer(let l): return l.children
    case .group(let g): return g.children
    default: return []
    }
}
