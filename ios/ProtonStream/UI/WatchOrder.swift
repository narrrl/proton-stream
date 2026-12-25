import SwiftUI

/// The franchise: every season, film and special of it in one row, in the
/// order they came out, the one on screen marked and the one after it named.
///
/// The only place the page offers them. What is in the row, in which order and
/// under which names is the shared core's `franchise::parts`. Each is a cover
/// with what it is beside it, no taller than two lines of chips: a row of
/// posters here put the episodes below the fold. Android's `WatchOrder`.
struct WatchOrder: View {
    let parts: [FranchisePartRecord]
    /// The part on screen, as an index into `parts`.
    let here: Int?
    let side: CGFloat
    let titleOf: (String) -> TitleRecord?
    let onOpen: (FranchisePartRecord) -> Void
    @Environment(\.scheme) private var scheme

    private var next: Int? {
        here.flatMap { parts[$0].next }.map { Int($0) }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 8) {
                Text("Watch order").textStyle(.titleMedium).foregroundStyle(scheme.onSurface)
                if let here {
                    Text("\(here + 1) of \(parts.count)").textStyle(.bodySmall).foregroundStyle(scheme.onSurfaceVariant)
                }
            }
            .padding(.horizontal, side)
            ScrollViewReader { row in
                ScrollView(.horizontal, showsIndicators: false) {
                    LazyHStack(spacing: 8) {
                        ForEach(Array(parts.enumerated()), id: \.offset) { at, part in
                            PartCard(
                                part: part,
                                place: at + 1,
                                stands: at == here ? .here : at == next ? .next : .elsewhere,
                                fallback: part.thumbnail(from: titleOf(part.key))
                            ) { onOpen(part) }
                                .id(at)
                        }
                    }
                    .padding(.horizontal, side)
                }
                // A long franchise opens on the part shown, not on its first.
                .onAppear { if let here { row.scrollTo(here) } }
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Watch order")
    }
}

/// Where a part of the franchise is from the one on screen.
private enum Stands {
    case here, next, elsewhere

    var word: String? {
        switch self {
        case .here: "Here"
        case .next: "Next"
        case .elsewhere: nil
        }
    }
}

extension FranchisePartRecord {
    var watched: Bool { (progress ?? 0) >= 1 }

    /// What to draw for a part nobody has a cover for: the thumbnail of its
    /// first file, out of its title.
    func thumbnail(from title: TitleRecord?) -> ThumbnailSource? {
        guard let title else { return nil }
        let index = Int(season)
        let first = title.seasons.indices.contains(index) ? title.seasons[index].episodes.first : nil
        return first?.thumbnailSource ?? title.thumbnailSource
    }
}

private struct PartCard: View {
    let part: FranchisePartRecord
    let place: Int
    let stands: Stands
    let fallback: ThumbnailSource?
    let action: () -> Void
    @Environment(\.scheme) private var scheme
    /// Four lines and their margins, at the size the text is.
    @ScaledMetric(relativeTo: .body) private var height: CGFloat = 92

    var body: some View {
        Button(action: action) {
            HStack(spacing: 0) {
                RemoteArtwork(part.posterUrl, part.name, fallback: fallback, labelled: false)
                    .frame(width: 60, height: height)
                    .clipped()
                    .overlay(alignment: .bottom) {
                        if let progress = part.progress, !part.watched {
                            AccentProgress(progress: progress).padding(6)
                        }
                    }
                VStack(alignment: .leading, spacing: 2) {
                    HStack(spacing: 4) {
                        Text([String(place), stands.word].compactMap { $0 }.joined(separator: "  ·  "))
                            .textStyle(.labelMedium)
                            .foregroundStyle(stands == .elsewhere ? scheme.onSurfaceVariant : scheme.accentInk)
                        Spacer(minLength: 0)
                        if part.watched {
                            Image(systemName: "checkmark.circle.fill")
                                .font(.system(size: 13))
                                .foregroundStyle(scheme.onSurfaceVariant)
                        }
                    }
                    Text(part.name)
                        .textStyle(.bodyMedium, semibold: true)
                        .foregroundStyle(scheme.onSurface)
                        .multilineTextAlignment(.leading)
                        .lineLimit(2)
                    Spacer(minLength: 0)
                    Text(part.facts)
                        .textStyle(.labelSmall)
                        .foregroundStyle(scheme.onSurfaceVariant)
                        .lineLimit(1)
                }
                .padding(.horizontal, 10)
                .padding(.vertical, 8)
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .frame(width: 224, height: height)
            .background(stands == .here ? scheme.secondaryContainer : scheme.surfaceContainerHigh)
            .clipShape(RoundedRectangle(cornerRadius: Corner.standard))
            .overlay {
                if stands == .here {
                    RoundedRectangle(cornerRadius: Corner.standard).strokeBorder(scheme.accentInk, lineWidth: 1.5)
                }
            }
        }
        .buttonStyle(.pressable)
        .allowsHitTesting(stands != .here)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel([String(place), part.name, part.facts, stands == .next ? "next" : nil].compactMap { $0 }.joined(separator: ", "))
        .accessibilityValue(part.watched ? "Watched" : "")
        .accessibilityAddTraits(stands == .here ? [.isButton, .isSelected] : .isButton)
    }
}
