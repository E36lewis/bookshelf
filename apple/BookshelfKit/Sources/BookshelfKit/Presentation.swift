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

    public static let emailWhy = "Optional. Book details and covers come from Open Library, a free public library "
        + "service run by the Internet Archive. If you add an email, it's sent along with your book searches and "
        + "cover downloads so they can contact you if there's ever a problem. It goes nowhere else. Leave it "
        + "blank to send nothing."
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
