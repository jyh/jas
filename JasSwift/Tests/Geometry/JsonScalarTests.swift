import Foundation
import Testing
@testable import JasLib

struct JsonScalarTests {

    @Test func jsonSerializedBooleansAndNumbersStayDistinct() throws {
        let raw = #"[true, false, 0, 1, 0.0, 1.0, 2, -1, 1.5, "true", "0", null, [], {}]"#
        let parsed = try JSONSerialization.jsonObject(with: Data(raw.utf8)) as! [Any]

        // JSON true / false
        #expect(jsonBool(parsed[0]) == true)
        #expect(jsonNumber(parsed[0]) == nil)
        #expect(jsonInt(parsed[0]) == nil)

        #expect(jsonBool(parsed[1]) == false)
        #expect(jsonNumber(parsed[1]) == nil)
        #expect(jsonInt(parsed[1]) == nil)

        // JSON 0 / 1 / 0.0 / 1.0 — valid numbers, NEVER booleans
        #expect(jsonBool(parsed[2]) == nil)
        #expect(jsonNumber(parsed[2]) == 0.0)
        #expect(jsonInt(parsed[2]) == 0)

        #expect(jsonBool(parsed[3]) == nil)
        #expect(jsonNumber(parsed[3]) == 1.0)
        #expect(jsonInt(parsed[3]) == 1)

        #expect(jsonBool(parsed[4]) == nil)
        #expect(jsonNumber(parsed[4]) == 0.0)
        #expect(jsonInt(parsed[4]) == 0)

        #expect(jsonBool(parsed[5]) == nil)
        #expect(jsonNumber(parsed[5]) == 1.0)
        #expect(jsonInt(parsed[5]) == 1)

        // Other numbers
        #expect(jsonBool(parsed[6]) == nil)
        #expect(jsonNumber(parsed[6]) == 2.0)
        #expect(jsonInt(parsed[6]) == 2)

        #expect(jsonBool(parsed[7]) == nil)
        #expect(jsonNumber(parsed[7]) == -1.0)
        #expect(jsonInt(parsed[7]) == -1)

        #expect(jsonBool(parsed[8]) == nil)
        #expect(jsonNumber(parsed[8]) == 1.5)
        #expect(jsonInt(parsed[8]) == nil)

        // Strings, null, containers
        for idx in 9..<parsed.count {
            #expect(jsonBool(parsed[idx]) == nil)
            #expect(jsonNumber(parsed[idx]) == nil)
            #expect(jsonInt(parsed[idx]) == nil)
        }
    }

    @Test func nativeSwiftValuesWorkIdentically() {
        let swiftValues: [Any] = [
            true,
            false,
            Int(0),
            Int(1),
            Double(0.0),
            Double(1.0),
            Double(1.5),
            Float(2.0),
            CGFloat(3.0),
            NSNumber(value: true),
            NSNumber(value: false),
            NSNumber(value: 0),
            NSNumber(value: 1),
        ]

        #expect(jsonBool(swiftValues[0]) == true)
        #expect(jsonNumber(swiftValues[0]) == nil)
        #expect(jsonInt(swiftValues[0]) == nil)

        #expect(jsonBool(swiftValues[1]) == false)
        #expect(jsonNumber(swiftValues[1]) == nil)
        #expect(jsonInt(swiftValues[1]) == nil)

        #expect(jsonBool(swiftValues[2]) == nil)
        #expect(jsonNumber(swiftValues[2]) == 0.0)
        #expect(jsonInt(swiftValues[2]) == 0)

        #expect(jsonBool(swiftValues[3]) == nil)
        #expect(jsonNumber(swiftValues[3]) == 1.0)
        #expect(jsonInt(swiftValues[3]) == 1)

        #expect(jsonBool(swiftValues[4]) == nil)
        #expect(jsonNumber(swiftValues[4]) == 0.0)
        #expect(jsonInt(swiftValues[4]) == 0)

        #expect(jsonBool(swiftValues[5]) == nil)
        #expect(jsonNumber(swiftValues[5]) == 1.0)
        #expect(jsonInt(swiftValues[5]) == 1)

        #expect(jsonBool(swiftValues[6]) == nil)
        #expect(jsonNumber(swiftValues[6]) == 1.5)
        #expect(jsonInt(swiftValues[6]) == nil)

        #expect(jsonNumber(swiftValues[7]) == 2.0)
        #expect(jsonInt(swiftValues[7]) == 2)

        #expect(jsonNumber(swiftValues[8]) == 3.0)
        #expect(jsonInt(swiftValues[8]) == 3)

        #expect(jsonBool(swiftValues[9]) == true)
        #expect(jsonNumber(swiftValues[9]) == nil)
        #expect(jsonBool(swiftValues[10]) == false)
        #expect(jsonNumber(swiftValues[10]) == nil)
        #expect(jsonBool(swiftValues[11]) == nil)
        #expect(jsonNumber(swiftValues[11]) == 0.0)
        #expect(jsonBool(swiftValues[12]) == nil)
        #expect(jsonNumber(swiftValues[12]) == 1.0)
        #expect(jsonBool(nil) == nil)
        #expect(jsonNumber(nil) == nil)
        #expect(jsonInt(nil) == nil)
    }
}
