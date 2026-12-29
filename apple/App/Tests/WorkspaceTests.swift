import XCTest

nonisolated final class WorkspaceTests: XCTestCase {
    @MainActor private var app: XCUIApplication { XCUIApplication() }

    @MainActor
    func testPairAskApproveAndReview() throws {
        let given = ProcessInfo.processInfo.environment
        guard let address = given["SHED_UI_ADDRESS"], let code = given["SHED_UI_CODE"] else {
            throw XCTSkip("no demo service")
        }
        continueAfterFailure = false
        let fresh = app
        fresh.launchEnvironment["SHED_UI_SPEECH"] = given["SHED_UI_SPEECH"]
        fresh.launch()
        type(address, into: app.textFields["Address"])
        type(code, into: app.textFields["Pairing code"])
        shoot("1-pair")
        app.buttons["Connect"].tap()
        converse()
        changes()
        filesAndTerminal()
        if app.navigationBars.buttons["BackButton"].exists { app.navigationBars.buttons["BackButton"].tap() }
        pages()
        settings()
    }

    @MainActor
    private func converse() {
        tap(app.buttons["New thread"].firstMatch)
        let prompt = app.descendants(matching: .any)["Say what you want"].firstMatch
        type("Change the greeting", into: prompt)
        let folder = app.buttons["The project's folder"].firstMatch
        if folder.waitForExistence(timeout: 5) {
            folder.tap()
            tap(app.buttons["Its own copy"].firstMatch)
        }
        shoot("2-new")
        app.buttons["Start"].tap()

        let allow = app.buttons["Allow once"]
        XCTAssertTrue(allow.waitForExistence(timeout: 20))
        shoot("3-approval")
        queue()
        allow.tap()
        XCTAssertTrue(app.staticTexts["Nothing is committed yet"].waitForExistence(timeout: 20))
        XCTAssertTrue(allow.waitForNonExistence(timeout: 5))
        shoot("4-reply")
        let readers = app.buttons.matching(identifier: "Read aloud")
        tap(readers.element(boundBy: readers.count - 1))
        XCTAssertTrue(app.buttons["Pause"].firstMatch.waitForExistence(timeout: 5))
        shoot("4a-reading")
        tap(app.buttons["Stop reading"].firstMatch)
        dictate()
        sideChat()
        tap(app.buttons["Message"].firstMatch)
        tap(app.buttons["What this changed"].firstMatch)
        XCTAssertTrue(app.staticTexts["src/main.rs"].waitForExistence(timeout: 10))
        shoot("4b-turn")
        tap(app.buttons["Close"].firstMatch)
    }

    @MainActor
    private var message: XCUIElement {
        let field = NSPredicate(format: "elementType IN %@", [XCUIElement.ElementType.textView, .textField].map(\.rawValue))
        return app.descendants(matching: .any).matching(identifier: "Message").matching(field).firstMatch
    }

    @MainActor
    private func queue() {
        type("Say goodbye too", into: message)
        app.buttons["Send"].firstMatch.press(forDuration: 1)
        tap(app.buttons["Send after this turn"].firstMatch)
        tap(app.buttons["Waiting message"].firstMatch)
        shoot("3a-queued")
        tap(app.buttons["Edit"].firstMatch)
        XCTAssertTrue(app.buttons["Waiting message"].firstMatch.waitForNonExistence(timeout: 5))
        XCTAssertEqual(message.value as? String, "Say goodbye too")
        type(" as in #7", into: message)
        let pull = app.buttons.containing(contains("#7 Greet by name")).firstMatch
        XCTAssertTrue(pull.waitForExistence(timeout: 10))
        shoot("3c-offers")
        pull.tap()
        XCTAssertTrue((message.value as? String ?? "").contains("[#7 Greet by name](https://"))
        app.buttons["Send"].firstMatch.tap()
        XCTAssertTrue(app.staticTexts.containing(contains("take that along")).firstMatch.waitForExistence(timeout: 10))
        XCTAssertTrue(app.descendants(matching: .any).containing(contains("as in #7 Greet by name")).firstMatch.exists)
        shoot("3b-steered")
    }

    @MainActor
    private func sideChat() {
        type("/side Where is it set", into: message)
        app.buttons["Send"].firstMatch.tap()
        let add = app.buttons["Add to chat"].firstMatch
        XCTAssertTrue(add.waitForExistence(timeout: 20))
        shoot("4d-side")
        add.tap()
        XCTAssertTrue(app.staticTexts["Nothing is committed yet"].waitForExistence(timeout: 10))
        XCTAssertTrue((message.value as? String ?? "").contains("> It is in"))
        XCTAssertTrue(app.buttons.containing(contains("Where is it set")).firstMatch.exists)
        shoot("4e-quoted")
    }

    @MainActor
    private func dictate() {
        guard ProcessInfo.processInfo.environment["SHED_UI_SPEECH"] != nil else { return }
        tap(app.buttons["mic"].firstMatch)
        shoot("4c-dictating")
        let refused = app.staticTexts["This device has no speech model"]
        XCTAssertTrue(refused.waitForExistence(timeout: 30))
        tap(app.buttons["OK"].firstMatch)
        XCTAssertTrue(app.buttons["mic"].waitForExistence(timeout: 5))
    }

    @MainActor
    private func changes() {
        tap(app.buttons.containing(NSPredicate(format: "label CONTAINS 'changed file'")).firstMatch)
        tap(app.buttons["Commit & push"])
        XCTAssertTrue(app.staticTexts["No changes"].waitForExistence(timeout: 20))
        shoot("5-pushed")
        app.segmentedControls.buttons["Whole branch"].tap()
        XCTAssertTrue(app.staticTexts["src/main.rs"].waitForExistence(timeout: 10))
        shoot("6-diff")
        tap(app.buttons["Close"].firstMatch)
    }

    @MainActor
    private func filesAndTerminal() {
        tap(app.buttons["More"].firstMatch)
        shoot("7-menu")
        tap(app.buttons["Files"].firstMatch)
        tap(app.buttons["README.md"].firstMatch)
        XCTAssertTrue(app.staticTexts["Hello"].waitForExistence(timeout: 10))
        tap(app.buttons["Edit"].firstMatch)
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 10))
        app.textViews.firstMatch.typeText("More words ")
        shoot("7b-edit")
        tap(app.buttons["Done"].firstMatch)
        XCTAssertTrue(app.staticTexts.containing(contains("More words")).firstMatch.waitForExistence(timeout: 10))
        shoot("7c-saved")
        app.navigationBars.buttons.firstMatch.tap()
        tap(app.buttons["Close"].firstMatch)

        tap(app.buttons["Terminal"].firstMatch)
        XCTAssertTrue(app.staticTexts.containing(contains("demo %")).firstMatch.waitForExistence(timeout: 15))
        app.typeText("ls")
        XCTAssertTrue(app.staticTexts.containing(contains("ls")).firstMatch.waitForExistence(timeout: 10))
        shoot("8-terminal")
        tap(app.buttons["Close"].firstMatch)
        browser()
    }

    @MainActor
    private func browser() {
        tap(app.buttons["More"].firstMatch)
        tap(app.buttons["Browser"].firstMatch)
        shoot("8b-browser")
        guard let site = ProcessInfo.processInfo.environment["SHED_UI_SITE"] else {
            tap(app.buttons["Close"].firstMatch)
            return
        }
        type("\(site)\n", into: app.textFields["Address, port or search"])
        let buy = app.webViews.buttons.firstMatch
        XCTAssertTrue(buy.waitForExistence(timeout: 20))
        sleep(2)
        shoot("8c-page")
        tap(app.buttons["Page"].firstMatch)
        tap(app.buttons["Point at an element"].firstMatch)
        XCTAssertTrue(app.buttons["Stop pointing"].waitForExistence(timeout: 5))
        buy.tap()
        let prompt = app.descendants(matching: .any)["Message"].firstMatch
        XCTAssertTrue(prompt.waitForExistence(timeout: 10))
        XCTAssertTrue((prompt.value as? String ?? "").contains("localhost:\(site)"))
        shoot("8d-picked")
    }

    @MainActor
    private func pages() {
        XCTAssertFalse(app.tabBars.firstMatch.exists)
        shoot("9b-threads")
        app.buttons.containing(contains("Change the greeting")).firstMatch.press(forDuration: 1)
        XCTAssertTrue(app.buttons["Copy link"].waitForExistence(timeout: 5))
        shoot("9c-held")
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.05)).tap()
        visit("Pull requests")
        tap(app.buttons.containing(contains("Greet by name")).firstMatch)
        XCTAssertTrue(app.staticTexts["Looks good"].waitForExistence(timeout: 10))
        shoot("10-pull")
        tap(app.buttons["Files"].firstMatch)
        XCTAssertTrue(app.staticTexts["src/main.rs"].waitForExistence(timeout: 10))
        shoot("10b-files")
        back()
        back()
        visit("Issues")
        XCTAssertTrue(app.staticTexts.containing(contains("Say goodbye too")).firstMatch.waitForExistence(timeout: 10)
            || app.buttons.containing(contains("Say goodbye too")).firstMatch.exists)
        tap(app.buttons["New issue"].firstMatch)
        shoot("11-form")
        tap(app.buttons["Cancel"].firstMatch)
        back()
        for name in ["Scheduled tasks", "Usage"] {
            visit(name)
            sleep(1)
            shoot("12-\(name)")
            back()
        }
    }

    @MainActor
    private func settings() {
        tap(app.buttons["Menu"].firstMatch)
        shoot("12b-menu")
        tap(app.buttons["Settings"].firstMatch)
        shoot("13-settings")
        open("Machines")
        shoot("13b-machines")
        back()
        tap(app.segmentedControls.buttons["Dark"])
        open("Projects")
        shoot("14-Projects")
        tap(app.buttons["Add a folder"].firstMatch)
        let folder = app.textFields["Folder"]
        type("/no/such/folder", into: folder)
        tap(app.buttons["Done"].firstMatch)
        XCTAssertTrue(app.staticTexts.containing(contains("does not exist")).firstMatch.waitForExistence(timeout: 10))
        shoot("15-trouble")
        XCTAssertEqual(folder.value as? String, "/no/such/folder")
        tap(app.buttons["Cancel"].firstMatch)
        back()
        for name in ["Agents and accounts", "Tools and secrets", "More"] {
            open(name)
            sleep(1)
            shoot("16-\(name)")
            back()
        }
        tap(app.buttons["Close"].firstMatch)
        shoot("17-dark")
    }

    private nonisolated func contains(_ text: String) -> NSPredicate {
        NSPredicate(format: "label CONTAINS %@", text)
    }

    @MainActor
    private func visit(_ name: String) {
        tap(app.buttons["Search"].firstMatch)
        tap(app.buttons[name].firstMatch)
    }

    @MainActor
    private func open(_ name: String) {
        let row = app.buttons[name].firstMatch
        for _ in 0 ..< 4 where !row.isHittable { app.swipeUp() }
        tap(row)
    }

    @MainActor
    private func back() {
        let button = app.navigationBars.buttons["BackButton"].firstMatch
        if button.waitForExistence(timeout: 2), button.isHittable { button.tap() }
    }

    @MainActor
    private func tap(_ element: XCUIElement) {
        XCTAssertTrue(element.waitForExistence(timeout: 15), "\(element)")
        element.tap()
    }

    @MainActor
    private func type(_ text: String, into field: XCUIElement) {
        tap(field)
        field.typeText(text)
    }

    @MainActor
    private func shoot(_ name: String) {
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        (shot.name, shot.lifetime) = (name, .keepAlways)
        add(shot)
    }
}
