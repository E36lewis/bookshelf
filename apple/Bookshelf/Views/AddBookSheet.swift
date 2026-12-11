import SwiftUI
import BookshelfKit

struct AddBookSheet: View {
    private struct SearchKey: Hashable {
        var query: String
        var by: SearchBy
        var sources: [BookSource]
    }

    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss

    @State private var query = ""
    @State private var by = SearchBy.anything
    @State private var chosenSources: Set<BookSource> = []
    @State private var oneOff: [BookSource]?
    @State private var everyTime = false
    @State private var sourcesLoaded = false
    @State private var savedSources: [BookSource] = []
    @State private var advancedOpen = false
    @State private var search: BookSearch?
    @State private var failure: String?
    @State private var saving: String?
    @State private var pickedBook: AppModel.PickedBook?
    @State private var askingShelf = false
    @State private var askingAgain = false
    @State private var addingByHand = false
    @State private var handForm = BookForm()
    @State private var handCover = CoverChange.keep
    @State private var handProblem: String?
    @State private var handSaving = false
    @FocusState private var fieldFocused: Bool

    private var trimmed: String { query.trimmingCharacters(in: .whitespacesAndNewlines) }
    private var currentSources: [BookSource] { oneOff ?? model.words.inOrder(chosenSources) }
    private var key: SearchKey { SearchKey(query: trimmed, by: by, sources: currentSources) }
    private var searching: Bool { search.map { !$0.finished } ?? false }

    var body: some View {
        Group {
            if addingByHand {
                handPage
            } else {
                searchPage
            }
        }
        .frame(width: 640, height: 600)
        .background(Palette.paper)
        .task { await loadSources() }
        .task(id: key) { await run(key) }
        .onChange(of: trimmed) { _, _ in oneOff = nil }
        .onChange(of: by) { _, _ in oneOff = nil }
        .onChange(of: chosenSources) { _, _ in
            oneOff = nil
            if everyTime { saveEveryTime(true) }
        }
        .onChange(of: everyTime) { _, on in saveEveryTime(on) }
        .confirmationDialog(
            "You've logged this book before", isPresented: $askingAgain, titleVisibility: .visible,
            presenting: pickedBook
        ) { picked in
            Button("Open My Entry") {
                if let id = picked.existingEntryID { Task { await model.openEntry(id) } }
            }
            Button("Read It Again") {
                if let id = picked.existingEntryID { Task { await model.readAgain(id) } }
            }
            Button("Cancel", role: .cancel) {}
        } message: { picked in
            Text("Open your entry for “\(picked.book.title)”, or start a new one for this reading?")
        }
        .confirmationDialog(
            "Add “\(pickedBook?.book.title ?? "")”", isPresented: $askingShelf, titleVisibility: .visible,
            presenting: pickedBook
        ) { picked in
            ForEach([Shelf.eventually, .reading, .finished], id: \.self) { shelf in
                Button(shelf.addTitle) { Task { await model.add(picked.book, to: shelf) } }
            }
            Button("Cancel", role: .cancel) {}
        } message: { _ in
            Text("Which shelf does it go on? You can change the dates afterwards.")
        }
    }

    // MARK: Search

    private var searchPage: some View {
        VStack(spacing: 0) {
            HStack(spacing: 10) {
                HStack(spacing: 10) {
                    Image(systemName: "magnifyingglass")
                        .foregroundStyle(Color.quietText)
                        .accessibilityHidden(true)
                    TextField("Search for a book", text: $query, prompt: Text(Wording.searchPrompt(by)))
                        .focused($fieldFocused)
                        .accessibilityIdentifier("addBook.query")
                    if searching {
                        ProgressView()
                            .controlSize(.small)
                            .accessibilityLabel("Searching")
                    }
                }
                .fieldChrome(focused: fieldFocused)
                Button {
                    advancedOpen.toggle()
                } label: {
                    Label("Advanced", systemImage: "line.3.horizontal.decrease")
                }
                .buttonStyle(PillButtonStyle(kind: advancedOpen ? .selected : .plain))
                .help("Pick what to search by, and which sources to ask")
                .accessibilityAddTraits(advancedOpen ? .isSelected : [])
                .accessibilityIdentifier("addBook.advanced")
            }
            .padding(16)
            Divider()
            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    if advancedOpen {
                        advancedPanel
                    }
                    if let search, !search.sources.isEmpty, !trimmed.isEmpty {
                        SourceStatusRow(search: search)
                    }
                    content
                }
                .padding(16)
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            Divider()
            HStack {
                Button {
                    startByHand()
                } label: {
                    Label("Add by Hand…", systemImage: "square.and.pencil")
                }
                .buttonStyle(PillButtonStyle())
                .help("Type in the book's details yourself")
                .accessibilityIdentifier("addBook.byHand")
                Spacer()
                Button("Cancel", role: .cancel) { dismiss() }
                    .buttonStyle(PillButtonStyle())
                    .keyboardShortcut(.cancelAction)
            }
            .padding(12)
        }
        .onAppear { fieldFocused = true }
    }

    @ViewBuilder
    private var content: some View {
        if let failure {
            SheetMessage(title: "Search Failed", systemImage: "wifi.exclamationmark",
                         text: failure + "\nBook search needs an internet connection.")
        } else if trimmed.isEmpty {
            SheetMessage(title: "Find a Book", systemImage: "books.vertical",
                         text: "Type a title, an author, or an ISBN. Results appear as you type.")
        } else if currentSources.isEmpty {
            SheetMessage(title: "Pick a Source", systemImage: "checklist",
                         text: "Pick at least one source to search.")
        } else if let search {
            let picture = SearchPicture(search)
            if !search.results.isEmpty {
                if let note = picture.failureNote(model.words) {
                    SearchNote(text: note, backups: backupsToo(picture))
                }
                results(search.results)
            } else if picture.nothingFound {
                BackupsPanel(
                    headline: picture.headline(model.words), backups: picture.backupsLeft(model.words),
                    search: { oneOff = $0 }, byHand: startByHand)
                if let note = picture.failureNote(model.words) {
                    SearchNote(text: note, backups: nil)
                }
            }
        }
    }

    private func backupsToo(_ picture: SearchPicture) -> (() -> Void)? {
        let left = picture.backupsLeft(model.words)
        guard !left.isEmpty else { return nil }
        let wanted = model.words.inOrder(Set(currentSources + left))
        return { oneOff = wanted }
    }

    private func results(_ found: [SearchResult]) -> some View {
        VStack(spacing: 0) {
            ForEach(Array(found.enumerated()), id: \.offset) { index, result in
                if index > 0 {
                    Divider()
                }
                Button {
                    pick(result)
                } label: {
                    ResultRow(result: result, saving: saving == Self.savingKey(result))
                }
                .buttonStyle(.plain)
                .disabled(saving != nil)
                .accessibilityIdentifier("addBook.result.\(result.title)")
            }
        }
        .background(RoundedRectangle(cornerRadius: CardButtonStyle.radius, style: .continuous).fill(Palette.card))
        .overlay(RoundedRectangle(cornerRadius: CardButtonStyle.radius, style: .continuous)
            .strokeBorder(Palette.edge, lineWidth: 1))
        .clipShape(RoundedRectangle(cornerRadius: CardButtonStyle.radius, style: .continuous))
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Results")
    }

    private var advancedPanel: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack(spacing: 8) {
                Text("Search by")
                    .font(.system(size: 13, weight: .bold))
                    .foregroundStyle(Palette.ink)
                    .frame(width: 84, alignment: .leading)
                    .accessibilityHidden(true)
                ForEach(Wording.searchKinds, id: \.self) { kind in
                    Button(Wording.searchByName(kind)) { by = kind }
                        .buttonStyle(PillButtonStyle(kind: by == kind ? .selected : .plain))
                        .accessibilityAddTraits(by == kind ? .isSelected : [])
                        .accessibilityIdentifier("addBook.by.\(Wording.searchByName(kind))")
                }
            }
            .accessibilityElement(children: .contain)
            .accessibilityLabel("Search by")
            HStack(alignment: .firstTextBaseline, spacing: 6) {
                Text("Sources")
                    .font(.system(size: 13, weight: .bold))
                    .foregroundStyle(Palette.ink)
                Text(Wording.sourcesPicked(chosenSources.count, of: model.words.sources.count))
                    .font(.system(size: 13))
                    .foregroundStyle(Color.quietText)
                Spacer()
                Button("Use the usual two") { chosenSources = Set(model.words.usual) }
                    .buttonStyle(.link)
                    .font(.system(size: 13, weight: .semibold))
                    .accessibilityIdentifier("addBook.usual")
            }
            LazyVGrid(columns: [GridItem(.flexible(), spacing: 8), GridItem(.flexible(), spacing: 8)], spacing: 8) {
                ForEach(model.words.sources, id: \.source) { info in
                    SourceCard(info: info, isOn: Binding(
                        get: { chosenSources.contains(info.source) },
                        set: { choose(info.source, $0) }))
                }
            }
            Toggle("Search these every time", isOn: $everyTime)
                .toggleStyle(.checkbox)
                .font(.system(size: 13))
                .disabled(chosenSources.isEmpty)
                .help("Keep this mix of sources for your next searches")
                .accessibilityIdentifier("addBook.everyTime")
        }
        .panel(padding: 18)
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Advanced search")
    }

    private func choose(_ source: BookSource, _ on: Bool) {
        if on {
            chosenSources.insert(source)
        } else {
            chosenSources.remove(source)
        }
    }

    private func loadSources() async {
        guard !sourcesLoaded else { return }
        let saved = await model.searchSources()
        chosenSources = Set(saved)
        everyTime = Set(saved) != Set(model.words.usual)
        savedSources = model.words.inOrder(Set(saved))
        sourcesLoaded = true
    }

    private func saveEveryTime(_ on: Bool) {
        let wanted = on ? model.words.inOrder(chosenSources) : model.words.usual
        guard sourcesLoaded, !wanted.isEmpty, wanted != savedSources else { return }
        savedSources = wanted
        model.setSearchSources(wanted)
    }

    private func run(_ key: SearchKey) async {
        guard sourcesLoaded, !key.query.isEmpty, !key.sources.isEmpty else {
            search = nil
            failure = nil
            return
        }
        do {
            try await Task.sleep(for: .milliseconds(400))
        } catch {
            return
        }
        failure = nil
        do {
            try await model.searchBooks(key.query, by: key.by, sources: key.sources) { update in
                guard !Task.isCancelled else { return }
                search = update
            }
        } catch {
            guard !Task.isCancelled else { return }
            search = nil
            failure = (error as? CoreError)?.userMessage ?? "Something went wrong."
        }
    }

    private static func savingKey(_ result: SearchResult) -> String {
        "\(result.source)|\(result.externalId)"
    }

    private func pick(_ result: SearchResult) {
        guard saving == nil else { return }
        saving = Self.savingKey(result)
        Task {
            defer { saving = nil }
            do {
                let book = try await model.pick(result)
                pickedBook = book
                if book.existingEntryID != nil { askingAgain = true } else { askingShelf = true }
            } catch {
                failure = (error as? CoreError)?.userMessage ?? "Something went wrong."
            }
        }
    }

    // MARK: By hand

    private func startByHand() {
        handForm = BookForm(query: query, by: by)
        handCover = .keep
        handProblem = nil
        addingByHand = true
    }

    private var handPage: some View {
        VStack(alignment: .leading, spacing: 16) {
            Text("Add the Book by Hand")
                .font(Typeface.title(model.headingFont, size: 24))
                .foregroundStyle(Palette.ink)
                .accessibilityAddTraits(.isHeader)
                .accessibilityIdentifier("addBook.handTitle")
            ScrollView {
                BookFormFields(form: $handForm, cover: $handCover, coverPath: nil)
                    .padding(4)
            }
            FormButtons(
                problem: handProblem, busy: handSaving, canSave: handForm.hasTitle, cancelTitle: "Back",
                save: saveByHand, cancel: { addingByHand = false })
        }
        .padding(24)
    }

    private func saveByHand() {
        guard !handSaving else { return }
        handSaving = true
        handProblem = nil
        let edit = handForm.edit(cover: handCover)
        Task {
            defer { handSaving = false }
            do {
                let book = try await model.addByHand(edit)
                addingByHand = false
                pickedBook = book
                askingShelf = true
            } catch {
                handProblem = (error as? CoreError)?.userMessage ?? "Something went wrong."
            }
        }
    }
}

struct SheetMessage: View {
    let title: String
    let systemImage: String
    let text: String

    var body: some View {
        VStack(spacing: 10) {
            Image(systemName: systemImage)
                .font(.system(size: 34, weight: .light))
                .foregroundStyle(Color.quietText)
                .accessibilityHidden(true)
            Text(title)
                .font(.system(size: 17, weight: .semibold))
                .foregroundStyle(Palette.ink)
                .accessibilityAddTraits(.isHeader)
            Text(text)
                .font(.system(size: 13))
                .foregroundStyle(Color.quietText)
                .multilineTextAlignment(.center)
                .fixedSize(horizontal: false, vertical: true)
        }
        .frame(maxWidth: .infinity)
        .padding(.top, 48)
    }
}

struct SourceCard: View {
    let info: SourceInfo
    @Binding var isOn: Bool

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: 12, style: .continuous)
        Toggle(isOn: $isOn) {
            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 6) {
                    Text(info.name)
                        .font(.system(size: 14, weight: .semibold))
                        .foregroundStyle(Palette.ink)
                    SourceMarkerView(marker: info.marker)
                    if info.usual {
                        Text("· usual")
                            .font(.system(size: 11))
                            .foregroundStyle(Color.quietText)
                    }
                }
                Text(info.note)
                    .font(.system(size: 12))
                    .foregroundStyle(Color.quietText)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .toggleStyle(.checkbox)
        .padding(10)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .background(shape.fill(isOn ? Palette.selectedCard : Palette.card))
        .overlay(shape.strokeBorder(isOn ? Palette.ink : Palette.edge, lineWidth: isOn ? 1.5 : 1))
        .accessibilityIdentifier("addBook.source.\(info.name)")
    }
}

struct SearchNote: View {
    let text: String
    let backups: (() -> Void)?

    var body: some View {
        HStack(alignment: .top, spacing: 12) {
            Image(systemName: "info.circle")
                .foregroundStyle(Color.quietText)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 4) {
                Text(text)
                    .font(.system(size: 13))
                    .foregroundStyle(Palette.ink)
                    .fixedSize(horizontal: false, vertical: true)
                if let backups {
                    Button("Search the backups too", action: backups)
                        .buttonStyle(.link)
                        .font(.system(size: 13, weight: .semibold))
                        .accessibilityIdentifier("addBook.backupsToo")
                }
            }
            Spacer(minLength: 0)
        }
        .padding(12)
        .background(RoundedRectangle(cornerRadius: 12, style: .continuous).fill(Palette.card))
        .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).strokeBorder(Palette.edge, lineWidth: 1))
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("addBook.note")
    }
}

struct BackupsPanel: View {
    let headline: String
    let backups: [BookSource]
    let search: ([BookSource]) -> Void
    let byHand: () -> Void

    @Environment(AppModel.self) private var model

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            VStack(alignment: .leading, spacing: 6) {
                Text(headline)
                    .font(Typeface.title(model.headingFont, size: 20))
                    .foregroundStyle(Palette.ink)
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityAddTraits(.isHeader)
                    .accessibilityIdentifier("addBook.nothingFound")
                if !backups.isEmpty {
                    Text(Wording.backupsHint)
                        .font(.system(size: 14))
                        .foregroundStyle(Color.quietText)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
            if !backups.isEmpty {
                WrapLayout(spacing: 8) {
                    Button("Search All Backups") { search(backups) }
                        .buttonStyle(PillButtonStyle(kind: .primary))
                        .accessibilityIdentifier("addBook.allBackups")
                    ForEach(backups, id: \.self) { source in
                        Button(model.words.name(source)) { search([source]) }
                            .buttonStyle(PillButtonStyle())
                            .help(model.words.sources.first(where: { $0.source == source })?.note ?? "")
                            .accessibilityHint("Searches only this source")
                    }
                }
            }
            Divider()
            HStack(spacing: 6) {
                Text("Still nothing?")
                    .foregroundStyle(Color.quietText)
                Button("Add the book by hand", action: byHand)
                    .buttonStyle(.link)
                    .fontWeight(.semibold)
                    .accessibilityIdentifier("addBook.byHandLink")
            }
            .font(.system(size: 13))
        }
        .panel(padding: 24)
    }
}

struct ResultRow: View {
    let result: SearchResult
    let saving: Bool

    @Environment(AppModel.self) private var model

    var body: some View {
        HStack(spacing: 14) {
            SearchCoverView(url: result.thumbnailUrl, title: result.title, width: 40)
            VStack(alignment: .leading, spacing: 2) {
                Text(result.title)
                    .font(.system(size: 15, weight: .semibold))
                    .foregroundStyle(Palette.ink)
                if let subtitle = result.subtitle, !subtitle.isEmpty {
                    Text(subtitle)
                        .font(.system(size: 13))
                        .foregroundStyle(Color.quietText)
                }
                let byline = Wording.byline(author: result.author, year: result.publishedDate)
                if !byline.isEmpty {
                    Text(byline)
                        .font(.system(size: 13))
                        .foregroundStyle(Color.quietText)
                }
            }
            Spacer(minLength: 8)
            if saving {
                ProgressView()
                    .controlSize(.small)
            }
            SourcePill(text: model.words.name(result.source), marker: model.words.marker(result.source))
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 10)
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
        .accessibilityHint("Adds this book")
    }
}
