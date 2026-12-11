import SwiftUI
import BookshelfKit

struct UpdateFromSourceSheet: View {
    enum Phase: Equatable {
        case looking
        case noMatch
        case failed(String)
        case ready
    }

    let book: BookInfo

    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var source: BookSource
    @State private var phase = Phase.looking
    @State private var update: SourceUpdate?
    @State private var ticks: UpdateTicks?
    @State private var applying = false
    @State private var problem: String?

    init(book: BookInfo) {
        self.book = book
        _source = State(initialValue: book.source == .addedByHand ? .openLibrary : book.source)
    }

    private var sourceName: String { model.words.name(source) }
    private var warning: String? { ticks?.warning(model.words) }
    private var replacesEdits: Bool { !(ticks?.replacedEdits.isEmpty ?? true) }
    private var nothingTicked: Bool { ticks?.fields.isEmpty ?? true }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("Update Details from a Source")
                .font(Typeface.title(model.headingFont, size: 24))
                .foregroundStyle(Palette.ink)
                .accessibilityAddTraits(.isHeader)
            sourceChoice
            Text(Wording.updateIntro)
                .font(.system(size: 13))
                .foregroundStyle(Color.quietText)
                .fixedSize(horizontal: false, vertical: true)
            ScrollView {
                comparison
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(2)
            }
            if let warning {
                WarningBox(headline: warning, tail: ticks?.tail ?? "")
            }
            HStack(spacing: 10) {
                if let problem {
                    Label(problem, systemImage: "exclamationmark.circle")
                        .font(.system(size: 13))
                        .foregroundStyle(Color.errorText)
                        .fixedSize(horizontal: false, vertical: true)
                }
                Spacer(minLength: 8)
                if applying {
                    ProgressView()
                        .controlSize(.small)
                        .accessibilityLabel("Updating")
                }
                Button("Cancel", role: .cancel) { dismiss() }
                    .buttonStyle(PillButtonStyle())
                    .keyboardShortcut(.cancelAction)
                    .accessibilityIdentifier("update.cancel")
                Button(ticks?.buttonTitle ?? "Nothing ticked") { apply() }
                    .buttonStyle(PillButtonStyle(kind: replacesEdits ? .destructive : .primary))
                    .keyboardShortcut(replacesEdits ? nil : KeyboardShortcut.defaultAction)
                    .disabled(nothingTicked || applying || phase != .ready)
                    .accessibilityIdentifier("update.apply")
            }
        }
        .padding(24)
        .frame(width: 680, height: 600)
        .background(Palette.paper)
        .task(id: source) { await look(in: source) }
        .onChange(of: warning) { _, warning in
            if let warning { AccessibilityNotification.Announcement(warning).post() }
        }
        .onChange(of: problem) { _, problem in
            if let problem { AccessibilityNotification.Announcement(problem).post() }
        }
    }

    private var sourceChoice: some View {
        HStack(spacing: 8) {
            Text("Compare with")
                .font(.system(size: 13))
                .foregroundStyle(Color.quietText)
                .accessibilityHidden(true)
            ForEach(chips, id: \.self) { choice in
                let selected = choice == source
                Button {
                    source = choice
                } label: {
                    HStack(spacing: 6) {
                        SourceMarkerView(marker: model.words.marker(choice), onInk: selected)
                        Text(model.words.name(choice))
                    }
                }
                .buttonStyle(PillButtonStyle(kind: selected ? .selected : .plain))
                .disabled(applying)
                .accessibilityLabel(model.words.name(choice))
                .accessibilityAddTraits(selected ? .isSelected : [])
                .accessibilityIdentifier("update.source.\(model.words.name(choice))")
            }
            Menu("More Sources") {
                ForEach(model.words.backups, id: \.self) { backup in
                    Button(model.words.name(backup)) { source = backup }
                }
            }
            .menuStyle(.borderlessButton)
            .tint(Palette.ink)
            .fixedSize()
            .disabled(applying)
            .help("Compare with one of the backup sources")
            .accessibilityIdentifier("update.moreSources")
        }
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Compare with")
    }

    private var chips: [BookSource] {
        model.words.usual + (model.words.usual.contains(source) ? [] : [source])
    }

    @ViewBuilder
    private var comparison: some View {
        switch phase {
        case .looking:
            HStack(spacing: 8) {
                ProgressView()
                    .controlSize(.small)
                    .accessibilityHidden(true)
                Text(Wording.looking(in: sourceName))
                    .font(.system(size: 13))
                    .foregroundStyle(Color.quietText)
            }
            .padding(.top, 8)
        case .noMatch:
            Text(Wording.noMatch(in: sourceName))
                .font(.system(size: 14))
                .foregroundStyle(Palette.ink)
                .padding(.top, 8)
        case let .failed(message):
            Text(message)
                .font(.system(size: 14))
                .foregroundStyle(Color.errorText)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.top, 8)
        case .ready:
            if let update, let ticks {
                if update.comparison.hasChanges {
                    VStack(alignment: .leading, spacing: 10) {
                        Text(Wording.found(update.comparison.foundTitle, in: sourceName))
                            .font(.system(size: 13))
                            .foregroundStyle(Palette.ink)
                        CompareTable(
                            ticks: ticks, sourceName: sourceName, bookTitle: book.title,
                            incomingCover: update.comparison.incomingCoverThumbnailUrl,
                            onTick: tick)
                    }
                } else {
                    Text(Wording.upToDate(with: sourceName))
                        .font(.system(size: 14))
                        .foregroundStyle(Palette.ink)
                        .padding(.top, 8)
                }
            }
        }
    }

    private func tick(_ field: BookField, _ on: Bool) {
        ticks?.set(field, on: on)
    }

    private func look(in source: BookSource) async {
        phase = .looking
        update = nil
        ticks = nil
        problem = nil
        do {
            let found = try await model.findUpdate(for: book, from: source)
            guard !Task.isCancelled else { return }
            if let found {
                update = found
                ticks = UpdateTicks(found.comparison)
                phase = .ready
            } else {
                phase = .noMatch
            }
        } catch {
            guard !Task.isCancelled else { return }
            phase = .failed((error as? CoreError)?.userMessage ?? "Something went wrong.")
        }
    }

    private func apply() {
        guard !applying, let update, let ticks, !ticks.fields.isEmpty else { return }
        applying = true
        problem = nil
        let fields = ticks.fields
        Task {
            defer { applying = false }
            do {
                try await model.applyUpdate(update, fields: fields, to: book)
                dismiss()
            } catch {
                problem = (error as? CoreError)?.userMessage ?? "Something went wrong."
            }
        }
    }
}

struct CompareTable: View {
    let ticks: UpdateTicks
    let sourceName: String
    let bookTitle: String
    let incomingCover: String?
    let onTick: (BookField, Bool) -> Void

    @Environment(AppModel.self) private var model

    var body: some View {
        Grid(alignment: .leading, horizontalSpacing: 12, verticalSpacing: 0) {
            GridRow {
                heading("Use")
                heading("Detail")
                heading("Yours now")
                heading("From \(sourceName)")
            }
            Divider()
            ForEach(ticks.rows, id: \.field) { row in
                GridRow(alignment: .center) {
                    useBox(row)
                        .padding(.vertical, 8)
                    Text(model.words.fieldName(row.field))
                        .font(.system(size: 13, weight: .semibold))
                        .foregroundStyle(Palette.ink)
                        .padding(.vertical, 8)
                    current(row)
                        .padding(.vertical, 8)
                        .frame(maxWidth: .infinity, alignment: .leading)
                    incoming(row)
                        .padding(.vertical, 8)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
                if row.field != ticks.rows.last?.field {
                    Divider()
                }
            }
        }
        .padding(.horizontal, 12)
        .background(RoundedRectangle(cornerRadius: CardButtonStyle.radius, style: .continuous).fill(Palette.card))
        .overlay(RoundedRectangle(cornerRadius: CardButtonStyle.radius, style: .continuous)
            .strokeBorder(Palette.edge, lineWidth: 1))
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Details compared")
    }

    private func heading(_ text: String) -> some View {
        Text(text)
            .font(.system(size: 12, weight: .semibold))
            .foregroundStyle(Color.quietText)
            .padding(.vertical, 8)
            .accessibilityAddTraits(.isHeader)
    }

    @ViewBuilder
    private func useBox(_ row: FieldComparison) -> some View {
        if row.offered {
            Toggle(isOn: Binding(get: { ticks.isTicked(row.field) }, set: { onTick(row.field, $0) })) {
                EmptyView()
            }
            .toggleStyle(.checkbox)
            .labelsHidden()
            .accessibilityLabel(Wording.useFrom(sourceName, model.words.label(row.field)))
            .accessibilityIdentifier("update.use.\(model.words.fieldName(row.field))")
        } else {
            Color.clear
                .frame(width: 16, height: 16)
                .accessibilityHidden(true)
        }
    }

    @ViewBuilder
    private func current(_ row: FieldComparison) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            if row.field == .cover, let path = row.current {
                CoverView(path: path, title: bookTitle, width: 34)
            } else if let value = row.current, !value.isEmpty {
                Text(value)
                    .font(.system(size: 13))
                    .foregroundStyle(Palette.ink)
                    .lineLimit(3)
            } else {
                Text(Wording.notSet)
                    .font(.system(size: 13))
                    .foregroundStyle(Color.quietText)
            }
            if row.edited {
                Text(ticks.mark(row))
                    .font(.system(size: 12, weight: .semibold))
                    .foregroundStyle(Palette.ink)
            }
        }
    }

    @ViewBuilder
    private func incoming(_ row: FieldComparison) -> some View {
        if !row.offered {
            Text(Wording.same)
                .font(.system(size: 13))
                .foregroundStyle(Color.quietText)
        } else if row.field == .cover {
            SearchCoverView(url: incomingCover, title: bookTitle, width: 34)
        } else {
            Text(row.incoming ?? "")
                .font(.system(size: 13))
                .foregroundStyle(Palette.ink)
                .lineLimit(3)
        }
    }
}

struct WarningBox: View {
    let headline: String
    let tail: String

    var body: some View {
        HStack(alignment: .top, spacing: 12) {
            Image(systemName: "exclamationmark.triangle")
                .foregroundStyle(Palette.warningInk)
                .accessibilityHidden(true)
            (Text(headline).bold() + Text(" " + tail))
                .font(.system(size: 13))
                .foregroundStyle(Palette.ink)
                .fixedSize(horizontal: false, vertical: true)
            Spacer(minLength: 0)
        }
        .padding(12)
        .background(RoundedRectangle(cornerRadius: 12, style: .continuous).fill(Palette.warningFill))
        .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).strokeBorder(Palette.warningEdge, lineWidth: 1))
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("update.warning")
    }
}
