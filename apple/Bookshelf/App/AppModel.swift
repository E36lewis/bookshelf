import AppKit
import SwiftUI
import os
import BookshelfKit

@MainActor
@Observable
final class AppModel {
    enum Phase: Equatable {
        case opening
        case failed(String)
        case welcome
        case ready
    }

    enum Page: Equatable {
        case profiles
        case shelves
        case book
        case reader
        case writer
    }

    struct Problem: Identifiable {
        let id = UUID()
        var title: String
        var message: String
    }

    enum BookSheet: Identifiable {
        case editDetails
        case update
        case history

        var id: Self { self }
    }

    struct PickedBook: Identifiable {
        var id: String { book.id }
        var book: BookInfo
        var existingEntryID: String?
    }

    // MARK: State

    private(set) var phase: Phase = .opening
    private(set) var profiles: [Profile] = []
    private(set) var profile: Profile?
    private(set) var settings: ProfileSettings?
    private(set) var palettes: AccentPalettes?
    private(set) var accentChoices: [Accent] = []
    private(set) var layout: PageLayout?
    private(set) var keys: [String: KeyCombo] = [:]
    private(set) var words = BookWords.empty

    private(set) var shelf: Shelf = .reading
    private(set) var shelves: [Shelf: ShelfView] = [:]
    private(set) var shelfSections: [Shelf: [ShelfSection]] = [:]
    private(set) var isSearchOpen = false
    private(set) var searchFocusRequest = 0
    var searchText = ""
    private(set) var searchResults: [ShelfSection]?

    private(set) var selectedEntryID: String?
    @ObservationIgnored private(set) var returningTo: String?
    private(set) var entry: EntryDetail?
    private(set) var summaryBlocks: [Block] = []
    private(set) var summaryPrompts = ""
    private(set) var edited = EditedWords.unedited
    private(set) var page: Page = .shelves
    private(set) var writer: WritingSession?
    var focusMode = false
    let writingPreferences = WritingPreferences()
    private(set) var lastRemoval: Removal?

    var problem: Problem?
    var isAddingBook = false
    var bookSheet: BookSheet?
    var focusNewProfile = false

    let options = LaunchOptions.current
    @ObservationIgnored weak var undoManager: UndoManager?
    @ObservationIgnored weak var mainWindow: NSWindow?
    @ObservationIgnored weak var editor: WritingTextView?
    @ObservationIgnored private var leavingWriter = false
    @ObservationIgnored private var openingWriter = false
    @ObservationIgnored private(set) var worker: JournalWorker?
    @ObservationIgnored private var backups: Task<Void, Never>?
    @ObservationIgnored var settingsWrites = SerialTasks()
    @ObservationIgnored private var entryWrites = SerialTasks()
    @ObservationIgnored private var shelvesStamp: (token: UInt64, day: String)?
    let backupFolder = BackupFolderAccess()

    private static let lastProfileKey = "lastProfileID"
    private let log = os.Logger(subsystem: "io.github.e36lewis.Bookshelf", category: "app")

    // MARK: Opening

    func start() async {
        guard phase == .opening, worker == nil else { return }
        CoreLog.start(subsystem: Bundle.main.bundleIdentifier ?? "io.github.e36lewis.Bookshelf.Preview")
        let options = self.options
        do {
            let worker = try await Task.detached(priority: .userInitiated) { try options.openJournal() }.value
            self.worker = worker
            keys = await JournalWorker.macShortcuts()
            accentChoices = await JournalWorker.accentChoices()
            words = await JournalWorker.bookWords()
            if options.journal == .demo {
                let avery = try await DemoJournal.seed(worker, theme: options.appearance ?? .system)
                UserDefaults.standard.set(avery.id, forKey: Self.lastProfileKey)
            }
            try await loadProfiles()
            startBackups()
        } catch {
            phase = .failed(Self.message(for: error))
        }
    }

    private func loadProfiles(preferring preferred: String? = nil) async throws {
        guard let worker else { return }
        profiles = try await worker.profiles()
        let wanted = preferred ?? UserDefaults.standard.string(forKey: Self.lastProfileKey)
        if let next = profiles.first(where: { $0.id == wanted }) ?? profiles.first {
            await openProfile(next)
        } else {
            profile = nil
            settings = nil
            shelves = [:]
            shelfSections = [:]
            clearSelection()
            phase = .welcome
        }
    }

    func openProfile(_ profile: Profile) async {
        guard let worker else { return }
        do {
            let settings = try await worker.settings(for: profile.id)
            self.profile = profile
            UserDefaults.standard.set(profile.id, forKey: Self.lastProfileKey)
            await apply(settings)
            shelf = settings.startShelf
            closeSearch()
            clearSelection()
            page = .shelves
            undoManager?.removeAllActions()
            shelvesStamp = nil
            try await reloadShelves()
            phase = .ready
        } catch {
            show(error, title: "Couldn't open \(profile.name)’s shelves")
        }
    }

    func switchTo(_ profile: Profile) {
        guard profile.id != self.profile?.id else {
            if phase == .ready { page = .shelves }
            return
        }
        Task {
            guard await leavePage() else { return }
            await openProfile(profile)
        }
    }

    func showProfiles() {
        Task {
            guard await leavePage() else { return }
            closeSearch()
            page = .profiles
        }
    }

    func newProfile() {
        Task {
            guard await leavePage() else { return }
            if phase == .ready {
                closeSearch()
                page = .profiles
            }
            focusNewProfile = true
        }
    }

    func createProfile(name: String, email: String) async throws {
        guard let worker else { return }
        let made = try await worker.createProfile(named: name, email: email)
        await leavePage()
        profiles = try await worker.profiles()
        await openProfile(made)
    }

    private static func message(for error: Error) -> String {
        (error as? CoreError)?.userMessage ?? "Something went wrong."
    }

    func show(_ error: Error, title: String) {
        log.error("\(title, privacy: .public): \(Self.message(for: error), privacy: .public)")
        problem = Problem(title: title, message: Self.message(for: error))
    }

    // MARK: Settings

    var calendar: Calendar {
        var calendar = Calendar.current
        calendar.firstWeekday = settings?.weekStart == .monday ? 2 : 1
        return calendar
    }

    func accent(for scheme: ColorScheme) -> Color {
        guard let palettes else { return .accentColor }
        return Color(hex: scheme == .dark ? palettes.dark.bg : palettes.light.bg) ?? .accentColor
    }

    func accentText(for scheme: ColorScheme) -> Color {
        guard let palettes else { return .accentColor }
        return Color(hex: scheme == .dark ? palettes.dark.text : palettes.light.text) ?? .accentColor
    }

    func journalAccent(for scheme: ColorScheme) -> JournalAccent {
        guard let palettes else { return .standard }
        let palette = scheme == .dark ? palettes.dark : palettes.light
        return JournalAccent(base: palette.bg, onFill: palette.fg, text: palette.text)
    }

    var headingFont: HeadingFont { settings?.headingFont ?? .serif }

    private func apply(_ settings: ProfileSettings) async {
        let accentChanged = settings.accent != self.settings?.accent || palettes == nil
        self.settings = settings
        if accentChanged {
            palettes = await JournalWorker.palettes(for: settings.accent)
        }
        layout = await JournalWorker.pageLayout(for: settings)
        Appearance.apply(settings.theme, override: options.appearance)
    }

    func updateSettings(_ change: (inout ProfileSettings) -> Void) {
        guard let worker, let current = settings else { return }
        var changed = current
        change(&changed)
        guard changed != current else { return }
        let datesChanged = changed.dateFormat != current.dateFormat
        let new = changed
        Task { await apply(new) }
        settingsWrites.enqueue { [weak self] in
            do {
                try await worker.updateSettings(new)
                if datesChanged {
                    try await self?.reloadShelves()
                    if let id = self?.selectedEntryID { await self?.loadEntry(id) }
                }
            } catch {
                self?.show(error, title: "Couldn't save that setting")
                if let self, self.settings == new { await self.apply(current) }
            }
        }
    }

    func rename(to name: String) async throws {
        guard let worker, let profile else { return }
        let renamed = try await worker.renameProfile(profile.id, to: name)
        self.profile = renamed
        profiles = try await worker.profiles()
    }

    func setEmail(_ email: String) async throws {
        guard let worker, let profile else { return }
        let checked = try await JournalWorker.checkedEmail(email)
        let updated = try await worker.setProfileEmail(profile.id, to: checked)
        self.profile = updated
        profiles = try await worker.profiles()
    }

    func deleteProfile() async {
        guard let worker, let profile else { return }
        do {
            guard await leavePage() else { return }
            try await worker.deleteProfile(profile.id)
            UserDefaults.standard.removeObject(forKey: Self.lastProfileKey)
            try await loadProfiles()
            announce("Deleted \(profile.name)")
        } catch {
            show(error, title: "Couldn't delete \(profile.name)")
        }
    }

    // MARK: Shelves and search

    func reloadShelves() async throws {
        guard let worker, let profile else { return }
        let today = Date()
        var views: [Shelf: ShelfView] = [:]
        for shelf in Shelf.inOrder {
            views[shelf] = try await worker.shelf(shelf, for: profile.id, on: today)
        }
        guard profile.id == self.profile?.id else { return }
        shelves = views
        shelfSections = views.mapValues { ShelfLayout.sections($0.rows) }
        let token = try await worker.changeToken()
        shelvesStamp = (token, JournalDate.string(from: today))
        await runSearch()
    }

    func refreshIfChanged() async {
        guard let worker, phase == .ready, let stamp = shelvesStamp else { return }
        do {
            let token = try await worker.changeToken()
            guard token != stamp.token || JournalDate.string(from: Date()) != stamp.day else { return }
            try await reloadShelves()
        } catch {
            log.error("refresh failed: \(Self.message(for: error), privacy: .public)")
        }
    }

    func show(_ shelf: Shelf) {
        self.shelf = shelf
        guard page != .shelves else { return }
        Task { await leaveToShelves() }
    }

    @discardableResult
    func leaveToShelves() async -> Bool {
        guard await leavePage() else { return false }
        page = .shelves
        return true
    }

    func runSearch() async {
        let query = searchText
        let found = await JournalWorker.search(shelves, for: query)
        guard query == searchText else { return }
        searchResults = found
    }

    var visibleSections: [ShelfSection] {
        guard let searchResults else { return shelfSections[shelf] ?? [] }
        return searchResults
            .filter { $0.title == shelf.title }
            .map { ShelfSection(id: $0.id, title: nil, detail: nil, entries: $0.entries) }
    }

    var isSearching: Bool { searchResults != nil }

    func focusSearch() {
        Task {
            if page != .shelves {
                guard await leaveToShelves() else { return }
            }
            isSearchOpen = true
            searchFocusRequest &+= 1
        }
    }

    func toggleSearch() {
        if isSearchOpen {
            closeSearch()
        } else {
            focusSearch()
        }
    }

    func closeSearch() {
        isSearchOpen = false
        searchText = ""
        searchResults = nil
    }

    // MARK: The book's page

    func openBook(_ id: String) {
        lastRemoval = nil
        if selectedEntryID != id {
            selectedEntryID = id
            entry = nil
            summaryBlocks = []
            edited = .unedited
            bookSheet = nil
        }
        page = .book
        Task { await loadEntry(id) }
    }

    private func clearSelection() {
        selectedEntryID = nil
        entry = nil
        summaryBlocks = []
        edited = .unedited
        lastRemoval = nil
        bookSheet = nil
    }

    func loadEntry(_ id: String) async {
        guard let worker, let profile else { return }
        do {
            let loaded = try await worker.entry(id)
            let blocks = await JournalWorker.blocks(for: loaded.body)
            let prompts = await JournalWorker.writingPrompts(for: loaded.shelf)
            let words = await JournalWorker.editedWords(
                for: loaded.book, viewer: profile.id, format: settings?.dateFormat ?? .long, calendar: calendar)
            guard selectedEntryID == id else { return }
            entry = loaded
            summaryBlocks = blocks
            summaryPrompts = prompts
            edited = words
        } catch {
            guard selectedEntryID == id else { return }
            show(error, title: "Couldn't open this book")
            if page == .book, selectedEntry == nil { page = .shelves }
        }
    }

    var selectedEntry: EntryDetail? {
        guard let entry, entry.summaryId == selectedEntryID else { return nil }
        return entry
    }

    func setDates(started: Date?, finished: Date?) {
        guard let worker, let entry = selectedEntry else { return }
        let id = entry.summaryId
        let calendar = self.calendar
        entryWrites.enqueue { [weak self] in
            guard let self else { return }
            do {
                let saved = try await worker.setDates(id, started: started, finished: finished, calendar: calendar)
                if self.selectedEntryID == id {
                    self.entry = saved
                    self.summaryPrompts = await JournalWorker.writingPrompts(for: saved.shelf)
                }
                try await self.reloadShelves()
                if self.selectedEntryID == id, saved.shelf != self.shelf {
                    self.shelf = saved.shelf
                    self.announce("Moved to \(saved.shelf.title)")
                }
            } catch {
                self.show(error, title: "Couldn't save the dates")
                await self.loadEntry(id)
            }
        }
    }

    func readAgain() {
        guard let entry = selectedEntry else { return }
        Task { await readAgain(entry.summaryId) }
    }

    func readAgain(_ id: String) async {
        guard let worker else { return }
        do {
            let fresh = try await worker.readAgain(id)
            isAddingBook = false
            try await reloadShelves()
            closeSearch()
            shelf = .reading
            openBook(fresh)
            announce("New reading started today")
        } catch {
            show(error, title: "Couldn't start a new reading")
        }
    }

    // MARK: Remove and Undo

    func removeSelected() {
        guard let entry = selectedEntry else { return }
        Task { await remove(entry.summaryId) }
    }

    func remove(_ id: String) async {
        guard let worker else { return }
        do {
            let removal = try await worker.remove(id)
            if selectedEntryID == id {
                selectedEntryID = nil
                entry = nil
                bookSheet = nil
                if page == .book { page = .shelves }
            }
            lastRemoval = removal
            registerUndo(of: removal)
            try await reloadShelves()
            announce("Removed “\(removal.title)”. Undo with Command-Z.")
        } catch {
            show(error, title: "Couldn't remove it")
        }
    }

    private func registerUndo(of removal: Removal) {
        guard let undoManager else { return }
        undoManager.registerUndo(withTarget: self) { model in
            MainActor.assumeIsolated { model.undo(removal) }
        }
        undoManager.setActionName("Remove “\(removal.title)”")
    }

    private func undo(_ removal: Removal) {
        if let undoManager {
            undoManager.registerUndo(withTarget: self) { model in
                MainActor.assumeIsolated { model.redo(removal) }
            }
            undoManager.setActionName("Remove “\(removal.title)”")
        }
        Task { await restore(removal) }
    }

    private func redo(_ removal: Removal) {
        Task { await remove(removal.summaryId) }
    }

    private func restore(_ removal: Removal) async {
        guard let worker else { return }
        do {
            try await worker.restoreEntry(removal.entry)
            if lastRemoval?.summaryId == removal.summaryId { lastRemoval = nil }
            try await reloadShelves()
            let back = try await worker.entry(removal.summaryId)
            if page == .shelves {
                closeSearch()
                shelf = back.shelf
            }
            announce("Restored “\(removal.title)”")
        } catch {
            show(error, title: "Couldn't undo")
        }
    }

    func undoLastRemoval() {
        undoManager?.undo()
    }

    func dismissRemoval() {
        lastRemoval = nil
    }

    func announce(_ message: String) {
        AccessibilityNotification.Announcement(message).post()
    }

    // MARK: Adding a book

    func pick(_ result: SearchResult) async throws -> PickedBook {
        guard let worker, let profile else { throw CoreError.NotFound(message: "No profile is open.") }
        let book = try await worker.saveSearchResult(result, for: profile.id)
        let existing = try await worker.existingEntry(for: profile.id, book: book.id)
        return PickedBook(book: book, existingEntryID: existing)
    }

    func add(_ book: BookInfo, to shelf: Shelf) async {
        guard let worker, let profile else { return }
        do {
            let id = try await worker.addToShelf(shelf, for: profile.id, book: book.id)
            isAddingBook = false
            closeSearch()
            try await reloadShelves()
            self.shelf = shelf
            openBook(id)
            announce("Added “\(book.title)” to \(shelf.title)")
        } catch {
            show(error, title: "Couldn't add “\(book.title)”")
        }
    }

    func openEntry(_ id: String) async {
        guard let worker else { return }
        do {
            let found = try await worker.entry(id)
            isAddingBook = false
            closeSearch()
            shelf = found.shelf
            openBook(id)
        } catch {
            show(error, title: "Couldn't open your entry")
        }
    }

    // MARK: Reading and writing pages

    var hasOpenSheet: Bool {
        isAddingBook || bookSheet != nil
    }

    var canOpenPages: Bool {
        selectedEntry != nil && page == .book && !hasOpenSheet
    }

    func openReader() {
        guard selectedEntry != nil else { return }
        if page == .writer {
            Task {
                guard await leavePage() else { return }
                page = .reader
            }
        } else {
            page = .reader
        }
    }

    func openWriter() {
        guard let worker, let entry = selectedEntry, page != .writer, !openingWriter else { return }
        openingWriter = true
        Task {
            defer { openingWriter = false }
            let delay = await JournalWorker.autosaveDelay()
            let words = await JournalWorker.words(in: entry.body)
            guard selectedEntryID == entry.summaryId else { return }
            focusMode = settings?.focusDefault ?? false
            writer = WritingSession(
                title: entry.book.title, text: entry.body, words: words, prompts: summaryPrompts, delay: delay,
                store: writingStore(for: entry.summaryId, title: entry.book.title, worker: worker))
            page = .writer
        }
    }

    private func writingStore(for id: String, title: String, worker: JournalWorker) -> WritingSession.Store {
        #if DEBUG
        if options.failSaves {
            let rescueFails = options.failRescue
            return WritingSession.Store(
                save: { _ in throw CoreError.Io(message: "Saving is switched off for this test.") },
                rescue: { body in
                    if rescueFails { throw CoreError.Io(message: "Recovery copies are switched off for this test.") }
                    return try await worker.rescueBody(title: title, body: body)
                })
        }
        #endif
        return WritingSession.Store(
            save: { try await worker.saveBody(id, $0).words },
            rescue: { try await worker.rescueBody(title: title, body: $0) })
    }

    func closePage() {
        Task { await leavePage() }
    }

    func closeBook() {
        guard page == .book else { return }
        bookSheet = nil
        returningTo = selectedEntryID
        page = .shelves
    }

    func returned() {
        returningTo = nil
    }

    @discardableResult
    func leavePage() async -> Bool {
        if let writer {
            guard !leavingWriter else { return false }
            leavingWriter = true
            defer { leavingWriter = false }
            guard await finish(writer, quitting: false) else { return false }
            if self.writer === writer { self.writer = nil }
            if let id = selectedEntryID { await loadEntry(id) }
            try? await reloadShelves()
        }
        if page == .reader || page == .writer { page = .book }
        return true
    }

    func finishWritingBeforeQuit() async -> Bool {
        guard let writer else { return true }
        guard !leavingWriter else { return false }
        leavingWriter = true
        defer { leavingWriter = false }
        guard await finish(writer, quitting: true) else { return false }
        self.writer = nil
        return true
    }

    private func finish(_ writer: WritingSession, quitting: Bool) async -> Bool {
        let outcome = await writer.finish()
        guard outcome != .saved else { return true }
        let choice = await RescueAlert.ask(outcome, title: writer.title, quitting: quitting, in: mainWindow)
        return choice == .closeAnyway
    }

    // MARK: Backups, export, quitting

    private func startBackups() {
        backups?.cancel()
        backups = Task { [weak self] in
            while !Task.isCancelled {
                await self?.backUpNow()
                try? await Task.sleep(for: .seconds(60 * 60))
            }
        }
    }

    func backUpNow() async {
        guard let worker else { return }
        do {
            try await backupFolder.whileAccessing { _ = try await worker.backUpNow() }
        } catch {
            log.error("daily backup failed: \(Self.message(for: error), privacy: .public)")
        }
    }

    func closeJournal() {
        backups?.cancel()
        do {
            try worker?.closeNow()
        } catch {
            log.error("couldn't tidy up the journal on quit: \(Self.message(for: error), privacy: .public)")
        }
    }
}

@MainActor
struct SerialTasks {
    private var last: Task<Void, Never>?

    mutating func enqueue(_ work: @escaping @MainActor () async -> Void) {
        let previous = last
        last = Task {
            await previous?.value
            await work()
        }
    }
}
