import XCTest
@testable import BookshelfKit

final class BuildChannelTests: XCTestCase {
    func testOnlyStableIsARelease() {
        XCTAssertEqual(BuildChannel.channel(infoValue: "Stable"), .stable)
        let others: [Any?] = [nil, "", "Preview", "stable", " Stable", "Release", 1]
        for value in others {
            XCTAssertEqual(BuildChannel.channel(infoValue: value), .preview, String(describing: value))
        }
        XCTAssertEqual(BuildChannel.current, .preview)
    }

    func testNames() {
        XCTAssertEqual(BuildChannel.appName(.stable), "Bookshelf")
        XCTAssertEqual(BuildChannel.appName(.preview), "Bookshelf Preview")
    }
}
