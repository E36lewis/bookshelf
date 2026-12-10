import AppKit
import SwiftUI
import BookshelfKit

struct BookshelfCommands: Commands {
    let model: AppModel

    var body: some Commands {
        CommandGroup(replacing: .appInfo) {
            let name = BuildChannel.appName(BuildChannel.current)
            Button("About \(name)") {
                NSApp.orderFrontStandardAboutPanel(options: [.applicationName: name])
            }
        }
        CommandGroup(replacing: .newItem) {
            FileMenuItems(model: model)
        }
        CommandGroup(replacing: .textEditing) {
            TextMenuItems(model: model)
        }
        CommandGroup(replacing: .textFormatting) {
            FormatMenuItems(model: model)
        }
        CommandGroup(before: .sidebar) {
            ShelfMenuItems(model: model)
            Divider()
        }
        CommandGroup(replacing: .toolbar) {}
        CommandGroup(after: .sidebar) {
            FocusModeMenuItem(model: model)
        }
        CommandMenu("Book") {
            BookMenuItems(model: model)
        }
        CommandGroup(replacing: .help) {
            HelpMenuItem(model: model)
        }
    }
}

private struct FileMenuItems: View {
    let model: AppModel

    var body: some View {
        Button("Add a Book…") { model.isAddingBook = true }
            .keyboardShortcut(model.shortcut(MenuShortcuts.addBook))
            .disabled(model.phase != .ready || model.page == .writer || model.page == .profiles || model.isAddingBook)
        Divider()
        Button("New Profile…") { model.newProfile() }
            .disabled((model.phase != .ready && model.phase != .welcome) || model.page == .writer || model.isAddingBook)
        Divider()
        Button("Save") { model.saveWriting() }
            .keyboardShortcut(model.shortcut(MenuShortcuts.save))
            .disabled(!model.isWriting)
    }
}

private struct ShelfMenuItems: View {
    let model: AppModel

    var body: some View {
        ForEach(Shelf.inOrder, id: \.self) { shelf in
            Button(shelf.title) { model.show(shelf) }
                .keyboardShortcut(model.shortcut(MenuShortcuts.title(for: shelf)))
                .disabled(model.phase != .ready || model.page == .writer || model.isAddingBook)
        }
    }
}

private struct BookMenuItems: View {
    let model: AppModel

    var body: some View {
        let entry = model.selectedEntry
        let onBookPage = model.canOpenPages
        Button(entry?.body.isEmpty == false ? "Edit Summary" : "Write Summary") { model.openWriter() }
            .keyboardShortcut(model.shortcut(MenuShortcuts.write))
            .disabled(!onBookPage && model.page != .reader)
        Button("Read Summary") { model.openReader() }
            .keyboardShortcut(model.shortcut(MenuShortcuts.read))
            .disabled(!onBookPage && !model.isWriting)
        Divider()
        Button("Read It Again") { model.readAgain() }
            .disabled(!onBookPage)
        Button("Remove from My Shelf") { remove() }
            .keyboardShortcut(.delete, modifiers: .command)
            .disabled(!onBookPage)
    }

    private func remove() {
        if let text = TextEditing.activeTextView {
            text.deleteToBeginningOfLine(nil)
            return
        }
        model.removeSelected()
    }
}

private struct HelpMenuItem: View {
    let model: AppModel
    @Environment(\.openWindow) private var openWindow

    var body: some View {
        Button("Bookshelf Help") { openWindow(id: SceneID.help) }
            .keyboardShortcut(model.shortcut(MenuShortcuts.manual))
    }
}

enum SceneID {
    static let main = "main"
    static let help = "help"
}
