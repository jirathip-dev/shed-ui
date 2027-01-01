import XCTest

nonisolated final class WorkspaceTests: XCTestCase {
    @MainActor private var app: XCUIApplication { XCUIApplication() }

    @MainActor
    func testPairAskApproveAndReview() throws {
        if ProcessInfo.processInfo.environment["SHED_UI_FULL"] != nil { throw XCTSkip("needs the demo without `full`") }
        try pair()
        earlier()
        converse()
        changes()
        filesAndTerminal()
        if app.navigationBars.buttons["BackButton"].exists { app.navigationBars.buttons["BackButton"].tap() }
        pages()
        settings()
    }

    /// Needs the demo with `full`, which has a second computer with threads of its own.
    @MainActor
    func testOneListOfAllComputers() throws {
        guard ProcessInfo.processInfo.environment["SHED_UI_FULL"] != nil else { throw XCTSkip("no demo with a second computer") }
        try pair()
        let computers = app.buttons["Computers"].firstMatch
        XCTAssertTrue(computers.waitForExistence(timeout: 15))
        XCTAssertTrue((computers.value as? String ?? "").contains("Studio: online"))
        let there = app.buttons.matching(contains("Clear out the picture folder")).firstMatch
        let own = app.buttons.matching(contains("Import old recipes")).firstMatch
        XCTAssertTrue(there.waitForExistence(timeout: 15) && own.exists)
        XCTAssertTrue(there.label.contains("Studio"), there.label)
        XCTAssertTrue(there.label.contains("May I delete the 12 pictures"), there.label)
        shoot("20-all-computers")
        computers.tap()
        tap(app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Studio'")).firstMatch)
        let only = app.buttons["Only Studio"].firstMatch
        XCTAssertTrue(only.waitForExistence(timeout: 5) && there.exists)
        XCTAssertFalse(own.exists)
        shoot("21-only-studio")
        let finished = app.buttons.matching(contains("Count the albums")).firstMatch
        XCTAssertTrue(finished.waitForExistence(timeout: 5))
        finished.press(forDuration: 1)
        let open = app.buttons["Open"].firstMatch
        XCTAssertTrue(open.waitForExistence(timeout: 5))
        for own in ["Settle", "Pin", "Fork", "Archive"] { XCTAssertFalse(app.buttons[own].exists, own) }
        shoot("21b-studio-menu")
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.1, dy: 0.9)).tap()
        XCTAssertTrue(open.waitForNonExistence(timeout: 5))
        only.tap()
        XCTAssertTrue(own.waitForExistence(timeout: 5))
        tap(there)
        XCTAssertTrue(app.staticTexts.matching(contains("Its agent asks")).firstMatch.waitForExistence(timeout: 15))
        XCTAssertTrue(app.navigationBars["Clear out the picture folder"].exists)
        shoot("22-asks-there")
    }

    @MainActor
    private func pair() throws {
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
    }

    @MainActor
    private func converse() {
        tap(app.buttons["square.and.pencil"].firstMatch)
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
        let clock = app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH 'Working for'")).firstMatch
        XCTAssertTrue(clock.exists)
        XCTAssertGreaterThan(clock.frame.minY, app.scrollViews.staticTexts["Change the greeting"].firstMatch.frame.maxY)
        queue()
        allow.tap()
        XCTAssertTrue(app.staticTexts["Nothing is committed yet"].waitForExistence(timeout: 20))
        XCTAssertTrue(allow.waitForNonExistence(timeout: 5))
        XCTAssertTrue(app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Worked for'")).firstMatch.waitForExistence(timeout: 10))
        XCTAssertTrue(clock.waitForNonExistence(timeout: 5))
        XCTAssertTrue(app.staticTexts["Thinking"].waitForNonExistence(timeout: 5))
        shoot("4-reply")
        table()
        let readers = app.buttons.matching(identifier: "Read aloud")
        tap(readers.element(boundBy: readers.count - 1))
        XCTAssertTrue(app.buttons["Pause"].firstMatch.waitForExistence(timeout: 5))
        shoot("4a-reading")
        tap(app.buttons["Stop reading"].firstMatch)
        dictate()
        sideChat()
        chooseModel()
        tap(app.buttons["Message"].firstMatch)
        tap(app.buttons["What this changed"].firstMatch)
        XCTAssertTrue(app.staticTexts["src/main.rs"].waitForExistence(timeout: 10))
        shoot("4b-turn")
        tap(app.buttons["Close"].firstMatch)
    }

    @MainActor
    private func chooseModel() {
        tap(app.buttons["Agent, model and access"].firstMatch)
        let opus = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Opus'")).firstMatch
        tap(opus)
        XCTAssertTrue(opus.wait(for: \.isSelected, toEqual: true, timeout: 5))
        XCTAssertTrue(opus.wait(for: \.isEnabled, toEqual: true, timeout: 5))
        XCTAssertTrue(app.buttons["Access"].exists)
        let effort = app.buttons["Reasoning"].firstMatch
        for _ in 0 ..< 2 {
            tap(effort)
            tap(app.buttons["high"].firstMatch)
            XCTAssertTrue(effort.wait(for: \.isEnabled, toEqual: true, timeout: 5))
            XCTAssertEqual(effort.value as? String, "high")
        }
        shoot("4f-model")
        type("hai", into: app.textFields["Find a model"])
        XCTAssertTrue(opus.waitForNonExistence(timeout: 5))
        let haiku = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Haiku'")).firstMatch
        tap(haiku)
        XCTAssertTrue(haiku.wait(for: \.isSelected, toEqual: true, timeout: 5))
        XCTAssertTrue(haiku.wait(for: \.isEnabled, toEqual: true, timeout: 5))
        shoot("4g-found")
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.15)).tap()
        XCTAssertTrue(app.textFields["Find a model"].waitForNonExistence(timeout: 5))
    }

    @MainActor
    private func table() {
        XCTAssertTrue(app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Git, ' AND label CONTAINS 'changed file'")).firstMatch.waitForExistence(timeout: 20))
        let first = app.staticTexts.containing(contains("Whoever starts the program")).firstMatch.frame
        let second = app.staticTexts.containing(contains("Nothing checks the words")).firstMatch.frame
        XCTAssertGreaterThan(first.height, app.staticTexts["Why"].frame.height * 2)
        XCTAssertGreaterThanOrEqual(first.minY, app.staticTexts["Why"].frame.maxY)
        XCTAssertGreaterThanOrEqual(second.minY, first.maxY)
        XCTAssertGreaterThanOrEqual(app.staticTexts["File"].frame.minX, app.frame.minX)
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
        tap(app.navigationBars.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Git, '")).firstMatch)
        shoot("4f-git")
        tap(app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Commit'")).firstMatch)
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

        tap(app.buttons["More"].firstMatch)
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
    private func earlier() {
        XCTAssertTrue(app.buttons["square.and.pencil"].firstMatch.waitForExistence(timeout: 30))
        tap(row("Page 0"))
        XCTAssertTrue(app.staticTexts.containing(contains("Page 44 is read")).firstMatch.waitForExistence(timeout: 90))
        XCTAssertTrue(app.buttons["Stop"].firstMatch.waitForNonExistence(timeout: 10))
        let high = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.25))
        let low = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.6))
        let way = low.screenPoint.y - high.screenPoint.y
        let joined = app.staticTexts["Page 25"].firstMatch
        var was = texts()
        for _ in 0 ..< 24 where !(joined.exists && joined.isHittable) {
            high.press(forDuration: 0.02, thenDragTo: low, withVelocity: .slow, thenHoldForDuration: 0.5)
            let now = texts()
            let steps = was.compactMap { text, y in now[text].map { $0 - y } }
            XCTAssertFalse(steps.isEmpty, "the page jumped")
            for step in steps { XCTAssertEqual(step, way - 10, accuracy: 10) }
            was = now
        }
        XCTAssertTrue(joined.isHittable)
        shoot("9a-earlier")
        back()
    }

    /// A thread that was read may be folded under "Quiet".
    @MainActor
    private func row(_ title: String) -> XCUIElement {
        let row = app.buttons.containing(contains(title)).firstMatch
        if !row.waitForExistence(timeout: 5) { tap(app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Quiet'")).firstMatch) }
        XCTAssertTrue(row.waitForExistence(timeout: 5))
        return row
    }

    @MainActor
    private func texts() -> [String: CGFloat] {
        guard let tree = try? app.snapshot() else { return [:] }
        var (found, left): ([String: CGFloat], [any XCUIElementSnapshot]) = ([:], [tree])
        while let one = left.popLast() {
            if one.elementType == .staticText, one.label.hasPrefix("Page "), one.label != "Page 0", app.frame.intersects(one.frame) { found[one.label] = one.frame.minY }
            left += one.children
        }
        return found
    }

    @MainActor
    private func pages() {
        XCTAssertFalse(app.tabBars.firstMatch.exists)
        shoot("9b-threads")
        row("Change the greeting").press(forDuration: 1)
        XCTAssertTrue(app.buttons["Copy link"].waitForExistence(timeout: 5))
        shoot("9c-held")
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.04, dy: 0.6)).tap()
        XCTAssertTrue(app.buttons["Copy link"].waitForNonExistence(timeout: 5))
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
        tap(app.collectionViews.buttons["Settings"].firstMatch)
        shoot("13-settings")
        open("Machines")
        shoot("13b-machines")
        back()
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
        let dark = app.segmentedControls.buttons["Dark"]
        for _ in 0 ..< 4 where !(dark.exists && dark.isHittable) { app.swipeUp() }
        tap(dark)
        tap(app.buttons["Close"].firstMatch)
        shoot("17-dark")
    }

    private nonisolated func contains(_ text: String) -> NSPredicate {
        NSPredicate(format: "label CONTAINS %@", text)
    }

    @MainActor
    private func visit(_ name: String) {
        tap(app.navigationBars.buttons["Search"].firstMatch)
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
