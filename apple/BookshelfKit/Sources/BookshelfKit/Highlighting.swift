import Foundation

public func highlightRanges(in text: String) -> [(kind: StyleKind, range: NSRange)] {
    markdownSpans(text: text).map { span in
        (span.kind, NSRange(location: Int(span.start), length: Int(span.end - span.start)))
    }
}
