import AppKit
import BookshelfKit

extension AppModel {
    var isWriting: Bool { page == .writer && writer != nil }

    func attach(_ view: WritingTextView, _ attached: Bool) {
        if attached {
            editor = view
        } else if editor === view {
            editor = nil
        }
    }

    func format(_ command: FormatCommand) {
        editor?.format(command.action, named: command.title)
    }

    func find(_ action: NSTextFinder.Action) {
        editor?.performFind(action)
    }

    func textCommand(_ selector: Selector) {
        editor?.perform(command: selector)
    }

    func saveWriting() {
        guard let writer else { return }
        Task {
            if await writer.save() { Announcer.say("Saved") }
        }
    }

    func helpText(for command: FormatCommand) -> String {
        guard let title = command.shortcutTitle, let keys = keys[title] else { return command.title }
        return "\(command.title) (\(keys.symbols))"
    }
}

extension KeyCombo {
    func matches(_ event: NSEvent) -> Bool {
        let held = event.modifierFlags.intersection([.command, .control, .shift, .option])
        var wanted: NSEvent.ModifierFlags = []
        if command { wanted.insert(.command) }
        if control { wanted.insert(.control) }
        if shift { wanted.insert(.shift) }
        guard held == wanted else { return false }
        switch key {
        case .character(let text):
            return event.charactersIgnoringModifiers?.lowercased() == text.lowercased()
        case .return:
            return event.charactersIgnoringModifiers == "\r"
        case .escape:
            return event.charactersIgnoringModifiers == "\u{1b}"
        case .function(let number):
            guard let scalar = UnicodeScalar(UInt32(NSF1FunctionKey) + UInt32(number) - 1) else { return false }
            return event.charactersIgnoringModifiers == String(Character(scalar))
        }
    }

    var symbols: String {
        var text = ""
        if control { text += "⌃" }
        if shift { text += "⇧" }
        if command { text += "⌘" }
        switch key {
        case .character(let character): text += character.uppercased()
        case .return: text += "↩"
        case .escape: text += "⎋"
        case .function(let number): text += "F\(number)"
        }
        return text
    }
}
