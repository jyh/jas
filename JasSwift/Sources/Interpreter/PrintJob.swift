import AppKit
import SwiftUI

// The Print dialog's picture of a sheet (specification/ARTBOARDS_PRINT.md, The
// picture of the page): what the PDF has there, drawn by the same function. Rust's
// twins are `interpreter/print_job.rs` and `canvas/page_picture.rs`.

/// `doc` with what `action`'s field writes would put into it, were it run with the
/// dialog's own fields as its params. So what the picture shows is what Done writes:
/// there is no second list of which field is which setting.
func withDialogFields(_ doc: Document, action: [String: Any], fields: [String: Any]) -> Document {
    var p = doc.printPreferences
    for effect in action["effects"] as? [Any] ?? [] {
        for (verb, args) in effect as? [String: Any] ?? [:] {
            guard verb.hasPrefix("doc.set_"), verb.hasSuffix("_field"), let args = args as? [String: Any],
                  let name = args["value"] as? String, name.hasPrefix("param."), let value = fields[String(name.dropFirst(6))],
                  let field = args["field"] as? String else { continue }
            p = printConfigField(p, verb: String(verb.dropFirst(4)), field: field, val: Value.fromJson(value),
                                 index: (args["index"] as? NSNumber)?.intValue ?? 0) ?? p
        }
    }
    return doc.replacing(printPreferences: p)
}

/// The sheet to show of `count`, from 1, when the dialog asks for `asked`.
func sheetShown(_ asked: Double, _ count: Int) -> Int {
    asked >= 1 ? Int(min(asked, Double(max(count, 1)))) : 1
}

/// A sheet of the job, `w` by `h` pixels, on white.
func sheetPicture(_ doc: Document, _ page: PrintPage, _ sheet: PrintSheet, _ w: Int, _ h: Int) -> CGImage? {
    guard let ctx = CGContext(data: nil, width: w, height: h, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!,
                              bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return nil }
    ctx.setFillColor(CGColor(srgbRed: 1, green: 1, blue: 1, alpha: 1))
    ctx.fill(CGRect(x: 0, y: 0, width: w, height: h))
    ctx.scaleBy(x: Double(w) / sheet.w, y: Double(h) / sheet.h)
    drawPage(ctx, asPrinted(doc), page, sheet)
    return ctx.makeImage()
}

/// The pictures of the last job that was shown: a dialog draws itself anew far more
/// often than its job changes.
@MainActor private final class PagePictures {
    static let shared = PagePictures()
    private var job = ""
    private var doc = Document()
    private var pages: [PrintPage] = []
    private var sheets: [PrintSheet] = []
    private var images: [Int: CGImage] = [:]

    /// Sheet `asked` of `doc`'s job, as large as fits into `place`, which it is, and
    /// how many there are.
    func sheet(_ doc: Document, job: String, asked: Double, place: CGSize) -> (CGImage?, CGSize, Int, Int)? {
        if job != self.job {
            (self.job, self.doc, images) = (job, doc, [:])
            pages = printPages(doc)
            sheets = printSheets(doc, pages)
        }
        let shown = sheetShown(asked, sheets.count)
        guard sheets.indices.contains(shown - 1) else { return nil }
        let sheet = sheets[shown - 1]
        let k = min(place.width / sheet.w, place.height / sheet.h)
        let size = CGSize(width: max(sheet.w * k, 1), height: max(sheet.h * k, 1))
        if images[shown] == nil {
            images[shown] = sheetPicture(self.doc, pages[sheet.page], sheet, Int((size.width * 2).rounded()), Int((size.height * 2).rounded()))
        }
        return (images[shown], size, shown, sheets.count)
    }
}

/// A sheet of the print job that the dialog's fields make, and the two buttons that go
/// through its sheets. `job` names the action that would write the fields.
struct PagePreviewView: View {
    let model: Model
    let element: [String: Any]
    let context: [String: Any]
    /// Writes the sheet's number, from 1, into the field that `bind.value` names.
    let go: (Int) -> Void

    var body: some View {
        let style = element["style"] as? [String: Any] ?? [:]
        let place = CGSize(width: jsonNumber(style["width"]) ?? 200, height: jsonNumber(style["height"]) ?? 260)
        let id = element["id"] as? String ?? ""
        let asked: Double = {
            guard let e = (element["bind"] as? [String: Any])?["value"] as? String,
                  case .number(let n) = evaluate(e, context: context) else { return 1 }
            return n
        }()
        let action = (WorkspaceData.load()?.actions()[element["job"] as? String ?? ""] as? [String: Any]) ?? [:]
        let doc = withDialogFields(model.document, action: action, fields: context["dialog"] as? [String: Any] ?? [:])
        let job = "\(model.recomputeIdentity) \(model.generation) \(doc.printPreferences)"
        if let (image, size, shown, count) = PagePictures.shared.sheet(doc, job: job, asked: asked, place: place) {
            VStack(spacing: 8) {
                ZStack {
                    if let image {
                        Image(nsImage: NSImage(cgImage: image, size: size))
                            .resizable()
                            .frame(width: size.width, height: size.height)
                            .overlay(Rectangle().stroke(SwiftUI.Color.gray, lineWidth: 1))
                            .accessibilityLabel(SwiftUI.Text("\(leafAxLabel(element, context) ?? ""), \(shown) of \(count)"))
                            .accessibilityIdentifier("\(id)_picture")
                    }
                }
                .frame(width: place.width, height: place.height)
                HStack(spacing: 8) {
                    Button("\u{2039}") { go(shown - 1) }.disabled(shown == 1)
                        .accessibilityLabel("Previous Page").accessibilityIdentifier("\(id)_previous")
                    SwiftUI.Text("\(shown) of \(count)").font(.system(size: 12)).accessibilityIdentifier("\(id)_count")
                    Button("\u{203a}") { go(shown + 1) }.disabled(shown == count)
                        .accessibilityLabel("Next Page").accessibilityIdentifier("\(id)_next")
                }
            }
            .frame(width: place.width)
        }
    }
}
