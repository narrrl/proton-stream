import CryptoKit
import ImageIO
import SwiftUI
import UIKit

/// One file to pull Proton's own thumbnail from when no provider poster exists.
///
/// Proton renders a thumbnail per file, so any episode of a show is a frame of
/// the right show — the desktop client picks the first for the same reason.
struct ThumbnailSource: Hashable, Sendable {
    let shareId: String
    let volumeId: String
    let linkId: String
    /// The cover of the title the file stands for, rather than a picture of
    /// this one file.
    var poster = false

    var key: String { "\(shareId)/\(linkId)\(poster ? "#poster" : "")" }
}

extension TitleRecord {
    /// What the first episode of a title offers as a poster. Metadata lookups
    /// are off by default, so for a freshly crawled library this is the only
    /// artwork there is.
    var thumbnailSource: ThumbnailSource? {
        seasons.lazy.compactMap(\.episodes.first).first.map {
            ThumbnailSource(shareId: $0.shareId, volumeId: $0.volumeId, linkId: $0.linkId, poster: true)
        }
    }
}

extension EpisodeRecord {
    var thumbnailSource: ThumbnailSource { ThumbnailSource(shareId: shareId, volumeId: volumeId, linkId: linkId) }
}

/// HTTPS-only artwork, cropped to whatever frame its parent gives it.
///
/// `fallback` is used only when there is no provider artwork or it fails to
/// load, which — with metadata off — is the common case rather than the rare
/// one. Until either answers, the box shimmers as a skeleton; when neither has
/// anything, it shows `ArtworkPlaceholder` rather than an empty card — without
/// initials when `labelled` is false, for art with the name already over it.
///
/// Art that arrives fades in over the skeleton, as on Android; art already
/// decoded is drawn in the first frame and has nothing to fade.
struct RemoteArtwork: View {
    let url: String?
    let description: String
    var fallback: ThumbnailSource?
    var labelled = true
    /// Told the picture's colour once it has arrived — see `pictureMood`.
    var onMood: ((UInt32) -> Void)?
    @State private var load: ArtworkLoad
    /// Which request `load` answers. SwiftUI keeps this view's state when the
    /// same tile is handed another picture — a match corrected, metadata
    /// arriving after a crawl — and without this the old picture stayed.
    @State private var shownFor: Request?

    init(
        _ url: String?,
        _ description: String,
        fallback: ThumbnailSource? = nil,
        labelled: Bool = true,
        onMood: ((UInt32) -> Void)? = nil
    ) {
        self.url = url
        self.description = description
        self.fallback = fallback
        self.labelled = labelled
        self.onMood = onMood
        // A poster already decoded draws in the first frame, so scrolling back
        // over the grid does not flash a skeleton per tile.
        let cached = ArtworkLoader.shared.cached(url: url, fallback: fallback)
        _load = State(initialValue: cached.map(ArtworkLoad.loaded) ?? .pending)
        _shownFor = State(initialValue: cached == nil ? nil : Request(url: url, fallback: fallback))
    }

    var body: some View {
        Color.clear
            .overlay {
                switch load {
                case .pending:
                    Skeleton().transition(.opacity)
                case .missing:
                    ArtworkPlaceholder(name: description, labelled: labelled).transition(.opacity)
                case let .loaded(image):
                    Image(uiImage: image).resizable().scaledToFill().transition(.opacity)
                }
            }
            .clipped()
            .accessibilityElement()
            .accessibilityLabel(description)
            .task(id: Request(url: url, fallback: fallback)) {
                let request = Request(url: url, fallback: fallback)
                let loader = ArtworkLoader.shared
                // The provider's picture, decoded already: nothing to fetch.
                // With no provider picture asked for, the same of the fallback.
                if let ready = url == nil ? loader.cached(url: nil, fallback: fallback) : loader.cachedRemote(url) {
                    load = .loaded(ready)
                    shownFor = request
                    report(ready)
                    return
                }
                // Another request's picture is on screen: put this one's
                // fallback, if decoded, or the skeleton in its place while the
                // provider's is fetched — a cached Proton thumbnail must not
                // stand in for a poster that has just become available.
                if shownFor != request {
                    load = loader.cached(url: nil, fallback: fallback).map(ArtworkLoad.loaded) ?? .pending
                    shownFor = request
                }
                let loaded = await loader.artwork(url: url, fallback: fallback)
                if Task.isCancelled { return }
                withAnimation(Motion.arrive) { load = loaded.map(ArtworkLoad.loaded) ?? .missing }
                if let loaded { report(loaded) }
            }
    }

    private func report(_ image: UIImage) {
        guard let onMood, let mood = moodOf(image) else { return }
        onMood(mood)
    }

    private struct Request: Hashable {
        let url: String?
        let fallback: ThumbnailSource?
    }
}

/// A picture squeezed to this many pixels a side is still its colours, and a
/// few hundred values to average — Android's `MOOD_EDGE`.
private let moodEdge = 24

/// The colour a picture leaves behind, as `0xAARRGGBB`: the shared
/// `appearance::mood`, over the picture squeezed to `moodEdge` pixels a side.
func moodOf(_ image: UIImage) -> UInt32? {
    guard let cgImage = image.cgImage else { return nil }
    var bytes = [UInt8](repeating: 0, count: moodEdge * moodEdge * 4)
    let drawn: Bool = bytes.withUnsafeMutableBytes { buffer in
        guard let context = CGContext(
            data: buffer.baseAddress,
            width: moodEdge,
            height: moodEdge,
            bitsPerComponent: 8,
            bytesPerRow: moodEdge * 4,
            space: CGColorSpaceCreateDeviceRGB(),
            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
        ) else { return false }
        context.interpolationQuality = .medium
        context.draw(cgImage, in: CGRect(x: 0, y: 0, width: moodEdge, height: moodEdge))
        return true
    }
    guard drawn else { return nil }
    let pixels: [UInt32] = stride(from: 0, to: bytes.count, by: 4).map { index in
        let alpha = UInt32(bytes[index + 3])
        // Premultiplied as drawn; the average wants the colour itself.
        let channel = { (value: UInt8) -> UInt32 in
            alpha == 0 ? 0 : min(255, UInt32(value) * 255 / alpha)
        }
        return alpha << 24 | channel(bytes[index]) << 16 | channel(bytes[index + 1]) << 8 | channel(bytes[index + 2])
    }
    return pictureMood(pixels: pixels)
}

extension Scheme {
    /// The page colour tinted by a picture's `mood`, for the veils over that
    /// picture — the shared `appearance::mood_veil`. The page colour itself
    /// until the mood is known.
    func veil(_ mood: UInt32?) -> Color {
        guard let mood else { return background }
        return argb(moodVeil(background: backgroundArgb, mood: mood, light: light))
    }
}

/// A title's art across the top of a page: its backdrop, or with none, its
/// poster as a wash of its own colours — blurred, so it reads as the poster's
/// light rather than a blown-up slice of it. The desktop's `Fit::Ambient`.
struct Backdrop: View {
    let title: TitleRecord
    var onMood: ((UInt32) -> Void)?

    var body: some View {
        let wash = title.backdropUrl == nil && title.posterUrl != nil
        RemoteArtwork(
            title.backdropUrl ?? title.posterUrl,
            title.displayName,
            fallback: title.thumbnailSource,
            labelled: false,
            onMood: onMood
        )
            .blur(radius: wash ? 24 : 0, opaque: true)
    }
}

/// A title's logo — its name as lettering — in place of `fallback`, once it
/// has loaded. `fallback` stands until then, and for good when there is none,
/// so a title without a logo looks as it always did and one with a logo only
/// gains.
///
/// Trimmed to what is not transparent before it is drawn: TVDB pads every
/// clear logo to a square, and the padding would otherwise decide its size
/// and place.
///
/// `maxWidth` and `maxHeight` bound the logo only; the fallback takes the room
/// it always did.
struct RemoteLogo<Fallback: View>: View {
    let url: String?
    let description: String
    let maxWidth: CGFloat
    let maxHeight: CGFloat
    let fallback: () -> Fallback
    @State private var logo: UIImage?

    init(
        _ url: String?,
        _ description: String,
        maxWidth: CGFloat,
        maxHeight: CGFloat,
        @ViewBuilder fallback: @escaping () -> Fallback
    ) {
        self.url = url
        self.description = description
        self.maxWidth = maxWidth
        self.maxHeight = maxHeight
        self.fallback = fallback
        _logo = State(initialValue: ArtworkLoader.shared.cachedLogo(url))
    }

    var body: some View {
        Group {
            if let logo {
                Image(uiImage: logo)
                    .resizable()
                    .scaledToFit()
                    .frame(maxWidth: maxWidth, maxHeight: maxHeight, alignment: .bottomLeading)
                    .accessibilityLabel(description)
                    .transition(.opacity)
            } else {
                fallback().transition(.opacity)
            }
        }
        .task(id: url) {
            // A logo kept from another URL, or from before the title lost its
            // logo, is not this one's: start from what the cache has for this.
            let cached = ArtworkLoader.shared.cachedLogo(url)
            if logo !== cached { logo = cached }
            if cached != nil || url == nil { return }
            let loaded = await ArtworkLoader.shared.logo(url)
            if Task.isCancelled { return }
            withAnimation(Motion.arrive) { logo = loaded }
        }
    }
}

/// Inclusive pixel bounds, top-left origin.
struct PixelBounds: Equatable {
    let left: Int
    let top: Int
    let right: Int
    let bottom: Int
}

/// The bounds of the pixels in a row-major `alpha` plane of `width` that are
/// not (nearly) transparent; `nil` when none are. Below the threshold is
/// anti-aliasing haze, not lettering.
func opaqueBounds(alpha: [UInt8], width: Int) -> PixelBounds? {
    var left = Int.max, top = Int.max, right = -1, bottom = -1
    for (index, value) in alpha.enumerated() where value > 8 {
        let x = index % width, y = index / width
        left = min(left, x)
        right = max(right, x)
        top = min(top, y)
        bottom = max(bottom, y)
    }
    return right < 0 ? nil : PixelBounds(left: left, top: top, right: right, bottom: bottom)
}

/// `image` cropped to `opaqueBounds`, or itself when there is nothing to crop.
func trimTransparent(_ image: UIImage) -> UIImage {
    guard let cgImage = image.cgImage else { return image }
    let width = cgImage.width, height = cgImage.height
    var pixels = [UInt8](repeating: 0, count: width * height * 4)
    let drawn = pixels.withUnsafeMutableBytes { buffer -> Bool in
        guard let context = CGContext(
            data: buffer.baseAddress,
            width: width,
            height: height,
            bitsPerComponent: 8,
            bytesPerRow: width * 4,
            space: CGColorSpaceCreateDeviceRGB(),
            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
        ) else { return false }
        context.draw(cgImage, in: CGRect(x: 0, y: 0, width: width, height: height))
        return true
    }
    guard drawn else { return image }
    let alpha = stride(from: 3, to: pixels.count, by: 4).map { pixels[$0] }
    guard let bounds = opaqueBounds(alpha: alpha, width: width),
          bounds != PixelBounds(left: 0, top: 0, right: width - 1, bottom: height - 1)
    else { return image }
    let rect = CGRect(
        x: bounds.left,
        y: bounds.top,
        width: bounds.right - bounds.left + 1,
        height: bounds.bottom - bounds.top + 1
    )
    guard let cropped = cgImage.cropping(to: rect) else { return image }
    return UIImage(cgImage: cropped, scale: image.scale, orientation: image.imageOrientation)
}

private enum ArtworkLoad {
    case pending
    case missing
    case loaded(UIImage)
}

/// How long things take to change: the desktop's `theme::motion`.
enum Motion {
    /// Artwork arriving over its skeleton.
    static let arrive = Animation.easeOut(duration: 0.24)
    /// One pass of a skeleton's highlight.
    static let shimmer = Animation.linear(duration: 1.4).repeatForever(autoreverses: false)
}

/// Something being loaded: the surface tint, with a soft highlight sweeping
/// across it on a diagonal.
///
/// A spinner per tile is a grid of spinners; a shape where the poster will be
/// says what is coming and where, and settles the layout before it arrives.
struct Skeleton: View {
    @Environment(\.scheme) private var scheme
    @State private var sweep: CGFloat = -1

    var body: some View {
        scheme.surfaceVariant
            .overlay {
                GeometryReader { geometry in
                    LinearGradient(
                        colors: [.clear, mix(scheme.surfaceVariant, scheme.onSurface, 0.07), .clear],
                        startPoint: .topLeading,
                        endPoint: .bottomTrailing
                    )
                    .frame(width: geometry.size.width * 1.2)
                    .offset(x: sweep * geometry.size.width)
                }
            }
            .clipped()
            .onAppear { withAnimation(Motion.shimmer) { sweep = 2 } }
    }
}

/// Art for a title that has none: a quiet card in the surface tone, with a
/// hairline and the title's initials. As on Android: a wall of hashed accent
/// gradients read as confetti, and the initials are what tells two apart.
struct ArtworkPlaceholder: View {
    let name: String
    var labelled = true
    @Environment(\.scheme) private var scheme

    var body: some View {
        GeometryReader { geometry in
            scheme.surfaceContainer
                .overlay { Rectangle().strokeBorder(scheme.outlineVariant, lineWidth: 1) }
                .overlay {
                    if labelled {
                        Text(initials(name))
                            .font(.inter(size: min(geometry.size.width, geometry.size.height) * 0.3, semibold: true))
                            .foregroundStyle(scheme.onSurfaceVariant.opacity(0.7))
                            .lineLimit(1)
                    }
                }
        }
    }
}

/// "Oshi no Ko" is "OK", "Akira" is "A": the first letters of up to two
/// capitalised words, so particles and articles in a romanised name do not
/// take a slot. A name with no capitals uses its first two words.
func initials(_ name: String) -> String {
    let words = name
        .split(whereSeparator: { " -_.:".contains($0) })
        .filter { $0.first.map { $0.isLetter || $0.isNumber } ?? false }
    let capitalised = words.filter { $0.first!.isUppercase || $0.first!.isNumber }
    return (capitalised.isEmpty ? words : capitalised).prefix(2).map { $0.first!.uppercased() }.joined()
}

/// `String.hashCode()` from the JVM, over UTF-16 code units.
func javaHash(_ text: String) -> Int32 {
    text.utf16.reduce(Int32(0)) { hash, unit in hash &* 31 &+ Int32(unit) }
}

private extension Int32 {
    /// Kotlin's `mod`: never negative.
    func modulo(_ divisor: Int32) -> Int32 {
        let remainder = self % divisor
        return remainder < 0 ? remainder + divisor : remainder
    }
}

/// The HTTPS-only fetch behind every poster, its disk cache under
/// `Caches/metadata-art`, and Proton's own thumbnails as the fallback.
final class ArtworkLoader: @unchecked Sendable {
    static let shared = ArtworkLoader()

    /// Decoded posters, so scrolling the grid re-reads neither disk nor
    /// decoder. Keyed by artwork URL or by `share/link` for a Proton
    /// thumbnail; the two cannot collide, since one is always an `https:` URL.
    ///
    /// Room for a few screens of posters: at 32 MB it held about eleven, less
    /// than one screen of the grid, so scrolling back re-read and re-decoded
    /// every tile behind a skeleton. NSCache still lets go under memory
    /// pressure.
    private let decoded: NSCache<NSString, UIImage> = {
        let cache = NSCache<NSString, UIImage>()
        cache.totalCostLimit = 80 * 1024 * 1024
        return cache
    }()

    /// Files known to have no Proton thumbnail, so the answer is paid for once.
    /// Deliberately not persisted: a re-upload can add one.
    private var missing = Set<String>()
    private let lock = NSLock()
    /// Loads running now, by what they fetch: a poster asked for by a shelf
    /// and by the grid in the same frame is downloaded and decoded once.
    /// Android's `artLoads`.
    private var inFlight: [String: Task<UIImage?, Never>] = [:]
    /// Bytes written to the disk cache since it was last pruned; the first
    /// write after launch prunes.
    private var unpruned = ArtworkLoader.pruneEveryBytes
    private var pruning = false
    /// Listing and sorting the cache after every write made a cold grid's
    /// burst of posters scale with the cache's size; it may now overshoot its
    /// bound by this much in between.
    private static let pruneEveryBytes = 4 * 1024 * 1024

    private let session: URLSession = {
        let configuration = URLSessionConfiguration.ephemeral
        configuration.timeoutIntervalForRequest = 10
        configuration.urlCache = nil
        return URLSession(configuration: configuration)
    }()

    private static let maxBytes = 12 * 1024 * 1024
    private static let maxCacheBytes = 48 * 1024 * 1024
    /// Longest edge worth decoding: a backdrop across a phone, or lock-screen
    /// art.
    private static let maxEdge = 1024
    /// The same for portrait art, which is a poster: tiles are 108 to about
    /// 216 points wide, so 768 pixels tall covers a phone at 3x and an iPad at
    /// 2x, at a little over half the memory. A poster standing in for a
    /// backdrop is blurred, so it loses nothing there either.
    private static let maxPortraitEdge = 768

    /// The provider's picture alone, if decoded: not the fallback's.
    func cachedRemote(_ url: String?) -> UIImage? {
        guard let url else { return nil }
        return decoded.object(forKey: url as NSString)
    }

    func cached(url: String?, fallback: ThumbnailSource?) -> UIImage? {
        if let url, let image = decoded.object(forKey: url as NSString) { return image }
        if let key = fallback?.key { return decoded.object(forKey: key as NSString) }
        return nil
    }

    func artwork(url: String?, fallback: ThumbnailSource?) async -> UIImage? {
        if let image = await remote(url) { return image }
        return await thumbnail(fallback)
    }

    func cachedLogo(_ url: String?) -> UIImage? {
        guard let url else { return nil }
        return decoded.object(forKey: "logo:\(url)" as NSString)
    }

    /// A title's logo, trimmed to its lettering — see `trimTransparent`.
    func logo(_ url: String?) async -> UIImage? {
        guard let url else { return nil }
        if let image = cachedLogo(url) { return image }
        guard let image = await remote(url) else { return nil }
        let trimmed = trimTransparent(image)
        decoded.setObject(trimmed, forKey: "logo:\(url)" as NSString, cost: trimmed.cost)
        return trimmed
    }

    /// One load per key at a time: a caller asking for what another is
    /// already loading waits for that load. The load is not the caller's
    /// task, so a tile scrolled away does not cancel what another tile waits
    /// on; what it loads lands in the decoded cache either way.
    private func coalesced(_ key: String, _ work: @escaping () async -> UIImage?) async -> UIImage? {
        let task: Task<UIImage?, Never> = lock.withLock {
            if let running = inFlight[key] { return running }
            let task = Task { await work() }
            inFlight[key] = task
            return task
        }
        let image = await task.value
        lock.withLock {
            if inFlight[key] == task { inFlight[key] = nil }
        }
        return image
    }

    /// Provider artwork, from the disk cache or the network.
    func remote(_ requested: String?) async -> UIImage? {
        guard let requested else { return nil }
        if let image = decoded.object(forKey: requested as NSString) { return image }
        return await coalesced(requested) { [self] in
            if let image = decoded.object(forKey: requested as NSString) { return image }
            return await fetchRemote(requested)
        }
    }

    private func fetchRemote(_ requested: String) async -> UIImage? {
        guard let url = URL(string: requested), url.scheme?.lowercased() == "https" else { return nil }
        let directory = Self.directory
        let digest = SHA256.hash(data: Data(requested.utf8)).map { String(format: "%02x", $0) }.joined()
        let cachedFile = directory.appendingPathComponent("\(digest).img")
        let files = FileManager.default
        let fresh = !files.fileExists(atPath: cachedFile.path)
        let bytes: Data
        if fresh {
            guard let downloaded = await download(url) else { return nil }
            bytes = downloaded
        } else {
            guard let read = try? Data(contentsOf: cachedFile) else { return nil }
            bytes = read
        }
        guard let image = Self.decodeSampled(bytes) else { return nil }
        if fresh {
            // Written only once it has decoded: caching the bytes first is what
            // turns one hostile poster into a failure on every launch.
            let temporary = directory.appendingPathComponent("\(digest).part")
            if (try? bytes.write(to: temporary)) != nil {
                try? files.moveItem(at: temporary, to: cachedFile)
                wrote(bytes.count, to: directory)
            }
        } else {
            try? files.setAttributes([.modificationDate: Date()], ofItemAtPath: cachedFile.path)
        }
        decoded.setObject(image, forKey: requested as NSString, cost: image.cost)
        return image
    }

    /// Ask again for every picture that was not there: there is a new place to look.
    func forgetMissing() { lock.withLock { missing.removeAll() } }

    /// Proton's own thumbnail for one file, decoded. A failed call is not
    /// remembered — an unreachable share is transient — but a file with no
    /// thumbnail is, for the session.
    func thumbnail(_ source: ThumbnailSource?) async -> UIImage? {
        guard let source else { return nil }
        let key = source.key
        if let image = decoded.object(forKey: key as NSString) { return image }
        if lock.withLock({ missing.contains(key) }) { return nil }
        return await coalesced("thumbnail:\(key)") { [self] in
            if let image = decoded.object(forKey: key as NSString) { return image }
            return await fetchThumbnail(source)
        }
    }

    private func fetchThumbnail(_ source: ThumbnailSource) async -> UIImage? {
        let key = source.key
        let fetched: Data?
        do {
            fetched = try await NativeRuntime.engine().thumbnail(shareId: source.shareId, linkId: source.linkId, poster: source.poster)
        } catch {
            return nil
        }
        guard let bytes = fetched, let image = Self.decodeSampled(bytes) else {
            lock.withLock { _ = missing.insert(key) }
            return nil
        }
        decoded.setObject(image, forKey: key as NSString, cost: image.cost)
        return image
    }

    /// The body of `url`, or nil when the request fails, leaves HTTPS or runs
    /// past `maxBytes`. Read in the chunks the network delivers: reading it a
    /// byte at a time through `bytes(from:)` was seconds of CPU for a screen
    /// of posters on an old iPad.
    private func download(_ url: URL) async -> Data? {
        let fetch = BoundedFetch(limit: Self.maxBytes)
        let task = session.dataTask(with: url)
        task.delegate = fetch
        return await withTaskCancellationHandler {
            await withCheckedContinuation { continuation in
                fetch.start(task, continuation)
            }
        } onCancel: {
            task.cancel()
        }
    }

    /// Decode within a bound the display can actually use: the compressed size
    /// says nothing about what an image costs decoded.
    private static func decodeSampled(_ bytes: Data) -> UIImage? {
        guard let source = CGImageSourceCreateWithData(bytes as CFData, nil) else { return nil }
        let properties = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any]
        let width = properties?[kCGImagePropertyPixelWidth] as? Int ?? 0
        let height = properties?[kCGImagePropertyPixelHeight] as? Int ?? 0
        let options: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceShouldCacheImmediately: true,
            kCGImageSourceThumbnailMaxPixelSize: height > width ? maxPortraitEdge : maxEdge,
        ]
        guard let image = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary) else { return nil }
        return UIImage(cgImage: image)
    }

    private static var directory: URL {
        let caches = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask)[0]
        let directory = caches.appendingPathComponent("metadata-art", isDirectory: true)
        try? FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        return directory
    }

    /// Note `count` bytes written to `directory`, and prune it once enough
    /// have been — one prune at a time, however many writes finish together.
    private func wrote(_ count: Int, to directory: URL) {
        let due: Bool = lock.withLock {
            unpruned += count
            guard unpruned >= Self.pruneEveryBytes, !pruning else { return false }
            unpruned = 0
            pruning = true
            return true
        }
        guard due else { return }
        Self.prune(directory)
        lock.withLock { pruning = false }
    }

    /// Hold the cache directory under `maxCacheBytes`, oldest first.
    private static func prune(_ directory: URL) {
        let keys: [URLResourceKey] = [.contentModificationDateKey, .fileSizeKey]
        guard let files = try? FileManager.default.contentsOfDirectory(at: directory, includingPropertiesForKeys: keys) else { return }
        let entries = files.compactMap { file -> (URL, Date, Int)? in
            guard let values = try? file.resourceValues(forKeys: Set(keys)) else { return nil }
            return (file, values.contentModificationDate ?? .distantPast, values.fileSize ?? 0)
        }.sorted { $0.1 < $1.1 }
        var total = entries.reduce(0) { $0 + $1.2 }
        for (file, _, size) in entries {
            if total <= maxCacheBytes { return }
            total -= size
            try? FileManager.default.removeItem(at: file)
        }
    }
}

private extension UIImage {
    var cost: Int {
        guard let image = cgImage else { return 0 }
        return image.bytesPerRow * image.height
    }
}

/// One artwork request's body, gathered as it arrives and abandoned once it
/// is over its limit or leaves HTTPS. The delegate of a single task: the
/// session calls it serially, and the lock guards only the continuation,
/// which cancellation can race.
private final class BoundedFetch: NSObject, URLSessionDataDelegate, @unchecked Sendable {
    private let limit: Int
    private var body = Data()
    private var refused = false
    private var continuation: CheckedContinuation<Data?, Never>?
    private let lock = NSLock()

    init(limit: Int) {
        self.limit = limit
    }

    func start(_ task: URLSessionDataTask, _ continuation: CheckedContinuation<Data?, Never>) {
        lock.withLock { self.continuation = continuation }
        task.resume()
    }

    func urlSession(
        _ session: URLSession,
        dataTask: URLSessionDataTask,
        didReceive response: URLResponse,
        completionHandler: @escaping (URLSession.ResponseDisposition) -> Void
    ) {
        guard let http = response as? HTTPURLResponse,
              (200 ... 299).contains(http.statusCode),
              // A redirect must not leave HTTPS.
              http.url?.scheme?.lowercased() == "https",
              // Refused before reading when the server says up front it is too big.
              response.expectedContentLength <= Int64(limit)
        else {
            refused = true
            completionHandler(.cancel)
            return
        }
        if response.expectedContentLength > 0 {
            body.reserveCapacity(Int(response.expectedContentLength))
        }
        completionHandler(.allow)
    }

    func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive data: Data) {
        body.append(data)
        // A missing or false Content-Length is caught here instead.
        if body.count > limit {
            refused = true
            dataTask.cancel()
        }
    }

    func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
        let result = error == nil && !refused ? body : nil
        let waiting = lock.withLock {
            defer { continuation = nil }
            return continuation
        }
        waiting?.resume(returning: result)
    }
}
