import AppKit
import SwiftUI
import BookshelfKit

enum Typeface {
    static let serifFamily = "Source Serif 4"
    static let duoFamily = "iA Writer Duo S"

    static func title(_ font: HeadingFont, size: CGFloat, weight: Font.Weight = .bold) -> Font {
        switch font {
        case .serif: .custom(serifFamily, size: size).weight(weight)
        case .sans: .system(size: size, weight: weight)
        }
    }

    static func text(_ font: HeadingFont, size: CGFloat) -> Font {
        switch font {
        case .serif: .custom(serifFamily, size: size)
        case .sans: .system(size: size)
        }
    }

    static func writing(_ font: WritingFont, size: CGFloat) -> Font {
        switch font {
        case .iaDuo: .custom(duoFamily, size: size)
        case .serif: .custom(serifFamily, size: size)
        case .sans: .system(size: size)
        case .mono: .system(size: size, design: .monospaced)
        }
    }

    @MainActor
    static func writingFonts(_ font: WritingFont, size: CGFloat) -> WritingFonts {
        let mono = NSFont.monospacedSystemFont(ofSize: size, weight: .regular)
        let regular: NSFont
        switch font {
        case .iaDuo: regular = family(duoFamily, size: size) ?? mono
        case .serif: regular = family(serifFamily, size: size) ?? .systemFont(ofSize: size)
        case .sans: regular = .systemFont(ofSize: size)
        case .mono: regular = mono
        }
        let code = font == .iaDuo || font == .mono
            ? regular : NSFont.monospacedSystemFont(ofSize: (size * 0.9).rounded(), weight: .regular)
        return WritingFonts(regular: regular, code: code)
    }

    @MainActor
    private static func family(_ name: String, size: CGFloat) -> NSFont? {
        NSFontManager.shared.font(withFamily: name, traits: [], weight: 5, size: size)
    }

    static func code(size: CGFloat) -> Font {
        .system(size: size * 0.9, design: .monospaced)
    }
}

extension ProfileSettings {
    var textSize: CGFloat { CGFloat(writingSize) }
}

extension PageLayout {
    var columnPoints: CGFloat { CGFloat(columnWidth) * 0.75 }
    var wrapPoints: CGFloat { CGFloat(wrapGap) * 0.75 }
    var linePoints: CGFloat { CGFloat(lineGap) * 0.75 }
}
