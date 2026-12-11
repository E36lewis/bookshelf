import XCTest
@testable import BookshelfKit

final class PresentationTests: XCTestCase {
    private func entry(_ id: String, _ haystack: String) -> ShelfEntry {
        ShelfEntry(
            summaryId: id, bookId: "b\(id)", title: id, author: nil, coverPath: nil, meta: "", excerpt: "",
            emptyNote: nil, haystack: haystack, isEdited: false, editedWords: nil)
    }

    func testShelvesBecomeSections() {
        let finished: [ShelfRow] = [
            .yearHeading(year: 2026, count: 2, label: "2 books"),
            .entry(item: entry("a", "dune herbert")),
            .entry(item: entry("b", "piranesi clarke")),
            .yearHeading(year: 2025, count: 1, label: "1 book"),
            .entry(item: entry("c", "emma austen")),
        ]
        let sections = ShelfLayout.sections(finished)
        XCTAssertEqual(sections.map(\.title), ["2026", "2025"])
        XCTAssertEqual(sections.map(\.detail), ["2 books", "1 book"])
        XCTAssertEqual(sections.map { $0.entries.map(\.id) }, [["a", "b"], ["c"]])
        XCTAssertEqual(ShelfLayout.count(sections), 3)

        let reading = ShelfLayout.sections([.entry(item: entry("x", "")), .entry(item: entry("y", ""))])
        XCTAssertEqual(reading.count, 1)
        XCTAssertNil(reading[0].title)
        XCTAssertEqual(reading[0].entries.map(\.id), ["x", "y"])
        XCTAssertTrue(ShelfLayout.sections([]).isEmpty)
        XCTAssertTrue(ShelfLayout.sections([.yearHeading(year: 2026, count: 0, label: "0 books")]).isEmpty)
    }

    func testTheBookGridHasThreeColumnsAtMost() {
        XCTAssertEqual(BookGrid.columns(forWidth: 688), 3)
        XCTAssertEqual(BookGrid.columns(forWidth: 600), 3)
        XCTAssertEqual(BookGrid.columns(forWidth: 599), 2)
        XCTAssertEqual(BookGrid.columns(forWidth: 400), 2)
        XCTAssertEqual(BookGrid.columns(forWidth: 399), 1)
        XCTAssertEqual(BookGrid.cardWidth(columns: 3, in: 688), 218)
        XCTAssertEqual(BookGrid.cardWidth(columns: 2, in: 588), 286)
        XCTAssertEqual(BookGrid.cardWidth(columns: 1, in: 350), 350)
        XCTAssertEqual(BookGrid.rows([1, 2, 3, 4, 5], columns: 3), [[1, 2, 3], [4, 5]])
        XCTAssertEqual(BookGrid.rows([1], columns: 3), [[1]])
        XCTAssertEqual(BookGrid.rows([Int](), columns: 2), [])
        XCTAssertEqual(Shelf.inOrder.map(\.heading), ["Reading now", "Finished", "Someday"])
    }

    func testSearchLooksAcrossEveryShelf() {
        func view(_ rows: [ShelfRow]) -> ShelfView {
            ShelfView(rows: rows, total: UInt32(rows.count), thisYear: 0, countLine: "")
        }
        let shelves: [Shelf: ShelfView] = [
            .reading: view([.entry(item: entry("r", "the left hand of darkness le guin"))]),
            .finished: view([
                .yearHeading(year: 2026, count: 2, label: "2 books"),
                .entry(item: entry("f1", "a wizard of earthsea le guin")),
                .entry(item: entry("f2", "dune herbert")),
            ]),
            .eventually: view([.entry(item: entry("e", "moby-dick melville"))]),
        ]
        let found = ShelfLayout.search(shelves, terms: queryTerms(query: "Le GUIN"))
        XCTAssertEqual(found.map(\.title), ["Reading", "Finished"])
        XCTAssertEqual(found.map { $0.entries.map(\.id) }, [["r"], ["f1"]])
        XCTAssertTrue(ShelfLayout.search(shelves, terms: queryTerms(query: "nothing like it")).isEmpty)
    }

    func testDatesAsTheProfileLikesThem() {
        XCTAssertEqual(JournalDate.display("2026-09-05", format: .long), "Sep 5, 2026")
        XCTAssertEqual(JournalDate.display("2026-09-05", format: .monthDayYear), "09/05/2026")
        XCTAssertEqual(JournalDate.display("2026-09-05", format: .dayMonthYear), "05/09/2026")
        XCTAssertEqual(JournalDate.display("2026-12-25", format: .yearMonthDay), "2026-12-25")
        XCTAssertEqual(JournalDate.display("nonsense", format: .long), "nonsense")
        XCTAssertEqual(JournalDate.display("2026-13-01", format: .long), "2026-13-01")
        let calendar = Calendar(identifier: .gregorian)
        let day = JournalDate.date(from: "2026-01-31", calendar: calendar)
        XCTAssertEqual(day.map { JournalDate.display($0, format: .long, calendar: calendar) }, "Jan 31, 2026")
    }

    func testWording() {
        XCTAssertNil(Wording.finishedIn(days: nil))
        XCTAssertEqual(Wording.finishedIn(days: 0), "Finished the same day")
        XCTAssertEqual(Wording.finishedIn(days: 1), "Finished in 1 day")
        XCTAssertEqual(Wording.finishedIn(days: 12), "Finished in 12 days")
        XCTAssertEqual(Wording.words(1), "1 word")
        XCTAssertEqual(Wording.words(0), "0 words")
        XCTAssertEqual(Wording.summaries(1), "1 summary")
        XCTAssertEqual(Wording.summaries(3), "3 summaries")
        XCTAssertEqual(Wording.byline(author: "Frank Herbert", year: "1965"), "Frank Herbert · 1965")
        XCTAssertEqual(Wording.byline(author: nil, year: "1965"), "1965")
        XCTAssertEqual(Wording.byline(author: "", year: nil), "")

        let book = BookInfo(
            id: "b", title: "Dune", subtitle: nil, author: "Frank Herbert", isbn: nil, publisher: "Ace",
            description: nil, publishedDate: "1965", pageCount: 412, coverPath: nil,
            source: .openLibrary, isEdited: false, hasHistory: false, editedFields: [], editedAtMs: nil, editors: [],
            descriptionCredit: nil)
        XCTAssertEqual(Wording.bookFacts(book), "Ace · 1965 · 412 pages")
        var bare = book
        bare.publisher = nil
        bare.pageCount = 0
        XCTAssertEqual(Wording.bookFacts(bare), "1965")

        let status = BackupStatus(folder: "/b", isCustom: false, available: true, latest: "2026-09-05", keep: 7)
        XCTAssertEqual(
            Wording.backup(status, format: .long),
            "One copy a day of every profile; the last 7 are kept. Latest: Sep 5, 2026.")
        var first = status
        first.latest = nil
        XCTAssertTrue(Wording.backup(first, format: .long).hasSuffix("the next time Bookshelf starts."))
        var away = status
        away.available = false
        XCTAssertTrue(Wording.backup(away, format: .long).hasPrefix("That folder isn't available"))
    }

    private let avery = BookEditor(userId: "u1", name: "Avery")
    private let sam = BookEditor(userId: "u2", name: "Sam")
    private let gone = BookEditor(userId: "u3", name: nil)

    private func dune(
        source: BookSource = .openLibrary, edited: [BookField] = [], by editors: [BookEditor] = []
    ) -> BookInfo {
        BookInfo(
            id: "b", title: "Dune", subtitle: nil, author: "Frank Herbert", isbn: nil, publisher: "Ace",
            description: "Sand.", publishedDate: "1965", pageCount: 412, coverPath: nil, source: source,
            isEdited: !edited.isEmpty, hasHistory: !edited.isEmpty, editedFields: edited,
            editedAtMs: edited.isEmpty ? nil : 1_765_000_000_000,
            editors: editors, descriptionCredit: nil)
    }

    private func row(
        _ field: BookField, _ current: String?, _ incoming: String?, by editor: EditedBy? = nil
    ) -> FieldComparison {
        let same = current == incoming
        let offered = incoming != nil && !same
        let edited = editor != nil
        return FieldComparison(
            field: field, current: current, incoming: incoming, same: same, offered: offered,
            edited: edited, ticked: offered && current == nil && !edited, editor: editor)
    }

    func testTheSourcesWordsComeFromTheCore() {
        let words = BookWords.fromCore()
        XCTAssertEqual(words.usual, [.openLibrary, .inventaire])
        XCTAssertEqual(
            words.backups,
            [.libraryOfCongress, .germanNationalLibrary, .frenchNationalLibrary, .crossref, .hathiTrust])
        XCTAssertEqual(words.sources.count, 7)
        XCTAssertEqual(words.name(.libraryOfCongress), "Library of Congress")
        XCTAssertEqual(words.pill(.inventaire), "From Inventaire")
        XCTAssertEqual(words.pill(.addedByHand), "Added by hand")
        XCTAssertEqual(words.marker(.openLibrary), .dot)
        XCTAssertEqual(words.marker(.inventaire), .square)
        XCTAssertEqual(words.marker(.crossref), .outline)
        XCTAssertEqual(words.marker(.addedByHand), .hidden)
        XCTAssertEqual(words.label(.pageCount), "pages")
        XCTAssertEqual(words.fieldName(.publishedDate), "Year")
        XCTAssertEqual(words.fieldName(.isbn), "ISBN")
        XCTAssertEqual(words.fieldName(.description), "About")
        XCTAssertEqual(words.formLabel(.title, edited: true), "Title · edited")
        XCTAssertEqual(words.formLabel(.description, edited: false), "About this book")
        XCTAssertEqual(words.inOrder([.hathiTrust, .openLibrary, .addedByHand]), [.openLibrary, .hathiTrust])
        XCTAssertEqual(BookWords.empty.name(.crossref), "")
    }

    func testSearchWording() {
        XCTAssertEqual(Wording.sourceStatus(.searching), "searching…")
        XCTAssertEqual(Wording.sourceStatus(.found(count: 6)), "6 found")
        XCTAssertEqual(Wording.sourceStatus(.nothingFound), "nothing found")
        XCTAssertEqual(Wording.sourceStatus(.skipped(reason: "Needs an ISBN")), "needs an ISBN")
        XCTAssertEqual(Wording.sourceStatus(.unavailable(message: "Couldn't connect.")), "didn’t answer")
        XCTAssertEqual(
            Wording.spokenStatus("Crossref", .unavailable(message: "Crossref is busy.")), "Crossref: Crossref is busy.")
        XCTAssertEqual(Wording.spokenStatus("Inventaire", .found(count: 2)), "Inventaire: 2 found")
        XCTAssertEqual(Wording.joined(["A", "B", "C"], with: "or"), "A, B or C")
        XCTAssertEqual(Wording.joined(["A"], with: "or"), "A")
        XCTAssertEqual(Wording.joined([], with: "or"), "")
        XCTAssertEqual(Wording.sourcesPicked(3, of: 7), "· 3 of 7 picked")
        XCTAssertEqual(Wording.sourcesPicked(0, of: 7), "· pick at least one")
        XCTAssertEqual(Wording.searchKinds.map(Wording.searchByName), ["Anything", "Title", "Author", "ISBN"])
        XCTAssertEqual(Wording.searchPrompt(.anything), "Search by title, author or ISBN")

        let words = BookWords.fromCore()
        let empty = SearchPicture(BookSearch(
            results: [], sources: [
                SourceStatus(source: .openLibrary, state: .nothingFound),
                SourceStatus(source: .inventaire, state: .nothingFound),
            ], finished: true))
        XCTAssertTrue(empty.nothingFound)
        XCTAssertEqual(empty.headline(words), "Nothing found in Open Library or Inventaire")
        XCTAssertNil(empty.failureNote(words))
        XCTAssertEqual(empty.backupsLeft(words).count, 5)

        let half = SearchPicture(BookSearch(
            results: [DemoJournal.searchResults[0]], sources: [
                SourceStatus(source: .openLibrary, state: .found(count: 1)),
                SourceStatus(source: .inventaire, state: .unavailable(message: "Couldn't connect to Inventaire.")),
                SourceStatus(source: .hathiTrust, state: .skipped(reason: "Needs an ISBN")),
            ], finished: true))
        XCTAssertFalse(half.nothingFound)
        XCTAssertEqual(half.failed, [.inventaire])
        XCTAssertEqual(half.answered, [.openLibrary])
        XCTAssertEqual(half.failureNote(words), "Inventaire didn’t answer, so these are from Open Library only.")
        XCTAssertEqual(half.backupsLeft(words).count, 4)

        let down = SearchPicture(BookSearch(
            results: [], sources: [SourceStatus(source: .openLibrary, state: .unavailable(message: "Down."))],
            finished: true))
        XCTAssertEqual(down.headline(words), "Nothing found")
        XCTAssertEqual(down.failureNote(words), "Open Library didn’t answer.")
        XCTAssertFalse(SearchPicture(BookSearch(results: [], sources: [], finished: false)).nothingFound)
    }

    func testTheEditedWordsNameWhoEdited() async {
        let mine = await JournalWorker.editedWords(
            for: dune(edited: [.publisher], by: [avery]), viewer: "u1", format: .long)
        XCTAssertEqual(mine.pill, "Edited by you")
        XCTAssertTrue(mine.line?.hasPrefix("You changed: publisher · ") ?? false, mine.line ?? "nil")

        let sams = await JournalWorker.editedWords(
            for: dune(edited: [.publisher], by: [sam]), viewer: "u1", format: .long)
        XCTAssertEqual(sams.pill, "Edited by Sam")
        XCTAssertTrue(sams.line?.hasPrefix("Sam changed: publisher · ") ?? false, sams.line ?? "nil")

        let someones = await JournalWorker.editedWords(
            for: dune(edited: [.publisher], by: [gone]), viewer: "u1", format: .long)
        XCTAssertEqual(someones.pill, "Edited")
        XCTAssertTrue(someones.line?.hasPrefix("Changed: publisher · ") ?? false, someones.line ?? "nil")

        let shared = await JournalWorker.editedWords(
            for: dune(edited: [.title, .publisher], by: [sam, avery]), viewer: "u1", format: .long)
        XCTAssertEqual(shared.pill, "Multiple editors")
        XCTAssertTrue(
            shared.line?.hasPrefix("Sam and you changed: title, publisher · ") ?? false, shared.line ?? "nil")

        let plain = await JournalWorker.editedWords(for: dune(), viewer: "u1", format: .long)
        XCTAssertEqual(plain, .unedited)

        XCTAssertEqual(DemoJournal.editor(of: dune(edited: [.title], by: [avery]), field: .title, viewer: "u1"), .you)
        XCTAssertEqual(
            DemoJournal.editor(of: dune(edited: [.title], by: [sam]), field: .title, viewer: "u1"), .named(name: "Sam"))
        XCTAssertEqual(DemoJournal.editor(of: dune(edited: [.title], by: [gone]), field: .title, viewer: "u1"), .someone)
        XCTAssertEqual(DemoJournal.editor(of: dune(), field: .title, viewer: "u1"), .someone)

        let both = dune(edited: [.publisher, .isbn], by: [sam, avery])
        XCTAssertEqual(DemoJournal.editor(of: both, field: .publisher, viewer: "u1"), .you)
        XCTAssertEqual(DemoJournal.editor(of: both, field: .isbn, viewer: "u1"), .named(name: "Sam"))
        XCTAssertEqual(DemoJournal.editor(of: both, field: .isbn, viewer: "u2"), .you)
        XCTAssertEqual(DemoJournal.editor(of: both, field: .title, viewer: "u1"), .named(name: "Sam"))
    }

    func testTheFormBecomesAnEdit() {
        var form = BookForm(book: dune())
        XCTAssertEqual(form.pages, "412")
        XCTAssertTrue(form.hasTitle)
        form.subtitle = "  "
        form.publisher = ""
        form.pages = " 500 "
        form.about = "Line one\nLine two"
        let edit = form.edit(cover: .remove)
        XCTAssertEqual(edit.title, "Dune")
        XCTAssertNil(edit.subtitle)
        XCTAssertNil(edit.publisher)
        XCTAssertEqual(edit.pageCount, 500)
        XCTAssertEqual(edit.publishedDate, "1965")
        XCTAssertEqual(edit.description, "Line one\nLine two")
        XCTAssertEqual(edit.cover, .remove)
        form.pages = "lots"
        XCTAssertEqual(form.edit(cover: .keep).pageCount, 0)
        form.pages = ""
        XCTAssertNil(form.edit(cover: .keep).pageCount)

        XCTAssertFalse(BookForm().hasTitle)
        XCTAssertEqual(BookForm(query: " Dune ", by: .anything).title, "Dune")
        XCTAssertEqual(BookForm(query: "Herbert", by: .author).author, "Herbert")
        XCTAssertEqual(BookForm(query: "9780441013593", by: .isbn).isbn, "9780441013593")
        XCTAssertEqual(BookForm(query: "9780441013593", by: .isbn).title, "")
    }

    func testTicksStartOnGapsAndWarnBeforeReplacingAnEdit() {
        let words = BookWords.fromCore()
        let comparison = BookComparison(
            bookId: "b", source: .inventaire, foundTitle: "Piranesi", fields: [
                row(.title, "Piranesi", "Piranesi: A Novel", by: .you),
                row(.subtitle, nil, nil),
                row(.author, "Susanna Clarke", "Susanna Clarke"),
                row(.publisher, "Bloomsbury", "Bloomsbury Publishing USA"),
                row(.pageCount, nil, "272"),
                row(.cover, "/covers/a.jpg", "https://inventaire.io/img/entities/x", by: .you),
            ], hasChanges: true, incomingCoverThumbnailUrl: nil)
        var ticks = UpdateTicks(comparison)
        XCTAssertEqual(ticks.mark(comparison.fields[0]), "✎ Your edit")
        XCTAssertEqual(ticks.rows.map(\.field), [.title, .author, .publisher, .pageCount, .cover])
        XCTAssertEqual(ticks.fields, [.pageCount])
        XCTAssertNil(ticks.warning(words))
        XCTAssertEqual(ticks.buttonTitle, "Use 1 ticked")

        ticks.set(.cover, on: true)
        XCTAssertEqual(ticks.fields, [.pageCount, .cover])
        XCTAssertEqual(ticks.replacedEdits, [.cover])
        XCTAssertEqual(ticks.replacedEditors, [.you])
        XCTAssertEqual(ticks.warning(words), "This replaces your edit: Cover.")
        XCTAssertEqual(ticks.buttonTitle, "Replace my edit and use 2")

        ticks.set(.title, on: true)
        XCTAssertEqual(ticks.warning(words), "This replaces 2 of your edits: Title, Cover.")
        XCTAssertEqual(ticks.buttonTitle, "Replace my edits and use 3")
        XCTAssertTrue(ticks.tail.hasPrefix("What you wrote there"))

        var sams = comparison
        sams.fields[5].editor = .named(name: "Sam")
        var theirs = UpdateTicks(sams)
        theirs.set(.cover, on: true)
        XCTAssertEqual(theirs.mark(sams.fields[5]), "✎ Sam’s edit")
        XCTAssertEqual(theirs.mark(sams.fields[0]), "✎ Your edit")
        XCTAssertEqual(theirs.warning(words), "This replaces Sam’s edit: Cover.")
        XCTAssertEqual(theirs.buttonTitle, "Replace Sam’s edit and use 2")
        XCTAssertTrue(theirs.tail.hasPrefix("What Sam wrote there"))

        theirs.set(.title, on: true)
        XCTAssertEqual(theirs.replacedEditors, [.you, .named(name: "Sam")])
        XCTAssertEqual(theirs.warning(words), "This replaces 2 edits by you and Sam: Title, Cover.")
        XCTAssertEqual(theirs.buttonTitle, "Replace 2 edits and use 3")
        XCTAssertTrue(theirs.tail.hasPrefix("What was written there"))

        sams.fields[5].editor = nil
        XCTAssertEqual(UpdateTicks(sams).mark(sams.fields[5]), "✎ Edited")
        XCTAssertEqual(
            replaceWarning(edits: [
                ReplacedEdit(name: "Title", who: .named(name: "Ann")),
                ReplacedEdit(name: "Author", who: .named(name: "Sam")),
            ]),
            "This replaces 2 edits by Ann and Sam: Title, Author.")

        ticks.set(.author, on: true)
        XCTAssertFalse(ticks.isTicked(.author), "a detail that's the same can't be ticked")

        for field in BookWords.everyField { ticks.set(field, on: false) }
        XCTAssertEqual(ticks.buttonTitle, "Nothing ticked")
        XCTAssertEqual(Wording.useFrom("Inventaire", "title"), "Use the title from Inventaire")
    }

    func testColors() {
        let blue = RGB(hex: "#2d71e5")
        XCTAssertEqual(blue?.hex, "#2d71e5")
        XCTAssertEqual(RGB(hex: "FFFFFF"), RGB(red: 1, green: 1, blue: 1))
        XCTAssertEqual(RGB(red: 2, green: -1, blue: 0.5).hex, "#ff0080")
        for bad in ["", "#fff", "#12345g", "#1234567", "blue"] {
            XCTAssertNil(RGB(hex: bad), bad)
        }
    }

    func testEveryMenuShortcutIsInTheCoresTable() {
        let table = MenuShortcuts.table(shortcuts(platform: .mac))
        for title in MenuShortcuts.all {
            XCTAssertNotNil(table[title], title)
        }
        XCTAssertEqual(
            table[MenuShortcuts.write], KeyCombo(key: .return, command: true, control: false, shift: false))
        XCTAssertEqual(
            table[MenuShortcuts.title(for: .finished)],
            KeyCombo(key: .character(text: "2"), command: true, control: false, shift: false))
        XCTAssertEqual(
            table[MenuShortcuts.fullScreen],
            KeyCombo(key: .character(text: "f"), command: true, control: true, shift: false))
    }

    func testTheWorkersPureHelpers() async throws {
        let worker = JournalWorker.self
        let blocks = await worker.blocks(for: "# Hi")
        XCTAssertEqual(blocks, [.heading(level: 1, runs: [Run(text: "Hi", styles: [])])])
        let manual = await worker.userManual()
        XCTAssertFalse(manual.sections.isEmpty)
        let keys = await worker.macShortcuts()
        XCTAssertNotNil(keys[MenuShortcuts.addBook])
        let choices = await worker.accentChoices()
        XCTAssertEqual(choices.count, 8)
        let palettes = await worker.palettes(for: "#2d71e5")
        XCTAssertNotEqual(palettes.light.text, palettes.dark.text)
        let delay = await worker.autosaveDelay()
        XCTAssertEqual(delay, .milliseconds(700))
        let words = await worker.words(in: "three small words")
        XCTAssertEqual(words, 3)
        let email = try await worker.checkedEmail("  me@example.com ")
        XCTAssertEqual(email, "me@example.com")
        let blank = try await worker.checkedEmail("  ")
        XCTAssertNil(blank)
        let none = await worker.search([:], for: "   ")
        XCTAssertNil(none)
        let shown = await worker.displayed("/Users/ann/b", home: "/Users/ann")
        XCTAssertEqual(shown, "~/b")
        let prompts = await worker.writingPrompts(for: .eventually)
        XCTAssertTrue(prompts.hasPrefix("Why do you want"))
    }
}
