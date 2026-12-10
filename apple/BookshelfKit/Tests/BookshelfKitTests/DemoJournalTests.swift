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
        let withCovers = DemoJournal.searchResults.compactMap(\.coverId)
        XCTAssertEqual(withCovers.count, DemoJournal.searchResults.count - 1, "one shows the stand-in")
        for id in withCovers {
            let png = try XCTUnwrap(DemoJournal.searchCover(id))
            XCTAssertEqual(Array(png.prefix(4)), [0x89, 0x50, 0x4E, 0x47])
        }

        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("bookshelf-demo-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: dir) }
        let worker = try JournalWorker(directory: dir)
        let avery = try await worker.createProfile(named: "Avery")
        let book = try await worker.saveSearchResult(DemoJournal.searchResults[2], for: avery.id)
        XCTAssertEqual(book.subtitle, "An Ambiguous Utopia")
        XCTAssertNil(book.coverPath)
    }
}
