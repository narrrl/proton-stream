package io.narl.protonstream.ui.tv

import io.narl.protonstream.ui.copperStar
import io.narl.protonstream.ui.starIcon
import io.narl.protonstream.ui.theme.CORNER
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.CheckCircle
import androidx.compose.material.icons.filled.DoneAll
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Replay
import androidx.compose.material.icons.outlined.CheckCircle
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.layout.boundsInParent
import androidx.compose.ui.layout.onPlaced
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.tv.material3.Button
import androidx.tv.material3.ButtonDefaults
import androidx.compose.foundation.shape.CircleShape
import androidx.tv.material3.ClickableSurfaceDefaults
import androidx.tv.material3.ExperimentalTvMaterial3Api
import androidx.tv.material3.Icon
import androidx.tv.material3.MaterialTheme
import androidx.tv.material3.OutlinedButton
import androidx.tv.material3.OutlinedButtonDefaults
import androidx.tv.material3.SelectableSurfaceDefaults
import androidx.tv.material3.Surface
import androidx.tv.material3.Text
import io.narl.protonstream.ui.RemoteArtwork
import io.narl.protonstream.ui.Stands
import io.narl.protonstream.ui.formatRuntime
import io.narl.protonstream.ui.heading
import io.narl.protonstream.ui.hereIndex
import io.narl.protonstream.ui.holdPlace
import io.narl.protonstream.ui.nextUpIndex
import io.narl.protonstream.ui.onMenuKey
import io.narl.protonstream.ui.stands
import io.narl.protonstream.ui.statusText
import io.narl.protonstream.ui.theme.AccentProgress
import io.narl.protonstream.ui.thumbnailFrom
import io.narl.protonstream.ui.thumbnailSource
import io.narl.protonstream.ui.timeLeft
import io.narl.protonstream.ui.tryFocus
import io.narl.protonstream.ui.watched
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import uniffi.pstr_android.EpisodeRecord
import uniffi.pstr_android.FranchisePartRecord
import uniffi.pstr_android.SeasonRecord
import uniffi.pstr_android.TitleRecord

/** What the title page can be asked to do. */
internal class TitleActions(
    /** Play this title's [Int]th episode, counted across its seasons. */
    val onPlay: (Int) -> Unit,
    val onSetOnList: (TitleRecord, Boolean) -> Unit,
    val onSetTitleWatched: (TitleRecord, Boolean) -> Unit,
    /** Several episodes seen or unseen at once, named for the message. */
    val onMarkEpisodes: (List<EpisodeRecord>, Boolean, String) -> Unit,
    val onOpenTitle: (TitleRecord) -> Unit,
    /** Go to a part of the franchise that is on another title's page. */
    val onOpenPart: (FranchisePartRecord) -> Unit = {},
)

/**
 * One title on a television: its backdrop behind it, what it is and the button
 * that plays it, then the parts of its franchise in order, the episodes of the
 * one picked, and what else is like it.
 *
 * Opens with Play focused, so OK straight away does what most visits are for.
 * Down goes through the page a step at a time: the buttons, which run onto a
 * second row where "Resume" is long, then the watch order. From the last of
 * them it goes to the episode Play would play, past the episodes before it: in
 * a season of a hundred that was eighty presses.
 */
@OptIn(ExperimentalTvMaterial3Api::class)
@Composable
internal fun TvTitle(
    title: TitleRecord,
    playerReady: Boolean,
    actions: TitleActions,
    /** The season to open on, for one picked on another title's page. */
    openSeason: Int? = null,
    titleOf: (String) -> TitleRecord? = { null },
    moreLike: List<TitleRecord> = emptyList(),
    page: LazyListState = rememberLazyListState(),
    /** The page this is the content of: see [FranchisePage]. */
    pageKey: String = title.key,
) {
    val playlist = remember(title) { title.seasons.flatMap(SeasonRecord::episodes) }
    val nextUp = remember(playlist) { nextUpIndex(playlist, title.continueIndex) }
    val upNext = playlist.getOrNull(nextUp)
    var seasonIndex by remember(title.key) {
        mutableIntStateOf(
            openSeason?.takeIf { it in title.seasons.indices }
                ?: title.seasons.indexOfFirst { season -> season.episodes.any { it.linkId == upNext?.linkId } }
                    .coerceAtLeast(0),
        )
    }
    val season = title.seasons.getOrNull(seasonIndex)
    var menuFor by remember { mutableStateOf<EpisodeRecord?>(null) }
    var titleMenu by remember { mutableStateOf<TitleRecord?>(null) }
    val play = remember { FocusRequester() }
    // On a part picked in the watch order the focus stays on its card.
    LaunchedEffect(pageKey) { play.tryFocus() }
    // The row of the episode Play would play, where the picked season holds it.
    val active = remember { FocusRequester() }
    val activeIndex = season?.episodes?.indexOfFirst { it.linkId == upNext?.linkId } ?: -1
    val parts = title.franchise
    val here = parts.hereIndex(title.key, seasonIndex)
    val firstEpisodeItem = if (parts.isNotEmpty()) 2 else 1
    val scope = rememberCoroutineScope()
    val toActive = {
        val target = firstEpisodeItem + activeIndex
        scope.launch {
            // The episode before it stays in sight above, so the row reads as "next".
            page.scrollToItem((target - 1).coerceAtLeast(0))
            snapshotFlow { page.layoutInfo.visibleItemsInfo.any { it.index == target } }.first { it }
            active.tryFocus()
        }
    }
    // Which row of the header's buttons has the focus, and whether it is the last.
    val rows = remember { ButtonRows() }
    val shownPart = remember { FocusRequester() }

    Box(Modifier.fillMaxSize()) {
        PageBackdrop(title, height = 0.85f)
        ScrollsJustEnough {
            LazyColumn(
                state = page,
                modifier = Modifier.fillMaxSize(),
                contentPadding = PaddingValues(top = TV_TOP + 24.dp, bottom = TV_TOP),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                item(key = "header") {
                    Column(Modifier.padding(start = TV_SIDE)) {
                        TitleName(title, Modifier.fillMaxWidth(HEADER_WIDTH).height(TITLE_LOGO))
                        Text(
                            copperStar(heroLine(title)),
                            inlineContent = starIcon(),
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            modifier = Modifier.padding(top = 8.dp),
                        )
                        statusText(title)?.let { (text, _) ->
                            Text(
                                text,
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.border,
                                modifier = Modifier.padding(top = 4.dp),
                            )
                        }
                        // The picked season's own name and synopsis, where the
                        // provider files it as an entry of its own.
                        season?.entryName?.let { name ->
                            Text(
                                listOfNotNull(name, season.year?.toString()).joinToString("  ·  "),
                                style = MaterialTheme.typography.titleSmall,
                                modifier = Modifier.padding(top = 12.dp),
                            )
                        }
                        (season?.overview ?: title.overview)?.let {
                            Text(
                                it,
                                style = MaterialTheme.typography.bodyMedium,
                                maxLines = 4,
                                overflow = TextOverflow.Ellipsis,
                                modifier = Modifier.fillMaxWidth(HEADER_WIDTH).padding(top = 12.dp),
                            )
                        }
                        // The secondary buttons on a wash of the page rather than
                        // bare: the row runs out over the artwork, and an outline
                        // alone left "Watched" white on a white sky.
                        val scheme = MaterialTheme.colorScheme
                        val quiet = OutlinedButtonDefaults.colors(
                            contentColor = scheme.onSurface,
                            focusedContainerColor = scheme.onSurface,
                            focusedContentColor = scheme.surface,
                            containerColor = MaterialTheme.colorScheme.surface.copy(alpha = QUIET_BUTTON_ALPHA),
                        )
                        FlowRow(
                            Modifier
                                .padding(top = 20.dp, end = TV_SIDE)
                                .onPlaced { rows.height = it.size.height }
                                .onDown { parts.isEmpty() && activeIndex >= 0 && rows.onLast && run { toActive(); true } },
                            horizontalArrangement = Arrangement.spacedBy(16.dp),
                            verticalArrangement = Arrangement.spacedBy(16.dp),
                            itemVerticalAlignment = Alignment.CenterVertically,
                        ) {
                            Button(
                                onClick = { actions.onPlay(nextUp) },
                                colors = ButtonDefaults.colors(
                                    containerColor = scheme.primary,
                                    contentColor = scheme.onPrimary,
                                    focusedContainerColor = scheme.primary,
                                    focusedContentColor = scheme.onPrimary,
                                ),
                                border = ButtonDefaults.border(focusedBorder = focusBorder(CircleShape)),
                                enabled = playerReady && playlist.isNotEmpty(),
                                contentPadding = PaddingValues(horizontal = 32.dp, vertical = 16.dp),
                                modifier = Modifier.focusRequester(play).inRow(rows),
                            ) {
                                Icon(Icons.Default.PlayArrow, contentDescription = null, modifier = Modifier.size(28.dp))
                                Spacer(Modifier.width(12.dp))
                                Text(
                                    when {
                                        !playerReady -> "Player loading…"
                                        upNext == null -> "Play"
                                        upNext.resumeAt != null ->
                                            listOfNotNull("Resume ${upNext.label}", upNext.timeLeft()).joinToString(" · ")
                                        // Watched through, it starts the show again: nothing to continue.
                                        title.watchedCount > 0uL && !upNext.watched -> "Continue with ${upNext.label}"
                                        playlist.size == 1 -> "Play"
                                        else -> "Play ${upNext.label}"
                                    },
                                    style = MaterialTheme.typography.titleMedium,
                                    maxLines = 1,
                                )
                            }
                            // Only where it would do something different: an unstarted
                            // show already starts at the beginning.
                            if (upNext?.resumeAt != null || title.watchedCount > 0uL) {
                                OutlinedButton(
                                    onClick = { actions.onPlay(0) },
                                    enabled = playerReady,
                                    colors = quiet,
                                    modifier = Modifier.inRow(rows),
                                ) {
                                    Icon(Icons.Default.Replay, contentDescription = null)
                                    Spacer(Modifier.width(8.dp))
                                    Text("Start over", maxLines = 1)
                                }
                            }
                            OutlinedButton(
                                onClick = { actions.onSetOnList(title, !title.onList) },
                                colors = quiet,
                                modifier = Modifier.inRow(rows),
                            ) {
                                Icon(if (title.onList) Icons.Default.Check else Icons.Default.Add, contentDescription = null)
                                Spacer(Modifier.width(8.dp))
                                Text("My List", maxLines = 1)
                            }
                            val allWatched = title.episodeCount > 0uL && title.watchedCount == title.episodeCount
                            OutlinedButton(
                                onClick = { actions.onSetTitleWatched(title, !allWatched) },
                                colors = quiet,
                                modifier = Modifier.inRow(rows),
                            ) {
                                Icon(
                                    if (allWatched) Icons.Default.CheckCircle else Icons.Outlined.CheckCircle,
                                    contentDescription = null,
                                )
                                Spacer(Modifier.width(8.dp))
                                Text(if (allWatched) "Watched" else "Mark watched", maxLines = 1)
                            }
                        }
                    }
                }
                if (parts.isNotEmpty()) {
                    item(key = "parts") {
                        // Down onto the row lands on the part shown, not on
                        // whichever sits level with the button left.
                        CardRow(
                            listOfNotNull("Watch order", "${here + 1} of ${parts.size}".takeIf { here >= 0 }).joinToString("  ·  "),
                            Modifier
                                .padding(top = 16.dp)
                                .onDown { activeIndex >= 0 && run { toActive(); true } },
                            rememberLazyListState(initialFirstVisibleItemIndex = here.coerceAtLeast(0)),
                            enter = shownPart,
                        ) {
                            itemsIndexed(parts, key = { _, part -> "${part.key}#${part.season}" }) { at, part ->
                                PartCard(
                                    part,
                                    at + 1,
                                    parts.stands(at, here),
                                    titleOf(part.key),
                                    onClick = {
                                        page.holdPlace("parts")
                                        if (part.key == title.key) seasonIndex = part.season.toInt() else actions.onOpenPart(part)
                                    },
                                    modifier = if (at == here) Modifier.focusRequester(shownPart) else Modifier,
                                )
                            }
                        }
                    }
                }
                season?.let { shown ->
                    // Counted across seasons, which is how the player and the menu's
                    // "up to here" count.
                    val offset = title.seasons.take(seasonIndex).sumOf { it.episodes.size }
                    itemsIndexed(shown.episodes, key = { _, it -> "${it.shareId}/${it.linkId}" }) { index, episode ->
                        EpisodeLine(
                            episode,
                            episode.heading(index),
                            enabled = playerReady,
                            onPlay = { actions.onPlay(offset + index) },
                            onMenu = { menuFor = episode },
                            modifier = Modifier
                                .padding(top = if (index == 0) 16.dp else 0.dp)
                                .then(if (index == activeIndex) Modifier.focusRequester(active) else Modifier),
                        )
                    }
                }
                if (moreLike.isNotEmpty()) {
                    item(key = "more-like") {
                        CardRow("More like this", Modifier.padding(top = 24.dp)) {
                            items(moreLike, key = { it.key }) { other ->
                                PosterCard(other, { actions.onOpenTitle(other) }, { titleMenu = other })
                            }
                        }
                    }
                }
            }
        }
    }

    menuFor?.let { episode ->
        val at = playlist.indexOfFirst { it.linkId == episode.linkId }
        TvMenu(
            episode.label,
            title.displayName,
            listOfNotNull(
                MenuEntry(Icons.Default.PlayArrow, if (episode.resumeAt != null) "Resume" else "Play") {
                    actions.onPlay(at)
                }.takeIf { playerReady && at >= 0 },
                MenuEntry(
                    if (episode.watched) Icons.Outlined.CheckCircle else Icons.Default.CheckCircle,
                    if (episode.watched) "Mark unwatched" else "Mark watched",
                ) { actions.onMarkEpisodes(listOf(episode), !episode.watched, episode.label) },
                MenuEntry(Icons.Default.DoneAll, "Mark watched up to here") {
                    actions.onMarkEpisodes(playlist.take(at + 1), true, "${title.displayName} up to ${episode.label}")
                }.takeIf { at > 0 },
            ),
            onDismiss = { menuFor = null },
        )
    }
    titleMenu?.let { other ->
        TvMenu(
            other.displayName,
            null,
            listOf(
                MenuEntry(
                    if (other.onList) Icons.Default.Check else Icons.Default.Add,
                    if (other.onList) "Remove from My List" else "Add to My List",
                ) { actions.onSetOnList(other, !other.onList) },
            ),
            onDismiss = { titleMenu = null },
        )
    }
}

/** Where the header's buttons ended up, which wrap onto a second row when they do not fit. */
private class ButtonRows {
    /** The height of all the rows, and the bottom edge of the button with the focus. */
    var height = 0
    var focusedBottom = 0f

    /** The buttons of a row are centred on it, and a row is taller than its smallest gap. */
    val onLast: Boolean get() = height - focusedBottom < height / 4f
}

/** Tell [rows] where this button is while it has the focus. */
@Composable
private fun Modifier.inRow(rows: ButtonRows): Modifier {
    var bottom by remember { mutableFloatStateOf(0f) }
    return onPlaced { bottom = it.boundsInParent().bottom }
        .onFocusChanged { if (it.hasFocus) rows.focusedBottom = bottom }
}

/** Down, for [act] to take: false leaves it to the ordinary focus search. */
private fun Modifier.onDown(act: () -> Boolean): Modifier = onPreviewKeyEvent { event ->
    event.key == Key.DirectionDown && event.type == KeyEventType.KeyDown && act()
}

/**
 * One episode: a frame of it with how far through it is, its name, and the
 * provider's synopsis. OK plays it; Menu has the rest.
 */
@Composable
private fun EpisodeLine(
    episode: EpisodeRecord,
    heading: String,
    enabled: Boolean,
    onPlay: () -> Unit,
    onMenu: () -> Unit,
    modifier: Modifier = Modifier,
) {
    Surface(
        onClick = onPlay,
        onLongClick = onMenu,
        enabled = enabled,
        modifier = modifier
            .padding(horizontal = TV_SIDE - EPISODE_INSET)
            .fillMaxWidth(EPISODE_WIDTH)
            .onMenuKey(onMenu),
        shape = ClickableSurfaceDefaults.shape(RoundedCornerShape(CORNER.dp)),
        colors = ClickableSurfaceDefaults.colors(
            containerColor = androidx.compose.ui.graphics.Color.Transparent,
            focusedContainerColor = MaterialTheme.colorScheme.surfaceVariant,
            // tv-material's focused text is for its own light focus colour; on
            // this one it would be dark on dark.
            contentColor = MaterialTheme.colorScheme.onSurface,
            focusedContentColor = MaterialTheme.colorScheme.onSurface,
        ),
        scale = ClickableSurfaceDefaults.scale(focusedScale = 1.02f),
        border = ClickableSurfaceDefaults.border(focusedBorder = focusBorder(RoundedCornerShape(CORNER.dp))),
    ) {
        Row(Modifier.padding(EPISODE_INSET), verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.width(STILL_WIDTH).aspectRatio(16f / 9f)) {
                RemoteArtwork(
                    episode.stillUrl,
                    heading,
                    Modifier.fillMaxSize().clearAndSetSemantics {},
                    fallback = episode.thumbnailSource,
                    labelled = false,
                    maxEdge = STILL_WIDTH,
                )
                episode.progress?.takeIf { !episode.watched }?.let { progress ->
                    AccentProgress(
                        progress = { progress.toFloat() },
                        modifier = Modifier.align(Alignment.BottomCenter).padding(6.dp),
                    )
                }
                if (episode.watched) {
                    Icon(
                        Icons.Default.CheckCircle,
                        contentDescription = "Watched",
                        tint = MaterialTheme.colorScheme.border,
                        modifier = Modifier.align(Alignment.TopEnd).padding(6.dp).size(20.dp),
                    )
                }
            }
            Column(Modifier.padding(start = 16.dp).weight(1f)) {
                Text(heading, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(
                    listOfNotNull(
                        episode.label,
                        episode.runtime?.let(::formatRuntime),
                        episode.timeLeft(),
                    ).joinToString(" · "),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 1,
                )
                episode.providerOverview?.let {
                    Text(
                        it,
                        style = MaterialTheme.typography.bodySmall,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.padding(top = 4.dp),
                    )
                }
            }
        }
    }
}

/**
 * One part of the franchise: its cover, its place in the order and what it is.
 * The phone's card, at a television's size.
 */
@Composable
private fun PartCard(
    part: FranchisePartRecord,
    place: Int,
    stands: Stands,
    title: TitleRecord?,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val scheme = MaterialTheme.colorScheme
    val shape = RoundedCornerShape(CORNER.dp)
    val here = stands == Stands.Here
    Surface(
        selected = here,
        onClick = { if (!here) onClick() },
        modifier = modifier.size(PART_WIDTH, PART_HEIGHT),
        shape = SelectableSurfaceDefaults.shape(shape),
        colors = SelectableSurfaceDefaults.colors(
            containerColor = scheme.surfaceVariant,
            contentColor = scheme.onSurface,
            focusedContainerColor = scheme.surfaceVariant,
            focusedContentColor = scheme.onSurface,
            selectedContainerColor = scheme.secondaryContainer,
            selectedContentColor = scheme.onSurface,
            focusedSelectedContainerColor = scheme.secondaryContainer,
            focusedSelectedContentColor = scheme.onSurface,
        ),
        scale = SelectableSurfaceDefaults.scale(focusedScale = 1.03f, focusedSelectedScale = 1.03f),
        border = SelectableSurfaceDefaults.border(
            focusedBorder = focusBorder(shape),
            focusedSelectedBorder = focusBorder(shape),
        ),
    ) {
        Row(Modifier.fillMaxSize()) {
            RemoteArtwork(
                part.posterUrl,
                part.name,
                Modifier.fillMaxHeight().aspectRatio(2f / 3f).clearAndSetSemantics {},
                fallback = part.thumbnailFrom(title),
                labelled = false,
                maxEdge = PART_HEIGHT,
            )
            Column(Modifier.padding(horizontal = 12.dp, vertical = 10.dp).weight(1f)) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(
                        listOfNotNull(place.toString(), stands.word).joinToString("  ·  "),
                        style = MaterialTheme.typography.labelMedium,
                        color = if (stands == Stands.Elsewhere) scheme.onSurfaceVariant else scheme.border,
                        maxLines = 1,
                        modifier = Modifier.weight(1f),
                    )
                    if (part.watched) {
                        Icon(
                            Icons.Default.CheckCircle,
                            contentDescription = "Watched",
                            tint = scheme.onSurfaceVariant,
                            modifier = Modifier.size(16.dp),
                        )
                    }
                }
                Text(
                    part.name,
                    style = MaterialTheme.typography.titleSmall,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f),
                )
                Text(
                    part.facts,
                    style = MaterialTheme.typography.bodySmall,
                    color = scheme.onSurfaceVariant,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                part.progress?.takeIf { !part.watched }?.let { seen ->
                    AccentProgress(progress = { seen.toFloat() }, modifier = Modifier.padding(top = 6.dp))
                }
            }
        }
    }
}

/** How far across the header runs, leaving the backdrop clear to its right. */
private const val HEADER_WIDTH = 0.62f

/** How far across an episode runs: a line of synopsis, not a paragraph. */
private const val EPISODE_WIDTH = 0.8f

private val PART_WIDTH = 300.dp
private val PART_HEIGHT = 112.dp

private val TITLE_LOGO = 88.dp
private val STILL_WIDTH = 176.dp
private val EPISODE_INSET = 8.dp

/** How much of the page shows under a secondary button over artwork. */
private const val QUIET_BUTTON_ALPHA = 0.72f
