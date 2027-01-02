import CoreGraphics
import Foundation

// Which pages a print job has, and on what paper they lie (specification/EXPORT.md,
// The pages): what the PDF (PDF.swift) and the Print dialog's picture both draw.
// Rust's twin is `geometry/print_pages.rs`.

/// Length of a single trim mark in points.
private let trimMarkLength = 12.0
/// Radius of the registration mark's circle; its cross goes 2 past it.
private let regMarkRadius = 4.0
/// Edge of one colour-bar square in points.
private let colorBarSwatch = 10.0
/// A poster is no larger than so many sheets each way.
private let mostSheets = 20.0

/// One page as it is before the paper: the artboard with its bleed and the room for
/// its marks. The artboard sits inside at `trimXOff`, `trimYOff`, y up.
struct PrintPage {
    let w: Double
    let h: Double
    let srcX: Double
    let srcY: Double
    let srcW: Double
    let srcH: Double
    let trimXOff: Double
    let trimYOff: Double
    /// The ink, when this page is one of a separations job.
    var separationLabel: String?
    /// The colour of its artboard; nil for a page of them all.
    let board: ArtboardFill?
}

/// One sheet of paper, and where a page lies on it.
struct PrintSheet {
    /// Its page, as an index into ``printPages(_:)``.
    let page: Int
    let w: Double
    let h: Double
    /// How much larger the whole page is on the paper, its bleed and marks with it.
    let scale: Double
    /// Where the page's upper left corner is, from the paper's, to the right and down.
    let x: Double
    let y: Double

    var box: CGRect { CGRect(x: 0, y: 0, width: w, height: h) }

    /// From the page, y up from its lower left corner, to the sheet, y up likewise.
    func place(_ page: PrintPage) -> CGAffineTransform {
        CGAffineTransform(a: scale, b: 0, c: 0, d: scale, tx: x, ty: h - y - page.h * scale)
    }
}

/// The sheets of the job in their order.
func printSheets(_ doc: Document, _ pages: [PrintPage]) -> [PrintSheet] {
    let all = pages.enumerated().flatMap { sheetsOf(doc, $0.offset, $0.element) }
    return doc.printPreferences.reverseOrder ? all.reversed() : all
}

private func sheetsOf(_ doc: Document, _ i: Int, _ page: PrintPage) -> [PrintSheet] {
    let p = doc.printPreferences
    let (w, h) = (page.w, page.h)
    let tiled = p.scalingMode == .tile
    let enlarged = tiled && p.customScale > 0 ? p.customScale / 100 : 1
    func whole(_ scale: Double) -> [PrintSheet] {
        [PrintSheet(page: i, w: w * scale, h: h * scale, scale: scale, x: 0, y: 0)]
    }
    typealias Paper = (w: Double, h: Double)
    guard let upright = paper(p) else { return whole(enlarged) }
    let turned = Paper(w: upright.h, h: upright.w)
    // Larger is better, then fewer.
    func better(_ of: (Paper) -> (Double, Int)) -> Paper {
        let (a, b) = (of(upright), of(turned))
        if !p.autoRotate || a == b { return p.orientation == .portrait ? upright : turned }
        return a.0 > b.0 || (a.0 == b.0 && a.1 < b.1) ? upright : turned
    }
    if tiled {
        func laid(_ on: Paper) -> (scale: Double, across: Int, down: Int, stepW: Double, stepH: Double) {
            let overW = p.tileOverlapH > 0 ? min(p.tileOverlapH, on.w / 2) : 0
            let overH = p.tileOverlapV > 0 ? min(p.tileOverlapV, on.h / 2) : 0
            let (stepW, stepH) = (on.w - overW, on.h - overH)
            let scale = min(enlarged, (mostSheets * stepW + overW) / w, (mostSheets * stepH + overH) / h)
            func many(_ all: Double, _ over: Double, _ step: Double) -> Int {
                Int(min(max(((all - over - 0.01) / step).rounded(.up), 1), mostSheets))
            }
            return (scale, many(w * scale, overW, stepW), many(h * scale, overH, stepH), stepW, stepH)
        }
        let on = better { let l = laid($0); return (l.scale, l.across * l.down) }
        let l = laid(on)
        return (0..<l.down).flatMap { row in (0..<l.across).map { col in
            PrintSheet(page: i, w: on.w, h: on.h, scale: l.scale, x: -Double(col) * l.stepW, y: -Double(row) * l.stepH)
        } }
    }
    func fits(_ on: Paper) -> Double { min(on.w / w, on.h / h, 1) }
    let on = better { (fits($0), 0) }
    let scale = p.scalingMode == .fitToPage ? fits(on) : 1
    if p.mediaSize == .definedByDriver { return whole(scale) }
    return [PrintSheet(page: i, w: on.w, h: on.h, scale: scale, x: (on.w - w * scale) / 2, y: (on.h - h * scale) / 2)]
}

/// The paper, upright; none where nothing asks for one, or it has no size.
private func paper(_ p: PrintPreferences) -> (w: Double, h: Double)? {
    let size: (w: Double, h: Double)
    switch p.mediaSize {
    case .letter: size = (612, 792)
    case .legal: size = (612, 1008)
    case .tabloid: size = (792, 1224)
    case .a3: size = (842, 1191)
    case .a4: size = (595, 842)
    case .a5: size = (420, 595)
    case .definedByDriver where p.scalingMode != .fitToPage && p.scalingMode != .tile: return nil
    // No driver tells its paper, so the two fields say it.
    case .custom, .definedByDriver: size = (p.mediaWidth, p.mediaHeight)
    }
    return size.w > 0 && size.h > 0 && size.w.isFinite && size.h.isFinite ? size : nil
}

// MARK: - Which artboards

/// The artboards that `text` names, from 0, of `n`; all of them if it names none.
private func range(_ text: String, _ n: Int) -> [Int] {
    var named = [Bool](repeating: false, count: n)
    let bare = String(text.unicodeScalars.filter { !$0.properties.isWhitespace }.map { $0 == "\u{2013}" ? "-" : Character($0) })
    func number(_ t: Substring) -> Int? {
        !t.isEmpty && t.utf8.allSatisfy { (48...57).contains($0) } ? Int(t) ?? .max : nil
    }
    for piece in bare.split(separator: ",", omittingEmptySubsequences: false) {
        let ends = piece.split(separator: "-", maxSplits: 1, omittingEmptySubsequences: false)
        let from: Int, to: Int
        if ends.count == 1 {
            guard let k = number(ends[0]) else { continue }
            (from, to) = (k, k)
        } else {
            if ends[0].isEmpty && ends[1].isEmpty { continue }
            guard let a = ends[0].isEmpty ? 1 : number(ends[0]), let b = ends[1].isEmpty ? max(n, a) : number(ends[1]) else { continue }
            (from, to) = (min(a, b), max(a, b))
        }
        let (first, last) = (max(from, 1), min(to, n))
        if first <= last { for k in first...last { named[k - 1] = true } }
    }
    let chosen = (0..<n).filter { named[$0] }
    return chosen.isEmpty ? Array(0..<n) : chosen
}

private func chosenArtboards(_ doc: Document) -> [Artboard] {
    let p = doc.printPreferences
    let all = doc.artboards.count
    let chosen = (p.artboardRangeMode == .range ? range(p.artboardRange, all) : Array(0..<all)).map { doc.artboards[$0] }
    guard p.skipBlankArtboards else { return chosen }
    let boxes = printedBoxes(doc)
    let s = artworkScale(doc)
    let full = chosen.filter { ab in
        boxes.contains { b in
            let (x, y) = (s * (b.x - ab.x) + p.placementX, s * (b.y - ab.y) + p.placementY)
            return max(x, 0) < min(x + s * b.width, ab.width) && max(y, 0) < min(y + s * b.height, ab.height)
        }
    }
    return full.isEmpty ? Array(chosen.prefix(1)) : full
}

/// The boxes of what is printed, with the strokes.
private func printedBoxes(_ doc: Document) -> [BBox] {
    let printed = asPrinted(doc)
    let resolver = DocResolver(printed)
    var out: [BBox] = []
    func walk(_ elem: Element, _ path: [Int]) {
        if elem.visibility == .invisible { return }
        let children: [Element]
        switch elem {
        case .layer(let l): children = l.children
        case .group(let g): children = g.children
        default:
            if let b = elementBoxOnPage(printed, path, resolver, { $0.bounds }) { out.append(b) }
            return
        }
        for (i, child) in children.enumerated() { walk(child, path + [i]) }
    }
    for (i, layer) in printed.layers.enumerated() { walk(.layer(layer), [i]) }
    return out
}

// MARK: - Pages

/// The bleed: the document setup's while `useDocumentBleed`, else the job's own.
func activeBleed(_ doc: Document) -> (Double, Double, Double, Double) {
    let m = doc.printPreferences.marksAndBleed
    if m.useDocumentBleed {
        let d = doc.documentSetup
        return (d.bleedTop, d.bleedRight, d.bleedBottom, d.bleedLeft)
    }
    return (m.bleedTop, m.bleedRight, m.bleedBottom, m.bleedLeft)
}

/// The pages of the job before they lie on paper.
func printPages(_ doc: Document) -> [PrintPage] {
    let (top, right, bottom, left) = activeBleed(doc)
    let m = doc.printPreferences.marksAndBleed
    let marked = m.allPrinterMarks || m.trimMarks || m.registrationMarks || m.colorBars || m.pageInformation
    let room = marked ? m.markOffset + trimMarkLength + 2 : 0
    func page(_ x: Double, _ y: Double, _ w: Double, _ h: Double, _ board: ArtboardFill?) -> PrintPage {
        PrintPage(w: w + left + right + 2 * room, h: h + top + bottom + 2 * room, srcX: x, srcY: y, srcW: w, srcH: h,
                  trimXOff: left + room, trimYOff: bottom + room, board: board)
    }
    let base: [PrintPage]
    if doc.artboards.isEmpty {
        base = [page(0, 0, 612, 792, nil)]
    } else if doc.printPreferences.ignoreArtboards {
        let (x, y) = (doc.artboards.map(\.x).min()!, doc.artboards.map(\.y).min()!)
        base = [page(x, y, doc.artboards.map { $0.x + $0.width }.max()! - x, doc.artboards.map { $0.y + $0.height }.max()! - y, nil)]
    } else {
        base = chosenArtboards(doc).map { page($0.x, $0.y, $0.width, $0.height, $0.fill) }
    }
    let out = doc.printPreferences.output
    let inks = out.mode == .separations ? out.inks.filter(\.print) : []
    if inks.isEmpty { return base }
    return base.flatMap { page in inks.map { ink in
        var p = page
        p.separationLabel = ink.name
        return p
    } }
}

/// The document as it is printed: the layers the job asks for, and each thing with
/// its looks, as an outline is a way of seeing the screen (PRINT.md, What is
/// printed).
func asPrinted(_ doc: Document) -> Document {
    let all = doc.printPreferences.printLayers == .all
    let forPaper = doc.printPreferences.printLayers == .visiblePrintable
    func printed(_ elem: Element) -> Element {
        var shown = elem.visibility == .outline ? Visibility.preview : elem.visibility
        if case .layer = elem, all, shown == .invisible { shown = .preview }
        // A layer that is not for print stays away with all it holds.
        if case .layer(let l) = elem, forPaper, !l.prints { shown = .invisible }
        var out = shown == elem.visibility ? elem : elem.withVisibility(shown)
        switch out {
        case .layer(let l): out = .layer(l.withChildren(l.children.map(printed)))
        case .group(let g): out = .group(g.withChildren(g.children.map(printed)))
        case .live(.transformed(var t)):
            t.child = printed(t.child)
            out = .live(.transformed(t))
        default: break
        }
        return out
    }
    let layers = doc.layers.map { l -> Layer in
        guard case .layer(let out) = printed(.layer(l)) else { return l }
        return out
    }
    return doc.replacing(layers: layers, symbols: doc.symbols.map(printed))
}

// MARK: - Marks

/// One thing of the marks, in the page's space, y up from its lower left corner.
enum PrintMark {
    /// Black lines and a circle (centre, radius), `width` wide.
    case lines(width: Double, [(Double, Double, Double, Double)], circle: (Double, Double, Double)?)
    /// A square from its lower left corner.
    case square(x: Double, y: Double, side: Double, (Double, Double, Double))
    /// Black Helvetica of 6 pt from the start of its baseline.
    case text(x: Double, y: Double, String)
}

/// The marks of a page (EXPORT.md, The marks), and the name of its ink.
func printMarks(_ doc: Document, _ page: PrintPage) -> [PrintMark] {
    let m = doc.printPreferences.marksAndBleed
    let (l, b, r, t) = (page.trimXOff, page.trimYOff, page.trimXOff + page.srcW, page.trimYOff + page.srcH)
    let o = m.markOffset
    var out: [PrintMark] = []
    if m.allPrinterMarks || m.trimMarks {
        var lines: [(Double, Double, Double, Double)] = []
        for (x, sx) in [(l, -1.0), (r, 1.0)] {
            for (y, sy) in [(b, -1.0), (t, 1.0)] {
                lines.append((x + sx * o, y, x + sx * (o + trimMarkLength), y))
                lines.append((x, y + sy * o, x, y + sy * (o + trimMarkLength)))
            }
        }
        out.append(.lines(width: max(m.trimMarkWeight, 0.05), lines, circle: nil))
    }
    if m.allPrinterMarks || m.registrationMarks {
        let (off, arm) = (o + regMarkRadius, regMarkRadius + 2)
        for (x, y) in [((l + r) / 2, t + off), ((l + r) / 2, b - off), (l - off, (b + t) / 2), (r + off, (b + t) / 2)] {
            out.append(.lines(width: 0.5, [(x - arm, y, x + arm, y), (x, y - arm, x, y + arm)], circle: (x, y, regMarkRadius)))
        }
    }
    if m.allPrinterMarks || m.colorBars {
        let inks: [(Double, Double, Double)] = [(0, 1, 1), (1, 0, 1), (1, 1, 0), (0, 0, 0), (1, 0, 0), (0, 1, 0), (0, 0, 1), (0.5, 0.5, 0.5)]
        for (i, rgb) in inks.enumerated() {
            out.append(.square(x: l + Double(i) * colorBarSwatch, y: t + o, side: colorBarSwatch, rgb))
        }
    }
    if m.allPrinterMarks || m.pageInformation {
        out.append(.text(x: l, y: b - o - 8, "Jas \u{b1} page"))
    }
    if let name = page.separationLabel {
        // EXPORT.md: letters of the name beyond plain ASCII are dropped.
        out.append(.text(x: r - 80, y: b - 14, String(name.unicodeScalars.filter { (0x20..<0x7f).contains($0.value) }.map(Character.init))))
    }
    return out
}

/// The job's own scale of the artwork on its page.
func artworkScale(_ doc: Document) -> Double {
    doc.printPreferences.scalingMode == .custom ? doc.printPreferences.customScale / 100 : 1
}
