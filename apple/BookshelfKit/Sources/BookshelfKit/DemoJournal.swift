import CoreGraphics
import Foundation
import ImageIO
import BookshelfFFI

public enum DemoJournal {
    struct Book {
        var key: String
        var title: String
        var subtitle: String? = nil
        var author: String
        var publisher: String
        var year: String
        var pages: Int64
        var about: String
        var started: Int? = nil
        var finished: Int? = nil
        var lastYear: (started: (Int, Int), finished: (Int, Int))? = nil
        var body = ""
        var source: BookSource = .openLibrary
        var edits: [BookField: String] = [:]
    }

    public static let editedPublisher = "Bloomsbury Publishing"
    public static let demoIsbn = "9780000000002"
    public static let dunesIsbn = "9780441013593"

    @discardableResult
    public static func seed(
        _ worker: JournalWorker, today: Date = Date(), calendar: Calendar = .current, theme: Theme = .system
    ) async throws -> Profile {
        let avery = try await worker.createProfile(named: "Avery", email: "avery@example.com")
        let sam = try await worker.createProfile(named: "Sam")
        let jordan = try await worker.createProfile(named: "Jordan")

        for profile in [avery, sam, jordan] {
            var settings = try await worker.settings(for: profile.id)
            settings.theme = theme
            try await worker.updateSettings(settings)
        }

        for book in averysBooks {
            try await add(book, for: avery, worker: worker, today: today, calendar: calendar)
        }
        for book in samsBooks {
            try await add(book, for: sam, worker: worker, today: today, calendar: calendar)
        }
        return avery
    }

    public static let searchResults: [SearchResult] = {
        let found: [(source: BookSource, key: String, title: String, subtitle: String?, year: String, cover: Int?)] = [
            (.openLibrary, "/works/DEMO21W", "A Wizard of Earthsea", nil, "1968", 1),
            (.inventaire, "wd:DEMO22", "The Left Hand of Darkness", nil, "1969", 2),
            (.openLibrary, "/works/DEMO23W", "The Dispossessed", "An Ambiguous Utopia", "1974", 3),
            (.inventaire, "wd:DEMO24", "The Lathe of Heaven", nil, "1971", nil),
            (.libraryOfCongress, "DEMO25", "Always Coming Home", nil, "1985", nil),
        ]
        return found.map { book in
            SearchResult(
                source: book.source, externalId: book.key, title: book.title, subtitle: book.subtitle,
                author: "Ursula K. Le Guin", isbn: nil, publisher: nil, description: "A demo book.",
                publishedDate: book.year, pageCount: nil, coverUrl: nil,
                thumbnailUrl: book.cover.map { "demo-cover:\($0)" }, coverId: nil, editionKey: nil)
        }
    }()

    public static func search(_ query: String, by: SearchBy, sources: [BookSource]) async -> BookSearch {
        let terms = queryTerms(query: query)
        let asked = BookWords.everySource.filter { $0 != .addedByHand && sources.contains($0) }
        let found: [SearchResult] = terms.isEmpty ? [] : searchResults.filter { result in
            let haystack = [result.title, result.subtitle ?? "", result.author ?? ""].joined(separator: " ")
            return asked.contains(result.source) && matches(haystack: haystack.lowercased(), terms: terms)
        }
        let states = asked.map { source -> SourceStatus in
            if source == .hathiTrust && by != .isbn {
                return SourceStatus(source: source, state: .skipped(reason: "Needs an ISBN"))
            }
            if source == .libraryOfCongress && by == .isbn {
                return SourceStatus(source: source, state: .skipped(reason: "Can't search by ISBN"))
            }
            let count = found.filter { $0.source == source }.count
            return SourceStatus(source: source, state: count == 0 ? .nothingFound : .found(count: UInt32(count)))
        }
        return BookSearch(results: found, sources: states, finished: true)
    }

    public static func searchCover(_ url: String) -> Data? {
        let prefix = "demo-cover:"
        guard url.hasPrefix(prefix), let number = Int(url.dropFirst(prefix.count)) else { return nil }
        let colours: [(CGFloat, CGFloat, CGFloat)] = [(0.42, 0.51, 0.45), (0.62, 0.42, 0.35), (0.36, 0.43, 0.56)]
        let (red, green, blue) = colours[Int(number.magnitude % 3)]
        guard let context = CGContext(
            data: nil, width: 180, height: 270, bitsPerComponent: 8, bytesPerRow: 0,
            space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)
        else { return nil }
        context.setFillColor(red: red, green: green, blue: blue, alpha: 1)
        context.fill(CGRect(x: 0, y: 0, width: 180, height: 270))
        let data = NSMutableData()
        guard let image = context.makeImage(),
            let file = CGImageDestinationCreateWithData(data as CFMutableData, "public.png" as CFString, 1, nil)
        else { return nil }
        CGImageDestinationAddImage(file, image, nil)
        return CGImageDestinationFinalize(file) ? data as Data : nil
    }

    public static func comparison(
        for book: BookInfo, from source: BookSource, named name: String, viewer: String
    ) -> BookComparison {
        let original = (averysBooks + samsBooks).first { $0.title == book.title }
        func row(_ field: BookField, _ current: String?, _ incoming: String?) -> FieldComparison {
            let same = current == incoming
            let offered = incoming != nil && !same
            let yours = book.editedFields.contains(field) || (book.source == .addedByHand && current != nil)
            return FieldComparison(
                field: field, current: current, incoming: incoming, same: same, offered: offered,
                edited: yours, ticked: offered && current == nil && !yours,
                editor: yours ? editor(of: book, field: field, viewer: viewer) : nil)
        }
        let pages = book.pageCount.map { String($0) }
        let fields = [
            row(.title, book.title, book.title),
            row(.subtitle, book.subtitle, book.subtitle),
            row(.author, book.author, book.author),
            row(.publisher, book.publisher, original?.publisher ?? book.publisher),
            row(.publishedDate, book.publishedDate, book.publishedDate),
            row(.pageCount, pages, pages ?? "300"),
            row(.isbn, book.isbn, book.isbn ?? demoIsbn),
            row(.description, book.description, "A demo description from \(name)."),
            row(.cover, book.coverPath, nil),
        ]
        return BookComparison(
            bookId: book.id, source: source, foundTitle: book.title, fields: fields,
            hasChanges: fields.contains { $0.offered }, incomingCoverThumbnailUrl: nil)
    }

    static func editor(of book: BookInfo, field: BookField, viewer: String) -> EditedBy {
        let seeded = seededEditor(of: book.title, field: field)
        let found = book.editors.first { seeded != nil && $0.name == seeded }
        guard let editor = found ?? book.editors.first else {
            return book.source == .addedByHand ? .you : .someone
        }
        if editor.userId == viewer { return .you }
        return editor.name.map { .named(name: $0) } ?? .someone
    }

    private static func seededEditor(of title: String, field: BookField) -> String? {
        let seeded: [(name: String, books: [Book])] = [("Avery", averysBooks), ("Sam", samsBooks)]
        let last = seeded.last { profile in
            profile.books.contains { book in book.title == title && book.edits[field] != nil }
        }
        return last?.name
    }

    public static func applying(_ comparison: BookComparison, fields: [BookField], to book: BookInfo) -> BookEdit {
        var form = BookForm(book: book)
        for row in comparison.fields where fields.contains(row.field) {
            set(row.field, to: row.incoming ?? "", in: &form)
        }
        return form.edit(cover: .keep)
    }

    private static func set(_ field: BookField, to value: String, in form: inout BookForm) {
        switch field {
        case .title: form.title = value
        case .subtitle: form.subtitle = value
        case .author: form.author = value
        case .publisher: form.publisher = value
        case .publishedDate: form.year = value
        case .pageCount: form.pages = value
        case .isbn: form.isbn = value
        case .description: form.about = value
        case .cover: break
        }
    }

    private static func add(
        _ book: Book, for profile: Profile, worker: JournalWorker, today: Date, calendar: Calendar
    ) async throws {
        let result = SearchResult(
            source: book.source, externalId: book.key, title: book.title, subtitle: book.subtitle,
            author: book.author, isbn: nil, publisher: book.publisher, description: book.about,
            publishedDate: book.year, pageCount: book.pages, coverUrl: nil, thumbnailUrl: nil, coverId: nil,
            editionKey: nil)
        let saved = try await worker.saveSearchResult(result, for: profile.id)
        var form = BookForm(book: saved)
        for (field, value) in book.edits {
            set(field, to: value, in: &form)
        }
        if form != BookForm(book: saved) {
            _ = try await worker.editBook(saved.id, form.edit(cover: .keep), for: profile.id)
        }
        let id = try await worker.addToShelf(.eventually, for: profile.id, book: saved.id)

        func daysAgo(_ n: Int?) -> Date? {
            n.flatMap { calendar.date(byAdding: .day, value: -$0, to: today) }
        }
        var started = daysAgo(book.started)
        var finished = daysAgo(book.finished)
        if let span = book.lastYear {
            let year = calendar.component(.year, from: today) - 1
            started = calendar.date(from: DateComponents(year: year, month: span.started.0, day: span.started.1))
            finished = calendar.date(from: DateComponents(year: year, month: span.finished.0, day: span.finished.1))
        }
        if started != nil || finished != nil {
            _ = try await worker.setDates(id, started: started, finished: finished, calendar: calendar)
        }
        if !book.body.isEmpty {
            _ = try await worker.saveBody(id, book.body)
        }
    }

    static let averysBooks: [Book] = [
        Book(
            key: "/works/DEMO1W", title: "The Left Hand of Darkness", author: "Ursula K. Le Guin",
            publisher: "Ace Books", year: "1969", pages: 304,
            about: "An envoy arrives alone on a frozen world whose people have no fixed sex, and has to learn "
                + "who to trust before the winter closes in.",
            started: 12,
            body: """
                ## Where I am

                Just crossed the **Gobrin Ice**. The pace has slowed right down and I don't mind at all.

                - Estraven is the real centre of the book
                - The weather is a character of its own

                > Light is the left hand of darkness.

                Next time: the *Handdara* chapters, and words like `shifgrethor`. ~~Skim~~ Read the ice slowly.
                """),
        Book(
            key: "/works/DEMO2W", title: "Middlemarch", subtitle: "A Study of Provincial Life",
            author: "George Eliot", publisher: "William Blackwood and Sons", year: "1871", pages: 880,
            about: "A whole town seen from the inside: marriages, ambitions and a new hospital, and the quiet "
                + "ways people's choices bend one another's lives.",
            started: 3),
        Book(
            key: "/works/DEMO3W", title: "Piranesi", author: "Susanna Clarke", publisher: "Bloomsbury",
            year: "2020", pages: 272,
            about: "A man lives in a house of endless halls and tides, keeping careful journals, until the "
                + "notes he finds start to contradict what he remembers.",
            started: 34, finished: 20,
            body: """
                # What stayed with me

                The House is *beautiful and kind*, and I believed it completely. Reading the journals \
                alongside the narrator felt like solving the mystery **with** him rather than ahead of him.

                ## Moments

                1. The first time the tides flood the lower halls
                2. Finding the numbered pages
                3. The last chapter, all of it

                ---

                I'd read it again in winter.
                """,
            edits: [.publisher: DemoJournal.editedPublisher]),
        Book(
            key: "/works/DEMO4W", title: "The Remains of the Day", author: "Kazuo Ishiguro", publisher: "Faber & Faber",
            year: "1989", pages: 245,
            about: "An English butler drives across the country in 1956 and looks back on decades of service, "
                + "and on what loyalty cost him.",
            started: 60, finished: 48,
            body: "A careful, *restrained* voice that slowly lets you see everything he can't say. The pier "
                + "scene near the end undid me."),
        Book(
            key: "/works/DEMO5W", title: "A Wizard of Earthsea", author: "Ursula K. Le Guin", publisher: "Parnassus Press",
            year: "1968", pages: 183,
            about: "A gifted, proud boy at a school for wizards unleashes a shadow on the world, and has to "
                + "follow it to the edge of the sea.",
            started: 9, finished: 2,
            body: "Short and *wise*. Names have power; so does knowing your own."),
        Book(
            key: "/works/DEMO6W", title: "Dune", author: "Frank Herbert", publisher: "Chilton Books",
            year: "1965", pages: 412,
            about: "On the desert planet Arrakis, the only source of the most valuable substance in the "
                + "universe, a young heir is drawn into a war for its future.",
            lastYear: ((9, 2), (10, 14)),
            body: """
                ## Big ideas

                - Ecology as politics
                - The danger of **heroes**

                The appendices are worth it. `Spice must flow.`
                """,
            edits: [.publisher: "Ace Books"]),
        Book(
            key: "/works/DEMO7W", title: "Pride and Prejudice", author: "Jane Austen", publisher: "T. Egerton",
            year: "1813", pages: 279,
            about: "Elizabeth Bennet and Mr Darcy misjudge each other at every turn in a sharp, funny novel of "
                + "manners and money.",
            lastYear: ((5, 1), (5, 19)),
            body: "Funnier than I remembered. ~~Darcy is awful~~ Darcy is *shy*."),
        Book(
            key: "wd:DEMO8", title: "Moby-Dick", subtitle: "or, The Whale", author: "Herman Melville",
            publisher: "Harper & Brothers", year: "1851", pages: 635,
            about: "Captain Ahab's obsessive hunt for the white whale, told by Ishmael, a sailor who signs on "
                + "to the Pequod.",
            source: .inventaire),
        Book(
            key: "/works/DEMO9W", title: "The Overstory", author: "Richard Powers", publisher: "W. W. Norton",
            year: "2018", pages: 502,
            about: "Nine strangers, each changed by a tree, are drawn together to try to save the last of the "
                + "old forests.",
            body: "Recommended by Sam. Why do I want to read it? *Trees*, mostly."),
    ]

    static let samsBooks: [Book] = [
        Book(
            key: "/works/DEMO6W", title: "Dune", author: "Frank Herbert", publisher: "Chilton Books",
            year: "1965", pages: 412,
            about: "On the desert planet Arrakis, the only source of the most valuable substance in the "
                + "universe, a young heir is drawn into a war for its future.",
            started: 5, edits: [.isbn: DemoJournal.dunesIsbn]),
    ]
}
