import AppKit
import BookshelfKit

final class WritingTextView: NSTextView {
    var topMargin: CGFloat = 36 {
        didSet { if oldValue != topMargin { invalidateTextContainerOrigin() } }
    }

    var prompts = NSAttributedString() {
        didSet {
            setAccessibilityPlaceholderValue(prompts.string)
            if isEmpty { needsDisplay = true }
        }
    }

    var isFocusing = false {
        didSet {
            guard oldValue != isFocusing else { return }
            refreshFocus()
            if isFocusing { scheduleCentering() }
        }
    }

    var dimmedColor: NSColor = WritingPalette().dimmed

    var onCheckingChanged: ((WritingTextView) -> Void)?

    let pageUndo = UndoManager()

    private var wasEmpty = true
    private var centeringScheduled = false
    private var caretRoomScheduled = false

    private var isEmpty: Bool { (textStorage?.length ?? 0) == 0 }

    // MARK: Layout

    override var textContainerOrigin: NSPoint {
        NSPoint(x: textContainerInset.width, y: topMargin)
    }

    override var undoManager: UndoManager? { pageUndo }

    @objc func undo(_ sender: Any?) {
        pageUndo.undo()
    }

    @objc func redo(_ sender: Any?) {
        pageUndo.redo()
    }

    override func validateMenuItem(_ item: NSMenuItem) -> Bool {
        switch item.action {
        case #selector(undo(_:)):
            item.title = pageUndo.undoMenuItemTitle
            return pageUndo.canUndo
        case #selector(redo(_:)):
            item.title = pageUndo.redoMenuItemTitle
            return pageUndo.canRedo
        default:
            return super.validateMenuItem(item)
        }
    }

    // MARK: Prompts

    override func draw(_ dirtyRect: NSRect) {
        super.draw(dirtyRect)
        guard isEmpty, prompts.length > 0, let container = textContainer else { return }
        let padding = container.lineFragmentPadding
        let origin = textContainerOrigin
        let rect = NSRect(
            x: origin.x + padding, y: origin.y,
            width: max(0, container.size.width - padding * 2), height: bounds.height - origin.y)
        prompts.draw(with: rect, options: [.usesLineFragmentOrigin, .usesFontLeading])
    }

    override func didChangeText() {
        super.didChangeText()
        if isEmpty != wasEmpty {
            wasEmpty = isEmpty
            needsDisplay = true
        }
        if isFocusing { scheduleCentering() } else { scheduleCaretRoom() }
    }

    // MARK: Focus mode

    override func setSelectedRanges(
        _ ranges: [NSValue], affinity: NSSelectionAffinity, stillSelecting: Bool
    ) {
        super.setSelectedRanges(ranges, affinity: affinity, stillSelecting: stillSelecting)
        guard !stillSelecting else { return }
        if isFocusing {
            refreshFocus()
            scheduleCentering()
        } else {
            scheduleCaretRoom()
        }
    }

    func refreshFocus() {
        guard let layout = layoutManager else { return }
        let length = textStorage?.length ?? 0
        let all = NSRange(location: 0, length: length)
        layout.removeTemporaryAttribute(.foregroundColor, forCharacterRange: all)
        guard isFocusing, length > 0 else { return }
        let lit = Sentences.around(selectedRange().location, in: string as NSString)
        if lit.location > 0 {
            layout.addTemporaryAttribute(
                .foregroundColor, value: dimmedColor, forCharacterRange: NSRange(location: 0, length: lit.location))
        }
        let end = NSMaxRange(lit)
        if end < length {
            layout.addTemporaryAttribute(
                .foregroundColor, value: dimmedColor, forCharacterRange: NSRange(location: end, length: length - end))
        }
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        needsDisplay = true
    }

    private func scheduleCentering() {
        guard !centeringScheduled else { return }
        centeringScheduled = true
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            centeringScheduled = false
            if isFocusing { centerCaretLine() }
        }
    }

    func centerCaretLine() {
        guard let scrollView = enclosingScrollView, let line = caretLineRect() else { return }
        let clip = scrollView.contentView
        let visible = clip.bounds
        let top = max(0, min(line.midY - visible.height / 2, frame.height - visible.height))
        guard abs(top - visible.origin.y) > 0.5 else { return }
        let target = NSPoint(x: visible.origin.x, y: top)
        if NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
            clip.scroll(to: target)
            scrollView.reflectScrolledClipView(clip)
        } else {
            NSAnimationContext.runAnimationGroup { context in
                context.duration = 0.18
                context.allowsImplicitAnimation = true
                clip.animator().setBoundsOrigin(target)
            } completionHandler: {
                scrollView.reflectScrolledClipView(clip)
            }
        }
    }

    // MARK: Room around the caret

    static let caretRoomLines: CGFloat = 3

    private func scheduleCaretRoom() {
        guard !isFocusing, !caretRoomScheduled, !isMouseEvent(NSApp.currentEvent) else { return }
        caretRoomScheduled = true
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            caretRoomScheduled = false
            keepCaretClear()
        }
    }

    private func keepCaretClear() {
        guard !isFocusing, selectedRange().length == 0, let line = caretLineRect(),
              let clip = enclosingScrollView?.contentView else { return }
        let room = Self.caretRoomLines * line.height
        guard line.height + 2 * room <= clip.bounds.height else { return }
        _ = scrollToVisible(line.insetBy(dx: 0, dy: -room))
    }

    private func isMouseEvent(_ event: NSEvent?) -> Bool {
        guard let type = event?.type else { return false }
        let mouse: [NSEvent.EventType] = [
            .leftMouseDown, .leftMouseDragged, .leftMouseUp, .rightMouseDown, .rightMouseUp,
            .otherMouseDown, .otherMouseUp, .scrollWheel,
        ]
        return mouse.contains(type)
    }

    func caretRoomDescription() -> String {
        guard let line = caretLineRect(), let clip = enclosingScrollView?.contentView else { return "" }
        let visible = clip.documentVisibleRect
        let above = (line.minY - visible.minY) / line.height
        let below = (visible.maxY - line.maxY) / line.height
        return String(format: "above=%.1f below=%.1f", above, below)
    }

    private func caretLineRect() -> NSRect? {
        guard let layout = layoutManager, let container = textContainer else { return nil }
        let length = textStorage?.length ?? 0
        let caret = min(selectedRange().location, length)
        layout.ensureLayout(forCharacterRange: NSRange(location: 0, length: min(caret + 1, length)))
        var rect: NSRect
        if caret == length, layout.extraLineFragmentTextContainer === container {
            rect = layout.extraLineFragmentRect
        } else if length > 0 {
            let glyph = layout.glyphIndexForCharacter(at: min(caret, length - 1))
            rect = layout.lineFragmentRect(forGlyphAt: glyph, effectiveRange: nil)
        } else {
            return nil
        }
        rect.origin.y += textContainerOrigin.y
        return rect
    }

    // MARK: Keys

    override func cancelOperation(_ sender: Any?) {
        if let window, window.styleMask.contains(.fullScreen) {
            window.toggleFullScreen(nil)
        } else {
            super.cancelOperation(sender)
        }
    }

    // MARK: Menu commands

    func performFind(_ action: NSTextFinder.Action) {
        let sender = NSMenuItem()
        sender.tag = action.rawValue
        window?.makeFirstResponder(self)
        performTextFinderAction(sender)
    }

    func perform(command: Selector) {
        window?.makeFirstResponder(self)
        _ = tryToPerform(command, with: nil)
    }

    func format(_ action: FormatAction, named name: String) {
        window?.makeFirstResponder(self)
        applyFormat(action, undoName: name)
    }

    // MARK: Checking and substitutions

    private var reportsChecking = true

    func applyChecking(_ values: WritingPreferences.Values) {
        reportsChecking = false
        values.apply(to: self)
        reportsChecking = true
    }

    override var isContinuousSpellCheckingEnabled: Bool {
        didSet { if reportsChecking, oldValue != isContinuousSpellCheckingEnabled { onCheckingChanged?(self) } }
    }

    override var isGrammarCheckingEnabled: Bool {
        didSet { if reportsChecking, oldValue != isGrammarCheckingEnabled { onCheckingChanged?(self) } }
    }

    override var isAutomaticSpellingCorrectionEnabled: Bool {
        didSet { if reportsChecking, oldValue != isAutomaticSpellingCorrectionEnabled { onCheckingChanged?(self) } }
    }

    override var isAutomaticQuoteSubstitutionEnabled: Bool {
        didSet { if reportsChecking, oldValue != isAutomaticQuoteSubstitutionEnabled { onCheckingChanged?(self) } }
    }

    override var isAutomaticDashSubstitutionEnabled: Bool {
        didSet { if reportsChecking, oldValue != isAutomaticDashSubstitutionEnabled { onCheckingChanged?(self) } }
    }

    override var isAutomaticTextReplacementEnabled: Bool {
        didSet { if reportsChecking, oldValue != isAutomaticTextReplacementEnabled { onCheckingChanged?(self) } }
    }

    override var smartInsertDeleteEnabled: Bool {
        didSet { if reportsChecking, oldValue != smartInsertDeleteEnabled { onCheckingChanged?(self) } }
    }
}
