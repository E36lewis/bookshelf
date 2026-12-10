import Foundation
import BookshelfFFI

extension JournalWorker {
    public static func blocks(for markdown: String) async -> [Block] {
        renderMarkdown(text: markdown)
    }

    public static func userManual() async -> Manual {
        manualFor(platform: .mac)
    }

    public static func macShortcuts() async -> [String: KeyCombo] {
        MenuShortcuts.table(shortcuts(platform: .mac))
    }

    public static func accentChoices() async -> [Accent] {
        accents()
    }

    public static func palettes(for hex: String) async -> AccentPalettes {
        AccentPalettes(light: accentColors(hex: hex, dark: false), dark: accentColors(hex: hex, dark: true))
    }

    public static func pageLayout(for settings: ProfileSettings) async -> PageLayout {
        writerLayout(settings: settings)
    }

    public static func writingPrompts(for shelf: Shelf) async -> String {
        prompts(shelf: shelf)
    }

    public static func autosaveDelay() async -> Duration {
        .milliseconds(Int(autosaveMs()))
    }

    public static func words(in text: String) async -> UInt32 {
        wordCount(text: text)
    }

    public static func checkedEmail(_ email: String) async throws -> String? {
        try validateEmail(email: email)
    }

    public static func search(_ shelves: [Shelf: ShelfView], for query: String) async -> [ShelfSection]? {
        let terms = queryTerms(query: query)
        guard !terms.isEmpty else { return nil }
        return ShelfLayout.search(shelves, terms: terms)
    }

    public static func displayed(_ path: String, home: String?) async -> String {
        displayPath(path: path, home: home)
    }

    public static func bookWords() async -> BookWords {
        BookWords.fromCore()
    }

    public static func editNote(for book: BookInfo, format: DateFormat, calendar: Calendar = .current) async -> String {
        guard book.isEdited, let at = book.editedAtMs else { return "" }
        let offset = JournalDate.utcOffsetMinutes(at: Date(unixMilliseconds: at), calendar: calendar)
        let line = try? BookshelfFFI.editedLine(
            fields: book.editedFields, editedAtMs: at, dateFormat: format, utcOffsetMinutes: offset)
        return line ?? ""
    }
}

public struct AccentPalettes: Equatable, Sendable {
    public var light: AccentPalette
    public var dark: AccentPalette

    public init(light: AccentPalette, dark: AccentPalette) {
        self.light = light
        self.dark = dark
    }
}
