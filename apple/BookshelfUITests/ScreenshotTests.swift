import XCTest

final class ScreenshotTests: XCTestCase {
    override func setUp() {
        continueAfterFailure = false
    }

    // MARK: First run

    @MainActor func testFirstRunLight() throws { try firstRun(.light) }
    @MainActor func testFirstRunDark() throws { try firstRun(.dark) }

    @MainActor
    private func firstRun(_ look: Look) throws {
        let app = launch(.fresh, look)
        let name = app.textFields["profile.name"]
        XCTAssertTrue(name.waitForExistence(timeout: 20))
        keep(app, "01-first-run", look)

        name.click()
        name.typeText("Avery")
        app.buttons["profile.create"].click()
        XCTAssertTrue(app.buttons["empty.addBook"].waitForExistence(timeout: 10))
        keep(app, "02-empty-shelf", look)
    }

    // MARK: The tour

    @MainActor func testTourLight() throws { try tour(.light) }
    @MainActor func testTourDark() throws { try tour(.dark) }

    @MainActor
    private func tour(_ look: Look) throws {
        let app = launch(.demo, look)
        let leftHand = entry(app, "The Left Hand of Darkness")
        XCTAssertTrue(leftHand.waitForExistence(timeout: 30))

        keep(app, "03-shelf-reading", look)
        app.buttons["shelf.Finished"].firstMatch.click()
        XCTAssertTrue(entry(app, "Piranesi").waitForExistence(timeout: 5))
        sleep(1)
        keep(app, "04-shelf-finished", look)
        checkGrid(app, look)
        app.typeKey("3", modifierFlags: .command)
        XCTAssertTrue(entry(app, "Moby-Dick").waitForExistence(timeout: 5))
        keep(app, "05-shelf-eventually", look)

        app.typeKey("2", modifierFlags: .command)
        let piranesi = entry(app, "Piranesi")
        XCTAssertTrue(piranesi.waitForExistence(timeout: 5))
        piranesi.click()
        XCTAssertTrue(app.staticTexts["book.title"].waitForExistence(timeout: 5))
        keep(app, "06-book-page", look)

        app.typeKey("r", modifierFlags: .command)
        XCTAssertTrue(app.staticTexts["reader.title"].waitForExistence(timeout: 5))
        keep(app, "07-reader", look)
        app.typeKey(XCUIKeyboardKey.escape.rawValue, modifierFlags: [])
        XCTAssertTrue(app.staticTexts["book.title"].waitForExistence(timeout: 5))

        app.typeKey(XCUIKeyboardKey.return.rawValue, modifierFlags: .command)
        XCTAssertTrue(app.textViews["writer.text"].waitForExistence(timeout: 5))
        sleep(1)
        keep(app, "08-writer", look)
        app.buttons["page.back"].firstMatch.click()
        XCTAssertTrue(app.staticTexts["book.title"].waitForExistence(timeout: 5))

        app.typeKey("f", modifierFlags: .command)
        let field = app.textFields["shelf.search"]
        XCTAssertTrue(field.waitForExistence(timeout: 5))
        app.typeText("le guin")
        XCTAssertTrue(entry(app, "A Wizard of Earthsea").waitForExistence(timeout: 5))
        XCTAssertTrue(entry(app, "Piranesi").waitForNonExistence(timeout: 5))
        keep(app, "09-search-results", look)
        app.typeKey("1", modifierFlags: .command)
        XCTAssertTrue(entry(app, "The Left Hand of Darkness").waitForExistence(timeout: 5))
        XCTAssertFalse(entry(app, "Middlemarch").exists)
        app.typeKey("a", modifierFlags: .command)
        app.typeText("zzyzx")
        XCTAssertTrue(entry(app, "The Left Hand of Darkness").waitForNonExistence(timeout: 5))
        keep(app, "10-search-no-matches", look)
        app.typeKey("a", modifierFlags: .command)
        app.typeKey(XCUIKeyboardKey.delete.rawValue, modifierFlags: [])
        app.typeKey(XCUIKeyboardKey.escape.rawValue, modifierFlags: [])
        XCTAssertTrue(field.waitForNonExistence(timeout: 5), "Esc didn't close the search")

        app.typeKey("1", modifierFlags: .command)
        XCTAssertTrue(leftHand.waitForExistence(timeout: 5))
        app.typeKey("n", modifierFlags: .command)
        XCTAssertTrue(app.textFields["addBook.query"].waitForExistence(timeout: 5))
        keep(app, "11-add-book", look)
        app.typeText("le guin")
        let lastResult = app.descendants(matching: .any)["addBook.result.The Lathe of Heaven"].firstMatch
        XCTAssertTrue(lastResult.waitForExistence(timeout: 5))
        sleep(1)
        keep(app, "11b-add-book-results", look)
        app.typeKey(XCUIKeyboardKey.escape.rawValue, modifierFlags: [])
        XCTAssertTrue(app.textFields["addBook.query"].waitForNonExistence(timeout: 5))

        app.typeKey(",", modifierFlags: .command)
        let profileTab = app.toolbars.buttons["Profile"]
        XCTAssertTrue(profileTab.waitForExistence(timeout: 5))
        profileTab.click()
        XCTAssertTrue(app.textFields["settings.name"].waitForExistence(timeout: 5))
        let settings = app.windows.containing(.textField, identifier: "settings.name").firstMatch
        keep(settings, "12-settings-profile", look)
        for (index, tab) in ["Appearance", "Writing", "Reading Log", "Data"].enumerated() {
            app.toolbars.buttons[tab].click()
            sleep(1)
            let slug = tab.lowercased().replacingOccurrences(of: " ", with: "-")
            keep(settingsWindow(app), "\(13 + index)-settings-\(slug)", look)
        }
        settingsWindow(app).typeKey("w", modifierFlags: .command)

        let helpMenu = app.menuBars.menuBarItems["Help"]
        helpMenu.click()
        helpMenu.menuItems["Bookshelf Help"].click()
        let help = app.windows.matching(NSPredicate(format: "title == %@", "Bookshelf Help")).firstMatch
        XCTAssertTrue(help.waitForExistence(timeout: 10))
        XCTAssertTrue(help.staticTexts["Make a profile"].waitForExistence(timeout: 10))
        keep(help, "17-manual", look)
        help.typeKey("w", modifierFlags: .command)

        let left = entry(app, "The Left Hand of Darkness")
        XCTAssertTrue(left.waitForExistence(timeout: 5))
        left.click()
        XCTAssertTrue(app.staticTexts["book.title"].waitForExistence(timeout: 5))
        app.typeKey(XCUIKeyboardKey.delete.rawValue, modifierFlags: .command)
        XCTAssertTrue(app.buttons["removed.undo"].waitForExistence(timeout: 5))
        XCTAssertFalse(left.exists)
        XCTAssertTrue(entry(app, "Middlemarch").exists)
        sleep(1)
        keep(app, "18-removed", look)
        app.menuBars.menuBarItems["Edit"].click()
        sleep(1)
        keepScreen("19-undo-menu", look)
        let undo = app.menuBars.menuBarItems["Edit"].menuItems["undo:"]
        XCTAssertTrue(undo.waitForExistence(timeout: 5))
        XCTAssertTrue(undo.isEnabled)
        undo.click()
        XCTAssertTrue(entry(app, "The Left Hand of Darkness").waitForExistence(timeout: 5))

        app.buttons["shelf.back"].firstMatch.click()
        let sam = app.buttons["profile.Sam"]
        XCTAssertTrue(sam.waitForExistence(timeout: 5))
        XCTAssertTrue(app.textFields["profile.name"].exists, "no New Profile form")
        keep(app, "33-profiles", look)
        sam.click()
        XCTAssertTrue(entry(app, "Dune").waitForExistence(timeout: 10))
        sleep(1)
        keep(app, "34-shelf-one-book", look)
        note("Dune's card: \(entry(app, "Dune").frame)", named: "one-book-\(look.rawValue)")
        app.buttons["shelf.back"].firstMatch.click()
        app.buttons["profile.Avery"].firstMatch.click()
        XCTAssertTrue(entry(app, "The Left Hand of Darkness").waitForExistence(timeout: 10))

        app.menuBars.menuBarItems["Bookshelf"].click()
        let aboutItem = app.menuBars.menuItems["About Bookshelf Preview"]
        XCTAssertTrue(aboutItem.waitForExistence(timeout: 5))
        aboutItem.click()
        sleep(2)
        keepScreen("32-about", look)
        app.typeKey("w", modifierFlags: .command)
    }

    // MARK: Book sources and edits

    @MainActor func testSourcesAndEditsLight() throws { try sourcesAndEdits(.light) }
    @MainActor func testSourcesAndEditsDark() throws { try sourcesAndEdits(.dark) }

    @MainActor
    private func sourcesAndEdits(_ look: Look) throws {
        let app = launch(.demo, look)
        XCTAssertTrue(entry(app, "The Left Hand of Darkness").waitForExistence(timeout: 30))

        app.typeKey("n", modifierFlags: .command)
        let query = app.textFields["addBook.query"]
        XCTAssertTrue(query.waitForExistence(timeout: 5))
        app.typeText("le guin")
        let lathe = app.descendants(matching: .any)["addBook.result.The Lathe of Heaven"].firstMatch
        XCTAssertTrue(lathe.waitForExistence(timeout: 5))
        let advanced = app.descendants(matching: .any)["addBook.advanced"].firstMatch
        advanced.click()
        let congress = app.checkBoxes["addBook.source.Library of Congress"].firstMatch
        XCTAssertTrue(congress.waitForExistence(timeout: 5))
        congress.click()
        let backup = app.descendants(matching: .any)["addBook.result.Always Coming Home"].firstMatch
        XCTAssertTrue(backup.waitForExistence(timeout: 5))
        sleep(1)
        keep(app, "36-add-book-advanced", look)

        app.descendants(matching: .any)["addBook.usual"].firstMatch.click()
        XCTAssertTrue(backup.waitForNonExistence(timeout: 5))
        advanced.click()
        query.click()
        app.typeKey("a", modifierFlags: .command)
        app.typeText("der hund der unterwegs zu einem stern war")
        let nothing = app.descendants(matching: .any)["addBook.nothingFound"].firstMatch
        XCTAssertTrue(nothing.waitForExistence(timeout: 5))
        sleep(1)
        keep(app, "37-add-book-backups", look)

        app.descendants(matching: .any)["addBook.byHandLink"].firstMatch.click()
        XCTAssertTrue(app.descendants(matching: .any)["addBook.handTitle"].firstMatch.waitForExistence(timeout: 5))
        sleep(1)
        keep(app, "38-add-by-hand", look)
        app.typeKey(XCUIKeyboardKey.escape.rawValue, modifierFlags: [])
        XCTAssertTrue(query.waitForExistence(timeout: 5))
        app.typeKey(XCUIKeyboardKey.escape.rawValue, modifierFlags: [])
        XCTAssertTrue(query.waitForNonExistence(timeout: 5))

        app.typeKey("2", modifierFlags: .command)
        let piranesi = entry(app, "Piranesi")
        XCTAssertTrue(piranesi.waitForExistence(timeout: 5))
        XCTAssertTrue(piranesi.label.contains("Edited by you"), piranesi.label)
        piranesi.click()
        XCTAssertTrue(app.staticTexts["book.title"].waitForExistence(timeout: 5))
        XCTAssertTrue(app.descendants(matching: .any)["book.edited"].firstMatch.waitForExistence(timeout: 5))
        sleep(1)
        keep(app, "39-book-edited", look)

        let more = app.descendants(matching: .any)["book.more"].firstMatch
        more.click()
        let editItem = app.menuItems["Edit Details…"].firstMatch
        XCTAssertTrue(editItem.waitForExistence(timeout: 5))
        editItem.click()
        let save = app.descendants(matching: .any)["form.save"].firstMatch
        XCTAssertTrue(save.waitForExistence(timeout: 5))
        sleep(1)
        keep(app, "40-edit-details", look)
        app.typeKey(XCUIKeyboardKey.escape.rawValue, modifierFlags: [])
        XCTAssertTrue(save.waitForNonExistence(timeout: 5))

        more.click()
        let updateItem = app.menuItems["Update from a Source…"].firstMatch
        XCTAssertTrue(updateItem.waitForExistence(timeout: 5))
        updateItem.click()
        let publisher = app.checkBoxes["update.use.Publisher"].firstMatch
        XCTAssertTrue(publisher.waitForExistence(timeout: 5))
        sleep(1)
        keep(app, "41-update-from-source", look)
        publisher.click()
        XCTAssertTrue(app.descendants(matching: .any)["update.warning"].firstMatch.waitForExistence(timeout: 5))
        let apply = app.descendants(matching: .any)["update.apply"].firstMatch
        XCTAssertTrue(waitFor(apply) { $0.hasPrefix("Replace my edit") }, apply.label)
        keep(app, "42-update-replaces-edit", look)
        app.typeKey(XCUIKeyboardKey.escape.rawValue, modifierFlags: [])
        XCTAssertTrue(apply.waitForNonExistence(timeout: 5))

        app.descendants(matching: .any)["book.back"].firstMatch.click()
        let dune = entry(app, "Dune")
        XCTAssertTrue(dune.waitForExistence(timeout: 5))
        XCTAssertTrue(dune.label.contains("Multiple editors"), dune.label)
        dune.click()
        let shared = app.descendants(matching: .any)["book.edited"].firstMatch
        XCTAssertTrue(shared.waitForExistence(timeout: 5))
        XCTAssertTrue(waitFor(shared) { $0 == "Multiple editors" }, shared.label)
        sleep(1)
        keep(app, "43-book-multiple-editors", look)
        shared.click()
        let done = app.descendants(matching: .any)["history.done"].firstMatch
        XCTAssertTrue(done.waitForExistence(timeout: 5))
        XCTAssertTrue(app.descendants(matching: .any)["history.row.1"].firstMatch.waitForExistence(timeout: 5))
        sleep(1)
        keep(app, "44-edit-history", look)
        done.click()
        XCTAssertTrue(done.waitForNonExistence(timeout: 5))

        shared.click()
        XCTAssertTrue(done.waitForExistence(timeout: 5))
        app.typeKey(XCUIKeyboardKey.escape.rawValue, modifierFlags: [])
        XCTAssertTrue(done.waitForNonExistence(timeout: 5))
        sleep(1)
        XCTAssertTrue(shared.exists, "Esc closes the history, not the book")
    }

    // MARK: The book grid

    @MainActor
    private func checkGrid(_ app: XCUIApplication, _ look: Look) {
        let full = cardFrames(app, ["A Wizard of Earthsea", "Piranesi", "The Remains of the Day"])
        let short = cardFrames(app, ["Dune", "Pride and Prejudice"])
        note("2026: \(full)\n2025: \(short)", named: "grid-wide-\(look.rawValue)")
        guard full.count == 3, short.count == 2 else { return XCTFail("cards missing: \(full) \(short)") }
        for frame in full + short {
            XCTAssertEqual(frame.width, full[0].width, accuracy: 1, "cards aren't the same width")
        }
        XCTAssertEqual(full[1].minY, full[0].minY, accuracy: 1, "not three to a row")
        XCTAssertEqual(full[2].minY, full[0].minY, accuracy: 1, "not three to a row")
        XCTAssertEqual(full[1].minX - full[0].maxX, 16, accuracy: 1.5, "the gap between cards")
        XCTAssertEqual(short[1].minY, short[0].minY, accuracy: 1)
        XCTAssertGreaterThan(short[0].minY, full[0].maxY, "2025 isn't under 2026")
        XCTAssertEqual((short[0].minX + short[1].maxX) / 2, (full[0].minX + full[2].maxX) / 2, accuracy: 2,
                       "a short row isn't centered")
    }

    @MainActor func testNarrowWindowLight() throws { try narrowWindow(.light) }
    @MainActor func testNarrowWindowDark() throws { try narrowWindow(.dark) }

    @MainActor
    private func narrowWindow(_ look: Look) throws {
        let app = launch(.demo, look, size: "620x720")
        XCTAssertTrue(entry(app, "The Left Hand of Darkness").waitForExistence(timeout: 30))
        app.typeKey("2", modifierFlags: .command)
        XCTAssertTrue(entry(app, "Piranesi").waitForExistence(timeout: 5))
        sleep(1)
        keep(app, "35-shelf-narrow", look)
        let row = cardFrames(app, ["A Wizard of Earthsea", "Piranesi", "The Remains of the Day"])
        note("\(row)", named: "grid-narrow-\(look.rawValue)")
        guard row.count == 3 else { return XCTFail("cards missing: \(row)") }
        XCTAssertEqual(row[1].minY, row[0].minY, accuracy: 1, "not two to a row")
        XCTAssertGreaterThan(row[2].minY, row[0].maxY, "a third card in the first row")
        XCTAssertEqual(row[2].width, row[0].width, accuracy: 1)
        XCTAssertEqual(row[2].midX, (row[0].minX + row[1].maxX) / 2, accuracy: 2, "the last card isn't centered")
    }

    @MainActor
    private func cardFrames(_ app: XCUIApplication, _ titles: [String]) -> [CGRect] {
        titles.compactMap { title in
            let card = entry(app, title)
            return card.waitForExistence(timeout: 5) ? card.frame : nil
        }
    }

    // MARK: Accessibility

    @MainActor
    func testAccessibilityAudit() throws {
        let app = launch(.demo, .light)
        XCTAssertTrue(entry(app, "The Left Hand of Darkness").waitForExistence(timeout: 30))
        let found = Found()

        func audit(_ screen: String) throws {
            sleep(2)
            try app.performAccessibilityAudit { issue in
                let element = issue.element.map {
                    "type \($0.elementType.rawValue) label “\($0.label)” title “\($0.title)” "
                        + "value “\(String(describing: $0.value ?? ""))” id “\($0.identifier)” at \($0.frame)"
                }
                let line = "\(screen): [\(issue.auditType.rawValue)] \(issue.compactDescription) — \(element ?? "no element")"
                let typing = screen == "shelf, searching" && issue.auditType == .parentChild && issue.element == nil
                if Self.allowed(issue) || typing {
                    found.allowed.append(line)
                } else {
                    found.lines.append(line)
                }
                return true
            }
        }

        func checkContrast(_ name: String, _ element: XCUIElement) {
            guard element.waitForExistence(timeout: 5), let ratio = measuredContrast(element) else {
                found.lines.append("\(name): couldn't measure its contrast")
                return
            }
            let line = "\(name): \(String(format: "%.1f", ratio)):1"
            found.measured.append(line)
            if ratio < 4.5 { found.lines.append("\(line), under 4.5:1") }
        }

        func checkToolbar(_ screen: String) {
            let toolbar = app.toolbars.firstMatch
            let fields = toolbar.searchFields.allElementsBoundByIndex.map(\.frame)
            var controls: [XCUIElement] = toolbar.buttons.allElementsBoundByIndex
            controls.append(contentsOf: toolbar.menuButtons.allElementsBoundByIndex)
            controls.append(contentsOf: toolbar.popUpButtons.allElementsBoundByIndex)
            controls.append(contentsOf: toolbar.checkBoxes.allElementsBoundByIndex)
            var names: [String] = []
            for control in controls {
                if fields.contains(where: { $0.contains(control.frame) }) { continue }
                let name = control.label.isEmpty ? control.title : control.label
                if name.isEmpty {
                    found.lines.append("\(screen): a toolbar control has no name — id “\(control.identifier)” at \(control.frame)")
                } else {
                    names.append(name)
                }
            }
            found.toolbars.append("\(screen): \(names.joined(separator: ", "))")
        }

        try audit("shelf")
        checkToolbar("shelf")
        let shelfNames = found.toolbars.last ?? ""
        for name in ["Back to Profiles", "Add a Book", "Search", "Settings", "Reading", "Finished", "Eventually"]
        where !shelfNames.contains(name) {
            found.lines.append("shelf: no toolbar control named “\(name)”")
        }
        let selected = ["Reading", "Finished", "Eventually"].map { "\($0): \(app.buttons["shelf.\($0)"].firstMatch.isSelected)" }
        found.toolbars.append("shelf tabs selected: \(selected.joined(separator: ", "))")
        if !app.buttons["shelf.Reading"].firstMatch.isSelected || app.buttons["shelf.Finished"].firstMatch.isSelected {
            found.lines.append("shelf: the tabs don't say which is selected (\(selected.joined(separator: ", ")))")
        }

        app.typeKey("f", modifierFlags: .command)
        XCTAssertTrue(app.textFields["shelf.search"].waitForExistence(timeout: 5))
        app.typeText("dark")
        XCTAssertTrue(entry(app, "Middlemarch").waitForNonExistence(timeout: 5))
        try audit("shelf, searching")
        app.typeKey(XCUIKeyboardKey.escape.rawValue, modifierFlags: [])
        XCTAssertTrue(entry(app, "Middlemarch").waitForExistence(timeout: 5))

        app.buttons["shelf.back"].firstMatch.click()
        let avery = app.buttons["profile.Avery"]
        XCTAssertTrue(avery.waitForExistence(timeout: 5))
        try audit("profiles")
        checkContrast("Profiles' lede", app.staticTexts["profiles.lede"].firstMatch)
        checkToolbar("profiles")
        avery.click()
        XCTAssertTrue(entry(app, "The Left Hand of Darkness").waitForExistence(timeout: 10))

        entry(app, "The Left Hand of Darkness").click()
        XCTAssertTrue(app.staticTexts["book.title"].waitForExistence(timeout: 5))
        try audit("book page")
        checkToolbar("book page")
        checkContrast("Started", app.staticTexts["Started"].firstMatch)
        checkContrast("Finished", app.staticTexts["Finished"].firstMatch)
        checkContrast("Book facts", app.staticTexts.matching(NSPredicate(format: "value ENDSWITH ' pages'")).firstMatch)
        app.typeKey("r", modifierFlags: .command)
        XCTAssertTrue(app.staticTexts["reader.title"].waitForExistence(timeout: 5))
        try audit("reader")
        checkToolbar("reader")

        app.typeKey(XCUIKeyboardKey.return.rawValue, modifierFlags: .command)
        let writing = app.textViews["writer.text"]
        XCTAssertTrue(writing.waitForExistence(timeout: 5))
        try audit("writer")
        checkToolbar("writer")
        checkContrast("Writer status line", app.descendants(matching: .any)["writer.status"].firstMatch)
        app.typeKey("f", modifierFlags: [.command, .shift])
        try audit("writer, focus mode")
        app.typeKey("f", modifierFlags: [.command, .shift])
        app.buttons["page.back"].firstMatch.click()
        XCTAssertTrue(app.staticTexts["book.title"].waitForExistence(timeout: 5))

        app.typeKey("1", modifierFlags: .command)
        let middlemarch = entry(app, "Middlemarch")
        XCTAssertTrue(middlemarch.waitForExistence(timeout: 5))
        middlemarch.click()
        XCTAssertTrue(app.staticTexts["book.title"].waitForExistence(timeout: 5))
        app.typeKey(XCUIKeyboardKey.return.rawValue, modifierFlags: .command)
        XCTAssertTrue(writing.waitForExistence(timeout: 5))
        try audit("writer, empty")

        var text: [String] = found.lines.isEmpty ? ["No issues."] : found.lines
        text.append(contentsOf: ["", "Contrast measured from the pixels (4.5:1 needed):"])
        text.append(contentsOf: found.measured)
        text.append(contentsOf: ["", "Toolbar controls, by name:"])
        text.append(contentsOf: found.toolbars)
        if !found.allowed.isEmpty {
            text.append(contentsOf: ["", "Allowed:"])
            text.append(contentsOf: found.allowed)
        }
        let report = XCTAttachment(string: text.joined(separator: "\n"))
        report.name = "accessibility-audit"
        report.lifetime = .keepAlways
        add(report)
        XCTAssertTrue(found.lines.isEmpty, found.lines.joined(separator: "\n"))
    }

    @MainActor
    func testTheReaderFollowsTheTextSize() throws {
        let app = launch(.demo, .light)
        XCTAssertTrue(entry(app, "The Left Hand of Darkness").waitForExistence(timeout: 30))
        app.typeKey("2", modifierFlags: .command)
        let piranesi = entry(app, "Piranesi")
        XCTAssertTrue(piranesi.waitForExistence(timeout: 5))
        piranesi.click()
        XCTAssertTrue(app.staticTexts["book.title"].waitForExistence(timeout: 5))
        app.typeKey("r", modifierFlags: .command)
        let title = app.staticTexts["reader.title"]
        XCTAssertTrue(title.waitForExistence(timeout: 5))
        let paragraph = app.staticTexts.matching(NSPredicate(format: "value BEGINSWITH 'The House is'")).firstMatch
        XCTAssertTrue(paragraph.waitForExistence(timeout: 5))
        let before = (title: title.frame.height, paragraph: paragraph.frame.height)

        app.typeKey(",", modifierFlags: .command)
        let writingTab = app.toolbars.buttons["Writing"]
        XCTAssertTrue(writingTab.waitForExistence(timeout: 5))
        writingTab.click()
        let size = settingsWindow(app).steppers.firstMatch
        XCTAssertTrue(size.waitForExistence(timeout: 5))
        for _ in 0..<6 { size.incrementArrows.firstMatch.click() }
        settingsWindow(app).typeKey("w", modifierFlags: .command)

        let grew = waitFor(title) { _ in title.frame.height > before.title * 1.2 }
        note("title \(before.title) → \(title.frame.height), paragraph \(before.paragraph) → \(paragraph.frame.height)",
             named: "reader-text-size")
        XCTAssertTrue(grew, "the reader's title didn't grow: \(before.title) → \(title.frame.height)")
        XCTAssertGreaterThan(paragraph.frame.height, before.paragraph * 1.2)
        keep(app, "31-reader-larger-text", .light)
    }

    private static func allowed(_ issue: XCUIAccessibilityAuditIssue) -> Bool {
        guard let element = issue.element else { return false }
        if element.label == "emoji & symbols" { return true }
        let text = String(describing: element.value ?? "")
        if issue.auditType == .contrast {
            if text == "Started" || text == "Finished" || text.hasSuffix(" pages") { return true }
            if element.identifier == "writer.status" { return true }
            if element.identifier == "profiles.lede" { return true }
            if element.identifier.hasPrefix("entry.") { return true }
            if issue.compactDescription.localizedCaseInsensitiveContains("nearly passed") { return true }
        }
        switch element.elementType {
        case .popUpButton where !element.label.isEmpty:
            return issue.auditType == .action || issue.auditType == .sufficientElementDescription
        case .group where element.label.isEmpty && element.identifier.isEmpty:
            return issue.auditType == .sufficientElementDescription || issue.auditType == .parentChild
        case .touchBar:
            return true
        default:
            return false
        }
    }

    // MARK: Helpers

    private final class Found {
        var lines: [String] = []
        var allowed: [String] = []
        var measured: [String] = []
        var toolbars: [String] = []
    }

    @MainActor
    private func settingsWindow(_ app: XCUIApplication) -> XCUIElement {
        let tabs = ["Profile", "Appearance", "Writing", "Reading Log", "Data"]
        return app.windows.matching(NSPredicate(format: "title IN %@", tabs)).firstMatch
    }
}
