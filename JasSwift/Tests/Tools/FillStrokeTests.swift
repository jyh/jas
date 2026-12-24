import Testing
@testable import JasLib

// MARK: - Model fillOnTop property

@Test func modelFillOnTopDefault() {
    let model = Model()
    #expect(model.fillOnTop == true)
}

@Test func modelFillOnTopToggle() {
    let model = Model()
    model.fillOnTop.toggle()
    #expect(model.fillOnTop == false)
    model.fillOnTop.toggle()
    #expect(model.fillOnTop == true)
}

// MARK: - Default fill/stroke values

@Test func modelDefaultFillIsNil() {
    let model = Model()
    #expect(model.defaultFill == nil)
}

@Test func modelDefaultStrokeIsBlack() {
    let model = Model()
    #expect(model.defaultStroke != nil)
    #expect(model.defaultStroke?.color == .black)
}

// MARK: - Reset defaults (d/D shortcut logic)

@Test func resetFillStrokeDefaults() {
    let model = Model()
    model.defaultFill = Fill(color: .white)
    model.defaultStroke = Stroke(color: Color(r: 1.0, g: 0.0, b: 0.0))
    // Reset
    model.defaultFill = nil
    model.defaultStroke = Stroke(color: .black)
    #expect(model.defaultFill == nil)
    #expect(model.defaultStroke?.color == .black)
}
