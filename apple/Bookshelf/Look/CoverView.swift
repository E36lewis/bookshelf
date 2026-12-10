import AppKit
import ImageIO
import SwiftUI

final class CoverCache: @unchecked Sendable {
    static let shared = CoverCache()

    private let cache = NSCache<NSString, CGImage>()

    private init() {
        cache.countLimit = 400
    }

    func thumbnail(at path: String, pixels: Int) async -> CGImage? {
        let key = "\(pixels)|\(path)" as NSString
        if let hit = cache.object(forKey: key) { return hit }
        let image = await Task.detached(priority: .utility) {
            Self.decode(path, pixels: pixels)
        }.value
        if let image { cache.setObject(image, forKey: key) }
        return image
    }

    func thumbnail(of data: Data, pixels: Int) async -> CGImage? {
        await Task.detached(priority: .utility) { () -> CGImage? in
            guard let source = CGImageSourceCreateWithData(data as CFData, [kCGImageSourceShouldCache: false] as CFDictionary)
            else { return nil }
            return Self.thumbnail(of: source, pixels: pixels)
        }.value
    }

    private static func decode(_ path: String, pixels: Int) -> CGImage? {
        let url = URL(fileURLWithPath: path)
        guard let source = CGImageSourceCreateWithURL(url as CFURL, [kCGImageSourceShouldCache: false] as CFDictionary)
        else { return nil }
        return thumbnail(of: source, pixels: pixels)
    }

    private static func thumbnail(of source: CGImageSource, pixels: Int) -> CGImage? {
        let options: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceShouldCacheImmediately: true,
            kCGImageSourceThumbnailMaxPixelSize: max(pixels, 16),
        ]
        return CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary)
    }
}

struct CoverView: View {
    let path: String?
    let title: String
    var author: String?
    let width: CGFloat

    @Environment(\.displayScale) private var scale
    @State private var image: CGImage?

    private var height: CGFloat { (width * 1.5).rounded() }

    var body: some View {
        CoverFrame(image: image, title: title, author: author, width: width)
            .task(id: path) {
                guard let path else {
                    image = nil
                    return
                }
                image = await CoverCache.shared.thumbnail(at: path, pixels: Int(height * scale))
            }
    }
}

struct SearchCoverView: View {
    let coverId: Int64?
    let title: String
    let width: CGFloat

    @Environment(AppModel.self) private var model
    @Environment(\.displayScale) private var scale
    @State private var image: CGImage?

    var body: some View {
        CoverFrame(image: image, title: title, author: nil, width: width)
            .task(id: coverId) {
                image = nil
                guard let coverId else { return }
                let pixels = Int((width * 1.5 * scale).rounded())
                let model = model
                guard let data = await SearchCoverLoads.shared.run({ await model.searchCover(coverId) }),
                    !Task.isCancelled
                else { return }
                image = await CoverCache.shared.thumbnail(of: data, pixels: pixels)
            }
    }
}

actor SearchCoverLoads {
    static let shared = SearchCoverLoads()
    private let limit = 3
    private var running = 0
    private var waiting: [CheckedContinuation<Void, Never>] = []

    func run<T: Sendable>(_ load: @Sendable () async -> T?) async -> T? {
        if running < limit {
            running += 1
        } else {
            await withCheckedContinuation { waiting.append($0) }
        }
        defer {
            if waiting.isEmpty { running -= 1 } else { waiting.removeFirst().resume() }
        }
        guard !Task.isCancelled else { return nil }
        return await load()
    }
}

private struct CoverFrame: View {
    let image: CGImage?
    let title: String
    let author: String?
    let width: CGFloat

    private var height: CGFloat { (width * 1.5).rounded() }

    var body: some View {
        ZStack(alignment: .leading) {
            if let image {
                Image(decorative: image, scale: 1)
                    .resizable()
                    .aspectRatio(contentMode: .fill)
                    .frame(width: width, height: height)
            } else {
                CoverPlaceholder(title: title, author: author, width: width)
            }
            Rectangle().fill(.white.opacity(0.18)).frame(width: max(1, width * 0.025))
        }
        .frame(width: width, height: height)
        .clipShape(UnevenRoundedRectangle(
            topLeadingRadius: min(3, width * 0.03), bottomLeadingRadius: min(3, width * 0.03),
            bottomTrailingRadius: min(6, width * 0.08), topTrailingRadius: min(6, width * 0.08)))
        .shadow(color: .black.opacity(0.25), radius: 4, y: 2)
        .accessibilityHidden(true)
    }
}

struct CoverPlaceholder: View {
    let title: String
    var author: String?
    let width: CGFloat

    private static let colors: [(Color, Color)] = [
        (Color(red: 0.42, green: 0.51, blue: 0.45), Color(red: 0.31, green: 0.40, blue: 0.35)),
        (Color(red: 0.62, green: 0.42, blue: 0.35), Color(red: 0.50, green: 0.32, blue: 0.27)),
        (Color(red: 0.36, green: 0.43, blue: 0.56), Color(red: 0.26, green: 0.32, blue: 0.45)),
        (Color(red: 0.53, green: 0.40, blue: 0.53), Color(red: 0.41, green: 0.30, blue: 0.42)),
        (Color(red: 0.66, green: 0.55, blue: 0.33), Color(red: 0.53, green: 0.43, blue: 0.24)),
        (Color(red: 0.30, green: 0.50, blue: 0.53), Color(red: 0.21, green: 0.39, blue: 0.42)),
    ]

    private var palette: (Color, Color) {
        let sum = title.unicodeScalars.reduce(0) { ($0 &* 31 &+ Int($1.value)) & 0xFFFF }
        return Self.colors[sum % Self.colors.count]
    }

    var body: some View {
        let (top, bottom) = palette
        ZStack {
            LinearGradient(colors: [top, bottom], startPoint: .top, endPoint: .bottom)
            if width >= 80 {
                VStack(spacing: width * 0.06) {
                    Text(title)
                        .font(.custom(Typeface.serifFamily, size: width * 0.11).weight(.bold))
                        .multilineTextAlignment(.center)
                        .lineLimit(4)
                        .minimumScaleFactor(0.7)
                    Rectangle().frame(width: width * 0.2, height: 1).opacity(0.6)
                    if let author {
                        Text(author)
                            .font(.custom(Typeface.serifFamily, size: width * 0.075))
                            .lineLimit(2)
                            .multilineTextAlignment(.center)
                            .opacity(0.85)
                    }
                }
                .foregroundStyle(.white)
                .padding(width * 0.1)
            } else {
                Text(String(title.prefix(1)))
                    .font(.custom(Typeface.serifFamily, size: width * 0.45).weight(.bold))
                    .foregroundStyle(.white.opacity(0.9))
            }
        }
    }
}
