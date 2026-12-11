import SwiftUI
import BookshelfKit

struct EditHistorySheet: View {
    enum Phase: Equatable {
        case loading
        case failed(String)
        case ready([HistoryLine])
    }

    let book: BookInfo

    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var phase = Phase.loading

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            VStack(alignment: .leading, spacing: 4) {
                Text("Edit History")
                    .font(Typeface.title(model.headingFont, size: 24))
                    .foregroundStyle(Palette.ink)
                    .accessibilityAddTraits(.isHeader)
                Text(book.title)
                    .font(.system(size: 13))
                    .foregroundStyle(Color.quietText)
                    .lineLimit(1)
            }
            ScrollView {
                content
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(2)
            }
            HStack {
                Spacer()
                Button("Done") { dismiss() }
                    .buttonStyle(PillButtonStyle(kind: .primary))
                    .keyboardShortcut(.defaultAction)
                    .accessibilityIdentifier("history.done")
            }
        }
        .padding(24)
        .frame(width: 480, height: 440)
        .background(Palette.paper)
        .onExitCommand { dismiss() }
        .task { await load() }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("history.sheet")
    }

    @ViewBuilder
    private var content: some View {
        switch phase {
        case .loading:
            HStack(spacing: 8) {
                ProgressView()
                    .controlSize(.small)
                    .accessibilityHidden(true)
                Text("Loading the history…")
                    .font(.system(size: 13))
                    .foregroundStyle(Color.quietText)
            }
            .padding(.top, 8)
        case let .failed(message):
            Text(message)
                .font(.system(size: 14))
                .foregroundStyle(Color.errorText)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.top, 8)
        case let .ready(lines):
            if lines.isEmpty {
                Text("No changes yet.")
                    .font(.system(size: 14))
                    .foregroundStyle(Palette.ink)
                    .padding(.top, 8)
            } else {
                changes(lines)
            }
        }
    }

    private func changes(_ lines: [HistoryLine]) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            ForEach(lines.indices, id: \.self) { index in
                if index > 0 {
                    Divider()
                }
                VStack(alignment: .leading, spacing: 2) {
                    Text(lines[index].text)
                        .font(.system(size: 13, weight: .semibold))
                        .foregroundStyle(Palette.ink)
                        .fixedSize(horizontal: false, vertical: true)
                    Text(lines[index].day)
                        .font(.system(size: 12))
                        .foregroundStyle(Color.quietText)
                }
                .padding(.vertical, 10)
                .frame(maxWidth: .infinity, alignment: .leading)
                .accessibilityElement(children: .combine)
                .accessibilityIdentifier("history.row.\(index)")
            }
        }
        .padding(.horizontal, 12)
        .background(RoundedRectangle(cornerRadius: CardButtonStyle.radius, style: .continuous).fill(Palette.card))
        .overlay(RoundedRectangle(cornerRadius: CardButtonStyle.radius, style: .continuous)
            .strokeBorder(Palette.edge, lineWidth: 1))
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Changes, newest first")
    }

    private func load() async {
        do {
            let lines = try await model.history(of: book)
            phase = .ready(lines)
        } catch {
            phase = .failed((error as? CoreError)?.userMessage ?? "Something went wrong.")
        }
    }
}
