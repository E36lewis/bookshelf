import AppKit

public struct WritingFonts: Equatable {
    public var regular: NSFont
    public var bold: NSFont
    public var italic: NSFont
    public var boldItalic: NSFont
    public var code: NSFont
    public var syntheticBold: Bool
    public var syntheticItalic: Bool

    @MainActor
    public init(regular: NSFont, code: NSFont? = nil) {
        let bold = Self.variant(of: regular, .boldFontMask)
        let italic = Self.variant(of: regular, .italicFontMask)
        self.regular = regular
        self.bold = bold ?? regular
        self.italic = italic ?? regular
        self.boldItalic = bold.flatMap { Self.variant(of: $0, .italicFontMask) }
            ?? italic.flatMap { Self.variant(of: $0, .boldFontMask) }
            ?? bold ?? italic ?? regular
        self.code = code ?? regular
        syntheticBold = bold == nil
        syntheticItalic = italic == nil
    }

    @MainActor
    private static func variant(of font: NSFont, _ trait: NSFontTraitMask) -> NSFont? {
        let manager = NSFontManager.shared
        let converted = manager.convert(font, toHaveTrait: trait)
        return manager.traits(of: converted).contains(trait) ? converted : nil
    }

    func face(bold: Bool, italic: Bool) -> NSFont {
        switch (bold, italic) {
        case (false, false): regular
        case (true, false): self.bold
        case (false, true): self.italic
        case (true, true): boldItalic
        }
    }
}

public struct WritingLook: Equatable {
    public var fonts: WritingFonts
    public var lineSpacing: CGFloat
    public var paragraphSpacing: CGFloat

    public init(fonts: WritingFonts, lineSpacing: CGFloat, paragraphSpacing: CGFloat) {
        self.fonts = fonts
        self.lineSpacing = lineSpacing
        self.paragraphSpacing = paragraphSpacing
    }

    public var paragraphStyle: NSParagraphStyle {
        style(spacingBelow: paragraphSpacing)
    }

    public var blankLineStyle: NSParagraphStyle {
        style(spacingBelow: 0)
    }

    private func style(spacingBelow: CGFloat) -> NSParagraphStyle {
        let style = NSMutableParagraphStyle()
        style.lineSpacing = lineSpacing
        style.paragraphSpacing = spacingBelow
        style.lineBreakMode = .byWordWrapping
        return style
    }

    public static func headingScale(_ level: Int) -> CGFloat {
        switch level {
        case 1: 1.4
        case 2: 1.22
        case 3: 1.1
        default: 1
        }
    }
}

public struct WritingPalette {
    public var text: NSColor = .textColor
    public var marks: NSColor = Self.ink(0.4, highContrast: 0.62)
    public var quote: NSColor = Self.ink(0.72, highContrast: 0.86)
    public var codeBackground: NSColor = Self.ink(0.07, highContrast: 0.14)
    public var dimmed: NSColor = Self.ink(0.3, highContrast: 0.5)
    public var prompt: NSColor = .placeholderTextColor

    public init() {}

    public static func ink(_ alpha: CGFloat, highContrast: CGFloat) -> NSColor {
        NSColor(name: nil) { appearance in
            let high = NSWorkspace.shared.accessibilityDisplayShouldIncreaseContrast
            var ink = NSColor.black
            appearance.performAsCurrentDrawingAppearance {
                ink = NSColor.textColor.usingColorSpace(.sRGB) ?? .black
            }
            return ink.withAlphaComponent(high ? highContrast : alpha)
        }
    }
}
