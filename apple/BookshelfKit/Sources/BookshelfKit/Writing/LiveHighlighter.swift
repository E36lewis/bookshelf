import AppKit

@MainActor
public final class LiveHighlighter: NSObject, NSTextStorageDelegate {
    public var styler: MarkdownStyler
    public weak var textView: NSTextView?
    public private(set) var lastRestyled: NSRange?

    public init(styler: MarkdownStyler) {
        self.styler = styler
    }

    public nonisolated func textStorage(
        _ textStorage: NSTextStorage, willProcessEditing editedMask: NSTextStorageEditActions,
        range editedRange: NSRange, changeInLength delta: Int
    ) {
        guard editedMask.contains(.editedCharacters) else { return }
        MainActor.assumeIsolated {
            guard textView?.hasMarkedText() != true else { return }
            lastRestyled = styler.restyle(textStorage, around: editedRange)
        }
    }
}

public enum Sentences {
    public static func around(_ location: Int, in text: NSString) -> NSRange {
        let caret = min(max(location, 0), text.length)
        let line = text.paragraphRange(for: NSRange(location: caret, length: 0))
        var content = line
        while content.length > 0 {
            let last = text.character(at: NSMaxRange(content) - 1)
            guard last == 0x0A || last == 0x0D || last == 0x2029 || last == 0x2028 else { break }
            content.length -= 1
        }
        var found: NSRange?
        var last: NSRange?
        text.enumerateSubstrings(in: content, options: [.bySentences, .substringNotRequired]) { _, range, enclosing, stop in
            last = range
            if caret >= enclosing.location, caret < NSMaxRange(enclosing) {
                found = range
                stop.pointee = true
            }
        }
        guard var sentence = found ?? last else { return NSRange(location: caret, length: 0) }
        while sentence.length > 0,
              let scalar = UnicodeScalar(text.character(at: NSMaxRange(sentence) - 1)),
              CharacterSet.whitespaces.contains(scalar) {
            sentence.length -= 1
        }
        return sentence
    }
}

extension NSTextView {
    @discardableResult
    public func applyFormat(_ action: FormatAction, undoName: String? = nil) -> Bool {
        var selection = selectedRange()
        if selection.length == 0, formatExpandsToWord(action: action) {
            selection = wordRange(at: selection.location)
        }
        guard let edit = formatEdit(text: string, selection: selection, action: action) else { return false }
        breakUndoCoalescing()
        guard shouldChangeText(in: edit.range, replacementString: edit.replacement) else { return false }
        textStorage?.replaceCharacters(in: edit.range, with: edit.replacement)
        didChangeText()
        setSelectedRange(edit.newSelection)
        if let undoName { undoManager?.setActionName(undoName) }
        breakUndoCoalescing()
        return true
    }

    @discardableResult
    public func applyListKey(_ key: ListKey) -> Bool {
        guard let edit = listKeyEdit(text: string, selection: selectedRange(), key: key) else { return false }
        guard edit.range.length > 0 || !edit.replacement.isEmpty else { return true }
        breakUndoCoalescing()
        guard shouldChangeText(in: edit.range, replacementString: edit.replacement) else { return true }
        textStorage?.replaceCharacters(in: edit.range, with: edit.replacement)
        didChangeText()
        setSelectedRange(edit.newSelection)
        breakUndoCoalescing()
        scrollRangeToVisible(selectedRange())
        return true
    }

    public func wordRange(at location: Int) -> NSRange {
        let text = string as NSString
        func isWord(_ range: NSRange) -> Bool {
            range.length > 0 && NSMaxRange(range) <= text.length
                && text.substring(with: range).rangeOfCharacter(from: .alphanumerics) != nil
        }
        let here = selectionRange(forProposedRange: NSRange(location: location, length: 0), granularity: .selectByWord)
        if isWord(here) { return here }
        if location > 0 {
            let before = selectionRange(
                forProposedRange: NSRange(location: location - 1, length: 0), granularity: .selectByWord)
            if isWord(before) { return before }
        }
        return NSRange(location: location, length: 0)
    }
}
