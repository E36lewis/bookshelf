import Foundation
@_exported import BookshelfFFI

public actor JournalWorker {
    private let journal: Journal

    public init(directory: URL) throws {
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        journal = try Journal.openAt(dir: directory.path)
    }

    public init(channel: Channel) throws {
        journal = try Journal.openDefault(channel: channel)
    }

    public nonisolated var dataDirectory: URL {
        URL(fileURLWithPath: journal.dataDir(), isDirectory: true)
    }

    public func close() throws {
        try journal.close()
    }

    public nonisolated func closeNow() throws {
        try journal.close()
    }

    public func changeToken() throws -> UInt64 {
        try journal.changeToken()
    }

    // MARK: Profiles

    public func profiles() throws -> [Profile] {
        try journal.profiles()
    }

    public func createProfile(named name: String, email: String? = nil) throws -> Profile {
        try journal.createProfile(name: name, email: email)
    }

    public func renameProfile(_ userId: String, to name: String) throws -> Profile {
        try journal.renameProfile(userId: userId, name: name)
    }

    public func setProfileEmail(_ userId: String, to email: String?) throws -> Profile {
        try journal.setProfileEmail(userId: userId, email: email)
    }

    public func deleteProfile(_ userId: String) throws {
        try journal.deleteProfile(userId: userId)
    }

    // MARK: Settings

    public func settings(for userId: String) throws -> ProfileSettings {
        try journal.settings(userId: userId)
    }

    public func updateSettings(_ settings: ProfileSettings) throws {
        try journal.updateSettings(settings: settings)
    }

    // MARK: Shelves and entries

    public func shelf(
        _ shelf: Shelf, for userId: String, on date: Date = Date(), calendar: Calendar = .current
    ) throws -> ShelfView {
        try journal.shelf(
            userId: userId, shelf: shelf,
            today: JournalDate.string(from: date, calendar: calendar),
            utcOffsetMinutes: JournalDate.utcOffsetMinutes(at: date, calendar: calendar))
    }

    public func entry(_ summaryId: String) throws -> EntryDetail {
        try journal.entry(summaryId: summaryId)
    }

    public func existingEntry(for userId: String, book bookId: String) throws -> String? {
        try journal.existingEntry(userId: userId, bookId: bookId)
    }

    public func addToShelf(_ shelf: Shelf, for userId: String, book bookId: String) throws -> String {
        try journal.addToShelf(userId: userId, bookId: bookId, shelf: shelf)
    }

    public func setDates(_ summaryId: String, started: Date?, finished: Date?, calendar: Calendar = .current) throws -> EntryDetail {
        try journal.setDates(
            summaryId: summaryId,
            started: started.map { JournalDate.string(from: $0, calendar: calendar) },
            finished: finished.map { JournalDate.string(from: $0, calendar: calendar) })
    }

    public func saveBody(_ summaryId: String, _ body: String) throws -> SaveResult {
        try journal.saveBody(summaryId: summaryId, body: body)
    }

    public func rescueBody(title: String, body: String) throws -> URL {
        URL(fileURLWithPath: try journal.rescueBody(title: title, body: body))
    }

    public func readAgain(_ summaryId: String) throws -> String {
        try journal.readAgain(summaryId: summaryId)
    }

    public func removeEntry(_ summaryId: String) throws -> RemovedEntry {
        try journal.removeEntry(summaryId: summaryId)
    }

    public func remove(_ summaryId: String) throws -> Removal {
        let removed = try journal.removeEntry(summaryId: summaryId)
        return Removal(entry: removed, summaryId: removed.summaryId(), title: removed.title())
    }

    public func restoreEntry(_ removed: RemovedEntry) throws {
        try journal.restoreEntry(removed: removed)
    }

    // MARK: Books and their details

    public func book(_ bookId: String) throws -> BookInfo {
        try journal.book(bookId: bookId)
    }

    public func addBook(_ edit: BookEdit, for userId: String) throws -> BookInfo {
        try journal.addBook(userId: userId, edit: edit)
    }

    public func editBook(_ bookId: String, _ edit: BookEdit, for userId: String) throws -> BookInfo {
        try journal.editBook(userId: userId, bookId: bookId, edit: edit)
    }

    public func searchSources(for userId: String) throws -> [BookSource] {
        try journal.searchSources(userId: userId)
    }

    public func setSearchSources(_ sources: [BookSource], for userId: String) throws {
        try journal.setSearchSources(userId: userId, sources: sources)
    }

    // MARK: Book sources (beside the queue)

    public nonisolated func startSearch(
        _ query: String, by: SearchBy, sources: [BookSource], for userId: String
    ) async throws -> SearchHandle {
        let journal = journal
        return try await Self.inBackground {
            try journal.startSearch(userId: userId, query: query, by: by, sources: sources)
        }
    }

    public static func nextUpdate(of handle: SearchHandle) async -> BookSearch? {
        await withTaskCancellationHandler {
            await withCheckedContinuation { (continuation: CheckedContinuation<BookSearch?, Never>) in
                DispatchQueue.global(qos: .userInitiated).async {
                    continuation.resume(returning: handle.nextUpdate())
                }
            }
        } onCancel: {
            DispatchQueue.global(qos: .userInitiated).async { handle.cancel() }
        }
    }

    public nonisolated func searchThumbnail(_ url: String, for userId: String) async throws -> Data? {
        let journal = journal
        return try await Self.inBackground { try journal.searchThumbnail(userId: userId, url: url) }
    }

    public nonisolated func saveSearchResult(_ result: SearchResult, for userId: String) async throws -> BookInfo {
        let journal = journal
        return try await Self.inBackground { try journal.saveSearchResult(userId: userId, result: result) }
    }

    public nonisolated func findSourceMatch(
        _ source: BookSource, book bookId: String, for userId: String
    ) async throws -> SourceUpdate? {
        let journal = journal
        return try await Self.inBackground {
            try journal.findSourceMatch(userId: userId, bookId: bookId, source: source)
                .map { SourceUpdate(comparison: $0.comparison(), match: $0) }
        }
    }

    public nonisolated func applySourceMatch(
        _ update: SourceUpdate, fields: [BookField], for userId: String
    ) async throws -> BookInfo {
        guard let match = update.match else {
            throw CoreError.Invalid(message: "There's no match to take details from.")
        }
        let journal = journal
        return try await Self.inBackground {
            try journal.applySourceMatch(userId: userId, matched: match, fields: fields)
        }
    }

    public nonisolated func history(
        of bookId: String, for userId: String, format: DateFormat, on date: Date = Date(),
        calendar: Calendar = .current
    ) async throws -> [HistoryLine] {
        let journal = journal
        let offset = JournalDate.utcOffsetMinutes(at: date, calendar: calendar)
        return try await Self.inBackground {
            try journal.bookHistory(userId: userId, bookId: bookId, dateFormat: format, utcOffsetMinutes: offset)
        }
    }

    // MARK: Backups and export (beside the queue)

    public nonisolated func backupStatus() async throws -> BackupStatus {
        let journal = journal
        return try await Self.inBackground { try journal.backupStatus() }
    }

    public nonisolated func setBackupFolder(_ folder: URL?) async throws {
        let journal = journal
        try await Self.inBackground { try journal.setBackupFolder(folder: folder?.path) }
    }

    @discardableResult
    public nonisolated func backUpNow() async throws -> URL? {
        let journal = journal
        return try await Self.inBackground { try journal.backUpNow().map { URL(fileURLWithPath: $0) } }
    }

    public nonisolated func exportMarkdown(for userId: String, into folder: URL) async throws -> ExportResult {
        let journal = journal
        return try await Self.inBackground { try journal.exportMarkdown(userId: userId, parentDir: folder.path) }
    }

    private static func inBackground<T: Sendable>(
        _ work: @escaping @Sendable () throws -> T
    ) async throws -> T {
        try await withCheckedThrowingContinuation { continuation in
            DispatchQueue.global(qos: .userInitiated).async {
                continuation.resume(with: Result { try work() })
            }
        }
    }
}

extension Profile: Identifiable {}

public struct SourceUpdate: Sendable {
    public let comparison: BookComparison
    public let match: SourceMatch?

    public init(comparison: BookComparison, match: SourceMatch?) {
        self.comparison = comparison
        self.match = match
    }
}

public struct Removal: Sendable {
    public let entry: RemovedEntry
    public let summaryId: String
    public let title: String
}
