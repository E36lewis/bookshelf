import Foundation
import BookshelfFFI

extension Shelf {
    public static let inOrder: [Shelf] = [.reading, .finished, .eventually]

    public var title: String {
        switch self {
        case .reading: "Reading"
        case .finished: "Finished"
        case .eventually: "Eventually"
        }
    }

    public var heading: String {
        switch self {
        case .reading: "Reading now"
        case .finished: "Finished"
        case .eventually: "Someday"
        }
    }

    public var addTitle: String {
        switch self {
        case .reading: "Reading Now"
        case .finished: "Finished"
        case .eventually: "Someday"
        }
    }

    public var emptyMessage: String {
        switch self {
        case .reading: "Books you've started will live here."
        case .finished: "Every book you finish gets its own page here."
        case .eventually: "Books you want to read someday wait here."
        }
    }

    public var systemImage: String {
        switch self {
        case .reading: "book"
        case .finished: "checkmark.circle"
        case .eventually: "bookmark"
        }
    }
}

extension ShelfEntry: Identifiable {
    public var id: String { summaryId }
}

extension ManualEntry: Identifiable {
    public var id: String { anchor }
}

extension ManualSection: Identifiable {
    public var id: String { anchor }
}

extension Accent: Identifiable {
    public var id: String { hex }
}

public struct ShelfSection: Identifiable, Equatable, Sendable {
    public var id: String
    public var title: String?
    public var detail: String?
    public var entries: [ShelfEntry]

    public init(id: String, title: String?, detail: String?, entries: [ShelfEntry]) {
        self.id = id
        self.title = title
        self.detail = detail
        self.entries = entries
    }
}

public enum ShelfLayout {
    public static func sections(_ rows: [ShelfRow]) -> [ShelfSection] {
        var sections: [ShelfSection] = []
        for row in rows {
            switch row {
            case let .yearHeading(year, _, label):
                sections.append(ShelfSection(id: "year-\(year)", title: String(year), detail: label, entries: []))
            case let .entry(item):
                if sections.isEmpty {
                    sections.append(ShelfSection(id: "all", title: nil, detail: nil, entries: []))
                }
                sections[sections.count - 1].entries.append(item)
            }
        }
        return sections.filter { !$0.entries.isEmpty }
    }

    public static func search(_ shelves: [Shelf: ShelfView], terms: [String]) -> [ShelfSection] {
        Shelf.inOrder.compactMap { shelf in
            guard let view = shelves[shelf] else { return nil }
            let found = view.rows.compactMap { row -> ShelfEntry? in
                guard case let .entry(item) = row, matches(haystack: item.haystack, terms: terms) else { return nil }
                return item
            }
            guard !found.isEmpty else { return nil }
            return ShelfSection(id: "search-\(shelf.title)", title: shelf.title, detail: nil, entries: found)
        }
    }

    public static func count(_ sections: [ShelfSection]) -> Int {
        sections.reduce(0) { $0 + $1.entries.count }
    }
}

public enum BookGrid {
    public static let maxWidth: Double = 688
    public static let gap: Double = 16

    public static func columns(forWidth width: Double) -> Int {
        width >= 600 ? 3 : width >= 400 ? 2 : 1
    }

    public static func cardWidth(columns: Int, in width: Double) -> Double {
        let n = Double(max(columns, 1))
        return max(0, ((width - gap * (n - 1)) / n).rounded(.down))
    }

    public static func rows<T>(_ items: [T], columns: Int) -> [[T]] {
        let n = max(columns, 1)
        return stride(from: 0, to: items.count, by: n).map { Array(items[$0..<min($0 + n, items.count)]) }
    }
}

extension JournalDate {
    private static let months = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"]

    public static func display(_ ymd: String, format: DateFormat) -> String {
        let parts = ymd.split(separator: "-").compactMap { Int($0) }
        guard parts.count == 3, (1...12).contains(parts[1]) else { return ymd }
        let (year, month, day) = (parts[0], parts[1], parts[2])
        let yyyy = zeroPadded(year, 4), mm = zeroPadded(month, 2), dd = zeroPadded(day, 2)
        switch format {
        case .long: return "\(months[month - 1]) \(day), \(yyyy)"
        case .monthDayYear: return "\(mm)/\(dd)/\(yyyy)"
        case .dayMonthYear: return "\(dd)/\(mm)/\(yyyy)"
        case .yearMonthDay: return "\(yyyy)-\(mm)-\(dd)"
        }
    }

    private static func zeroPadded(_ n: Int, _ width: Int) -> String {
        let digits = String(n)
        return String(repeating: "0", count: max(0, width - digits.count)) + digits
    }

    public static func display(_ date: Date, format: DateFormat, calendar: Calendar = .current) -> String {
        display(string(from: date, calendar: calendar), format: format)
    }
}

public enum Wording {
    public static func finishedIn(days: Int64?) -> String? {
        switch days {
        case nil: nil
        case 0: "Finished the same day"
        case 1: "Finished in 1 day"
        case let n?: "Finished in \(n) days"
        }
    }

    public static func words(_ n: UInt32) -> String {
        n == 1 ? "1 word" : "\(n) words"
    }

    public static func summaries(_ n: UInt32) -> String {
        n == 1 ? "1 summary" : "\(n) summaries"
    }

    public static func byline(author: String?, year: String?) -> String {
        [author, year].compactMap { $0?.isEmpty == false ? $0 : nil }.joined(separator: " · ")
    }

    public static func bookFacts(_ book: BookInfo) -> String {
        var facts: [String] = []
        if let publisher = book.publisher, !publisher.isEmpty { facts.append(publisher) }
        if let year = book.publishedDate, !year.isEmpty { facts.append(year) }
        if let pages = book.pageCount, pages > 0 { facts.append(pages == 1 ? "1 page" : "\(pages) pages") }
        return facts.joined(separator: " · ")
    }

    public static func backup(_ status: BackupStatus, format: DateFormat) -> String {
        guard status.available else {
            return "That folder isn't available right now (is the drive plugged in?). Backups are paused "
                + "until it's back, or until you choose another folder."
        }
        let when = status.latest.map { "Latest: \(JournalDate.display($0, format: format))." }
            ?? "The first one is made the next time Bookshelf starts."
        return "One copy a day of every profile; the last \(status.keep) are kept. \(when)"
    }

    public static let editedByYou = "Edited by you"
    public static let yourEdit = "✎ Your edit"
    public static let notSet = "Not set"
    public static let same = "Same"
    public static let wikipediaCredit = "Description from Wikipedia (CC BY-SA)"
    public static let backupsHint = "Try the backup sources. They’re slower and most have no covers, "
        + "but they know books the usual two don’t."
    public static let editNote = "Saving marks the book “Edited by you” and each changed detail “✎ Your edit”. "
        + "Nothing replaces them on its own: “Update from a source…” never ticks them, and warns you before "
        + "you replace one."
    public static let updateIntro = "Tick what you want to take. To start, only details you don’t have yet are "
        + "ticked; your own edits (✎ Your edit) are never ticked for you."
    public static let replacesEditsTail = "What you wrote there will be gone, though you can always edit it again."

    public static let searchKinds: [SearchBy] = [.anything, .title, .author, .isbn]

    public static func searchByName(_ by: SearchBy) -> String {
        switch by {
        case .anything: "Anything"
        case .title: "Title"
        case .author: "Author"
        case .isbn: "ISBN"
        }
    }

    public static func searchPrompt(_ by: SearchBy) -> String {
        switch by {
        case .anything: "Search by title, author or ISBN"
        case .title: "A book’s title"
        case .author: "An author’s name"
        case .isbn: "An ISBN, 10 or 13 digits"
        }
    }

    public static func capitalized(_ text: String) -> String {
        guard let first = text.first else { return text }
        return first.uppercased() + text.dropFirst()
    }

    public static func lowercasedFirst(_ text: String) -> String {
        guard let first = text.first else { return text }
        return first.lowercased() + text.dropFirst()
    }

    public static func joined(_ items: [String], with word: String) -> String {
        guard let last = items.last else { return "" }
        guard items.count > 1 else { return last }
        return items.dropLast().joined(separator: ", ") + " \(word) " + last
    }

    public static func sourceStatus(_ state: SourceState) -> String {
        switch state {
        case .searching: "searching…"
        case let .found(count): "\(count) found"
        case .nothingFound: "nothing found"
        case let .skipped(reason): lowercasedFirst(reason)
        case .unavailable: "didn’t answer"
        }
    }

    public static func spokenStatus(_ name: String, _ state: SourceState) -> String {
        if case let .unavailable(message) = state { return "\(name): \(message)" }
        return "\(name): \(sourceStatus(state))"
    }

    public static func nothingFound(in names: [String]) -> String {
        names.isEmpty ? "Nothing found" : "Nothing found in " + joined(names, with: "or")
    }

    public static func didntAnswer(_ failed: [String], answered: [String]) -> String {
        let who = joined(failed, with: "and")
        guard !answered.isEmpty else { return "\(who) didn’t answer." }
        return "\(who) didn’t answer, so these are from \(joined(answered, with: "and")) only."
    }

    public static func sourcesPicked(_ count: Int, of total: Int) -> String {
        count == 0 ? "· pick at least one" : "· \(count) of \(total) picked"
    }

    public static func descriptionCredit(_ book: BookInfo) -> String? {
        guard book.source == .inventaire, !book.editedFields.contains(.description),
              let about = book.description, !about.isEmpty
        else { return nil }
        return wikipediaCredit
    }

    public static func replacesEdits(_ names: [String]) -> String? {
        switch names.count {
        case 0: return nil
        case 1: return "This replaces your edit: \(names[0])."
        default: return "This replaces \(names.count) of your edits: \(names.joined(separator: ", "))."
        }
    }

    public static func useTicked(_ count: Int, replacing edits: Int) -> String {
        if count == 0 { return "Nothing ticked" }
        switch edits {
        case 0: return "Use \(count) ticked"
        case 1: return "Replace my edit and use \(count)"
        default: return "Replace my edits and use \(count)"
        }
    }

    public static func useFrom(_ source: String, _ label: String) -> String {
        "Use the \(label) from \(source)"
    }

    public static func found(_ title: String, in source: String) -> String {
        "\(source) found “\(title)”."
    }

    public static func noMatch(in source: String) -> String {
        "\(source) has no match for this book."
    }

    public static func upToDate(with source: String) -> String {
        "Already up to date: \(source) has nothing different."
    }

    public static func looking(in source: String) -> String {
        "Looking in \(source)…"
    }

    public static let emailWhy = "Optional. Book details and covers come from Open Library, a free public library "
        + "service run by the Internet Archive. If you add an email, it's sent along with your book searches and "
        + "cover downloads so they can contact you if there's ever a problem. It goes nowhere else. Leave it "
        + "blank to send nothing."
}

public struct BookWords: Sendable {
    public static let everySource: [BookSource] = [
        .openLibrary, .inventaire, .addedByHand, .libraryOfCongress, .germanNationalLibrary,
        .frenchNationalLibrary, .crossref, .hathiTrust,
    ]
    public static let everyField: [BookField] = [
        .title, .subtitle, .author, .publisher, .publishedDate, .pageCount, .isbn, .description, .cover,
    ]
    public static let empty = BookWords(sources: [], names: [:], pills: [:], markers: [:], labels: [:])

    public let sources: [SourceInfo]
    private let names: [BookSource: String]
    private let pills: [BookSource: String]
    private let markers: [BookSource: SourceMarker]
    private let labels: [BookField: String]

    public init(
        sources: [SourceInfo], names: [BookSource: String], pills: [BookSource: String],
        markers: [BookSource: SourceMarker], labels: [BookField: String]
    ) {
        self.sources = sources
        self.names = names
        self.pills = pills
        self.markers = markers
        self.labels = labels
    }

    public static func fromCore() -> BookWords {
        BookWords(
            sources: bookSources(),
            names: Dictionary(uniqueKeysWithValues: everySource.map { ($0, bookSourceName(source: $0)) }),
            pills: Dictionary(uniqueKeysWithValues: everySource.map { ($0, bookSourcePill(source: $0)) }),
            markers: Dictionary(uniqueKeysWithValues: everySource.map { ($0, bookSourceMarker(source: $0)) }),
            labels: Dictionary(uniqueKeysWithValues: everyField.map { ($0, bookFieldLabel(field: $0)) }))
    }

    public func name(_ source: BookSource) -> String { names[source] ?? "" }
    public func pill(_ source: BookSource) -> String { pills[source] ?? "" }
    public func marker(_ source: BookSource) -> SourceMarker { markers[source] ?? .hidden }
    public func label(_ field: BookField) -> String { labels[field] ?? "" }

    public func fieldName(_ field: BookField) -> String {
        field == .description ? "About" : Wording.capitalized(label(field))
    }

    public func formLabel(_ field: BookField, edited: Bool) -> String {
        let name = field == .description ? "About this book" : fieldName(field)
        return edited ? "\(name) · edited" : name
    }

    public func spokenNames(_ list: [BookSource]) -> [String] {
        list.map { name($0) }
    }

    public var usual: [BookSource] { sources.filter(\.usual).map(\.source) }
    public var backups: [BookSource] { sources.filter { !$0.usual }.map(\.source) }

    public func inOrder(_ picked: Set<BookSource>) -> [BookSource] {
        sources.map(\.source).filter { picked.contains($0) }
    }
}

public struct SearchPicture: Equatable, Sendable {
    public let search: BookSearch

    public init(_ search: BookSearch) {
        self.search = search
    }

    public var asked: [BookSource] { search.sources.map(\.source) }
    public var failed: [BookSource] { states(where: Self.isUnavailable) }
    public var emptyHanded: [BookSource] { states(where: { $0 == .nothingFound }) }
    public var answered: [BookSource] { states(where: Self.isFound) }
    public var nothingFound: Bool { search.finished && search.results.isEmpty }

    public func backupsLeft(_ words: BookWords) -> [BookSource] {
        words.backups.filter { !asked.contains($0) }
    }

    public func headline(_ words: BookWords) -> String {
        Wording.nothingFound(in: words.spokenNames(emptyHanded))
    }

    public func failureNote(_ words: BookWords) -> String? {
        guard !failed.isEmpty else { return nil }
        return Wording.didntAnswer(words.spokenNames(failed), answered: words.spokenNames(answered))
    }

    private func states(where test: (SourceState) -> Bool) -> [BookSource] {
        search.sources.filter { test($0.state) }.map(\.source)
    }

    private static func isUnavailable(_ state: SourceState) -> Bool {
        if case .unavailable = state { return true }
        return false
    }

    private static func isFound(_ state: SourceState) -> Bool {
        if case .found = state { return true }
        return false
    }
}

public struct BookForm: Equatable, Sendable {
    public var title = ""
    public var subtitle = ""
    public var author = ""
    public var publisher = ""
    public var year = ""
    public var pages = ""
    public var isbn = ""
    public var about = ""

    public init() {}

    public init(book: BookInfo) {
        title = book.title
        subtitle = book.subtitle ?? ""
        author = book.author ?? ""
        publisher = book.publisher ?? ""
        year = book.publishedDate ?? ""
        pages = book.pageCount.map { String($0) } ?? ""
        isbn = book.isbn ?? ""
        about = book.description ?? ""
    }

    public init(query: String, by: SearchBy) {
        let text = query.trimmingCharacters(in: .whitespacesAndNewlines)
        switch by {
        case .anything, .title: title = text
        case .author: author = text
        case .isbn: isbn = text
        }
    }

    public var hasTitle: Bool { Self.filled(title) != nil }

    public func edit(cover: CoverChange) -> BookEdit {
        BookEdit(
            title: title, subtitle: Self.filled(subtitle), author: Self.filled(author),
            publisher: Self.filled(publisher), publishedDate: Self.filled(year), pageCount: Self.pageCount(pages),
            isbn: Self.filled(isbn), description: Self.filled(about), cover: cover)
    }

    static func filled(_ text: String) -> String? {
        text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? nil : text
    }

    static func pageCount(_ text: String) -> Int64? {
        let digits = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !digits.isEmpty else { return nil }
        return Int64(digits) ?? 0
    }
}

public struct UpdateTicks: Equatable, Sendable {
    public let rows: [FieldComparison]
    public private(set) var ticked: Set<BookField>

    public init(_ comparison: BookComparison) {
        rows = comparison.fields.filter { $0.offered || ($0.same && !($0.current ?? "").isEmpty) }
        ticked = Set(comparison.fields.filter { $0.offered && $0.ticked }.map(\.field))
    }

    public func isTicked(_ field: BookField) -> Bool {
        ticked.contains(field)
    }

    public mutating func set(_ field: BookField, on: Bool) {
        guard rows.contains(where: { $0.field == field && $0.offered }) else { return }
        if on {
            ticked.insert(field)
        } else {
            ticked.remove(field)
        }
    }

    public var fields: [BookField] {
        rows.map(\.field).filter { ticked.contains($0) }
    }

    public var replacedEdits: [BookField] {
        rows.filter { $0.editedByYou && ticked.contains($0.field) }.map(\.field)
    }

    public func warning(_ words: BookWords) -> String? {
        Wording.replacesEdits(replacedEdits.map { words.fieldName($0) })
    }

    public var buttonTitle: String {
        Wording.useTicked(ticked.count, replacing: replacedEdits.count)
    }
}

public struct RGB: Equatable, Sendable {
    public var red, green, blue: Double

    public init(red: Double, green: Double, blue: Double) {
        self.red = red
        self.green = green
        self.blue = blue
    }

    public init?(hex: String) {
        var digits = Substring(hex.trimmingCharacters(in: .whitespaces))
        if digits.hasPrefix("#") { digits = digits.dropFirst() }
        guard digits.count == 6, digits.allSatisfy(\.isHexDigit), let value = UInt32(digits, radix: 16) else {
            return nil
        }
        red = Double((value >> 16) & 0xff) / 255
        green = Double((value >> 8) & 0xff) / 255
        blue = Double(value & 0xff) / 255
    }

    public var hex: String {
        func byte(_ c: Double) -> String {
            let hex = String(Int((min(max(c, 0), 1) * 255).rounded()), radix: 16)
            return hex.count == 1 ? "0" + hex : hex
        }
        return "#" + byte(red) + byte(green) + byte(blue)
    }
}

public enum MenuShortcuts {
    public static let reading = "Reading"
    public static let finished = "Finished"
    public static let eventually = "Eventually"
    public static let addBook = "Add a book"
    public static let search = "Search your shelves"
    public static let settings = "Settings"
    public static let write = "Write or edit your summary"
    public static let read = "Read your summary"
    public static let fullScreen = "Full screen"
    public static let manual = "User manual"
    public static let save = "Save now (it also saves as you type)"
    public static let bold = "Bold"
    public static let italic = "Italic"
    public static let link = "Link"
    public static let focusMode = "Focus mode"

    public static let all = [
        reading, finished, eventually, addBook, search, settings, write, read, fullScreen, manual,
        save, bold, italic, link, focusMode,
    ]

    public static func table(_ groups: [ShortcutGroup]) -> [String: KeyCombo] {
        var table: [String: KeyCombo] = [:]
        for item in groups.flatMap(\.items) {
            if case let .keys(combo) = item.accel { table[item.title] = combo }
        }
        return table
    }

    public static func title(for shelf: Shelf) -> String {
        switch shelf {
        case .reading: reading
        case .finished: finished
        case .eventually: eventually
        }
    }
}
