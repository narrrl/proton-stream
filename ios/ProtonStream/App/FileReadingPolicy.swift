import Foundation
import Network

/// Tells the engine when it may read videos for their pictures and details.
///
/// That downloads megabytes per title, so it happens on an unmetered connection
/// only. Elsewhere the engine says "not now" rather than "there is none", and
/// the same picture is asked for again later.
final class FileReadingPolicy: @unchecked Sendable {
    static let shared = FileReadingPolicy()

    private let lock = NSLock()
    private let monitor = NWPathMonitor()
    private var engine: AndroidEngine?
    private var unmetered = false

    private init() {}

    /// Called once, by whoever built the engine.
    func start(_ engine: AndroidEngine) {
        lock.withLock { self.engine = engine }
        apply()
        monitor.pathUpdateHandler = { [weak self] path in
            guard let self else { return }
            let now = path.status == .satisfied && !path.isExpensive && !path.isConstrained
                && !path.usesInterfaceType(.cellular)
            lock.withLock { self.unmetered = now }
            apply()
        }
        monitor.start(queue: DispatchQueue(label: "io.narl.protonstream.file-reading"))
    }

    /// After the setting changed.
    func apply() {
        let (engine, unmetered) = lock.withLock { (self.engine, self.unmetered) }
        engine?.setFileReading(reading: fileReading(wanted: SettingsStore().readFiles, unmetered: unmetered))
    }
}

func fileReading(wanted: Bool, unmetered: Bool) -> FileReading {
    if !wanted { return .off }
    return unmetered ? .on : .paused
}
