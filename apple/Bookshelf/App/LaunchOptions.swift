import Foundation
import BookshelfKit

struct LaunchOptions: Sendable {
    enum JournalChoice: Sendable {
        case own
        case fresh
        case demo
    }

    var journal: JournalChoice = .own
    var appearance: Theme?
    var windowSize: CGSize?
    var failSaves = false
    var failRescue = false
    var styleProbe = false

    static let current = LaunchOptions(arguments: CommandLine.arguments)

    init(arguments: [String]) {
        if arguments.contains("-BookshelfDemoJournal") {
            journal = .demo
        } else if arguments.contains("-BookshelfFreshJournal") {
            journal = .fresh
        }
        guard journal != .own else { return }
        #if DEBUG
        styleProbe = arguments.contains("-BookshelfStyleProbe")
        failSaves = arguments.contains("-BookshelfFailSaves")
        failRescue = failSaves && arguments.contains("-BookshelfFailRescue")
        #endif
        switch Self.value(after: "-BookshelfAppearance", in: arguments) {
        case "light": appearance = .light
        case "dark": appearance = .dark
        default: break
        }
        if let size = Self.value(after: "-BookshelfWindowSize", in: arguments) {
            let parts = size.split(separator: "x").compactMap { Double($0) }
            if parts.count == 2, (400...4000).contains(parts[0]), (300...3000).contains(parts[1]) {
                windowSize = CGSize(width: parts[0], height: parts[1])
            }
        }
    }

    private static func value(after flag: String, in arguments: [String]) -> String? {
        guard let i = arguments.firstIndex(of: flag), arguments.indices.contains(i + 1) else { return nil }
        return arguments[i + 1]
    }

    func openJournal() throws -> JournalWorker {
        switch journal {
        case .own:
            return try JournalWorker(channel: BuildChannel.current)
        case .fresh, .demo:
            let dir = FileManager.default.temporaryDirectory
                .appendingPathComponent("journal-\(UUID().uuidString)", isDirectory: true)
            return try JournalWorker(directory: dir)
        }
    }
}
