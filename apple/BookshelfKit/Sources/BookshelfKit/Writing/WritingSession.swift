import AppKit
import Observation

@MainActor
@Observable
public final class WritingSession {
    public enum Status: Equatable {
        case saved
        case unsaved
        case saving
        case failed(String)
    }

    public enum Outcome: Equatable {
        case saved
        case rescued(problem: String, file: URL)
        case copied(problem: String, rescueProblem: String)
    }

    public struct Store: Sendable {
        public var save: @Sendable (String) async throws -> UInt32
        public var rescue: @Sendable (String) async throws -> URL
        public var count: @Sendable (String) async -> UInt32

        public init(
            save: @escaping @Sendable (String) async throws -> UInt32,
            rescue: @escaping @Sendable (String) async throws -> URL,
            count: @escaping @Sendable (String) async -> UInt32 = { await JournalWorker.words(in: $0) }
        ) {
            self.save = save
            self.rescue = rescue
            self.count = count
        }
    }

    public let title: String
    public let prompts: String
    public private(set) var words: UInt32
    public private(set) var status: Status = .saved

    @ObservationIgnored public private(set) var text: String
    @ObservationIgnored private var savedText: String
    @ObservationIgnored private var pending: Task<Void, Never>?
    @ObservationIgnored private let delay: Duration
    @ObservationIgnored private let store: Store

    public init(title: String, text: String, words: UInt32, prompts: String, delay: Duration, store: Store) {
        self.title = title
        self.text = text
        self.savedText = text
        self.words = words
        self.prompts = prompts
        self.delay = delay
        self.store = store
    }

    public func update(_ newText: String) {
        text = newText
        if status != .unsaved { status = .unsaved }
        pending?.cancel()
        pending = Task { [weak self, delay] in
            try? await Task.sleep(for: delay)
            guard !Task.isCancelled else { return }
            await self?.save()
        }
    }

    @discardableResult
    public func save() async -> Bool {
        pending?.cancel()
        let snapshot = text
        guard snapshot != savedText else {
            if status != .saved { status = .saved }
            return true
        }
        status = .saving
        do {
            let counted = try await store.save(snapshot)
            savedText = snapshot
            words = counted
            if text == snapshot { status = .saved } else if status == .saving { status = .unsaved }
            return true
        } catch {
            status = .failed(Self.message(for: error))
            let counted = await store.count(snapshot)
            if text == snapshot { words = counted }
            return false
        }
    }

    public func finish(pasteboard: NSPasteboard = .general) async -> Outcome {
        if await save() { return .saved }
        let problem = failure ?? "Something went wrong."
        do {
            return .rescued(problem: problem, file: try await store.rescue(text))
        } catch {
            pasteboard.clearContents()
            pasteboard.setString(text, forType: .string)
            return .copied(problem: problem, rescueProblem: Self.message(for: error))
        }
    }

    public var failure: String? {
        if case .failed(let message) = status { return message }
        return nil
    }

    public var statusText: String {
        switch status {
        case .saved: "Saved"
        case .unsaved, .saving: "Saving…"
        case .failed(let message): "Not saved: \(message)"
        }
    }

    private static func message(for error: Error) -> String {
        (error as? CoreError)?.userMessage ?? "Something went wrong."
    }
}

extension Wording {
    public static func notSaved(_ title: String) -> String {
        "Your summary of “\(title)” couldn't be saved"
    }

    public static func rescue(_ outcome: WritingSession.Outcome) -> String {
        switch outcome {
        case .saved:
            return ""
        case let .rescued(problem, file):
            return "\(problem)\n\nBookshelf kept a copy of your text in its recovery folder, "
                + "as “\(file.lastPathComponent)”. Nothing was lost."
        case let .copied(problem, rescueProblem):
            let why = rescueProblem.hasSuffix(".") ? String(rescueProblem.dropLast()) : rescueProblem
            return "\(problem)\n\nA recovery copy couldn't be written either (\(why)), so your text was "
                + "copied to the clipboard. Paste it somewhere safe before closing Bookshelf."
        }
    }
}
