import Foundation
import os
import BookshelfFFI

public final class CoreLog: BookshelfFFI.Logger {
    private let osLog: os.Logger

    public init(subsystem: String) {
        osLog = os.Logger(subsystem: subsystem, category: "core")
    }

    public func log(level: LogLevel, target: String, message: String) {
        switch level {
        case .error:
            osLog.error("\(target, privacy: .public): \(message, privacy: .public)")
        case .warn:
            osLog.warning("\(target, privacy: .public): \(message, privacy: .public)")
        case .info:
            osLog.info("\(target, privacy: .public): \(message, privacy: .public)")
        }
    }

    public static func start(subsystem: String) {
        setLogger(logger: CoreLog(subsystem: subsystem))
    }
}
