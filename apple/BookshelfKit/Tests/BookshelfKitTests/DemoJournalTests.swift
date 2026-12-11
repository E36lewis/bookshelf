import XCTest
@testable import BookshelfKit

final class DemoJournalTests: XCTestCase {
    func testTheDemoJournalFillsEveryShelfOffline() async throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("bookshelf-demo-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: dir) }
        let worker = try JournalWorker(directory: dir)
        let calendar = Calendar(identifier: .gregorian)
        let today = try XCTUnwrap(JournalDate.date(from: "2026-10-02", calendar: calendar))

        let avery = try await DemoJournal.seed(worker, today: today, calendar: calendar, theme: .dark)
        XCTAssertEqual(avery.name, "Avery")
        let names = try await worker.profiles().map(\.name)
        XCTAssertEqual(names.sorted(), ["Avery", "Jordan", "Sam"])
        let settings = try await worker.settings(for: avery.id)
        XCTAssertEqual(settings.theme, .dark)

        let reading = try await worker.shelf(.reading, for: avery.id, on: today, calendar: calendar)
        let finished = try await worker.shelf(.finished, for: avery.id, on: today, calendar: calendar)
        let eventually = try await worker.shelf(.eventually, for: avery.id, on: today, calendar: calendar)
        XCTAssertEqual(reading.total, 2)
        XCTAssertEqual(finished.total, 5)
        XCTAssertEqual(eventually.total, 2)
        XCTAssertEqual(finished.thisYear, 3)

        let years = ShelfLayout.sections(finished.rows).map(\.title)
        XCTAssertEqual(years, ["2026", "2025"])

        let all = [reading, finished, eventually].flatMap { ShelfLayout.sections($0.rows).flatMap(\.entries) }
        XCTAssertTrue(all.allSatisfy { $0.coverPath == nil })
        XCTAssertTrue(all.contains { $0.excerpt.contains("Gobrin Ice") })
        XCTAssertTrue(all.contains { $0.emptyNote != nil })
        let edited = Dictionary(uniqueKeysWithValues: all.filter(\.isEdited).map { ($0.title, $0.editedWords) })
        XCTAssertEqual(edited, ["Piranesi": "Edited by you", "Dune": "Multiple editors"])

        let piranesi = try await worker.entry(try XCTUnwrap(all.first { $0.title == "Piranesi" }).summaryId).book
        XCTAssertEqual(piranesi.publisher, DemoJournal.editedPublisher)
        XCTAssertEqual(piranesi.editedFields, [.publisher])
        let moby = try await worker.entry(try XCTUnwrap(all.first { $0.title == "Moby-Dick" }).summaryId).book
        XCTAssertEqual(moby.source, .inventaire)
        XCTAssertEqual(moby.descriptionCredit, "Description from Wikipedia (CC BY-SA)")
        XCTAssertNil(piranesi.descriptionCredit)

        let dune = try await worker.entry(try XCTUnwrap(all.first { $0.title == "Dune" }).summaryId).book
        XCTAssertEqual(dune.editors.map(\.name), ["Sam", "Avery"])
        XCTAssertEqual(dune.editedFields, [.publisher, .isbn])
        XCTAssertEqual(dune.isbn, DemoJournal.dunesIsbn)
        let history = try await worker.history(of: dune.id, for: avery.id, format: .long, calendar: calendar)
        XCTAssertEqual(history.map(\.text), ["Sam changed ISBN", "You changed publisher"])
        let comparison = DemoJournal.comparison(for: dune, from: .openLibrary, named: "Open Library", viewer: avery.id)
        let publisher = try XCTUnwrap(comparison.fields.first { $0.field == .publisher })
        XCTAssertEqual(publisher.editor, .you)
        XCTAssertEqual(publisher.incoming, "Chilton Books")
        let isbn = try XCTUnwrap(comparison.fields.first { $0.field == .isbn })
        XCTAssertEqual(isbn.editor, .named(name: "Sam"))
        XCTAssertNil(comparison.fields.first { $0.field == .title }?.editor)

        guard case let .entry(first) = reading.rows.first else { return XCTFail("no entry") }
        let removal = try await worker.remove(first.summaryId)
        XCTAssertEqual(removal.summaryId, first.summaryId)
        XCTAssertEqual(removal.title, first.title)
        let fewer = try await worker.shelf(.reading, for: avery.id, on: today, calendar: calendar)
        XCTAssertEqual(fewer.total, 1)
        try await worker.restoreEntry(removal.entry)
        let back = try await worker.shelf(.reading, for: avery.id, on: today, calendar: calendar)
        XCTAssertEqual(back, reading)
        try worker.closeNow()

        let sam = try await worker.profiles().first { $0.name == "Sam" }
        let samsReading = try await worker.shelf(.reading, for: try XCTUnwrap(sam).id, on: today, calendar: calendar)
        XCTAssertEqual(samsReading.total, 1)
    }

    func testDemoSearchResultsHaveMadeUpCoversAndSaveOffline() async throws {
        let withCovers = DemoJournal.searchResults.compactMap(\.thumbnailUrl)
        XCTAssertEqual(withCovers.count, DemoJournal.searchResults.count - 2, "two show the stand-in")
        for url in withCovers {
            let png = try XCTUnwrap(DemoJournal.searchCover(url))
            XCTAssertEqual(Array(png.prefix(4)), [0x89, 0x50, 0x4E, 0x47])
        }
        XCTAssertNil(DemoJournal.searchCover("https://covers.openlibrary.org/b/id/1-M.jpg"))

        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("bookshelf-demo-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: dir) }
        let worker = try JournalWorker(directory: dir)
        let avery = try await worker.createProfile(named: "Avery")
        let book = try await worker.saveSearchResult(DemoJournal.searchResults[2], for: avery.id)
        XCTAssertEqual(book.subtitle, "An Ambiguous Utopia")
        XCTAssertNil(book.coverPath)
        let fromInventaire = try await worker.saveSearchResult(DemoJournal.searchResults[1], for: avery.id)
        XCTAssertEqual(fromInventaire.source, .inventaire)
        let fromBackup = try await worker.saveSearchResult(DemoJournal.searchResults[4], for: avery.id)
        XCTAssertEqual(fromBackup.source, .libraryOfCongress)

        let comparison = DemoJournal.comparison(for: book, from: .inventaire, named: "Inventaire", viewer: avery.id)
        let ticks = UpdateTicks(comparison)
        XCTAssertEqual(ticks.fields, [.pageCount, .isbn])
        let updated = try await worker.editBook(
            book.id, DemoJournal.applying(comparison, fields: ticks.fields, to: book), for: avery.id)
        XCTAssertEqual(updated.pageCount, 300)
        XCTAssertEqual(updated.isbn, DemoJournal.demoIsbn)
    }

    func testTheDemoSearchFollowsTheSourcesAsked() async {
        let usual = await DemoJournal.search("le guin", by: .anything, sources: [.openLibrary, .inventaire])
        XCTAssertTrue(usual.finished)
        XCTAssertEqual(usual.results.map(\.title), [
            "A Wizard of Earthsea", "The Left Hand of Darkness", "The Dispossessed", "The Lathe of Heaven",
        ])
        XCTAssertEqual(usual.sources.map(\.state), [.found(count: 2), .found(count: 2)])

        let backups = await DemoJournal.search(
            "le guin", by: .anything, sources: [.hathiTrust, .libraryOfCongress, .crossref])
        XCTAssertEqual(backups.results.map(\.title), ["Always Coming Home"])
        XCTAssertEqual(backups.sources.map(\.source), [.libraryOfCongress, .crossref, .hathiTrust])
        XCTAssertEqual(backups.sources.last?.state, .skipped(reason: "Needs an ISBN"))

        let none = await DemoJournal.search("der hund", by: .anything, sources: [.openLibrary, .inventaire])
        XCTAssertTrue(SearchPicture(none).nothingFound)
    }
}
