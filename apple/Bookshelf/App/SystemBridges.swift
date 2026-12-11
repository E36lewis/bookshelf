import AppKit
import SwiftUI
import BookshelfKit

@MainActor
enum Appearance {
    static func apply(_ theme: Theme, override: Theme? = nil) {
        switch override ?? theme {
        case .system: NSApp.appearance = nil
        case .light: NSApp.appearance = NSAppearance(named: .aqua)
        case .dark: NSApp.appearance = NSAppearance(named: .darkAqua)
        }
    }
}

@MainActor
enum TextEditing {
    static var activeTextView: NSTextView? {
        guard let view = NSApp.keyWindow?.firstResponder as? NSTextView, view.isEditable else { return nil }
        return view
    }
}

@MainActor
enum FolderPicker {
    static func choose(message: String, prompt: String, startingIn folder: URL? = nil) async -> URL? {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.canCreateDirectories = true
        panel.allowsMultipleSelection = false
        panel.message = message
        panel.prompt = prompt
        panel.directoryURL = folder
        let response = await withCheckedContinuation { continuation in
            panel.begin { continuation.resume(returning: $0) }
        }
        return response == .OK ? panel.url : nil
    }

    static func reveal(_ url: URL) {
        NSWorkspace.shared.activateFileViewerSelecting([url])
    }
}

enum HomeFolder {
    static var path: String? {
        guard let entry = getpwuid(getuid()), let dir = entry.pointee.pw_dir else { return nil }
        return String(cString: dir)
    }
}

@MainActor
final class BackupFolderAccess {
    private let key = "backupFolderBookmark"

    func remember(_ folder: URL) throws {
        let data = try folder.bookmarkData(
            options: [.withSecurityScope], includingResourceValuesForKeys: nil, relativeTo: nil)
        UserDefaults.standard.set(data, forKey: key)
    }

    func forget() {
        UserDefaults.standard.removeObject(forKey: key)
    }

    func whileAccessing<T>(_ work: () async throws -> T) async rethrows -> T {
        let folder = resolve()
        let accessing = folder?.startAccessingSecurityScopedResource() ?? false
        defer {
            if accessing { folder?.stopAccessingSecurityScopedResource() }
        }
        return try await work()
    }

    private func resolve() -> URL? {
        guard let data = UserDefaults.standard.data(forKey: key) else { return nil }
        var stale = false
        guard let url = try? URL(
            resolvingBookmarkData: data, options: [.withSecurityScope], relativeTo: nil,
            bookmarkDataIsStale: &stale)
        else { return nil }
        if stale, url.startAccessingSecurityScopedResource() {
            try? remember(url)
            url.stopAccessingSecurityScopedResource()
        }
        return url
    }
}

extension Color {
    init?(hex: String) {
        guard let rgb = RGB(hex: hex) else { return nil }
        self.init(.sRGB, red: rgb.red, green: rgb.green, blue: rgb.blue)
    }

    var hex: String? {
        guard let srgb = NSColor(self).usingColorSpace(.sRGB) else { return nil }
        return RGB(red: srgb.redComponent, green: srgb.greenComponent, blue: srgb.blueComponent).hex
    }
}

extension KeyCombo {
    var keyboardShortcut: KeyboardShortcut? {
        let equivalent: KeyEquivalent
        switch key {
        case .character(let text):
            guard text.count == 1, let character = text.first else { return nil }
            equivalent = KeyEquivalent(character)
        case .return:
            equivalent = .return
        case .escape:
            equivalent = .escape
        case .function(let number):
            guard (1...12).contains(number),
                  let scalar = UnicodeScalar(UInt32(NSF1FunctionKey) + UInt32(number) - 1)
            else { return nil }
            equivalent = KeyEquivalent(Character(scalar))
        }
        var modifiers: EventModifiers = []
        if command { modifiers.insert(.command) }
        if control { modifiers.insert(.control) }
        if shift { modifiers.insert(.shift) }
        return KeyboardShortcut(equivalent, modifiers: modifiers)
    }
}

extension AppModel {
    func shortcut(_ title: String) -> KeyboardShortcut? {
        keys[title]?.keyboardShortcut
    }

    func help(_ text: String, keys title: String) -> String {
        guard let combo = keys[title] else { return text }
        return "\(text) (\(combo.symbols))"
    }
}
