import AVFoundation
import SwiftUI
import UIKit

@main
struct ProtonStreamApp: App {
    @UIApplicationDelegateAdaptor(AppDelegate.self) private var delegate
    @State private var model = AppModel()
    @State private var appearance = AppearanceState.shared

    init() {
        // `.playback` keeps the audio going with the screen locked or the app
        // in the background, which `UIBackgroundModes: audio` then permits.
        try? AVAudioSession.sharedInstance().setCategory(.playback, mode: .moviePlayback)
        // The palette read before the first frame, so the first frame is
        // already painted in it.
        AppearanceState.shared.seed(NativeRuntime.initialPalette())
    }

    var body: some Scene {
        WindowGroup {
            let scheme = appearance.scheme
            RootView()
                .environment(model)
                .environment(\.scheme, scheme)
                .preferredColorScheme(scheme.colorScheme)
                .tint(scheme.accentInk)
                .font(.inter(.bodyLarge))
                .background(scheme.background.ignoresSafeArea())
                .task { await appearance.load() }
        }
    }
}

final class AppDelegate: NSObject, UIApplicationDelegate {
    func application(_: UIApplication, didFinishLaunchingWithOptions _: [UIApplication.LaunchOptionsKey: Any]?) -> Bool {
        NewEpisodes.register()
        NewEpisodes.schedule()
        NewEpisodes.requestPermission()
        return true
    }

    func application(_: UIApplication, supportedInterfaceOrientationsFor _: UIWindow?) -> UIInterfaceOrientationMask {
        MainActor.assumeIsolated { OrientationLock.mask }
    }
}

/// From this width the library and an open title share the window.
private let twoPaneWidth: CGFloat = 840

/// From this width the destinations are a rail down the side, not a bar.
private let railWidth: CGFloat = 600

/// How wide the rail itself is. The page has the window less this: given the
/// whole window, it ran this far off the right edge, under the library bar's
/// last buttons and the mini transport.
private let railBarWidth: CGFloat = 80

/// How much room the floating mini transport needs at the foot of a page.
private let miniTransportInset: CGFloat = 88

enum Destination: String, CaseIterable {
    case library, history, shares, downloads, settings

    var label: String {
        switch self {
        case .library: "Library"
        case .history: "History"
        case .shares: "Shares"
        case .downloads: "Downloads"
        case .settings: "Settings"
        }
    }

    var icon: String {
        switch self {
        case .library: "play.rectangle.on.rectangle.fill"
        case .history: "clock.arrow.circlepath"
        case .shares: "square.and.arrow.up"
        case .downloads: "arrow.down.circle"
        case .settings: "gearshape"
        }
    }
}

struct RootView: View {
    @Environment(AppModel.self) private var model
    @Environment(\.scheme) private var scheme
    @Environment(\.scenePhase) private var phase
    // Keys, not records: what has to survive is *which* title, and a record is
    // no longer current after the library reloads. Everything else is derived,
    // so a reload that renames a season updates the open screen.
    @SceneStorage("destination") private var destination: Destination = .library
    @SceneStorage("selectedTitle") private var selectedTitleKey: String?
    /// The part of a franchise that title was opened at from another one's
    /// page: which season to show, until the page is left.
    @State private var selectedPart: FranchisePartRecord?
    /// The title the franchise was entered at, while going through its watch
    /// order: one page whose content changes, which keeps its scroll position.
    @State private var enteredAt: String?
    @State private var incomingLink: String?
    @State private var host = PlayerHost.shared
    /// What a genre, studio or director chip opened, over the library pane,
    /// and the title it was opened from, which is where back goes.
    @State private var browsing: BrowseFacet?
    @State private var browseFrom: String?
    @State private var browsed: [String] = []
    /// "More like this" for the open title.
    @State private var similar: [String] = []

    var body: some View {
        GeometryReader { geometry in
            let wide = geometry.size.width >= railWidth
            ZStack(alignment: .bottom) {
                HStack(spacing: 0) {
                    if wide { NavigationRail(destination: $destination, onSelect: select) }
                    page(width: geometry.size.width - (wide ? railBarWidth : 0), window: geometry.size.width)
                        .safeAreaInset(edge: .bottom, spacing: 0) {
                            VStack(spacing: 8) {
                                if host.isOpen && host.minimized {
                                    MiniTransport(host: host)
                                }
                                if !wide { NavigationBar(destination: $destination, onSelect: select) }
                            }
                        }
                }
                VStack(spacing: 8) {
                    ActivityBanner()
                    Snackbar()
                }
                .padding(.bottom, (wide ? 16 : 72) + (host.isOpen && host.minimized ? miniTransportInset : 0))
                .animation(.easeInOut(duration: 0.2), value: model.activity)
            }
            .background(scheme.background.ignoresSafeArea())
            // Covered by the player, but still there to VoiceOver, which
            // would otherwise walk the library behind the picture.
            .accessibilityHidden(host.isOpen && !host.minimized)
        }
        .overlay {
            // Over the shell rather than instead of it: the page behind stays
            // where it was, so leaving the player finds the title page as it was.
            if host.isOpen && !host.minimized {
                Group {
                    if let player = host.player {
                        PlayerView(host: host, player: player)
                    } else {
                        ZStack(alignment: .topTrailing) {
                            Color.black.ignoresSafeArea()
                            Text(host.playbackError ?? "Playback is unavailable: libmpv did not start.")
                                .foregroundStyle(.white)
                                .frame(maxWidth: .infinity, maxHeight: .infinity)
                            IconButton("xmark", "Close", tint: .white, action: host.close)
                        }
                    }
                }
                .transition(.move(edge: .bottom))
            }
        }
        .animation(.easeInOut(duration: 0.25), value: host.isOpen && !host.minimized)
        .onAppear {
            model.start()
            host.onSaveProgress = { [model] episode, position, duration, watched in
                model.saveProgress(episode, position: position, duration: duration, watched: watched)
            }
            host.onClosed = { [model] in model.playerClosed() }
        }
        .onChange(of: model.titles) { _, titles in host.update(titles: titles) }
        .onChange(of: phase) { _, phase in
            switch phase {
            case .background:
                host.enteredBackground()
                model.syncInBackground()
            case .active:
                host.enteredForeground()
                model.enteredForeground()
                DownloadCoordinator.shared.resumeQueued()
            default:
                break
            }
        }
        // A link opened in this app: show the Add form with it filled in. A
        // playing episode keeps going in the mini transport rather than
        // covering the form.
        .onOpenURL { url in
            guard let link = shareLink(from: url) else { return }
            incomingLink = link
            destination = .shares
            selectedTitleKey = nil
            if host.isOpen { host.minimized = true }
        }
        .onChange(of: selectedTitleKey) { _, key in
            if selectedPart?.key != key {
                selectedPart = nil
                enteredAt = nil
            }
        }
    }

    private func select(_ target: Destination) {
        destination = target
        selectedTitleKey = nil
        browsing = nil
    }

    private func play(_ title: TitleRecord, _ index: Int) {
        host.play(title, at: index)
    }

    /// `width` is the page's own room; `window` decides whether a title opens
    /// beside the library, as it did before the rail was taken off the page.
    @ViewBuilder private func page(width: CGFloat, window: CGFloat) -> some View {
        switch destination {
        case .library:
            libraryPage(width: width, twoPane: window >= twoPaneWidth)
        case .history:
            HistoryView(onPlay: play, onTitle: { title in
                destination = .library
                selectedTitleKey = title.key
            })
        case .shares:
            // The first share is the library: watch it fill rather than stay
            // on a form that has done its job.
            SharesView(incomingLink: $incomingLink, onFirstShareAdded: { select(.library) })
        case .downloads:
            DownloadsView(onPlay: play, onOpen: { title in
                destination = .library
                selectedTitleKey = title.key
            })
        case .settings:
            SettingsView()
        }
    }

    /// Side by side where there is room for both: on a tablet the library
    /// stays in view while a title is open, so moving between titles is one
    /// tap rather than back and in again.
    @ViewBuilder private func libraryPage(width: CGFloat, twoPane: Bool) -> some View {
        let selected = selectedTitleKey.flatMap { model.index.byKey[$0] }
        let open = { (title: TitleRecord) in withAnimation(.easeOut(duration: 0.25)) { selectedTitleKey = title.key } }
        let library = Group {
            if let browsing {
                BrowseView(
                    facet: browsing,
                    titles: browsed.compactMap { model.index.byKey[$0] },
                    onBack: {
                        self.browsing = nil
                        if let browseFrom { selectedTitleKey = browseFrom }
                    },
                    onTitle: open
                )
            } else {
                LibraryView(
                    // A search that led somewhere is one worth offering again.
                    onResume: { title, index in
                        model.rememberSearch()
                        play(title, index)
                    },
                    onTitle: { title in
                        model.rememberSearch()
                        open(title)
                    },
                    // The form as a pasted link opens it, only with nothing in it.
                    onAddShare: {
                        incomingLink = ""
                        destination = .shares
                    },
                    onOpenSettings: { select(.settings) },
                    onBrowse: { facet in
                        model.rememberSearch()
                        browsing = facet
                        browseFrom = nil
                    }
                )
            }
        }
        .task(id: [browsing.map { "\($0)" } ?? "", "\(model.revision ?? 0)"]) {
            if let browsing {
                browsed = await model.browse(browsing)
            } else {
                browsed = []
            }
        }
        // One structure for both layouts, with the library always first in
        // it: a rotation or a Split View resize that moves between one pane
        // and two keeps the library's view, and so how far its grid was
        // scrolled. Two branches rebuilt it, at the top, on every switch.
        //
        // On a phone the library stays underneath the title page rather than
        // being rebuilt, so going back finds the grid scrolled where it was.
        let covered = !twoPane && selected != nil
        ZStack(alignment: .leading) {
            HStack(spacing: 0) {
                library
                    .frame(width: twoPane ? width * 0.45 : width)
                    .opacity(covered ? 0 : 1)
                    .allowsHitTesting(!covered)
                    .accessibilityHidden(covered)
                    .environment(\.libraryCovered, covered)
                    .environment(\.selectedTitle, twoPane ? selected?.key : nil)
                if twoPane {
                    Rectangle().fill(scheme.outlineVariant).frame(width: 1).ignoresSafeArea()
                    Group {
                        if let selected { titlePane(selected, twoPane: true) } else { EmptyState("Choose a title", "Its seasons and episodes open here.") }
                    }
                    .frame(maxWidth: .infinity)
                }
            }
            if !twoPane, let selected {
                titlePane(selected, twoPane: false)
                    .transition(.asymmetric(insertion: .move(edge: .trailing), removal: .opacity.combined(with: .scale(scale: 0.9))))
                    .zIndex(1)
            }
        }
    }

    /// What the page on screen is known by: see `enteredAt`.
    private func pageKey(_ title: TitleRecord) -> String {
        selectedPart?.key == title.key ? enteredAt ?? title.key : title.key
    }

    private func titlePane(_ selected: TitleRecord, twoPane: Bool) -> some View {
        TitleView(
            title: selected,
            onPlay: { _, index in host.play(selected, at: index) },
            onBack: { withAnimation(.easeOut(duration: 0.25)) { selectedTitleKey = nil } },
            openSeason: selectedPart.flatMap { $0.key == selected.key ? Int($0.season) : nil },
            onOpenPart: { part in
                enteredAt = pageKey(selected)
                selectedPart = part
                selectedTitleKey = part.key
            },
            titleOf: { model.index.byKey[$0] },
            onOpenTitle: { selectedTitleKey = $0.key },
            moreLike: similar.compactMap { model.index.byKey[$0] },
            onBrowse: { facet in
                browsing = facet
                browseFrom = selected.key
                // On a phone the list is under the title; the page it opens
                // is the library pane's.
                if !twoPane { withAnimation(.easeOut(duration: 0.25)) { selectedTitleKey = nil } }
            }
        )
        .id(pageKey(selected))
        .task(id: [selected.key, "\(model.revision ?? 0)"]) {
            similar = await model.moreLike(selected.key)
        }
        .task(id: selected.key) { await model.describe(selected.key) }
    }
}

/// The destinations along the foot of a phone, the selected one in an accent
/// pill — the desktop's rule is that the accent marks the thing you are on.
private struct NavigationBar: View {
    @Binding var destination: Destination
    let onSelect: (Destination) -> Void
    @Environment(\.scheme) private var scheme

    var body: some View {
        HStack(spacing: 0) {
            ForEach(Destination.allCases, id: \.self) { item in
                let selected = item == destination
                Button { onSelect(item) } label: {
                    VStack(spacing: 4) {
                        Image(systemName: item.icon)
                            .font(.system(size: 18))
                            .foregroundStyle(selected ? scheme.onPrimary : scheme.onSurfaceVariant)
                            .frame(width: 56, height: 30)
                            .background(selected ? scheme.primary : .clear, in: Capsule())
                        Text(item.label)
                            .textStyle(.labelMedium, semibold: selected)
                            .foregroundStyle(selected ? scheme.onSurface : scheme.onSurfaceVariant)
                            .lineLimit(1)
                            .minimumScaleFactor(0.8)
                    }
                    .frame(maxWidth: .infinity)
                    .padding(.top, 10)
                    .padding(.bottom, 6)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.pressable)
                .accessibilityLabel(item.label)
                .accessibilityAddTraits(selected ? .isSelected : [])
            }
        }
        .background(scheme.surfaceContainer.ignoresSafeArea(edges: .bottom))
    }
}

/// The same destinations down the side of a wide window.
private struct NavigationRail: View {
    @Binding var destination: Destination
    let onSelect: (Destination) -> Void
    @Environment(\.scheme) private var scheme

    var body: some View {
        VStack(spacing: 12) {
            ForEach(Destination.allCases, id: \.self) { item in
                let selected = item == destination
                Button { onSelect(item) } label: {
                    VStack(spacing: 4) {
                        Image(systemName: item.icon)
                            .font(.system(size: 18))
                            .foregroundStyle(selected ? scheme.onPrimary : scheme.onSurfaceVariant)
                            .frame(width: 56, height: 32)
                            .background(selected ? scheme.primary : .clear, in: Capsule())
                        Text(item.label)
                            .textStyle(.labelMedium, semibold: selected)
                            .foregroundStyle(selected ? scheme.onSurface : scheme.onSurfaceVariant)
                    }
                    .frame(width: railBarWidth)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.pressable)
                .accessibilityLabel(item.label)
                .accessibilityAddTraits(selected ? .isSelected : [])
            }
            Spacer()
        }
        .padding(.top, 24)
        .background(scheme.surface.ignoresSafeArea())
    }
}

/// What the app is busy with, for as long as it is: a spinner and one line.
/// Not dismissible and not timed — it goes when the work does.
private struct ActivityBanner: View {
    @Environment(AppModel.self) private var model
    @Environment(\.scheme) private var scheme

    var body: some View {
        if let activity = model.activity {
            HStack(spacing: 12) {
                ProgressView().controlSize(.small).tint(scheme.primary)
                Text(activity)
                    .textStyle(.bodyMedium)
                    .foregroundStyle(scheme.onSurface)
                    .lineLimit(2)
                    .frame(maxWidth: .infinity, alignment: .leading)
                // A crawl of a large share can take minutes, and is the
                // viewer's to call off; what it has read so far stays.
                if model.crawling {
                    Button("Stop", action: model.stopCrawl).buttonStyle(.quiet)
                }
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 12)
            .background(scheme.surfaceContainerHighest, in: RoundedRectangle(cornerRadius: Corner.tight))
            .padding(.horizontal, 12)
            .transition(.move(edge: .bottom).combined(with: .opacity))
            .accessibilityElement(children: model.crawling ? .contain : .combine)
            .accessibilityAddTraits(.updatesFrequently)
        }
    }
}

/// The app's one line of feedback: what just happened, with Undo where it can
/// be taken back.
private struct Snackbar: View {
    @Environment(AppModel.self) private var model
    @Environment(\.scheme) private var scheme

    var body: some View {
        if let message = model.message {
            HStack(spacing: 8) {
                Text(message)
                    .textStyle(.bodyMedium)
                    .foregroundStyle(scheme.inverseOnSurface)
                    .frame(maxWidth: .infinity, alignment: .leading)
                if model.undo != nil {
                    Button("Undo", action: model.performUndo)
                        .textStyle(.labelLarge)
                        .foregroundStyle(scheme.inversePrimary)
                        .buttonStyle(.pressable)
                        .padding(.horizontal, 8)
                }
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 14)
            .background(scheme.inverseSurface, in: RoundedRectangle(cornerRadius: Corner.tight))
            .padding(.horizontal, 12)
            .transition(.move(edge: .bottom).combined(with: .opacity))
            .onTapGesture(perform: model.dismissMessage)
            // Long with an Undo to reach for, short without — Material's two
            // snackbar durations.
            .task(id: message) {
                try? await Task.sleep(for: .seconds(model.undo != nil ? 10 : 4))
                if !Task.isCancelled, model.message == message { model.dismissMessage() }
            }
        }
    }
}
