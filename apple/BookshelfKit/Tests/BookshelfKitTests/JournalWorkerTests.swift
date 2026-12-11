import XCTest
@testable import BookshelfKit

final class JournalWorkerTests: XCTestCase {
    private var dir: URL!

    override func setUpWithError() throws {
        dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("bookshelf-tests-\(UUID().uuidString)")
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: dir)
    }

    private func offlineBook(_ key: String, _ title: String) -> SearchResult {
        SearchResult(
            source: .openLibrary, externalId: key, title: title, subtitle: nil, author: "Frank Herbert", isbn: nil,
            publisher: nil, description: "Sand, and the people of it.", publishedDate: "1965",
            pageCount: 412, coverUrl: nil, thumbnailUrl: nil, coverId: nil, editionKey: nil)
    }

    private func folder(_ name: String) throws -> URL {
        let url = dir.appendingPathComponent(name, isDirectory: true)
        try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        return url
    }

    func testTheWholeJourneyOffline() async throws {
        let worker = try JournalWorker(directory: dir)
        let avery = try await worker.createProfile(named: "Avery", email: " avery@example.com ")
        XCTAssertEqual(avery.email, "avery@example.com")

        let book = try await worker.saveSearchResult(offlineBook("/works/OL1W", "Dune"), for: avery.id)
        XCTAssertEqual(book.description, "Sand, and the people of it.")
        XCTAssertNil(book.coverPath)
        let before = try await worker.existingEntry(for: avery.id, book: book.id)
        XCTAssertNil(before)
        let id = try await worker.addToShelf(.reading, for: avery.id, book: book.id)
        let existing = try await worker.existingEntry(for: avery.id, book: book.id)
        XCTAssertEqual(existing, id)

        let saved = try await worker.saveBody(id, "# Dune\r\nSpice **must** flow.")
        XCTAssertEqual(saved.words, 5)
        let entry = try await worker.entry(id)
        XCTAssertEqual(entry.body, "# Dune\nSpice **must** flow.")
        XCTAssertEqual(entry.shelf, .reading)
        XCTAssertEqual(entry.started, JournalDate.string(from: Date()))
        XCTAssertEqual(entry.book.title, "Dune")
        XCTAssertLessThan(abs(entry.createdAt.timeIntervalSinceNow), 600)

        let reading = try await worker.shelf(.reading, for: avery.id)
        XCTAssertEqual(reading.countLine, "1 book")
        guard case let .entry(item) = reading.rows.first else {
            return XCTFail("expected an entry, got \(reading.rows)")
        }
        XCTAssertEqual(item.title, "Dune")
        XCTAssertEqual(item.excerpt, "Spice must flow.")
        XCTAssertTrue(item.meta.hasSuffix("day 1"), item.meta)
        XCTAssertTrue(matches(haystack: item.haystack, terms: queryTerms(query: "SPICE herbert")))

        let done = try await worker.setDates(
            id, started: JournalDate.date(from: "2026-09-01"), finished: JournalDate.date(from: "2026-09-11"))
        XCTAssertEqual(done.shelf, .finished)
        XCTAssertEqual(done.days, 10)
        XCTAssertEqual(done.finished, "2026-09-11")
        XCTAssertEqual(done.finishedDate, JournalDate.date(from: "2026-09-11"))
        do {
            _ = try await worker.setDates(
                id, started: JournalDate.date(from: "2026-09-11"), finished: JournalDate.date(from: "2026-09-01"))
            XCTFail("finishing before starting should be refused")
        } catch let error as CoreError {
            guard case .Invalid = error else { return XCTFail("unexpected \(error)") }
            XCTAssertEqual(error.userMessage, "Finished date is before started date.")
        }

        let removed = try await worker.removeEntry(id)
        XCTAssertEqual(removed.title(), "Dune")
        let empty = try await worker.shelf(.finished, for: avery.id)
        XCTAssertEqual(empty.total, 0)
        try await worker.restoreEntry(removed)
        let back = try await worker.shelf(.finished, for: avery.id)
        XCTAssertEqual(back.total, 1)
        let restored = try await worker.entry(id)
        XCTAssertEqual(restored, done)

        let again = try await worker.readAgain(id)
        XCTAssertNotEqual(again, id)
        let second = try await worker.entry(again)
        XCTAssertEqual(second.shelf, .reading)

        let backups = try folder("backups")
        try await worker.setBackupFolder(backups)
        let made = try await worker.backUpNow()
        let file = try XCTUnwrap(made)
        XCTAssertTrue(FileManager.default.fileExists(atPath: file.path))
        let again2 = try await worker.backUpNow()
        XCTAssertNil(again2, "one backup a day")
        let status = try await worker.backupStatus()
        XCTAssertTrue(status.isCustom)
        XCTAssertTrue(status.available)
        XCTAssertEqual(status.latest, JournalDate.string(from: Date()))
        XCTAssertTrue(status.folder.hasSuffix("backups"))

        let out = try folder("export")
        let exported = try await worker.exportMarkdown(for: avery.id, into: out)
        XCTAssertEqual(exported.count, 2)
        let dune = try String(
            contentsOf: URL(fileURLWithPath: exported.folder).appendingPathComponent("dune.md"), encoding: .utf8)
        XCTAssertTrue(dune.contains("Spice **must** flow."), dune)

        try await worker.close()
        try await worker.close()
    }

    func testEditsAndBooksAddedByHandOffline() async throws {
        let worker = try JournalWorker(directory: dir)
        let avery = try await worker.createProfile(named: "Avery")
        let saved = try await worker.saveSearchResult(offlineBook("/works/OL1W", "Dune"), for: avery.id)
        XCTAssertEqual(saved.source, .openLibrary)
        XCTAssertFalse(saved.isEdited)
        XCTAssertNil(saved.editedAtMs)

        var form = BookForm(book: saved)
        form.publisher = "Chilton Books"
        let edited = try await worker.editBook(saved.id, form.edit(cover: .keep), for: avery.id)
        XCTAssertTrue(edited.isEdited)
        XCTAssertEqual(edited.editors, [BookEditor(userId: avery.id, name: "Avery")])
        XCTAssertEqual(edited.publisher, "Chilton Books")
        XCTAssertEqual(edited.editedFields, [.publisher])
        XCTAssertNotNil(edited.editedAtMs)
        let read = try await worker.book(saved.id)
        XCTAssertEqual(read, edited)
        let mine = await JournalWorker.editedWords(for: edited, viewer: avery.id, format: .long)
        XCTAssertEqual(mine.pill, "Edited by you")
        XCTAssertTrue(mine.line?.hasPrefix("You changed: publisher · ") ?? false, mine.line ?? "nil")
        let sam = try await worker.createProfile(named: "Sam")
        let seenBySam = await JournalWorker.editedWords(for: read, viewer: sam.id, format: .long)
        XCTAssertEqual(seenBySam.pill, "Edited by Avery")
        XCTAssertTrue(seenBySam.line?.hasPrefix("Avery changed: publisher · ") ?? false, seenBySam.line ?? "nil")
        let none = await JournalWorker.editedWords(for: saved, viewer: avery.id, format: .long)
        XCTAssertEqual(none, .unedited)

        let unchanged = try await worker.editBook(saved.id, BookForm(book: edited).edit(cover: .keep), for: avery.id)
        XCTAssertEqual(unchanged.editedFields, [.publisher])

        var bad = BookForm(book: edited)
        bad.pages = "many"
        do {
            _ = try await worker.editBook(saved.id, bad.edit(cover: .keep), for: avery.id)
            XCTFail("pages that aren't a number should be refused")
        } catch let error as CoreError {
            guard case .Invalid = error else { return XCTFail("unexpected \(error)") }
        }

        var byHand = BookForm(query: " The Tombs of Atuan ", by: .title)
        byHand.author = "Ursula K. Le Guin"
        let added = try await worker.addBook(byHand.edit(cover: .remove), for: avery.id)
        XCTAssertEqual(added.source, .addedByHand)
        XCTAssertEqual(added.title, "The Tombs of Atuan")
        XCTAssertFalse(added.isEdited)
        XCTAssertTrue(added.editedFields.isEmpty)
        XCTAssertNil(added.coverPath)
        do {
            _ = try await worker.addBook(BookForm().edit(cover: .keep), for: avery.id)
            XCTFail("a book needs a title")
        } catch let error as CoreError {
            XCTAssertEqual(error.userMessage, "A book needs a title.")
        }
        let addedHistory = try await worker.history(of: added.id, for: avery.id, format: .long)
        XCTAssertEqual(addedHistory.map(\.text), ["You added this book by hand"])
    }

    func testTwoEditorsMakeMultipleEditorsAndAHistory() async throws {
        let worker = try JournalWorker(directory: dir)
        let avery = try await worker.createProfile(named: "Avery")
        let sam = try await worker.createProfile(named: "Sam")
        let saved = try await worker.saveSearchResult(offlineBook("/works/OL1W", "Dune"), for: avery.id)
        let untouched = try await worker.history(of: saved.id, for: avery.id, format: .long)
        XCTAssertTrue(untouched.isEmpty)

        var mine = BookForm(book: saved)
        mine.publisher = "Chilton Books"
        let edited = try await worker.editBook(saved.id, mine.edit(cover: .keep), for: avery.id)
        var sams = BookForm(book: edited)
        sams.pages = "896"
        let shared = try await worker.editBook(saved.id, sams.edit(cover: .keep), for: sam.id)
        XCTAssertEqual(shared.editors, [
            BookEditor(userId: sam.id, name: "Sam"), BookEditor(userId: avery.id, name: "Avery"),
        ])

        let words = await JournalWorker.editedWords(for: shared, viewer: avery.id, format: .long)
        XCTAssertEqual(words.pill, "Multiple editors")
        XCTAssertTrue(
            words.line?.hasPrefix("Sam and you changed: publisher, pages · ") ?? false, words.line ?? "nil")
        _ = try await worker.addToShelf(.reading, for: avery.id, book: saved.id)
        let reading = try await worker.shelf(.reading, for: avery.id)
        let cards = ShelfLayout.sections(reading.rows).flatMap(\.entries)
        XCTAssertEqual(cards.map(\.editedWords), ["Multiple editors"])

        let history = try await worker.history(of: saved.id, for: avery.id, format: .long)
        XCTAssertEqual(history.map(\.text), ["Sam changed pages", "You changed publisher"])
        XCTAssertTrue(history.allSatisfy { !$0.day.isEmpty })
        XCTAssertGreaterThanOrEqual(history[0].atMs, history[1].atMs)
        let seenBySam = try await worker.history(of: saved.id, for: sam.id, format: .long)
        XCTAssertEqual(seenBySam.map(\.text), ["You changed pages", "Avery changed publisher"])
    }

    func testTheSourcesToSearchEveryTime() async throws {
        let worker = try JournalWorker(directory: dir)
        let avery = try await worker.createProfile(named: "Avery")
        let usual = try await worker.searchSources(for: avery.id)
        XCTAssertEqual(usual, [.openLibrary, .inventaire])
        try await worker.setSearchSources([.crossref, .openLibrary], for: avery.id)
        let picked = try await worker.searchSources(for: avery.id)
        XCTAssertEqual(picked, [.openLibrary, .crossref])
        do {
            try await worker.setSearchSources([], for: avery.id)
            XCTFail("at least one source is needed")
        } catch let error as CoreError {
            guard case .Invalid = error else { return XCTFail("unexpected \(error)") }
        }
        do {
            _ = try await worker.searchThumbnail("https://example.com/cover.jpg", for: avery.id)
            XCTFail("only a source's cover host is allowed")
        } catch let error as CoreError {
            guard case .Invalid = error else { return XCTFail("unexpected \(error)") }
        }
    }

    func testASearchStreamsEachSourcesAnswerOffline() async throws {
        let worker = try JournalWorker(directory: dir)
        let avery = try await worker.createProfile(named: "Avery")
        let handle = try await worker.startSearch(
            "dune", by: .title, sources: [.hathiTrust, .addedByHand], for: avery.id)
        var updates: [BookSearch] = []
        while let update = await JournalWorker.nextUpdate(of: handle) {
            updates.append(update)
        }
        let last = try XCTUnwrap(updates.last)
        XCTAssertTrue(last.finished)
        XCTAssertTrue(last.results.isEmpty)
        XCTAssertEqual(last.sources, [SourceStatus(source: .hathiTrust, state: .skipped(reason: "Needs an ISBN"))])
        XCTAssertEqual(SearchPicture(last).headline(BookWords.fromCore()), "Nothing found")

        let stopped = try await worker.startSearch("dune", by: .title, sources: [.hathiTrust], for: avery.id)
        let task = Task { () -> Int in
            var count = 0
            while await JournalWorker.nextUpdate(of: stopped) != nil {
                count += 1
            }
            return count
        }
        task.cancel()
        let given = await task.value
        XCTAssertLessThanOrEqual(given, 2)
    }

    func testProfilesAndSettings() async throws {
        let worker = try JournalWorker(directory: dir)
        let none = try await worker.profiles()
        XCTAssertTrue(none.isEmpty)
        let avery = try await worker.createProfile(named: "Avery")
        let names = try await worker.profiles().map(\.name)
        XCTAssertEqual(names, ["Avery"])

        do {
            _ = try await worker.createProfile(named: "Avery")
            XCTFail("expected an error")
        } catch let error as CoreError {
            guard case .Invalid = error else { return XCTFail("unexpected \(error)") }
            XCTAssertEqual(error.userMessage, "That name is already taken.")
        }
        do {
            _ = try await worker.createProfile(named: "Sam", email: "not an email")
            XCTFail("expected an error")
        } catch let error as CoreError {
            XCTAssertEqual(error.userMessage, "That doesn't look like an email address.")
        }

        var settings = try await worker.settings(for: avery.id)
        XCTAssertEqual(settings.theme, .system)
        XCTAssertEqual(settings.writingFont, .iaDuo)
        XCTAssertEqual(settings.startShelf, .reading)
        settings.theme = .dark
        settings.dateFormat = .yearMonthDay
        settings.writingSize = 18
        try await worker.updateSettings(settings)
        let read = try await worker.settings(for: avery.id)
        XCTAssertEqual(read, settings)
        XCTAssertEqual(writerLayout(settings: read).fontPx, 24)

        let renamed = try await worker.renameProfile(avery.id, to: "Ave")
        XCTAssertEqual(renamed.name, "Ave")
        let emailed = try await worker.setProfileEmail(avery.id, to: "ave@example.com")
        XCTAssertEqual(emailed.email, "ave@example.com")
        try await worker.deleteProfile(avery.id)
        let left = try await worker.profiles()
        XCTAssertTrue(left.isEmpty)
    }

    func testDatesAndRanges() {
        let calendar = Calendar(identifier: .gregorian)
        let day = JournalDate.date(from: "2024-02-29", calendar: calendar)
        XCTAssertNotNil(day)
        XCTAssertEqual(JournalDate.string(from: day!, calendar: calendar), "2024-02-29")
        XCTAssertNil(JournalDate.date(from: "2026-02-30"))
        XCTAssertNil(JournalDate.date(from: "2026-9-1"))
        XCTAssertNil(JournalDate.date(from: "+026-09-01"))
        XCTAssertEqual(Date(unixMilliseconds: 1_500), Date(timeIntervalSince1970: 1.5))

        let edit = formatEdit(text: "📚 word", selection: NSRange(location: 3, length: 4), action: .bold)
        XCTAssertEqual(edit?.replacement, "**word**")
        XCTAssertEqual(edit?.range, NSRange(location: 3, length: 4))
        XCTAssertEqual(edit?.newSelection, NSRange(location: 5, length: 4))
    }

    func testHighlightRangesCountUTF16() {
        let ranges = highlightRanges(in: "📚 **b**")
        XCTAssertEqual(ranges.first?.kind, .bold)
        XCTAssertEqual(ranges.first?.range, NSRange(location: 5, length: 1))
    }

    func testReadingPageAndHelp() {
        let blocks = renderMarkdown(text: "# Hi\n\n**bold**")
        XCTAssertEqual(blocks.first, .heading(level: 1, runs: [Run(text: "Hi", styles: [])]))
        XCTAssertEqual(blocks.last, .paragraph(runs: [Run(text: "bold", styles: [.bold])]))
        XCTAssertTrue(manual().intro.hasPrefix("# Bookshelf"))
        let mac = shortcuts(platform: .mac).flatMap(\.items)
        let bold = mac.first { $0.title == "Bold" }
        XCTAssertEqual(
            bold?.accel, .keys(combo: KeyCombo(key: .character(text: "b"), command: true, control: false, shift: false)))
        XCTAssertEqual(accents().first?.hex, "#2d71e5")
        XCTAssertEqual(accentColors(hex: "#2d71e5", dark: false).bg, "#2d71e5")
        XCTAssertEqual(autosaveMs(), 700)
        XCTAssertEqual(wordCount(text: "two words"), 2)
        XCTAssertTrue(prompts(shelf: .finished).hasPrefix("What stayed with you"))
    }

    func testCoreLogIsAcceptedAsTheLogger() {
        CoreLog.start(subsystem: "io.github.e36lewis.Bookshelf.Tests")
    }
}
