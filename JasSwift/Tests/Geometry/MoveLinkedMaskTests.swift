import Testing
import Foundation
@testable import JasLib

private func moveLinkedMaskFixtureURL() -> URL {
    URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .appendingPathComponent("test_fixtures")
        .appendingPathComponent("algorithms/move_linked_mask.json")
}

@Test func moveLinkedMaskCorpus() throws {
    let data = try Data(contentsOf: moveLinkedMaskFixtureURL())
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

        let opDict = try #require(c["op"] as? [String: Any])

        let model = Model(document: doc)
        let ctrl = Controller(model: model)
        model.beginTxn()
        let err = opApply(model, ctrl, opDict)
        model.commitTxn()
        #expect(err == nil, "\(name): opApply error \(String(describing: err))")

        let got = documentToTestJson(model.document)
        #expect(got == want, "\(name): document mismatch")
    }
}
