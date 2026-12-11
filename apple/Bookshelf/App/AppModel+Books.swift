import Foundation
import BookshelfKit

extension AppModel {
    func searchSources() async -> [BookSource] {
        guard let worker, let profile else { return words.usual }
        return (try? await worker.searchSources(for: profile.id)) ?? words.usual
    }

    func setSearchSources(_ sources: [BookSource]) {
        guard let worker, let profile, !sources.isEmpty else { return }
        let id = profile.id
        settingsWrites.enqueue { [weak self] in
            do {
                try await worker.setSearchSources(sources, for: id)
            } catch {
                self?.show(error, title: "Couldn't save the sources to search")
            }
        }
    }

    func searchBooks(
        _ query: String, by: SearchBy, sources: [BookSource], onUpdate: (BookSearch) -> Void
    ) async throws {
        guard let worker, let profile else { return }
        if options.journal == .demo {
            onUpdate(await DemoJournal.search(query, by: by, sources: sources))
            return
        }
        let handle = try await worker.startSearch(query, by: by, sources: sources, for: profile.id)
        while let update = await JournalWorker.nextUpdate(of: handle) {
            onUpdate(update)
        }
    }

    func searchThumbnail(_ url: String) async -> Data? {
        if options.journal == .demo { return DemoJournal.searchCover(url) }
        guard let worker, let profile else { return nil }
        return try? await worker.searchThumbnail(url, for: profile.id)
    }

    func addByHand(_ edit: BookEdit) async throws -> PickedBook {
        guard let worker, let profile else { throw CoreError.NotFound(message: "No profile is open.") }
        let book = try await worker.addBook(edit, for: profile.id)
        return PickedBook(book: book, existingEntryID: nil)
    }

    func saveDetails(_ edit: BookEdit, of book: BookInfo) async throws {
        guard let worker, let profile else { return }
        let saved = try await worker.editBook(book.id, edit, for: profile.id)
        await bookChanged(announcing: "Saved your changes to “\(saved.title)”")
    }

    func findUpdate(for book: BookInfo, from source: BookSource) async throws -> SourceUpdate? {
        guard let worker, let profile else { return nil }
        if options.journal == .demo {
            let comparison = DemoJournal.comparison(
                for: book, from: source, named: words.name(source), viewer: profile.id)
            return SourceUpdate(comparison: comparison, match: nil)
        }
        return try await worker.findSourceMatch(source, book: book.id, for: profile.id)
    }

    func applyUpdate(_ update: SourceUpdate, fields: [BookField], to book: BookInfo) async throws {
        guard let worker, let profile else { return }
        let saved: BookInfo
        if options.journal == .demo {
            let edit = DemoJournal.applying(update.comparison, fields: fields, to: book)
            saved = try await worker.editBook(book.id, edit, for: profile.id)
        } else {
            saved = try await worker.applySourceMatch(update, fields: fields, for: profile.id)
        }
        await bookChanged(announcing: "Updated “\(saved.title)” from \(words.name(update.comparison.source))")
    }

    func history(of book: BookInfo) async throws -> [HistoryLine] {
        guard let worker, let profile else { return [] }
        return try await worker.history(
            of: book.id, for: profile.id, format: settings?.dateFormat ?? .long, calendar: calendar)
    }

    private func bookChanged(announcing message: String) async {
        if let id = selectedEntryID { await loadEntry(id) }
        do {
            try await reloadShelves()
        } catch {
            show(error, title: "Couldn't refresh your shelves")
        }
        announce(message)
    }
}
