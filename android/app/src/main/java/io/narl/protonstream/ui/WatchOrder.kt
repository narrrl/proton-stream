package io.narl.protonstream.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.CheckCircle
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import io.narl.protonstream.ui.theme.AccentProgress
import io.narl.protonstream.ui.theme.LocalBrand
import uniffi.pstr_android.FranchisePartRecord
import uniffi.pstr_android.TitleRecord

/** Where a part of the franchise is from the one on screen. */
internal enum class Stands(val word: String?) { Here("Here"), Next("Next"), Elsewhere(null) }

/** The part of [this] page's franchise on screen: the title and the season of it that is picked. */
internal fun List<FranchisePartRecord>.hereIndex(key: String, season: Int): Int =
    indexOfFirst { it.key == key && it.season.toInt() == season }

internal fun List<FranchisePartRecord>.stands(at: Int, here: Int): Stands = when (at) {
    here -> Stands.Here
    getOrNull(here)?.next?.toInt() -> Stands.Next
    else -> Stands.Elsewhere
}

/**
 * Which page a title is on: the one the franchise was entered at, for a part
 * opened from the watch order of another.
 *
 * Going through the watch order is one page whose content changes. As a page
 * each, every part faded in from nothing, scrolled back to its top.
 */
internal class FranchisePage(entered: String? = null, part: String? = null) {
    private var entered by mutableStateOf(entered)
    private var part by mutableStateOf(part)

    fun of(title: String?): String? = if (title != null && title == part) entered else title

    /** [to] is opened from the watch order of [from]. */
    fun open(from: String?, to: String) {
        entered = of(from)
        part = to
    }

    /** [title] is on screen now, however it was opened. */
    fun showing(title: String?) {
        if (title != part) part = null
    }

    companion object {
        val Saver = listSaver<FranchisePage, String?>(
            save = { listOf(it.entered, it.part) },
            restore = { FranchisePage(it[0], it[1]) },
        )
    }
}

/**
 * Leave the item of this [key] where it is on screen for the next layout: what
 * is above the watch order is seldom as tall on the part just picked.
 */
internal fun LazyListState.holdPlace(key: Any) {
    val item = layoutInfo.visibleItemsInfo.firstOrNull { it.key == key } ?: return
    requestScrollToItem(item.index, -item.offset)
}

internal val FranchisePartRecord.watched: Boolean get() = (progress ?: 0.0) >= 1.0

/** What to draw for a part nobody has a cover for: the thumbnail of its first file, out of its [title]. */
internal fun FranchisePartRecord.thumbnailFrom(title: TitleRecord?): ThumbnailSource? =
    title?.seasons?.getOrNull(season.toInt())?.episodes?.firstOrNull()?.thumbnailSource ?: title?.thumbnailSource

/**
 * The franchise: every season, film and special of it in one row, in the order
 * they came out, the one on screen marked and the one after it named.
 *
 * The only place the page offers them. What is in the row, in which order and
 * under which names is the shared core's `franchise::parts`. Each is a cover
 * with what it is beside it, no taller than two lines of chips: a row of
 * posters here put the episodes below the fold.
 */
@Composable
internal fun WatchOrder(
    parts: List<FranchisePartRecord>,
    here: Int,
    onOpen: (FranchisePartRecord) -> Unit,
    contentPadding: PaddingValues,
    modifier: Modifier = Modifier,
    titleOf: (String) -> TitleRecord? = { null },
) {
    Column(modifier) {
        Row(Modifier.padding(contentPadding), verticalAlignment = Alignment.CenterVertically) {
            Text("Watch order", style = MaterialTheme.typography.titleMedium)
            if (here >= 0) {
                Text(
                    "${here + 1} of ${parts.size}",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(start = 8.dp),
                )
            }
        }
        LazyRow(
            // A long franchise opens on the part shown, not on its first.
            state = rememberLazyListState(initialFirstVisibleItemIndex = here.coerceAtLeast(0)),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            contentPadding = contentPadding,
            modifier = Modifier.padding(top = 8.dp),
        ) {
            itemsIndexed(parts, key = { _, part -> "${part.key}#${part.season}" }) { at, part ->
                PartCard(part, at + 1, parts.stands(at, here), titleOf(part.key)) { onOpen(part) }
            }
        }
    }
}

@Composable
private fun PartCard(part: FranchisePartRecord, place: Int, stands: Stands, title: TitleRecord?, onClick: () -> Unit) {
    val scheme = MaterialTheme.colorScheme
    val shape = MaterialTheme.shapes.medium
    val here = stands == Stands.Here
    // Its place, two lines of name and what it is, at the size the text is.
    // Line by line: large type grows less than small type does.
    val type = MaterialTheme.typography
    val height = with(LocalDensity.current) {
        type.labelMedium.lineHeight.toDp() + type.bodyMedium.lineHeight.toDp() * 2 + type.labelSmall.lineHeight.toDp()
    } + 18.dp
    Box(
        Modifier
            .size(width = PART_WIDTH, height = height)
            .focusHighlight(shape)
            .clip(shape)
            .background(if (here) scheme.secondaryContainer else scheme.surfaceContainerHigh)
            .then(if (here) Modifier.border(1.5.dp, LocalBrand.current.accentInk, shape) else Modifier)
            .clickable(enabled = !here, onClick = onClick)
            .semantics(mergeDescendants = true) { selected = here },
    ) {
        Row(Modifier.fillMaxSize()) {
            RemoteArtwork(
                part.posterUrl,
                part.name,
                Modifier.fillMaxHeight().width(PART_COVER).clearAndSetSemantics {},
                fallback = part.thumbnailFrom(title),
                labelled = false,
                maxEdge = height,
            )
            Column(Modifier.padding(horizontal = 10.dp, vertical = 8.dp).weight(1f)) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(
                        listOfNotNull(place.toString(), stands.word).joinToString("  ·  "),
                        style = MaterialTheme.typography.labelMedium,
                        color = if (stands == Stands.Elsewhere) scheme.onSurfaceVariant else LocalBrand.current.accentInk,
                        maxLines = 1,
                        modifier = Modifier.weight(1f),
                    )
                    if (part.watched) {
                        Icon(
                            Icons.Default.CheckCircle,
                            contentDescription = "Watched",
                            tint = scheme.onSurfaceVariant,
                            modifier = Modifier.size(14.dp),
                        )
                    }
                }
                Text(
                    part.name,
                    style = MaterialTheme.typography.bodyMedium,
                    fontWeight = FontWeight.SemiBold,
                    color = scheme.onSurface,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f),
                )
                Text(
                    part.facts,
                    style = MaterialTheme.typography.labelSmall,
                    color = scheme.onSurfaceVariant,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
        part.progress?.takeIf { !part.watched }?.let { seen ->
            AccentProgress(
                progress = { seen.toFloat() },
                modifier = Modifier.align(Alignment.BottomStart).padding(horizontal = 6.dp, vertical = 4.dp).width(PART_COVER - 12.dp),
            )
        }
    }
}

private val PART_WIDTH: Dp = 224.dp
private val PART_COVER: Dp = 60.dp
