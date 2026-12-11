import AppKit
import SwiftUI

@MainActor
@Observable
final class WritingPreferences {
    struct Values: Equatable {
        var checkSpelling: Bool
        var checkGrammar: Bool
        var correctSpelling: Bool
        var smartCopyPaste: Bool
        var smartQuotes: Bool
        var smartDashes: Bool
        var textReplacement: Bool
    }

    var values: Values {
        didSet { if values != oldValue { store() } }
    }

    private let defaults: UserDefaults
    private static let prefix = "writing."

    init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
        func flag(_ key: String, _ fallback: Bool) -> Bool {
            defaults.object(forKey: Self.prefix + key) as? Bool ?? fallback
        }
        values = Values(
            checkSpelling: flag("checkSpelling", true),
            checkGrammar: flag("checkGrammar", false),
            correctSpelling: flag("correctSpelling", NSSpellChecker.isAutomaticSpellingCorrectionEnabled),
            smartCopyPaste: flag("smartCopyPaste", true),
            smartQuotes: flag("smartQuotes", false),
            smartDashes: flag("smartDashes", false),
            textReplacement: flag("textReplacement", false))
    }

    private func store() {
        let all: [(String, Bool)] = [
            ("checkSpelling", values.checkSpelling), ("checkGrammar", values.checkGrammar),
            ("correctSpelling", values.correctSpelling), ("smartCopyPaste", values.smartCopyPaste),
            ("smartQuotes", values.smartQuotes), ("smartDashes", values.smartDashes),
            ("textReplacement", values.textReplacement),
        ]
        for (key, value) in all { defaults.set(value, forKey: Self.prefix + key) }
    }

    func binding(_ key: WritableKeyPath<Values, Bool>) -> Binding<Bool> {
        Binding(get: { self.values[keyPath: key] }, set: { self.values[keyPath: key] = $0 })
    }
}

extension WritingPreferences.Values {
    @MainActor
    init(_ view: NSTextView) {
        self.init(
            checkSpelling: view.isContinuousSpellCheckingEnabled,
            checkGrammar: view.isGrammarCheckingEnabled,
            correctSpelling: view.isAutomaticSpellingCorrectionEnabled,
            smartCopyPaste: view.smartInsertDeleteEnabled,
            smartQuotes: view.isAutomaticQuoteSubstitutionEnabled,
            smartDashes: view.isAutomaticDashSubstitutionEnabled,
            textReplacement: view.isAutomaticTextReplacementEnabled)
    }

    @MainActor
    func apply(to view: NSTextView) {
        if view.isContinuousSpellCheckingEnabled != checkSpelling { view.isContinuousSpellCheckingEnabled = checkSpelling }
        if view.isGrammarCheckingEnabled != checkGrammar { view.isGrammarCheckingEnabled = checkGrammar }
        if view.isAutomaticSpellingCorrectionEnabled != correctSpelling {
            view.isAutomaticSpellingCorrectionEnabled = correctSpelling
        }
        if view.smartInsertDeleteEnabled != smartCopyPaste { view.smartInsertDeleteEnabled = smartCopyPaste }
        if view.isAutomaticQuoteSubstitutionEnabled != smartQuotes { view.isAutomaticQuoteSubstitutionEnabled = smartQuotes }
        if view.isAutomaticDashSubstitutionEnabled != smartDashes { view.isAutomaticDashSubstitutionEnabled = smartDashes }
        if view.isAutomaticTextReplacementEnabled != textReplacement {
            view.isAutomaticTextReplacementEnabled = textReplacement
        }
    }
}
