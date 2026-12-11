import Foundation
import BookshelfFFI

public enum BuildChannel {
    public static func channel(infoValue: Any?) -> Channel {
        (infoValue as? String) == "Stable" ? .stable : .preview
    }

    public static let current = channel(infoValue: Bundle.main.object(forInfoDictionaryKey: "BookshelfChannel"))

    public static func appName(_ channel: Channel) -> String {
        channel == .stable ? "Bookshelf" : "Bookshelf Preview"
    }
}
