import BookshelfFFI

public enum FormatCommand: CaseIterable, Hashable, Sendable {
    case bold, italic, strikethrough, code
    case heading1, heading2, heading3
    case quote, bulletedList, numberedList
    case link

    public var title: String {
        switch self {
        case .bold: "Bold"
        case .italic: "Italic"
        case .strikethrough: "Strikethrough"
        case .code: "Code"
        case .heading1: "Heading 1"
        case .heading2: "Heading 2"
        case .heading3: "Heading 3"
        case .quote: "Quote"
        case .bulletedList: "Bulleted List"
        case .numberedList: "Numbered List"
        case .link: "Link"
        }
    }

    public var action: FormatAction {
        switch self {
        case .bold: .bold
        case .italic: .italic
        case .strikethrough: .strike
        case .code: .code
        case .heading1: .heading(level: 1)
        case .heading2: .heading(level: 2)
        case .heading3: .heading(level: 3)
        case .quote: .quote
        case .bulletedList: .bullets
        case .numberedList: .numbered
        case .link: .link
        }
    }

    public var systemImage: String {
        switch self {
        case .bold: "bold"
        case .italic: "italic"
        case .strikethrough: "strikethrough"
        case .code: "chevron.left.forwardslash.chevron.right"
        case .heading1: "1.square"
        case .heading2: "2.square"
        case .heading3: "3.square"
        case .quote: "text.quote"
        case .bulletedList: "list.bullet"
        case .numberedList: "list.number"
        case .link: "link"
        }
    }

    public var shortcutTitle: String? {
        switch self {
        case .bold: MenuShortcuts.bold
        case .italic: MenuShortcuts.italic
        case .link: MenuShortcuts.link
        default: nil
        }
    }

    public static let groups: [[FormatCommand]] = [
        [.bold, .italic, .strikethrough, .code],
        [.heading1, .heading2, .heading3],
        [.quote, .bulletedList, .numberedList],
        [.link],
    ]

    public static let headings: [FormatCommand] = [.heading1, .heading2, .heading3]
}
