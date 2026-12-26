import Testing
import Foundation
@testable import JasLib

private func movePathFixtureURL() -> URL {
    URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .appendingPathComponent("test_fixtures")
        .appendingPathComponent("algorithms/move_path_command_points.json")
}

@Test func movePathCommandPointsCorpus() throws {
    let data = try Data(contentsOf: movePathFixtureURL())
    let root = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    let cases = try #require(root["cases"] as? [[String: Any]])
    #expect(!cases.isEmpty)

    for c in cases {
        let name = try #require(c["name"] as? String)
        let docData = try JSONSerialization.data(withJSONObject: try #require(c["doc"]))
        let docJson = try #require(String(data: docData, encoding: .utf8))
        let doc = testJsonToDocument(docJson)

        let expData = try JSONSerialization.data(withJSONObject: try #require(c["expected"]))
        let expJson = try #require(String(data: expData, encoding: .utf8))
        let want = documentToTestJson(testJsonToDocument(expJson))

        let dx = try #require((c["dx"] as? NSNumber)?.doubleValue)
        let dy = try #require((c["dy"] as? NSNumber)?.doubleValue)

        let model = Model(document: doc)
        let ctrl = Controller(model: model)
        model.beginTxn()
        let err = opApply(model, ctrl, ["op": "move_selection", "dx": dx, "dy": dy])
        model.commitTxn()
        #expect(err == nil, "\(name): opApply error \(String(describing: err))")

        let got = documentToTestJson(model.document)
        #expect(got == want, "\(name): document mismatch")
    }
}
