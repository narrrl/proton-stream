import SwiftUI

/// Where an episode's download stands: the one answer the title page's row
/// and the Downloads page both draw. Android's `OfflineState`.
enum OfflineState: Equatable {
    case absent, queued, running, paused, failed, available
}

func offlineState(offline: Bool, download: RetainedDownload?) -> OfflineState {
    if offline { return .available }
    guard let download else { return .absent }
    switch download.status {
    case RetainedDownload.statusQueued: return .queued
    case RetainedDownload.statusRunning: return .running
    case RetainedDownload.statusPaused: return .paused
    case RetainedDownload.statusFailed: return .failed
    // Cancelled is a download taken back: as if never asked for.
    default: return .absent
    }
}

/// Why a download stopped, in words, for a failed one.
func failureReason(_ download: RetainedDownload) -> String {
    if let error = download.error, !error.isEmpty { return error }
    return "The download stopped before it finished."
}

/// An episode's download control, one slot wide whatever its state: start
/// it, a ring of its progress with pause while it runs or waits, resume once
/// paused, a warning that explains the failure and retries, and a tick once
/// the episode is saved. Android's `DownloadSlot`.
struct DownloadSlot: View {
    let state: OfflineState
    let download: RetainedDownload?
    let onDownload: () -> Void
    @Environment(\.scheme) private var scheme
    @State private var explaining = false

    var body: some View {
        Group {
            switch state {
            case .available:
                Image(systemName: "checkmark.icloud")
                    .font(.system(size: 20))
                    .foregroundStyle(scheme.tertiary)
                    .accessibilityLabel("Saved offline")
            case .queued, .running:
                ZStack {
                    if state == .running, let download, download.total > 0 {
                        // Drawn rather than a `ProgressView`, whose circular
                        // style spins whatever value it is given.
                        Circle()
                            .trim(from: 0, to: min(max(Double(download.downloaded) / Double(download.total), 0), 1))
                            .stroke(scheme.tertiary, style: StrokeStyle(lineWidth: 2, lineCap: .round))
                            .rotationEffect(.degrees(-90))
                            .frame(width: 36, height: 36)
                    } else {
                        ProgressView().tint(scheme.tertiary).opacity(0.6)
                    }
                    IconButton("pause.fill", state == .queued ? "Queued. Pause download" : "Pause download") {
                        if let download { DownloadCoordinator.shared.pause(download) }
                    }
                }
            case .paused:
                IconButton("arrow.down.circle", "Paused. Resume download") {
                    if let download { DownloadCoordinator.shared.resume(download) }
                }
            case .failed:
                IconButton("exclamationmark.circle", "Download failed. Show why", tint: scheme.error) { explaining = true }
            case .absent:
                IconButton("arrow.down.circle", "Download", action: onDownload)
            }
        }
        .frame(width: 48, height: 48)
        .alert("Download failed", isPresented: $explaining) {
            Button("Retry") { if let download { DownloadCoordinator.shared.resume(download) } }
            Button("Not now", role: .cancel) {}
        } message: {
            Text(download.map(failureReason) ?? "")
        }
    }
}
