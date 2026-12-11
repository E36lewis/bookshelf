import Foundation
import BookshelfFFI

public enum JournalDate {
    public static func string(from date: Date, calendar: Calendar = .current) -> String {
        let c = calendar.dateComponents([.year, .month, .day], from: date)
        return "\(padded(c.year ?? 0, 4))-\(padded(c.month ?? 0, 2))-\(padded(c.day ?? 0, 2))"
    }

    private static func padded(_ n: Int, _ width: Int) -> String {
        let digits = String(n)
        return String(repeating: "0", count: max(0, width - digits.count)) + digits
    }

    public static func date(from string: String, calendar: Calendar = .current) -> Date? {
        let parts = string.split(separator: "-", omittingEmptySubsequences: false)
        guard string.count == 10, parts.count == 3, parts[0].count == 4,
              string.allSatisfy({ $0 == "-" || ("0"..."9").contains($0) }),
              let year = Int(parts[0]), let month = Int(parts[1]), let day = Int(parts[2])
        else { return nil }
        guard let date = calendar.date(from: DateComponents(year: year, month: month, day: day))
        else { return nil }
        let back = calendar.dateComponents([.year, .month, .day], from: date)
        guard back.year == year, back.month == month, back.day == day else { return nil }
        return date
    }

    public static func utcOffsetMinutes(at date: Date = Date(), calendar: Calendar = .current) -> Int32 {
        Int32(calendar.timeZone.secondsFromGMT(for: date) / 60)
    }
}

extension Date {
    public init(unixMilliseconds ms: Int64) {
        self.init(timeIntervalSince1970: TimeInterval(ms) / 1000)
    }
}

extension EntryDetail {
    public var startedDate: Date? { started.flatMap { JournalDate.date(from: $0) } }
    public var finishedDate: Date? { finished.flatMap { JournalDate.date(from: $0) } }
    public var createdAt: Date { Date(unixMilliseconds: createdAtMs) }
    public var updatedAt: Date { Date(unixMilliseconds: updatedAtMs) }
}

extension TextEdit {
    public var range: NSRange { NSRange(location: Int(start), length: max(0, Int(end) - Int(start))) }
    public var newSelection: NSRange {
        NSRange(location: Int(newSelStart), length: max(0, Int(newSelEnd) - Int(newSelStart)))
    }
}

public func formatEdit(text: String, selection: NSRange, action: FormatAction) -> TextEdit? {
    let start = UInt32(clamping: max(selection.location, 0))
    let end = UInt32(clamping: max(selection.location + selection.length, 0))
    return BookshelfFFI.formatEdit(text: text, selStart: start, selEnd: end, action: action)
}

public func listKeyEdit(text: String, selection: NSRange, key: ListKey) -> TextEdit? {
    let start = UInt32(clamping: max(selection.location, 0))
    let end = UInt32(clamping: max(selection.location + selection.length, 0))
    return BookshelfFFI.listKeyEdit(text: text, selStart: start, selEnd: end, key: key)
}

extension CoreError {
    public var userMessage: String {
        switch self {
        case let .Database(message), let .Network(message), let .Io(message),
             let .NotFound(message), let .Invalid(message):
            return message
        case let .NewerJournal(_, _, message):
            return message
        }
    }
}
