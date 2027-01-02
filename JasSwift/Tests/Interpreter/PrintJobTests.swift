import CoreGraphics
import Foundation
import Testing
@testable import JasLib

/// Rust's twins are in `interpreter/print_job.rs`.
@Test func thePictureShowsWhatDoneWouldWrite() throws {
    let actions = try #require(WorkspaceData.load()).actions()
    let fields: [String: Any] = ["media_size": "a4", "mab_trim_marks": true, "out_mode": "separations", "out_ink2_print": false,
                                 "gfx_flatness": 3, "cm_rendering_intent": "saturation", "tile_overlap_v": 7, "page": 4]
    let doc = Document(printPreferences: PrintPreferences(copies: 9))
    for name in ["print_dialog_done", "print_dialog_print"] {
        let p = withDialogFields(doc, action: try #require(actions[name] as? [String: Any]), fields: fields).printPreferences
        #expect(p.mediaSize == .a4 && p.marksAndBleed.trimMarks && p.output.mode == .separations && p.graphics.flatness == 3)
        #expect(p.output.inks.map(\.print) == [true, true, false, true])
        #expect(p.colorManagement.renderingIntent == .saturation && p.tileOverlapV == 7)
        // What the dialog does not show stays.
        #expect(p.copies == 9 && p.mediaWidth == 612)
    }
}

@Test func thePictureGoesThroughTheSheetsThereAre() {
    for (asked, count, want) in [(1.0, 3, 1), (3, 3, 3), (4, 3, 3), (0, 3, 1), (-2, 3, 1), (2, 0, 1)] {
        #expect(sheetShown(asked, count) == want, "\(asked) of \(count)")
    }
}

/// The picture has the artwork, the marks and the white paper where the PDF has them.
@Test func thePictureOfASheet() throws {
    let red = Element.rect(Rect(x: 0, y: 0, width: 50, height: 50, fill: Fill(color: .rgb(r: 1, g: 0, b: 0, a: 1))))
    let p = PrintPreferences(mediaSize: .custom, mediaWidth: 200, mediaHeight: 200, marksAndBleed: MarksAndBleed(colorBars: true, markOffset: 6))
    let doc = Document(layers: [Layer(children: [red])], artboards: [Artboard(id: "a", name: "A", x: 0, y: 0, width: 100, height: 100)],
                       printPreferences: p)
    let pages = printPages(doc)
    let image = try #require(sheetPicture(doc, pages[0], printSheets(doc, pages)[0], 400, 400))
    let data = try #require(image.dataProvider?.data as Data?)
    func at(_ x: Int, _ y: Int) -> [UInt8] { (0..<3).map { data[2 * y * image.bytesPerRow + 2 * x * 4 + $0] } }
    // The artboard's corner is 50 from the paper's, as it lies in the middle.
    #expect(at(55, 55) == [255, 0, 0] && at(97, 97) == [255, 0, 0])
    #expect(at(45, 55) == [255, 255, 255] && at(105, 55) == [255, 255, 255] && at(5, 5) == [255, 255, 255])
    // Cyan is the first of the squares, its lower side 6 above the edge.
    #expect(at(55, 40) == [0, 255, 255] && at(55, 46) == [255, 255, 255])
}
