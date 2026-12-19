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
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.runtime.derivedStateOf
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.platform.LocalDensity
import kotlin.coroutines.cancellation.CancellationException
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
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
import androidx.compose.material.icons.filled.Pause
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
import androidx.compose.material.icons.filled.DownloadDone
import androidx.compose.material.icons.automirrored.filled.OpenInNew
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.graphics.vector.ImageVector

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
        val backdropHeight = minOf(maxWidth * 9f / 16f, maxHeight * 0.55f)
        val list = rememberLazyListState()
        var mood by remember(title.key) { mutableStateOf<Color?>(null) }
        val veil = moodVeil(mood)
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
                    // The other names it goes by: the share's when the shown one
                    // is the provider's, and the original-language one.
                    listOfNotNull(
                        title.name.takeIf { it != title.displayName },
                        title.originalName?.takeIf { it != title.displayName && it != title.canonicalName },
                    ).joinToString("  ·  ").takeIf(String::isNotEmpty)?.let {
                        Text(it, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    Text(
                        copperStar(
                            listOfNotNull(
                                title.formatLabel,
                            title.seasonLabel ?: (title.metadataYear ?: title.year)?.toString(),
                            // A series' running time is its episodes', which each row says.
                            title.runtime?.takeIf { title.kind == TitleType.FILM }?.let(::formatRuntime),
                            title.rating?.let { "★ %.1f".format(it) },
                            "${title.watchedCount} of ${title.episodeCount} watched".takeIf { title.episodeCount > 1uL },
                            ).joinToString("  ·  "),
                        ),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.padding(top = 6.dp),
                    )
                    // Where the title stands, then what the files are rather
                    // than what the title is.
                    val status = statusText(title)
                    if (title.quality.isNotEmpty() || status != null) {
                        Row(
                            Modifier.padding(top = 8.dp),
                            horizontalArrangement = Arrangement.spacedBy(4.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            status?.let { (text, live) ->
                                StatusChip(text, live, Modifier.padding(end = 4.dp))
                            }
                            title.quality.forEach { SpecBadge(it) }
                        }
                    }
                    // The one thing the page is for, full width and naming what it
                    // will play: "Resume" alone left the viewer guessing which
                    // episode of forty it meant.
                    AccentButton(
                        onClick = { onPlay(playlist, nextUp) },
                        enabled = playerReady && playlist.isNotEmpty(),
                        modifier = Modifier.fillMaxWidth().padding(top = 16.dp),
                    ) {
                        Icon(Icons.Default.PlayArrow, contentDescription = null, modifier = Modifier.size(20.dp))
                        Spacer(Modifier.width(8.dp))
                        Text(
                            when {
                                !playerReady -> "Player loading…"
                                upNext == null -> "Play"
                                upNext.resumeAt != null -> "Resume ${upNext.label}"
                                // Watched through, it starts the show again: nothing to continue.
                                title.watchedCount > 0uL && !upNext.watched -> "Continue with ${upNext.label}"
                                playlist.size == 1 -> "Play"
                                else -> "Play ${upNext.label}"
                            },
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                    // Everything else as labelled icons in one row: four actions of
                    // three button styles used to wrap over three lines and bury
                    // the episodes under them.
                    Row(Modifier.fillMaxWidth().padding(top = 12.dp)) {
                        TitleAction(
                            if (title.onList) Icons.Default.Check else Icons.Default.Add,
                            "My List",
                            Modifier.weight(1f).semantics {
                                stateDescription = if (title.onList) "On My List" else "Not on My List"
                            },
                        ) { onSetOnList(title, !title.onList) }
                        // Only where it would do something different: an unstarted
                        // show already starts at the beginning.
                        if (upNext?.resumeAt != null || title.watchedCount > 0uL) {
                            TitleAction(Icons.Default.Replay, "Start over", Modifier.weight(1f), enabled = playerReady) {
                                onPlay(playlist, 0)
                            }
                        }
                        TitleAction(Icons.Default.Download, "Download", Modifier.weight(1f)) {
                            download(playlist, title.displayName)
                        }
                        TitleAction(Icons.Default.Edit, "Match", Modifier.weight(1f)) { showMatch = true }
                        // The provider's own page for this title: where a viewer goes
                        // to check that the thing the app matched is what they have.
                        title.externalUrl?.let { url ->
                            TitleAction(
                                Icons.AutoMirrored.Filled.OpenInNew,
                                title.metadataProvider?.displayName() ?: "Provider",
                                Modifier.weight(1f),
                            ) {
                                runCatching {
                                    context.startActivity(Intent(Intent.ACTION_VIEW, url.toUri()))
                                }.onFailure(onPreferenceError)
                            }
                        }
                    }
                    // The picked season, where the provider files it as an
                    // entry of its own: its cover and name, and its synopsis in
                    // place of season one's.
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
                        // Three lines, then a tap for the rest: a synopsis with its
                        // source notes ran to a screen and a half on a phone.
                        Text(
                            overview.trim(),
                            maxLines = if (overviewOpen) Int.MAX_VALUE else 3,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier
                                .padding(top = 12.dp)
                                .clickable { overviewOpen = !overviewOpen },
                        )
                    }
                    // In the browser: the app itself never requests it.
                    title.trailerUrl?.let { url ->
                        QuietButton(
                            onClick = {
                                runCatching {
                                    context.startActivity(Intent(Intent.ACTION_VIEW, url.toUri()))
                                }.onFailure(onPreferenceError)
                            },
                            modifier = Modifier.padding(top = 4.dp),
                        ) {
                            Icon(Icons.Default.Movie, contentDescription = null, modifier = Modifier.size(18.dp))
                            Spacer(Modifier.width(8.dp))
                            Text("Trailer")
                        }
                    }
                    // Genres as chips, then the provider's tags quieter after
                    // them: a tag is its community describing it, not what it
                    // is filed as.
                    if (title.genres.isNotEmpty()) {
                        FlowRow(
                            Modifier.padding(top = 12.dp),
                            horizontalArrangement = Arrangement.spacedBy(6.dp),
                            verticalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            title.genres.forEach { genre -> GenreChip(genre) { onBrowse(BrowseFacet.Genre(genre)) } }
                        }
                    }
                    // Who made it, as chips that open everything else by them:
                    // the desktop's credits row.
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
            item(key = "seasons") {
                Row(
                    Modifier.fillMaxWidth().padding(start = side + 16.dp, end = side + 4.dp, top = 12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    if (title.seasons.size > SEASON_CHIPS) {
                        // A long-running show's row of chips is a scroll of
                        // its own; past a handful it is a list to pick from.
                        SeasonList(title.seasons, seasonIndex, { seasonIndex = it }, Modifier.weight(1f))
                    } else {
                        LazyRow(Modifier.weight(1f), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            // By position: two seasons can share a label, and a
                            // repeated key is a crash in a lazy list.
                            itemsIndexed(title.seasons, key = { index, _ -> index }) { index, entry ->
                                FilterChip(
                                    selected = index == seasonIndex,
                                    onClick = { seasonIndex = index },
                                    label = { Text(entry.label) },
                                )
                            }
                        }
                    }
                    season?.let {
                        // For someone joining the show partway, who would
                        // otherwise tick every earlier episode one by one.
                        val seen = it.episodes.all(EpisodeRecord::watched)
                        IconButton(onClick = { onMarkEpisodes(it.episodes, !seen, "${title.displayName} ${it.label}") }) {
                            Icon(
                                if (seen) Icons.Default.RemoveDone else Icons.Default.DoneAll,
                                contentDescription = "Mark ${it.label} ${if (seen) "unwatched" else "watched"}",
                            )
                        }
                        IconButton(onClick = { download(it.episodes, "${title.displayName} ${it.label}") }) {
                            Icon(Icons.Default.Download, contentDescription = "Download ${it.label}")
                        }
                    }
                }
            }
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
                .background(Color.Black.copy(alpha = 0.4f * (1f - solid))),
        ) {
            Icon(
                Icons.AutoMirrored.Filled.ArrowBack,
                contentDescription = "Back to library",
                tint = lerp(Color.White, scheme.onSurface, solid),
            )
        }
        Text(
            name,
            style = MaterialTheme.typography.titleLarge,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f).padding(end = 16.dp).graphicsLayer { alpha = solid },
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
                        Modifier.border(2.dp, MaterialTheme.colorScheme.primary, MaterialTheme.shapes.medium)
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
    val running = download?.status == RetainedDownload.STATUS_RUNNING ||
        download?.status == RetainedDownload.STATUS_QUEUED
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
            DropdownMenuItem(
                text = { Text("Mark watched up to here") },
                leadingIcon = { Icon(Icons.Default.DoneAll, contentDescription = null) },
                onClick = {
                    menu = false
                    onWatchedUpTo()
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
                        numbering,
                        // How long it runs says more than how big it is; the
                        // size is what there is when no provider said.
                        episode.runtime?.let(::formatRuntime) ?: episode.size?.let(::formatBytes),
                        episode.airDate,
                    ).joinToString(" · "),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.padding(top = 2.dp),
                )
            }
            // Watched is a judgement the viewer is allowed to overrule: a
            // half-watched episode they are done with, or one the 90 % rule
            // marked seen because they sat through the credits.
            IconButton(onClick = { onSetWatched(!episode.watched) }) {
                Icon(
                    if (episode.watched) Icons.Default.CheckCircle else Icons.Outlined.CheckCircle,
                    contentDescription = if (episode.watched) "Mark unwatched" else "Mark watched",
                    tint = if (episode.watched) {
                        MaterialTheme.colorScheme.primary
                    } else {
                        MaterialTheme.colorScheme.outline
                    },
                )
            }
            // One slot, always the same width, whatever state the download
            // is in — including "there is nothing to say", where an empty
            // box keeps the rows above and below it aligned.
            Box(Modifier.size(48.dp), contentAlignment = Alignment.Center) {
                when {
                    episode.offline -> Icon(
                        Icons.Default.DownloadDone,
                        contentDescription = "Saved offline",
                        tint = MaterialTheme.colorScheme.tertiary,
                    )
                    running -> IconButton(onClick = { onPause(download!!) }) {
                        Icon(Icons.Default.Pause, contentDescription = "Pause download")
                    }
                    download != null -> IconButton(onClick = { onResume(download) }) {
                        Icon(Icons.Default.Download, contentDescription = "Resume download")
                    }
                    else -> IconButton(onClick = onDownload) {
                        Icon(Icons.Default.Download, contentDescription = "Download")
                    }
                }
            }
        }
        episode.providerOverview?.let {
            Text(
                it,
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.padding(top = 6.dp),
            )
        }
        download?.takeIf { it.total > 0L && !episode.offline }?.let { active ->
            AccentProgress(
                progress = { (active.downloaded.toFloat() / active.total).coerceIn(0f, 1f) },
                modifier = Modifier.fillMaxWidth().padding(top = 8.dp),
                fill = solid(MaterialTheme.colorScheme.tertiary),
            )
            Text(
                downloadStatusLine(active, rememberQueueReason(active)),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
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
                        runCatching { withContext(Dispatchers.IO) { NativeRuntime.engine().forgetMatch(title.key) } }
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
                RemoteTextField(term, { term = it }, Modifier.fillMaxWidth().padding(vertical = 8.dp), singleLine = true)
                AccentButton(enabled = term.isNotBlank() && !searching, onClick = {
                    searching = true
                    scope.launch {
                        runCatching {
                            withContext(Dispatchers.IO) { NativeRuntime.engine().searchMatches(title.key, term) }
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
                                        withContext(Dispatchers.IO) { NativeRuntime.engine().chooseMatch(title.key, option) }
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
