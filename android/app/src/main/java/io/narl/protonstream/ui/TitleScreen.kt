package io.narl.protonstream.ui

import io.narl.protonstream.ui.theme.TileShape
import androidx.compose.ui.unit.sp
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.foundation.text.TextAutoSize
import android.content.Intent
import androidx.activity.compose.PredictiveBackHandler
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.layout.widthIn
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.runtime.derivedStateOf
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.platform.LocalDensity
import kotlin.coroutines.cancellation.CancellationException
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import io.narl.protonstream.ui.theme.LocalBrand
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.CheckCircle
import androidx.compose.material.icons.outlined.CheckCircle
import androidx.compose.material.icons.filled.DoneAll
import androidx.compose.material.icons.filled.Download
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Edit
import androidx.compose.material.icons.filled.RemoveDone
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.livedata.observeAsState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.core.net.toUri
import androidx.work.WorkManager
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import io.narl.protonstream.download.DownloadCoordinator
import io.narl.protonstream.download.DownloadStateStore
import io.narl.protonstream.download.RetainedDownload
import io.narl.protonstream.native.NativeRuntime
import io.narl.protonstream.ui.theme.AccentButton
import io.narl.protonstream.ui.theme.DangerButton
import io.narl.protonstream.ui.theme.AccentProgress
import io.narl.protonstream.ui.theme.EdgedButton
import io.narl.protonstream.ui.theme.QuietButton
import io.narl.protonstream.ui.theme.TonalButton
import io.narl.protonstream.ui.theme.solid
import androidx.compose.foundation.border
import uniffi.pstr_android.BrowseFacet
import uniffi.pstr_android.CastRecord
import androidx.compose.material.icons.filled.Movie
import uniffi.pstr_android.TitleRecord
import uniffi.pstr_android.TitleType
import uniffi.pstr_android.EpisodeRecord
import uniffi.pstr_android.SeasonRecord
import uniffi.pstr_android.MatchRecord
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.material3.FilterChip
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.ArrowDropDown
import androidx.compose.material.icons.filled.Replay
import androidx.compose.material.icons.automirrored.filled.OpenInNew
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.material3.Tab
import androidx.compose.material3.PrimaryTabRow
import androidx.compose.material.icons.filled.Info
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.MoreHoriz
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.runtime.saveable.rememberSaveable

@Composable
internal fun TitleScreen(
    title: TitleRecord,
    playerReady: Boolean,
    onPlay: (List<EpisodeRecord>, Int) -> Unit,
    onBack: () -> Unit,
    onPreferenceError: (Throwable) -> Unit,
    onMetadataChanged: () -> Unit,
    onSetWatched: (EpisodeRecord, Boolean) -> Unit,
    padding: PaddingValues,
    /** Several episodes seen or unseen at once, named for the message. */
    onMarkEpisodes: (List<EpisodeRecord>, Boolean, String) -> Unit = { _, _, _ -> },
    /** Every title of its franchise, in release order, this one included. */
    franchise: List<TitleRecord> = emptyList(),
    onOpenTitle: (TitleRecord) -> Unit = {},
    onSetOnList: (TitleRecord, Boolean) -> Unit = { _, _ -> },
    /** The titles most like it, best first. */
    moreLike: List<TitleRecord> = emptyList(),
    /** Open every title sharing a genre, studio or director. */
    onBrowse: (BrowseFacet) -> Unit = {},
    /** Which tab a title with episodes opens on; About for a screenshot of it. */
    initialTab: TitleTab = TitleTab.Episodes,
) {
    val context = LocalContext.current
    val download = rememberDownload()
    var showMatch by remember(title.key) { mutableStateOf(false) }
    var overviewOpen by remember(title.key) { mutableStateOf(false) }

    // Predictive back: the page shrinks towards the library as the gesture
    // is dragged, and springs back if it is let go of, so the viewer sees
    // where back goes before committing to it.
    var backProgress by remember { mutableFloatStateOf(0f) }
    PredictiveBackHandler { gesture ->
        try {
            gesture.collect { backProgress = it.progress }
            onBack()
        } catch (cancelled: CancellationException) {
            backProgress = 0f
            throw cancelled
        }
    }

    // Display order across seasons: what previous/next and autoplay walk, and
    // the same order the desktop client uses.
    val playlist = remember(title) { title.seasons.flatMap(SeasonRecord::episodes) }
    val nextUp = remember(playlist) { nextUpIndex(playlist, title.continueIndex) }
    val upNext = playlist.getOrNull(nextUp)
    // One season on screen at a time, opened on the one Play would land in: a
    // forty-episode show as stacked sections is one long scroll to the part
    // that matters.
    var seasonIndex by remember(title.key) {
        mutableStateOf(
            title.seasons.indexOfFirst { season -> season.episodes.any { it.linkId == upNext?.linkId } }
                .coerceAtLeast(0),
        )
    }
    val season = title.seasons.getOrNull(seasonIndex)
    // Live download state per episode, so a row can show progress and be paused
    // without a trip to the Downloads tab.
    val work by WorkManager.getInstance(context)
        .getWorkInfosByTagLiveData(DownloadCoordinator.TAG).observeAsState(emptyList())
    // Decoded off the main thread: WorkManager reports progress several times
    // a second while a season downloads, and each report re-reads every record.
    val downloads by produceState(emptyList<RetainedDownload>(), work) {
        value = withContext(Dispatchers.IO) { DownloadStateStore(context).records() }
    }
    // Looked up per episode row: by share and link, not a scan per row.
    val downloadsByEpisode = remember(downloads) { downloads.associateBy { it.shareId to it.linkId } }

    // On a tablet the page keeps a phone's reading width, centred: a Play
    // button and synopsis lines two thousand pixels wide are read by turning
    // the head. The backdrop still spans the window, but no taller than about
    // half of it, or a landscape tablet opened on a picture and nothing else.
    BoxWithConstraints(
        Modifier
            .fillMaxSize()
            .graphicsLayer {
                val scale = 1f - 0.1f * backProgress
                scaleX = scale
                scaleY = scale
                shape = RoundedCornerShape((32 * backProgress).dp)
                clip = backProgress > 0f
            }
            .padding(padding),
    ) {
        val side = ((maxWidth - READABLE_WIDTH) / 2).coerceAtLeast(0.dp)
        // Shallow: on a phone the picture said what the title was and then
        // took the first screen, and the episodes began below the fold.
        val backdropHeight = minOf(maxWidth * 9f / 16f, maxHeight * if (LocalDensity.current.fontScale > 1.3f) 0.18f else 0.28f)
        val list = rememberLazyListState()
        var mood by remember(title.key) { mutableStateOf<Color?>(null) }
        val veil = moodVeil(mood)
        // Episodes and About as tabs, for anything with more than one file to
        // pick: the next episode within a thumb's reach, the rest one tap
        // away. A film has one file and no list to put first.
        val tabbed = playlist.size > 1
        var tab by rememberSaveable(title.key) { mutableStateOf(initialTab) }
        val showing = if (tabbed) tab else TitleTab.About
        val seasonPicker = @Composable { modifier: Modifier ->
            SeasonBar(
                title = title,
                seasonIndex = seasonIndex,
                onPick = { seasonIndex = it },
                onMarkEpisodes = onMarkEpisodes,
                onDownload = { episodes, label -> download(episodes, label) },
                modifier = modifier,
            )
        }
        val tabsAndSeasons = @Composable {
            Column(Modifier.fillMaxWidth().background(MaterialTheme.colorScheme.background)) {
                if (tabbed) {
                    TitleTabs(tab, { tab = it }, Modifier.padding(horizontal = side + 16.dp))
                }
                if (showing == TitleTab.Episodes) {
                    seasonPicker(Modifier.padding(start = side + 16.dp, end = side + 4.dp, top = 4.dp))
                }
            }
        }
        LazyColumn(
            modifier = Modifier.fillMaxSize(),
            state = list,
            contentPadding = PaddingValues(bottom = 24.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            item(key = "backdrop") {
                // Edge to edge, fading into the page: the art is the first thing
                // the page says, and a framed thumbnail with a margin round it read
                // as one card among the many below it.
                Box(Modifier.sharedArt(title.key).fillMaxWidth().height(backdropHeight).clipToBounds()) {
                    // At half the speed of the page, so the picture stays
                    // behind the page rather than being part of it.
                    Backdrop(
                        title,
                        Modifier.fillMaxSize().graphicsLayer {
                            translationY = if (list.firstVisibleItemIndex == 0) list.firstVisibleItemScrollOffset * PARALLAX else 0f
                        },
                        onMood = { mood = it },
                    )
                    Box(
                        Modifier.fillMaxSize().background(
                            Brush.verticalGradient(
                                0.4f to Color.Transparent,
                                // The picture's own colour on the way into the
                                // page, as on the library's banner.
                                0.75f to veil.copy(alpha = 0.55f),
                                1f to MaterialTheme.colorScheme.background,
                            ),
                        ),
                    )
                }
            }
            item(key = "heading") {
                Column(Modifier.padding(horizontal = side + 16.dp)) {
                    val heading = @Composable {
                        Text(title.displayName, style = MaterialTheme.typography.displayLarge)
                    }
                    // A light page keeps the name: a clear logo is lettering
                    // made for dark art, white as often as not.
                    if (MaterialTheme.colorScheme.background.luminance() < 0.5f) {
                        RemoteLogo(
                            title.logoUrl,
                            title.displayName,
                            Modifier.fillMaxWidth(0.7f).heightIn(max = 88.dp).padding(bottom = 4.dp),
                            heading,
                        )
                    } else {
                        heading()
                    }
                    // One line of what it is, and where it stands beside it.
                    val status = statusText(title)
                    FlowRow(
                        Modifier.padding(top = 6.dp),
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                        verticalArrangement = Arrangement.spacedBy(4.dp),
                        itemVerticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(
                            copperStar(
                                listOfNotNull(
                                    title.formatLabel,
                                    title.seasonLabel ?: (title.metadataYear ?: title.year)?.toString(),
                                    // A series' running time is its episodes', which each row says.
                                    title.runtime?.takeIf { title.kind == TitleType.FILM }?.let(::formatRuntime),
                                    title.rating?.let { "$STAR %.1f".format(it) },
                                    "${title.watchedCount} of ${title.episodeCount} watched".takeIf { title.episodeCount > 1uL },
                                ).joinToString("  ·  "),
                            ),
                            inlineContent = starIcon(),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        status?.let { (text, live) -> StatusChip(text, live) }
                    }
                    // The one thing the page is for, full width and naming what it
                    // will play and how much of it is left: "Resume" alone left
                    // the viewer guessing which episode of forty it meant.
                    AccentButton(
                        onClick = { onPlay(playlist, nextUp) },
                        enabled = playerReady && playlist.isNotEmpty(),
                        modifier = Modifier.fillMaxWidth().padding(top = 16.dp),
                    ) {
                        Icon(Icons.Default.PlayArrow, contentDescription = null, modifier = Modifier.size(20.dp))
                        Spacer(Modifier.width(8.dp))
                        // Two lines at a large font size, rather than cutting
                        // off how much is left.
                        Text(
                            playLabel(playerReady, upNext, title.watchedCount > 0uL, playlist.size),
                            maxLines = 2,
                            overflow = TextOverflow.Ellipsis,
                            textAlign = TextAlign.Center,
                        )
                    }
                    // Three actions and a menu: the rest are things done once
                    // to a title, not each time it is opened.
                    FlowRow(
                        Modifier.fillMaxWidth().padding(top = 12.dp),
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                        maxItemsInEachRow = if (LocalDensity.current.fontScale > 1.3f) 2 else 3,
                    ) {
                        TitleAction(
                            if (title.onList) Icons.Default.Check else Icons.Default.Add,
                            "My List",
                            Modifier.weight(1f).semantics {
                                stateDescription = if (title.onList) "On My List" else "Not on My List"
                            },
                        ) { onSetOnList(title, !title.onList) }
                        TitleAction(Icons.Default.Download, "Download", Modifier.weight(1f)) {
                            download(playlist, title.displayName)
                        }
                        Box(Modifier.weight(1f)) {
                            var more by remember { mutableStateOf(false) }
                            TitleAction(Icons.Default.MoreHoriz, "More", Modifier.fillMaxWidth()) { more = true }
                            DropdownMenu(expanded = more, onDismissRequest = { more = false }) {
                                // Only where it would do something different: an
                                // unstarted show already starts at the beginning.
                                if (upNext?.resumeAt != null || title.watchedCount > 0uL) {
                                    DropdownMenuItem(
                                        text = { Text("Start over") },
                                        leadingIcon = { Icon(Icons.Default.Replay, contentDescription = null) },
                                        enabled = playerReady,
                                        onClick = {
                                            more = false
                                            onPlay(playlist, 0)
                                        },
                                    )
                                }
                                DropdownMenuItem(
                                    text = { Text("Change match") },
                                    leadingIcon = { Icon(Icons.Default.Edit, contentDescription = null) },
                                    onClick = {
                                        more = false
                                        showMatch = true
                                    },
                                )
                                // In the browser: the app itself never requests it.
                                title.trailerUrl?.let { url ->
                                    DropdownMenuItem(
                                        text = { Text("Trailer") },
                                        leadingIcon = { Icon(Icons.Default.Movie, contentDescription = null) },
                                        onClick = {
                                            more = false
                                            runCatching {
                                                context.startActivity(Intent(Intent.ACTION_VIEW, url.toUri()))
                                            }.onFailure(onPreferenceError)
                                        },
                                    )
                                }
                                // The provider's own page for this title: where a
                                // viewer goes to check the match is what they have.
                                title.externalUrl?.let { url ->
                                    DropdownMenuItem(
                                        text = { Text("Open on ${title.metadataProvider?.displayName() ?: "the provider"}") },
                                        leadingIcon = { Icon(Icons.AutoMirrored.Filled.OpenInNew, contentDescription = null) },
                                        onClick = {
                                            more = false
                                            runCatching {
                                                context.startActivity(Intent(Intent.ACTION_VIEW, url.toUri()))
                                            }.onFailure(onPreferenceError)
                                        },
                                    )
                                }
                            }
                        }
                    }
                    // Two lines of what it is about, for someone who has not
                    // started it; the whole of it is under About.
                    if (tabbed && title.watchedCount == 0uL && tab == TitleTab.Episodes) {
                        title.overview?.let { overview ->
                            Text(
                                overview.trim(),
                                maxLines = 2,
                                overflow = TextOverflow.Ellipsis,
                                style = MaterialTheme.typography.bodyMedium,
                                modifier = Modifier
                                    .padding(top = 8.dp)
                                    .clickable { tab = TitleTab.About },
                            )
                        }
                    }
                }
            }
            // On the page and not only under About: the library folds a film
            // into its series' tile, and this is the way to it from there.
            if (franchise.size > 1) {
                item(key = "parts") {
                    FranchiseChips(franchise, title.key, onOpenTitle, PaddingValues(horizontal = side + 16.dp))
                }
            }
            if (tabbed || showing == TitleTab.Episodes) {
                item(key = "tabs") { tabsAndSeasons() }
            }
            when (showing) {
                TitleTab.Episodes -> season?.let { shown ->
                    itemsIndexed(shown.episodes, key = { _, it -> it.linkId }) { position, episode ->
                        Box(Modifier.padding(horizontal = side)) {
                            EpisodeRow(
                                episode = episode,
                                numbering = episode.numbering(shown.number, position),
                                position = position,
                                download = downloadsByEpisode[episode.shareId to episode.linkId],
                                playerReady = playerReady,
                                onPlay = { onPlay(playlist, playlist.indexOfFirst { it.linkId == episode.linkId }) },
                                onDownload = { DownloadCoordinator.enqueue(context, episode) },
                                onPause = { DownloadCoordinator.pause(context, it) },
                                onResume = { DownloadCoordinator.resume(context, it) },
                                onSetWatched = { onSetWatched(episode, it) },
                                onWatchedUpTo = {
                                    val upTo = playlist.indexOfFirst { it.linkId == episode.linkId }
                                    onMarkEpisodes(
                                        playlist.take(upTo + 1),
                                        true,
                                        "${title.displayName} up to ${episode.label}",
                                    )
                                },
                            )
                        }
                    }
                }
                TitleTab.About -> {
                    item(key = "about") {
                        About(
                            title = title,
                            season = season,
                            overviewOpen = overviewOpen,
                            onToggleOverview = { overviewOpen = !overviewOpen },
                            onBrowse = onBrowse,
                            modifier = Modifier.padding(horizontal = side + 16.dp),
                        )
                    }
                    if (title.cast.isNotEmpty()) {
                        item(key = "cast") {
                            Column(Modifier.padding(top = 16.dp)) {
                                Text(
                                    "Cast",
                                    style = MaterialTheme.typography.titleMedium,
                                    modifier = Modifier.padding(horizontal = side + 16.dp),
                                )
                                LazyRow(
                                    horizontalArrangement = Arrangement.spacedBy(16.dp),
                                    contentPadding = PaddingValues(start = side + 16.dp, end = side + 16.dp, top = 10.dp),
                                ) {
                                    // Unkeyed: two characters can share a name.
                                    items(title.cast) { member ->
                                        CastTile(member) { actor -> onBrowse(BrowseFacet.Person(actor)) }
                                    }
                                }
                            }
                        }
                    }
                    if (franchise.size > 1) {
                        item(key = "franchise") {
                            Column(Modifier.padding(top = 12.dp)) {
                                Text(
                                    "In this franchise",
                                    style = MaterialTheme.typography.titleMedium,
                                    modifier = Modifier.padding(horizontal = side + 16.dp),
                                )
                                LazyRow(
                                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                                    contentPadding = PaddingValues(start = side + 16.dp, end = side + 16.dp, top = 10.dp),
                                ) {
                                    items(franchise, key = { it.key }) { member ->
                                        FranchiseTile(member, here = member.key == title.key) { onOpenTitle(member) }
                                    }
                                }
                            }
                        }
                    }
                    // A film has its one file here, under what it is about,
                    // where its download can be followed.
                    if (!tabbed) {
                        season?.let { shown ->
                            itemsIndexed(shown.episodes, key = { _, it -> it.linkId }) { position, episode ->
                                Box(Modifier.padding(horizontal = side)) {
                                    EpisodeRow(
                                        episode = episode,
                                        numbering = episode.numbering(shown.number, position),
                                        position = position,
                                        download = downloadsByEpisode[episode.shareId to episode.linkId],
                                        playerReady = playerReady,
                                        onPlay = { onPlay(playlist, playlist.indexOfFirst { it.linkId == episode.linkId }) },
                                        onDownload = { DownloadCoordinator.enqueue(context, episode) },
                                        onPause = { DownloadCoordinator.pause(context, it) },
                                        onResume = { DownloadCoordinator.resume(context, it) },
                                        onSetWatched = { onSetWatched(episode, it) },
                                    )
                                }
                            }
                        }
                    }
                }
            }
            // Under the episodes rather than over them: where to go once this
            // one is done, not what the page is for.
            if (moreLike.isNotEmpty()) {
                item(key = "more-like-this") {
                    Column(Modifier.padding(top = 16.dp)) {
                        Text(
                            "More like this",
                            style = MaterialTheme.typography.titleMedium,
                            modifier = Modifier.padding(horizontal = side + 16.dp),
                        )
                        LazyRow(
                            horizontalArrangement = Arrangement.spacedBy(12.dp),
                            contentPadding = PaddingValues(start = side + 16.dp, end = side + 16.dp, top = 10.dp),
                        ) {
                            items(moreLike, key = { it.key }) { other ->
                                FranchiseTile(other, here = false) { onOpenTitle(other) }
                            }
                        }
                    }
                }
            }
        }
        // The tabs and the season picker stay under the bar once the list has
        // scrolled them up to it: a forty-episode season is a long way back up
        // to change season. Drawn over the list rather than as a sticky item,
        // so pinning them moves nothing.
        val barBottom = with(LocalDensity.current) {
            WindowInsets.statusBars.getTop(this) + TITLE_BAR.roundToPx()
        }
        val tabsIndex = if (franchise.size > 1) TABS_INDEX + 1 else TABS_INDEX
        val pinned by remember(list, tabsIndex) {
            derivedStateOf {
                val tabs = list.layoutInfo.visibleItemsInfo.firstOrNull { it.key == "tabs" }
                when {
                    tabs != null -> tabs.offset < barBottom
                    else -> list.layoutInfo.visibleItemsInfo.firstOrNull()?.let { it.index > tabsIndex } == true
                }
            }
        }
        if (pinned && (tabbed || showing == TitleTab.Episodes)) {
            Box(Modifier.padding(top = with(LocalDensity.current) { barBottom.toDp() })) { tabsAndSeasons() }
        }
        TitleBar(title.displayName, list, with(LocalDensity.current) { backdropHeight.toPx() }, onBack)
    }
    if (showMatch) {
        ChangeMatchDialog(
            title = title,
            onDismiss = { showMatch = false },
            onChanged = { showMatch = false; onMetadataChanged() },
            onError = onPreferenceError,
        )
    }
}

/** The two halves of a title page with episodes to pick. */
internal enum class TitleTab(val label: String) { Episodes("Episodes"), About("About") }

/**
 * Where the tabs sit among the list's items: after the backdrop and the
 * heading, and one further down under a franchise's chips.
 */
private const val TABS_INDEX = 2

/**
 * The parts of the franchise as one line of chips, in release order with the
 * open one picked: from a series to its film and back. The covers are under
 * About; a row of them here put the episodes below the fold.
 */
@Composable
private fun FranchiseChips(
    franchise: List<TitleRecord>,
    openKey: String,
    onOpen: (TitleRecord) -> Unit,
    contentPadding: PaddingValues,
) {
    val here = franchise.indexOfFirst { it.key == openKey }.coerceAtLeast(0)
    LazyRow(
        modifier = Modifier.semantics { contentDescription = "In this franchise" },
        // A long franchise opens on the part shown, not on its first.
        state = rememberLazyListState(initialFirstVisibleItemIndex = here),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        contentPadding = contentPadding,
    ) {
        items(franchise, key = { it.key }) { part ->
            FilterChip(
                selected = part.key == openKey,
                onClick = { if (part.key != openKey) onOpen(part) },
                label = {
                    // Cut in the middle: parts of one story often start with
                    // the same words and differ in the last ones.
                    Text(
                        part.displayName,
                        maxLines = 1,
                        overflow = TextOverflow.MiddleEllipsis,
                        modifier = Modifier.widthIn(max = 240.dp),
                    )
                },
            )
        }
    }
}

@Composable
private fun TitleTabs(tab: TitleTab, onPick: (TitleTab) -> Unit, modifier: Modifier = Modifier) {
    PrimaryTabRow(
        selectedTabIndex = tab.ordinal,
        modifier = modifier,
        containerColor = Color.Transparent,
    ) {
        TitleTab.entries.forEach { entry ->
            Tab(
                selected = entry == tab,
                onClick = { onPick(entry) },
                text = { Text(entry.label) },
                selectedContentColor = LocalBrand.current.accentInk,
                unselectedContentColor = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

/**
 * The words on the Play button: which episode, and for one started, how much
 * of it is left — "Resume S02E04 · 18 min left".
 */
internal fun playLabel(playerReady: Boolean, upNext: EpisodeRecord?, started: Boolean, files: Int): String = when {
    !playerReady -> "Player loading…"
    upNext == null -> "Play"
    upNext.resumeAt != null -> listOfNotNull("Resume ${upNext.label}", upNext.timeLeft()).joinToString(" · ")
    // Watched through, it starts the show again: nothing to continue.
    started && !upNext.watched -> "Continue with ${upNext.label}"
    files == 1 -> "Play"
    else -> "Play ${upNext.label}"
}

/** The season chips or list, and what can be done to the whole season. */
@Composable
private fun SeasonBar(
    title: TitleRecord,
    seasonIndex: Int,
    onPick: (Int) -> Unit,
    onMarkEpisodes: (List<EpisodeRecord>, Boolean, String) -> Unit,
    onDownload: (List<EpisodeRecord>, String) -> Unit,
    modifier: Modifier = Modifier,
) {
    val season = title.seasons.getOrNull(seasonIndex)
    Row(modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        if (title.seasons.size > SEASON_CHIPS || LocalDensity.current.fontScale > 1.3f) {
            // A long-running show's row of chips is a scroll of its own; past a
            // handful it is a list to pick from.
            SeasonList(title.seasons, seasonIndex, onPick, Modifier.weight(1f))
        } else {
            LazyRow(Modifier.weight(1f), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                // By position: two seasons can share a label, and a repeated
                // key is a crash in a lazy list.
                itemsIndexed(title.seasons, key = { index, _ -> index }) { index, entry ->
                    FilterChip(
                        selected = index == seasonIndex,
                        onClick = { onPick(index) },
                        label = { Text(entry.label) },
                    )
                }
            }
        }
        season?.let {
            // For someone joining the show partway, who would otherwise tick
            // every earlier episode one by one.
            val seen = it.episodes.all(EpisodeRecord::watched)
            IconButton(onClick = { onMarkEpisodes(it.episodes, !seen, "${title.displayName} ${it.label}") }) {
                Icon(
                    if (seen) Icons.Default.RemoveDone else Icons.Default.DoneAll,
                    contentDescription = "Mark ${it.label} ${if (seen) "unwatched" else "watched"}",
                )
            }
            IconButton(onClick = { onDownload(it.episodes, "${title.displayName} ${it.label}") }) {
                Icon(Icons.Default.Download, contentDescription = "Download ${it.label}")
            }
        }
    }
}

/**
 * What the title is, for someone deciding whether to watch it: its other
 * names, the picked season's entry, the synopsis, what it is filed under and
 * who made it.
 */
@Composable
private fun About(
    title: TitleRecord,
    season: SeasonRecord?,
    overviewOpen: Boolean,
    onToggleOverview: () -> Unit,
    onBrowse: (BrowseFacet) -> Unit,
    modifier: Modifier = Modifier,
) {
    Column(modifier) {
        // The other names it goes by: the share's when the shown one is the
        // provider's, and the original-language one.
        listOfNotNull(
            title.name.takeIf { it != title.displayName },
            title.originalName?.takeIf { it != title.displayName && it != title.canonicalName },
        ).joinToString("  ·  ").takeIf(String::isNotEmpty)?.let {
            Text(it, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        // What the files are rather than what the title is.
        if (title.quality.isNotEmpty()) {
            Row(Modifier.padding(top = 8.dp), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                title.quality.forEach { SpecBadge(it) }
            }
        }
        title.languages?.let {
            Text(
                it,
                Modifier.padding(top = 8.dp),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        // The picked season, where the provider files it as an entry of its
        // own: its cover and name, and its synopsis in place of season one's.
        season?.takeIf { it.posterUrl != null || it.entryName != null }?.let { art ->
            Row(Modifier.padding(top = 16.dp), verticalAlignment = Alignment.CenterVertically) {
                art.posterUrl?.let { url ->
                    RemoteArtwork(
                        url,
                        art.entryName ?: art.label,
                        Modifier.width(56.dp).aspectRatio(2f / 3f).clip(MaterialTheme.shapes.small),
                        labelled = false,
                        // A 2:3 cover's height.
                        maxEdge = 84.dp,
                    )
                    Spacer(Modifier.width(12.dp))
                }
                Column {
                    Text(art.entryName ?: art.label, style = MaterialTheme.typography.titleSmall)
                    Text(
                        listOfNotNull(art.label, art.year?.toString()).joinToString("  ·  "),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
        }
        (season?.overview ?: title.overview)?.let { overview ->
            // Six lines, then a tap for the rest: a synopsis with its source
            // notes ran to a screen and a half on a phone.
            Text(
                overview.trim(),
                maxLines = if (overviewOpen) Int.MAX_VALUE else 6,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier
                    .padding(top = 12.dp)
                    .clickable(onClick = onToggleOverview),
            )
        }
        // Genres as chips, then the provider's tags quieter after them: a tag
        // is its community describing it, not what it is filed as.
        if (title.genres.isNotEmpty()) {
            FlowRow(
                Modifier.padding(top = 12.dp),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                title.genres.forEach { genre -> GenreChip(genre) { onBrowse(BrowseFacet.Genre(genre)) } }
            }
        }
        // Who made it, as chips that open everything else by them: the
        // desktop's credits row.
        val studios = title.studios.take(2)
        val director = title.directors.take(1)
        if (studios.isNotEmpty() || director.isNotEmpty()) {
            FlowRow(
                Modifier.padding(top = 8.dp),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp),
                itemVerticalAlignment = Alignment.CenterVertically,
            ) {
                listOf(
                    Triple("Studio", studios) { name: String -> BrowseFacet.Studio(name) },
                    Triple("Director", director) { name: String -> BrowseFacet.Person(name) },
                ).filter { it.second.isNotEmpty() }.forEach { (label, names, facet) ->
                    Text(
                        label,
                        style = MaterialTheme.typography.labelMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    names.forEach { name -> GenreChip(name) { onBrowse(facet(name)) } }
                }
            }
        }
        if (title.tags.isNotEmpty()) {
            Text(
                title.tags.take(4).joinToString("  ·  "),
                style = MaterialTheme.typography.labelMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(top = 8.dp),
            )
        }
        // Said plainly, because it changes what a re-match will do: a
        // hand-picked match is not overwritten by an automatic pass.
        if (title.manualMatch) {
            Text(
                "Matched by hand",
                style = MaterialTheme.typography.labelMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(top = 8.dp),
            )
        }
    }
}

/** How fast the backdrop moves against the page scrolling over it. */
private const val PARALLAX = 0.5f

/**
 * The bar over the title page: only the back button while the backdrop is on
 * screen, then — once the backdrop has scrolled away — a solid bar with the
 * title's name, so the page still says whose episodes these are.
 */
@Composable
private fun TitleBar(name: String, list: LazyListState, backdrop: Float, onBack: () -> Unit) {
    val reach = with(LocalDensity.current) { TITLE_BAR.toPx() }
    val solid by remember(list, backdrop) {
        derivedStateOf {
            if (list.firstVisibleItemIndex > 0) {
                1f
            } else {
                ((list.firstVisibleItemScrollOffset - (backdrop - 2 * reach)) / reach).coerceIn(0f, 1f)
            }
        }
    }
    val scheme = MaterialTheme.colorScheme
    Row(
        Modifier
            .fillMaxWidth()
            .background(scheme.surfaceContainer.copy(alpha = solid))
            .statusBarsPadding()
            .height(TITLE_BAR),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        IconButton(
            onClick = onBack,
            modifier = Modifier
                .padding(8.dp)
                .clip(CircleShape)
                // A disc behind the arrow over the picture, gone once the bar
                // is there to sit on.
                .background(Color.Black.copy(alpha = if (solid < 0.9f) 0.62f else 0f)),
        ) {
            Icon(
                Icons.AutoMirrored.Filled.ArrowBack,
                contentDescription = "Back to library",
                tint = if (solid < 0.9f) Color.White else scheme.onSurface,
            )
        }
        Text(
            name,
            style = MaterialTheme.typography.titleLarge,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f).padding(end = 16.dp).graphicsLayer { alpha = if (solid >= 0.9f) 1f else 0f },
        )
    }
}

private val TITLE_BAR = 56.dp

/**
 * One character: a round portrait over their name and who voices them. A voice
 * actor opens every title in the library they are in.
 */
@Composable
private fun CastTile(member: CastRecord, onActor: (String) -> Unit) {
    Column(
        Modifier
            .width(88.dp)
            .focusHighlight(MaterialTheme.shapes.medium, grow = true)
            .clip(MaterialTheme.shapes.medium)
            .then(
                member.actor?.let { actor ->
                    Modifier.clickable(onClickLabel = "Browse $actor") { onActor(actor) }
                } ?: Modifier,
            ),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        RemoteArtwork(
            member.characterImage ?: member.actorImage,
            member.character,
            Modifier.size(76.dp).clip(CircleShape),
            labelled = false,
            // A portrait cropped to the circle's width needs half again its height.
            maxEdge = 114.dp,
        )
        Text(
            member.character,
            style = MaterialTheme.typography.labelMedium,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.padding(top = 6.dp),
        )
        member.actor?.let {
            Text(
                it,
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

/**
 * One part of the franchise, or one title like this one: its cover, what it is
 * and when. In the franchise row this title's own is marked rather than left
 * out, so the row says where it sits in the story.
 */
@Composable
private fun FranchiseTile(title: TitleRecord, here: Boolean, onClick: () -> Unit) {
    Column(
        Modifier
            .width(96.dp)
            .focusHighlight(MaterialTheme.shapes.medium, grow = true)
            .clip(TileShape)
            .clickable(enabled = !here, onClick = onClick),
    ) {
        RemoteArtwork(
            title.posterUrl ?: title.backdropUrl,
            title.displayName,
            Modifier
                .fillMaxWidth()
                .aspectRatio(2f / 3f)
                .clip(MaterialTheme.shapes.medium)
                .then(
                    if (here) {
                        Modifier.border(2.dp, LocalBrand.current.accentInk, MaterialTheme.shapes.medium)
                    } else {
                        Modifier
                    },
                ),
            fallback = title.thumbnailSource,
            // A 96 dp wide 2:3 poster's height.
            maxEdge = 144.dp,
        )
        Text(
            title.displayName,
            style = MaterialTheme.typography.labelMedium,
            fontWeight = if (here) FontWeight.SemiBold else null,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.padding(top = 6.dp),
        )
        Text(
            listOfNotNull(
                title.formatLabel ?: if (title.kind == TitleType.FILM) "Film" else "Series",
                (title.metadataYear ?: title.year)?.toString(),
            ).joinToString(" · "),
            style = MaterialTheme.typography.labelSmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            maxLines = 1,
        )
    }
}

/**
 * What the status chip says — "Airing · episode 7 Sat 11 Oct", "Finished" —
 * and whether more is coming. The desktop's `status_text`.
 */
internal fun statusText(title: TitleRecord): Pair<String, Boolean>? {
    val at = title.nextAiringAt
    val episode = title.nextEpisode
    val next = at != null && episode != null
    val label = title.status ?: (if (next || title.airing) "Airing" else return null)
    val live = next || title.airing
    if (at == null || episode == null) return label to live
    val day = java.time.Instant.ofEpochSecond(at).atZone(java.time.ZoneId.systemDefault())
    return "$label  ·  episode $episode " + day.format(java.time.format.DateTimeFormatter.ofPattern("EEE d MMM")) to live
}

/** The most seasons picked from a row of chips; past it, a list. The desktop's `SEASON_PILLS`. */
private const val SEASON_CHIPS = 5

/** The season shown, as a button that opens the list of all of them. */
@Composable
private fun SeasonList(seasons: List<SeasonRecord>, picked: Int, onPick: (Int) -> Unit, modifier: Modifier = Modifier) {
    var open by remember { mutableStateOf(false) }
    Box(modifier) {
        FilterChip(
            selected = true,
            onClick = { open = true },
            label = { Text(seasons.getOrNull(picked)?.label.orEmpty()) },
            trailingIcon = { Icon(Icons.Default.ArrowDropDown, contentDescription = null) },
        )
        DropdownMenu(expanded = open, onDismissRequest = { open = false }) {
            seasons.forEachIndexed { index, season ->
                DropdownMenuItem(
                    text = { Text(season.label) },
                    onClick = {
                        open = false
                        onPick(index)
                    },
                    trailingIcon = if (index == picked) {
                        { Icon(Icons.Default.Check, contentDescription = "Shown") }
                    } else {
                        null
                    },
                )
            }
        }
    }
}

/** How wide the page's text and controls run on a window wider than a phone. */
private val READABLE_WIDTH = 720.dp

/** One of the title's secondary actions: an icon with its name under it. */
@Composable
private fun TitleAction(
    icon: ImageVector,
    label: String,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    onClick: () -> Unit,
) {
    Column(
        modifier
            .focusHighlight(MaterialTheme.shapes.medium)
            .clip(MaterialTheme.shapes.medium)
            .clickable(enabled = enabled, onClick = onClick)
            .padding(vertical = 8.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Icon(icon, contentDescription = null)
        // Four or five of these share a phone's width. At a large font size a
        // label breaks at its space ("Start / over") or shrinks to fit, rather
        // than ending as "Start …", which says nothing.
        Text(
            label,
            style = MaterialTheme.typography.labelMedium,
            textAlign = TextAlign.Center,
            // A one-word label shrinks; it never breaks inside the word.
            maxLines = if (' ' in label) 2 else 1,
            autoSize = TextAutoSize.StepBased(minFontSize = 8.sp, maxFontSize = MaterialTheme.typography.labelMedium.fontSize),
            modifier = Modifier.padding(top = 4.dp, start = 2.dp, end = 2.dp),
        )
    }
}

/**
 * `S03E38`, `E38`, or the row's place in the season.
 *
 * Mirrors `Episode::numbering` in `pstr-core`, plus the desktop client's
 * fallback to the season folder's number. The last case is deliberately *not*
 * printed as an episode number — nothing in the name numbered this file, and
 * `#4` says "fourth in the list" where `E04` would be a claim about the show.
 * Some ordinal is required regardless: a season of rows that all read the same
 * is a season the viewer cannot navigate at all.
 */
private fun EpisodeRecord.numbering(fallbackSeason: UInt?, position: Int): String {
    val season = this.season ?: fallbackSeason
    val number = this.number
    return when {
        season != null && number != null -> "S%02dE%02d".format(season.toInt(), number.toInt())
        number != null -> "E%02d".format(number.toInt())
        else -> "#${position + 1}"
    }
}

/**
 * One episode: play it, see where it was left, and drive its download.
 *
 * The row *is* the play button — the still, the number and the name are one
 * target, which is what lets the trailing controls be two icons in a fixed
 * column rather than a second row of buttons under every episode.
 */
@Composable
private fun EpisodeRow(
    episode: EpisodeRecord,
    numbering: String,
    position: Int,
    download: RetainedDownload?,
    playerReady: Boolean,
    onPlay: () -> Unit,
    onDownload: () -> Unit,
    onPause: (RetainedDownload) -> Unit,
    onResume: (RetainedDownload) -> Unit,
    onSetWatched: (Boolean) -> Unit,
    onWatchedUpTo: () -> Unit = {},
) {
    // A long press, for someone joining a show partway: everything before
    // this one ticked at once rather than one by one.
    var menu by remember { mutableStateOf(false) }
    // The air date, the file's size and the synopsis, on request: a season
    // of rows that each carry them is scanned past rather than read.
    var open by rememberSaveable(episode.linkId) { mutableStateOf(false) }
    val offline = offlineState(episode.offline, download)
    val heading = episode.heading(position)
    Column(
        Modifier
            .fillMaxWidth()
            .focusHighlight(MaterialTheme.shapes.small)
            .onMenuKey { menu = true }
            .combinedClickable(
                enabled = playerReady,
                onClick = onPlay,
                onLongClick = { menu = true },
                onLongClickLabel = "More for this episode",
            )
            .padding(horizontal = 16.dp, vertical = 6.dp),
    ) {
        DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
            // Watched is a judgement the viewer is allowed to overrule: a
            // half-watched episode they are done with, or one the 90 % rule
            // marked seen because they sat through the credits.
            DropdownMenuItem(
                text = { Text(if (episode.watched) "Mark unwatched" else "Mark watched") },
                leadingIcon = {
                    Icon(
                        if (episode.watched) Icons.Outlined.CheckCircle else Icons.Default.CheckCircle,
                        contentDescription = null,
                    )
                },
                onClick = {
                    menu = false
                    onSetWatched(!episode.watched)
                },
            )
            DropdownMenuItem(
                text = { Text("Mark watched up to here") },
                leadingIcon = { Icon(Icons.Default.DoneAll, contentDescription = null) },
                onClick = {
                    menu = false
                    onWatchedUpTo()
                },
            )
            DropdownMenuItem(
                text = { Text(if (open) "Hide details" else "Show details") },
                leadingIcon = { Icon(Icons.Default.Info, contentDescription = null) },
                onClick = {
                    menu = false
                    open = !open
                },
            )
        }
        Row(verticalAlignment = Alignment.CenterVertically) {
            // With metadata off the provider has no still, and Proton's own
            // thumbnail is a frame of this very episode. Where it was left sits
            // on the still's lower edge, the way every streaming app shows it.
            Box(
                Modifier
                    .width(128.dp)
                    .aspectRatio(16f / 9f)
                    .clip(MaterialTheme.shapes.small),
                contentAlignment = Alignment.Center,
            ) {
                RemoteArtwork(
                    episode.stillUrl,
                    heading,
                    Modifier.fillMaxSize(),
                    fallback = episode.thumbnailSource,
                    labelled = false,
                    maxEdge = 128.dp,
                )
                episode.progress?.takeIf { !episode.watched }?.let { progress ->
                    AccentProgress(
                        progress = { progress.toFloat().coerceIn(0f, 1f) },
                        modifier = Modifier.fillMaxWidth().align(Alignment.BottomCenter),
                    )
                }
                // Seen, said on the picture as well as by the mark at the
                // row's end: a season is scanned by its stills.
                if (episode.watched) {
                    Icon(
                        Icons.Default.Check,
                        contentDescription = null,
                        tint = MaterialTheme.colorScheme.onPrimary,
                        modifier = Modifier
                            .align(Alignment.TopEnd)
                            .padding(5.dp)
                            .size(18.dp)
                            .background(MaterialTheme.colorScheme.primary, CircleShape)
                            .padding(2.dp),
                    )
                }
            }
            Column(Modifier.weight(1f).padding(horizontal = 12.dp)) {
                Text(
                    heading,
                    style = MaterialTheme.typography.titleSmall,
                    // Seen episodes stay legible but stop competing with the
                    // one the viewer has not watched yet.
                    color = if (episode.watched) {
                        MaterialTheme.colorScheme.onSurfaceVariant
                    } else {
                        MaterialTheme.colorScheme.onSurface
                    },
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    listOfNotNull(
                        // How long it runs says more than how big it is; the
                        // size is what there is when no provider said.
                        episode.runtime?.let(::formatRuntime) ?: episode.size?.let(::formatBytes),
                        episode.timeLeft()?.takeIf { !episode.watched },
                    ).joinToString(" · "),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.padding(top = 2.dp),
                )
            }
            // One slot, always the same width, whatever state the download
            // is in, drawn as the Downloads page draws it.
            DownloadSlot(offline, download, onDownload, onPause, onResume)
            // Marking and details: the same menu a long press opens, for
            // whoever does not know the gesture.
            IconButton(onClick = { menu = true }) {
                Icon(Icons.Default.MoreVert, contentDescription = "More for ${episode.label}")
            }
        }
        if (open) {
            Text(
                listOfNotNull(
                    numbering,
                    episode.airDate,
                    episode.size?.takeIf { episode.runtime != null }?.let(::formatBytes),
                ).joinToString(" · "),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(top = 6.dp),
            )
            episode.providerOverview?.let {
                Text(
                    it,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(top = 4.dp),
                )
            }
        }
        // Every state between asking and having says so in words too, not
        // only once bytes arrive: a queued download with nothing yet was a
        // row that looked as if nothing had happened.
        download?.takeIf { offline != OfflineState.None && offline != OfflineState.Available }?.let { active ->
            if (active.total > 0L && offline != OfflineState.Failed) {
                AccentProgress(
                    progress = { (active.downloaded.toFloat() / active.total).coerceIn(0f, 1f) },
                    modifier = Modifier.fillMaxWidth().padding(top = 8.dp),
                    fill = solid(MaterialTheme.colorScheme.tertiary),
                )
            }
            Text(
                if (offline == OfflineState.Failed) {
                    "Download failed: ${failureReason(active)}"
                } else {
                    downloadStatusLine(active, rememberQueueReason(active))
                },
                style = MaterialTheme.typography.bodySmall,
                color = if (offline == OfflineState.Failed) {
                    MaterialTheme.colorScheme.error
                } else {
                    MaterialTheme.colorScheme.onSurfaceVariant
                },
                modifier = Modifier.padding(top = 4.dp),
            )
        }
    }
}

@Composable
internal fun ChangeMatchDialog(
    title: TitleRecord,
    onDismiss: () -> Unit,
    onChanged: () -> Unit,
    onError: (Throwable) -> Unit,
) {
    var term by remember(title.key) { mutableStateOf(title.canonicalName ?: title.name) }
    // A show joined from several folders has a match for each of them.
    var folder by remember(title.key) { mutableStateOf(title.parts.firstOrNull()) }
    var choosingFolder by remember { mutableStateOf(false) }
    val key = folder?.key ?: title.key
    var searching by remember { mutableStateOf(false) }
    // Choosing fetches the entry's episodes too, which is a few requests.
    var choosing by remember { mutableStateOf(false) }
    var options by remember { mutableStateOf<List<MatchRecord>>(emptyList()) }
    var confirmForget by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    if (confirmForget) {
        // Asked, because a match chosen by hand is work the next look-up
        // does not redo: it decides again on its own.
        AlertDialog(
            onDismissRequest = { confirmForget = false },
            title = { Text("Forget this match?") },
            text = {
                Text(
                    "Its poster, description and episode names go, and the next look-up " +
                        "matches it again on its own. A match you chose by hand is lost.",
                )
            },
            confirmButton = {
                DangerButton(onClick = {
                    confirmForget = false
                    scope.launch {
                        runCatching { withContext(Dispatchers.IO) { NativeRuntime.engine().forgetMatch(key) } }
                            .onSuccess { onChanged() }.onFailure(onError)
                    }
                }) { Text("Forget") }
            },
            dismissButton = { TonalButton(onClick = { confirmForget = false }) { Text("Cancel") } },
        )
        return
    }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Change match") },
        text = {
            Column {
                Text("Search the configured metadata providers. Nothing is stored until you choose an entry.")
                folder?.let { picked ->
                    Box(Modifier.padding(top = 8.dp)) {
                        TonalButton(onClick = { choosingFolder = true }) { Text("Folder: ${picked.name}") }
                        DropdownMenu(choosingFolder, onDismissRequest = { choosingFolder = false }) {
                            title.parts.forEach { part ->
                                DropdownMenuItem(
                                    text = { Text(part.name) },
                                    onClick = {
                                        choosingFolder = false
                                        folder = part
                                        term = part.name
                                        options = emptyList()
                                    },
                                )
                            }
                        }
                    }
                }
                RemoteTextField(
                    term,
                    { term = it },
                    Modifier.fillMaxWidth().padding(vertical = 8.dp),
                    label = "Title to search for",
                    singleLine = true,
                )
                AccentButton(enabled = term.isNotBlank() && !searching, onClick = {
                    searching = true
                    scope.launch {
                        runCatching {
                            withContext(Dispatchers.IO) { NativeRuntime.engine().searchMatches(key, term) }
                        }.onSuccess { options = it }.onFailure(onError)
                        searching = false
                    }
                }) { Text(if (searching) "Searching…" else "Search") }
                if (choosing) {
                    Text(
                        "Fetching its episodes…",
                        style = MaterialTheme.typography.bodySmall,
                        modifier = Modifier.padding(top = 8.dp),
                    )
                }
                LazyColumn(Modifier.fillMaxWidth().heightIn(max = 300.dp)) {
                    items(options, key = { "${it.provider}:${it.remoteId}" }) { option ->
                        EdgedButton(
                            onClick = {
                                choosing = true
                                scope.launch {
                                    runCatching {
                                        withContext(Dispatchers.IO) { NativeRuntime.engine().chooseMatch(key, option) }
                                    }.onSuccess { onChanged() }.onFailure(onError)
                                    choosing = false
                                }
                            },
                            enabled = !choosing,
                            modifier = Modifier.fillMaxWidth().padding(top = 6.dp),
                        ) {
                            Column(Modifier.fillMaxWidth()) {
                                Text(option.name, fontWeight = FontWeight.SemiBold)
                                Text(
                                    listOfNotNull(option.year?.toString(), option.originalName, option.provider.displayName())
                                        .joinToString(" · "),
                                )
                            }
                        }
                    }
                }
            }
        },
        confirmButton = {
            QuietButton(onClick = { confirmForget = true }) { Text("Forget match") }
        },
        dismissButton = { TonalButton(onClick = onDismiss) { Text("Close") } },
    )
}
