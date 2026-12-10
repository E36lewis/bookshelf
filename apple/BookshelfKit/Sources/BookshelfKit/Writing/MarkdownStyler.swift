import AppKit
import BookshelfFFI

extension NSAttributedString.Key {
    public static let markdownStyle = NSAttributedString.Key("BookshelfMarkdownStyle")
}

public struct MarkdownStyle: OptionSet, Hashable {
    public let rawValue: UInt16
    public init(rawValue: UInt16) { self.rawValue = rawValue }

    public static let bold = MarkdownStyle(rawValue: 1 << 0)
    public static let italic = MarkdownStyle(rawValue: 1 << 1)
    public static let quote = MarkdownStyle(rawValue: 1 << 2)
    public static let code = MarkdownStyle(rawValue: 1 << 3)
    public static let strike = MarkdownStyle(rawValue: 1 << 4)
    public static let marks = MarkdownStyle(rawValue: 1 << 5)

    private static let levelShift: UInt16 = 8
    private static let levelMask: UInt16 = 0b111 << levelShift

    public var headingLevel: Int {
        get { Int((rawValue & Self.levelMask) >> Self.levelShift) }
        set {
            let level = UInt16(min(max(newValue, 0), 6))
            self = MarkdownStyle(rawValue: (rawValue & ~Self.levelMask) | (level << Self.levelShift))
        }
    }

    init(_ kind: StyleKind) {
        switch kind {
        case .bold: self = .bold
        case .italic: self = .italic
        case .quote: self = .quote
        case .code: self = .code
        case .strike: self = .strike
        case .syntax: self = .marks
        case .heading: self = []
        }
    }
}

@MainActor
public final class MarkdownStyler {
    public let look: WritingLook
    public let palette: WritingPalette
    public let paragraphStyle: NSParagraphStyle
    public let blankLineStyle: NSParagraphStyle
    private var cache: [MarkdownStyle: [NSAttributedString.Key: Any]] = [:]

    public init(look: WritingLook, palette: WritingPalette = WritingPalette()) {
        self.look = look
        self.palette = palette
        paragraphStyle = look.paragraphStyle
        blankLineStyle = look.blankLineStyle
    }

    public var plainAttributes: [NSAttributedString.Key: Any] { attributes(for: []) }

    public func restyleAll(_ storage: NSTextStorage) {
        storage.beginEditing()
        restyle(storage, around: NSRange(location: 0, length: storage.length))
        storage.endEditing()
    }

    @discardableResult
    public func restyle(_ storage: NSTextStorage, around range: NSRange) -> NSRange {
        let all = storage.string as NSString
        let safe = NSRange(location: min(range.location, all.length),
                           length: min(range.length, all.length - min(range.location, all.length)))
        let lines = all.paragraphRange(for: safe)
        guard lines.length > 0 else { return lines }
        let text = all.substring(with: lines)
        let styles = Self.styles(of: text, length: lines.length)
        var start = 0
        while start < styles.count {
            var end = start + 1
            while end < styles.count, styles[end] == styles[start] { end += 1 }
            storage.setAttributes(attributes(for: styles[start]),
                                  range: NSRange(location: lines.location + start, length: end - start))
            start = end
        }
        spaceLines(storage, lines, in: all)
        return lines
    }

    private func spaceLines(_ storage: NSTextStorage, _ lines: NSRange, in text: NSString) {
        var location = lines.location
        if location > 0 {
            location = text.paragraphRange(for: NSRange(location: location - 1, length: 0)).location
        }
        let end = NSMaxRange(lines)
        while location < end {
            let line = text.paragraphRange(for: NSRange(location: location, length: 0))
            let next = NSMaxRange(line)
            let close = Self.isBlank(line, in: text)
                || (next < text.length && Self.isBlank(text.paragraphRange(for: NSRange(location: next, length: 0)), in: text))
            storage.addAttribute(.paragraphStyle, value: close ? blankLineStyle : paragraphStyle, range: line)
            guard next > location else { break }
            location = next
        }
    }

    static func isBlank(_ line: NSRange, in text: NSString) -> Bool {
        for i in line.location..<NSMaxRange(line) {
            switch text.character(at: i) {
            case 0x20, 0x09, 0x0A, 0x0D, 0x2028, 0x2029: continue
            default: return false
            }
        }
        return true
    }

    static func styles(of text: String, length: Int) -> [MarkdownStyle] {
        var styles = [MarkdownStyle](repeating: [], count: length)
        var units: [UInt16]?
        for span in markdownSpans(text: text) {
            let start = min(Int(span.start), length)
            let end = min(Int(span.end), length)
            guard start < end else { continue }
            if span.kind == .heading {
                if units == nil { units = Array(text.utf16) }
                let hash = UInt16(UInt8(ascii: "#"))
                var level = 0
                if let units {
                    var i = start
                    while i < end, units[i] == UInt16(UInt8(ascii: " ")) { i += 1 }
                    while i < end, units[i] == hash, level < 6 { level += 1; i += 1 }
                }
                for i in start..<end { styles[i].headingLevel = max(level, 1) }
            } else {
                let bit = MarkdownStyle(span.kind)
                for i in start..<end { styles[i].formUnion(bit) }
            }
        }
        return styles
    }

    public func attributes(for style: MarkdownStyle) -> [NSAttributedString.Key: Any] {
        if let made = cache[style] { return made }
        let fonts = look.fonts
        let heading = style.headingLevel
        let bold = style.contains(.bold) || heading > 0
        let italic = style.contains(.italic) || style.contains(.quote)
        var font = style.contains(.code) ? fonts.code : fonts.face(bold: bold, italic: italic)
        let scale = WritingLook.headingScale(heading)
        if scale != 1 {
            font = NSFont(descriptor: font.fontDescriptor, size: font.pointSize * scale) ?? font
        }
        var made: [NSAttributedString.Key: Any] = [
            .font: font,
            .paragraphStyle: paragraphStyle,
            .foregroundColor: style.contains(.marks) ? palette.marks
                : style.contains(.quote) ? palette.quote : palette.text,
            .markdownStyle: NSNumber(value: style.rawValue),
        ]
        if !style.contains(.code) {
            if italic, fonts.syntheticItalic { made[.obliqueness] = 0.18 }
            if bold, fonts.syntheticBold { made[.strokeWidth] = -3 }
        }
        if style.contains(.code) { made[.backgroundColor] = palette.codeBackground }
        if style.contains(.strike) { made[.strikethroughStyle] = NSUnderlineStyle.single.rawValue }
        cache[style] = made
        return made
    }

    public static func describe(_ storage: NSAttributedString) -> String {
        var ranges: [String: [NSRange]] = [:]
        storage.enumerateAttribute(.markdownStyle, in: NSRange(location: 0, length: storage.length)) { value, range, _ in
            guard let raw = (value as? NSNumber)?.uint16Value else { return }
            let style = MarkdownStyle(rawValue: raw)
            var names: [String] = []
            if style.headingLevel > 0 { names.append("heading\(style.headingLevel)") }
            for (bit, name) in [(MarkdownStyle.bold, "bold"), (.italic, "italic"), (.quote, "quote"),
                                (.code, "code"), (.strike, "strike"), (.marks, "marks")]
            where style.contains(bit) {
                names.append(name)
            }
            for name in names {
                var list = ranges[name, default: []]
                if let last = list.last, NSMaxRange(last) == range.location {
                    list[list.count - 1].length += range.length
                } else {
                    list.append(range)
                }
                ranges[name] = list
            }
        }
        return ranges.keys.sorted().map { name in
            ([name] + (ranges[name] ?? []).map { "\($0.location)-\(NSMaxRange($0))" }).joined(separator: " ")
        }.joined(separator: "\n")
    }
}
