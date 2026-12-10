import AppKit
import SwiftUI
import BookshelfKit

struct ReaderView: View {
    @Environment(AppModel.self) private var model
    @Environment(\.colorScheme) private var colorScheme

    var body: some View {
        if let entry = model.selectedEntry {
            page(entry)
        } else {
            Color.clear.onAppear { model.closePage() }
        }
    }

    private func page(_ entry: EntryDetail) -> some View {
        let size = model.settings?.textSize ?? 15
        let width = model.layout?.columnPoints ?? 540
        return ScrollView {
            VStack(alignment: .leading, spacing: 6) {
                Text(entry.book.title)
                    .font(Typeface.title(model.headingFont, size: size * 2.1))
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityAddTraits(.isHeader)
                    .accessibilityHeading(.h1)
                    .accessibilityIdentifier("reader.title")
                if let author = entry.book.author, !author.isEmpty {
                    Text(author)
                        .font(.system(size: size * 1.1, weight: .semibold))
                        .foregroundStyle(model.accentText(for: colorScheme))
                }
                Group {
                    if model.summaryBlocks.isEmpty {
                        Text("Nothing written yet.")
                            .font(Typeface.text(model.headingFont, size: size))
                            .italic()
                            .foregroundStyle(Color.quietText)
                    } else {
                        BlocksView(blocks: model.summaryBlocks, font: model.headingFont, size: size, lineSpacing: size * 0.4)
                    }
                }
                .padding(.top, 28)
            }
            .textSelection(.enabled)
            .frame(maxWidth: width, alignment: .leading)
            .padding(.horizontal, 40)
            .padding(.top, 56)
            .padding(.bottom, 160)
            .frame(maxWidth: .infinity)
        }
        .foregroundStyle(Palette.ink)
        .pageBackground(Palette.card)
        .navigationTitle(entry.book.title)
        .navigationSubtitle("Reading")
        .toolbar {
            ToolbarItem(placement: .navigation) {
                Button {
                    leaveFullScreenOrPage()
                } label: {
                    Label("Back to the Book's Page", systemImage: "chevron.backward")
                }
                .buttonStyle(BackButtonStyle())
                .keyboardShortcut(.cancelAction)
                .help("Back to the book's page (Esc)")
                .accessibilityIdentifier("page.back")
            }
            ToolbarItem(placement: .principal) {
                Text(entry.book.title)
                    .font(.system(size: 13, weight: .semibold))
                    .foregroundStyle(Palette.ink)
                    .lineLimit(1)
                    .frame(maxWidth: 360)
                    .accessibilityHidden(true)
            }
            ToolbarItem(placement: .primaryAction) {
                Button {
                    model.openWriter()
                } label: {
                    Label("Edit", systemImage: "square.and.pencil")
                }
                .buttonStyle(PillButtonStyle())
                .help(model.help("Edit this summary", keys: MenuShortcuts.write))
            }
        }
        .toolbarHidesInFullScreen()
        .frame(minWidth: 600, minHeight: 480)
    }

    private func leaveFullScreenOrPage() {
        if let window = NSApp.keyWindow, window.styleMask.contains(.fullScreen) {
            window.toggleFullScreen(nil)
        } else {
            model.closePage()
        }
    }
}
