package io.narl.protonstream.ui

import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.background
import androidx.compose.animation.slideOutVertically
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.fadeOut
import androidx.compose.animation.fadeIn
import androidx.compose.animation.AnimatedVisibility
import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.ExperimentalSharedTransitionApi
import androidx.compose.animation.SharedTransitionLayout
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.material3.VerticalDivider
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.calculateEndPadding
import androidx.compose.foundation.layout.calculateStartPadding
import androidx.compose.material3.Card
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.ScaffoldDefaults
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.plus
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarDuration
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.SnackbarResult
import androidx.compose.material3.Text
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.VideoLibrary
import androidx.compose.material.icons.filled.Share
import androidx.compose.material.icons.filled.Sync
import androidx.compose.material.icons.filled.Download
import androidx.compose.material.icons.filled.History
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Pause
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material3.adaptive.currentWindowAdaptiveInfo
import androidx.compose.material3.adaptive.navigationsuite.NavigationSuiteScaffold
import androidx.compose.material3.adaptive.navigationsuite.NavigationSuiteScaffoldDefaults
import androidx.compose.material3.adaptive.navigationsuite.NavigationSuiteType
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import kotlinx.coroutines.delay
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.shadow
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.widthIn
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.viewmodel.compose.viewModel
import androidx.work.WorkManager
import io.narl.protonstream.ui.theme.QuietButton
import io.narl.protonstream.ui.theme.accentNavigationColors
import uniffi.pstr_android.BrowseFacet
import uniffi.pstr_android.FranchisePartRecord
import uniffi.pstr_android.TitleRecord
import uniffi.pstr_android.EpisodeRecord
import uniffi.pstr_android.SeasonRecord
import io.narl.protonstream.playback.LibmpvHost
import io.narl.protonstream.playback.NativeMpvHost
import io.narl.protonstream.playback.PlayerScreen
import io.narl.protonstream.playback.mediaKeyAt
import io.narl.protonstream.playback.rememberPlaying

/** From this width the library and an open title share the window. */
private val TWO_PANE_WIDTH = 840.dp

/** Android TV's overscan-safe margins: five percent of a 960×540dp screen. */
private val TV_SIDE_MARGIN = 48.dp
private val TV_TOP_MARGIN = 27.dp

/** How much room the floating mini transport needs at the foot of a page. */
private val MINI_TRANSPORT_INSET = 88.dp

/** What the player was asked to open: a title's episodes, and which one. */
private data class PlayRequest(
    val title: TitleRecord,
    val episodes: List<EpisodeRecord>,
    val index: Int,
)

private enum class Destination(val label: String, val icon: ImageVector) {
    Library("Library", Icons.Default.VideoLibrary),
    History("History", Icons.Default.History),
    Shares("Shares", Icons.Default.Share),
    Downloads("Downloads", Icons.Default.Download),
    Settings("Settings", Icons.Default.Settings),
}

@OptIn(ExperimentalMaterial3Api::class, ExperimentalSharedTransitionApi::class)
@Composable
fun ProtonStreamApp(
    playerHost: LibmpvHost? = null,
    shareLink: String? = null,
    onShareLinkTaken: () -> Unit = {},
    model: AppViewModel = viewModel(
        factory = AppViewModel.Factory(
            LocalContext.current,
            WorkManager.getInstance(LocalContext.current),
        ),
    ),
) {
    val state by model.state.collectAsState()
    val snackbars = remember { SnackbarHostState() }
    // Keys, not records: what has to survive process recreation is *which* title
    // and which episode, and a `TitleRecord` is neither parcelable nor still
    // current after the library reloads. Everything else is derived, so a reload
    // that renames a season updates the open screen rather than pinning a stale
    // copy of it.
    var destination by rememberSaveable { mutableStateOf(Destination.Library) }
    var selectedTitleKey by rememberSaveable { mutableStateOf<String?>(null) }
    // The part of a franchise that title was opened at from another one's page:
    // which season to show, until the page is left.
    var selectedPart by remember { mutableStateOf<FranchisePartRecord?>(null) }
    val franchisePage = rememberSaveable(saver = FranchisePage.Saver) { FranchisePage() }
    var playingTitleKey by rememberSaveable { mutableStateOf<String?>(null) }
    // The episode by its share and link, not its place in the playlist: a
    // reload can put another episode at that place. See `PlayingEpisode`.
    var playingMedia by rememberSaveable { mutableStateOf<String?>(null) }
    // Playing, but not on screen: the episode keeps going and the mini transport
    // is what says so. Saved, because a rotation must not throw the viewer back
    // into the video they had just left.
    var playerMinimized by rememberSaveable { mutableStateOf(false) }
    var addingShare by remember { mutableStateOf(false) }
    // What a genre, studio or director chip opened, over the library pane.
    // As its two parts, which survive process recreation where the record
    // would not.
    var browseKind by rememberSaveable { mutableStateOf<String?>(null) }
    var browseName by rememberSaveable { mutableStateOf("") }
    // The title it was opened from, which is where back goes, as on the
    // desktop.
    var browseFrom by rememberSaveable { mutableStateOf<String?>(null) }
    // The library's own saved state, kept while navigation disposes it: on a
    // phone a title's page replaces the library, and the grid's scroll
    // position went with it, so Back opened the library at its top. One entry
    // for the library, one per page of a genre or a person.
    val panes = rememberSaveableStateHolder()
    val browsing = when (browseKind) {
        "genre" -> BrowseFacet.Genre(browseName)
        "studio" -> BrowseFacet.Studio(browseName)
        "person" -> BrowseFacet.Person(browseName)
        else -> null
    }
    val browse = { facet: BrowseFacet ->
        browseKind = when (facet) {
            is BrowseFacet.Genre -> "genre"
            is BrowseFacet.Studio -> "studio"
            is BrowseFacet.Person -> "person"
        }
        browseName = facet.label
    }

    val selectedTitle = selectedTitleKey?.let(state.byKey::get)
    val playingTitle = playingTitleKey?.let { key -> state.byKey[key] }
    val playlist = remember(playingTitle) { playingTitle?.seasons?.flatMap(SeasonRecord::episodes).orEmpty() }
    val resolved = rememberPlaying(playlist, playingMedia)
    val playing = playingTitle?.let { PlayRequest(it, resolved.episodes, resolved.index) }
    val play = { title: TitleRecord, index: Int ->
        playingTitleKey = title.key
        playingMedia = mediaKeyAt(title.seasons.flatMap(SeasonRecord::episodes), index)
        playerMinimized = false
    }

    // A link opened from a browser or shared from another app: show the Add
    // form with it filled in. A playing episode keeps going in the mini
    // transport rather than covering the form.
    LaunchedEffect(shareLink) {
        if (shareLink != null) {
            destination = Destination.Shares
            selectedTitleKey = null
            if (playingTitleKey != null) playerMinimized = true
        }
    }
    LaunchedEffect(state.message) {
        state.message?.let {
            val undoable = state.undo != null
            val result = snackbars.showSnackbar(
                it,
                actionLabel = if (undoable) "Undo" else null,
                duration = if (undoable) SnackbarDuration.Long else SnackbarDuration.Short,
            )
            if (result == SnackbarResult.ActionPerformed) model.undo() else model.dismissMessage()
        }
    }
    // Read out here because `navigationSuiteItems` is not a composable scope.
    val navigation = accentNavigationColors()
    val television = isTelevision()
    // Closing a title disposes the tile it was opened from, and the focus with
    // it; on a remote that left the next press of the D-pad starting over from
    // the corner. The library hands the focus back to that tile instead.
    var returnFocusTo by remember { mutableStateOf<String?>(null) }
    var lastTitle by remember { mutableStateOf(selectedTitleKey) }
    LaunchedEffect(selectedTitleKey) {
        if (selectedTitleKey == null) returnFocusTo = lastTitle
        if (selectedPart?.key != selectedTitleKey) selectedPart = null
        franchisePage.showing(selectedTitleKey)
        lastTitle = selectedTitleKey
    }
    NavigationSuiteScaffold(
        // A television's edge may be cut off by the set (overscan): Android TV's
        // guidance keeps everything inside a five percent margin. And the rail,
        // always: a bar along the bottom is a phone's, under a thumb.
        modifier = if (television) Modifier.padding(horizontal = TV_SIDE_MARGIN, vertical = TV_TOP_MARGIN) else Modifier,
        layoutType = if (television) {
            NavigationSuiteType.NavigationRail
        } else {
            NavigationSuiteScaffoldDefaults.calculateFromAdaptiveInfo(currentWindowAdaptiveInfo())
        },
        navigationSuiteItems = {
            Destination.entries.forEach { item ->
                item(
                    selected = destination == item,
                    onClick = { destination = item; selectedTitleKey = null; browseKind = null },
                    icon = { Icon(item.icon, contentDescription = item.label) },
                    label = { Text(item.label) },
                    colors = navigation,
                )
            }
        },
    ) {
        Scaffold(
            snackbarHost = { SnackbarHost(snackbars) },
            // Each page draws its own bar under the status bar, and the title
            // page draws its backdrop there, so the top inset is theirs.
            contentWindowInsets = ScaffoldDefaults.contentWindowInsets
                .only(WindowInsetsSides.Horizontal + WindowInsetsSides.Bottom),
        ) { padding ->
            // Back from a secondary tab returns to the library rather than
            // leaving the app; the library's own back is the system's, which is
            // what a top-level destination should do.
            BackHandler(enabled = destination != Destination.Library) {
                destination = Destination.Library
            }
            val minimizedHost = (playerHost as? NativeMpvHost)?.takeIf { playing != null && playerMinimized }
            // The mini transport floats over the page, so the page has to end
            // above it. Without this the last episode of a season sits under the
            // bar and cannot be scrolled clear of it.
            val direction = LocalLayoutDirection.current
            val body = if (minimizedHost == null) padding else PaddingValues(
                start = padding.calculateStartPadding(direction),
                end = padding.calculateEndPadding(direction),
                top = padding.calculateTopPadding(),
                bottom = padding.calculateBottomPadding() + MINI_TRANSPORT_INSET,
            )
            Box(Modifier.fillMaxSize()) {
            CompositionLocalProvider(LocalFocusReturn provides FocusReturn(returnFocusTo) { returnFocusTo = null }) {
            AnimatedContent(destination, label = "primary navigation") { target ->
                when (target) {
                    // Side by side where there is room for both: on a tablet the
                    // library stays in view while a title is open, so moving
                    // between titles is one tap rather than back and in again.
                    Destination.Library -> BoxWithConstraints(Modifier.fillMaxSize()) {
                        // Not on a television: two panes there were a tablet's
                        // layout seen from across a room, too small to read.
                        val twoPane = maxWidth >= TWO_PANE_WIDTH && !television
                        val browsed by produceState(emptyList<String>(), browsing, state.titles) {
                            value = browsing?.let { model.browse(it) }.orEmpty()
                        }
                        val libraryPane = @Composable {
                            panes.SaveableStateProvider(if (browsing != null) "browse:$browseKind:$browseName" else "library") {
                            browsing?.let { facet ->
                                BrowseScreen(
                                    facet,
                                    browsed.mapNotNull(state.byKey::get),
                                    onBack = {
                                        browseKind = null
                                        browseFrom?.let { selectedTitleKey = it }
                                    },
                                    onTitle = { selectedTitleKey = it.key },
                                    padding = body,
                                )
                            } ?: LibraryScreen(
                                state,
                                model::search,
                                { title, index ->
                                    // A search that led somewhere is one
                                    // worth offering again.
                                    model.rememberSearch()
                                    play(title, index)
                                },
                                { model.rememberSearch(); selectedTitleKey = it.key },
                                model::refresh,
                                model::setTitleWatched,
                                model::forgetPosition,
                                body,
                                onMatchChanged = model::reloadAfterMetadataChange,
                                onError = model::reportError,
                                onArrange = model::arrange,
                                onAddShare = {
                                    destination = Destination.Shares
                                    addingShare = true
                                },
                                onOpenSettings = { destination = Destination.Settings },
                                onFilter = model::filter,
                                onSetOnList = model::setOnList,
                                onBrowse = { facet ->
                                    model.rememberSearch()
                                    browse(facet)
                                    browseFrom = null
                                },
                                onForgetSearches = model::forgetSearches,
                                )
                            }
                        }
                        val titlePane = @Composable { selected: TitleRecord, page: String ->
                                val similar by produceState(emptyList<String>(), selected.key, state.titles) {
                                    value = model.moreLike(selected.key)
                                }
                                LaunchedEffect(selected.key) { model.describe(selected.key) }
                                TitleScreen(
                                selected,
                                playerHost != null,
                                { _, index ->
                                    play(selected, index)
                                },
                                { selectedTitleKey = null },
                                model::reportError,
                                model::reloadAfterMetadataChange,
                                model::setWatched,
                                body,
                                onMarkEpisodes = model::markEpisodes,
                                openSeason = selectedPart?.takeIf { it.key == selected.key }?.season?.toInt(),
                                pageKey = page,
                                onOpenPart = { part ->
                                    franchisePage.open(selected.key, part.key)
                                    selectedPart = part
                                    selectedTitleKey = part.key
                                },
                                titleOf = state.byKey::get,
                                onOpenTitle = { selectedTitleKey = it.key },
                                onSetOnList = model::setOnList,
                                moreLike = similar.mapNotNull(state.byKey::get),
                                onBrowse = { facet ->
                                    browse(facet)
                                    browseFrom = selected.key
                                    // On a phone the list is under the title;
                                    // the page it opens is the library pane's.
                                    if (!twoPane) selectedTitleKey = null
                                },
                                )
                        }
                        if (twoPane) {
                            Row(Modifier.fillMaxSize()) {
                                Box(Modifier.weight(0.45f)) {
                                    CompositionLocalProvider(LocalSelectedTitle provides selectedTitle?.key) {
                                        libraryPane()
                                    }
                                }
                                VerticalDivider()
                                Box(Modifier.weight(0.55f)) {
                                    selectedTitle?.let { titlePane(it, franchisePage.of(it.key) ?: it.key) } ?: Box(Modifier.padding(body)) {
                                        EmptyState("Choose a title", "Its seasons and episodes open here.")
                                    }
                                }
                            }
                        } else {
                            SharedTransitionLayout {
                                AnimatedContent(
                                    selectedTitle?.let { (franchisePage.of(it.key) ?: it.key) to it },
                                    contentKey = { it?.first },
                                    label = "title",
                                ) { open ->
                                    CompositionLocalProvider(
                                        LocalSharedTransition provides this@SharedTransitionLayout,
                                        LocalPaneVisibility provides this,
                                    ) {
                                        open?.let { (page, title) -> titlePane(title, page) } ?: libraryPane()
                                    }
                                }
                            }
                        }
                    }
                    Destination.Shares -> SharesScreen(
                        state.shares,
                        { name, url, password ->
                            // The first share is the library: watch it fill
                            // rather than stay on a form that has done its job.
                            val first = state.titles.isEmpty()
                            model.addShare(name, url, password).also { refusal ->
                                if (refusal == null && first) destination = Destination.Library
                            }
                        },
                        model::repairShare,
                        model::refreshShare,
                        model::removeShare,
                        // The empty library's button opens the form as a
                        // pasted link would, only with nothing in it.
                        shareLink ?: "".takeIf { addingShare },
                        { addingShare = false; onShareLinkTaken() },
                        body,
                        account = state.account,
                        accountActions = AccountActions(
                            signIn = model::signIn,
                            submitSecondFactor = model::submitSecondFactor,
                            submitMailboxPassword = model::submitMailboxPassword,
                            cancelSignIn = model::cancelSignIn,
                            dismissVerification = model::dismissVerification,
                            signOut = model::signOut,
                            syncNow = model::syncNow,
                            addFolder = model::addAccountFolder,
                            onError = model::reportError,
                        ),
                        onRename = model::renameShare,
                        moreAccounts = { io.narl.protonstream.flavor.FlavorAccounts(model) },
                        decodeInvite = model::decodeInvite,
                        onAddInvited = model::addInvited,
                        inviteLink = model::inviteLink,
                    )
                    Destination.History -> HistoryScreen(
                        state,
                        { title, index ->
                            play(title, index)
                        },
                        { destination = Destination.Library; selectedTitleKey = it.key },
                        model::removeFromHistory,
                        body,
                    )
                    Destination.Downloads -> DownloadsScreen(
                        state,
                        model::removeOffline,
                        model::pauseDownload,
                        model::resumeDownload,
                        model::deletePartial,
                        body,
                        onPlay = { title, index ->
                            play(title, index)
                        },
                        onOpen = { title ->
                            destination = Destination.Library
                            selectedTitleKey = title.key
                        },
                    )
                    Destination.Settings -> SettingsScreen(
                        state,
                        model::saveMetadataSettings,
                        { model.matchTitles(force = true) },
                        model::clearBlockCache,
                        model::removeAllOffline,
                        body,
                        onNamesChanged = model::reloadAfterMetadataChange,
                        onRefreshStorage = model::refreshStorage,
                    )
                }
            }
            }
            minimizedHost?.let { core ->
                MiniTransport(
                    host = core,
                    onRestore = { playerMinimized = false },
                    onClose = {
                        playingTitleKey = null
                        playerMinimized = false
                        model.playerClosed()
                    },
                    modifier = Modifier
                        .align(Alignment.BottomCenter)
                        .padding(bottom = padding.calculateBottomPadding() + 8.dp),
                )
            }
            ActivityBanner(
                state.activity,
                onStop = model::stopCrawl.takeIf { state.crawling },
                progress = state.activityProgress,
                modifier = Modifier
                    .align(Alignment.BottomCenter)
                    .padding(bottom = body.calculateBottomPadding() + 8.dp),
            )
            }
        }
    }

    // Drawn over the scaffold rather than instead of it. The player owns the
    // whole window while it is up — it is a screen, not a dialog over one, which
    // is what lets it draw into the cutout — but the page behind it stays
    // composed, so leaving the player finds the title page where it was rather
    // than rebuilt from the top.
    playing?.let { request ->
        PlayerScreen(
            title = request.title,
            episodes = request.episodes,
            index = request.index,
            host = playerHost,
            minimized = playerMinimized,
            onIndexChange = { playingMedia = mediaKeyAt(resolved.episodes, it) },
            gone = resolved.gone,
            onSaveProgress = model::saveProgress,
            onMinimize = { playerMinimized = true },
            onClose = {
                playingTitleKey = null
                playerMinimized = false
                model.playerClosed()
            },
        )
    }
}

/**
 * The bar that says playback is still going, and gets back to it.
 *
 * Leaving the player does not stop it — the episode keeps playing, which is the
 * whole point of the background-audio setting — so there has to be something on
 * screen that says so and takes one tap to return to. Without it, the only way
 * back to a playing episode is to find it in the library again.
 */
@Composable
private fun MiniTransport(
    host: NativeMpvHost,
    onRestore: () -> Unit,
    onClose: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val state by host.state.collectAsState()
    val playing by host.nowPlaying.collectAsState()
    val episode = playing ?: return
    Card(modifier.fillMaxWidth().padding(horizontal = 8.dp).clickable(onClick = onRestore)) {
        Row(Modifier.padding(8.dp), verticalAlignment = Alignment.CenterVertically) {
            RemoteArtwork(
                episode.artworkUrl,
                episode.show ?: episode.title,
                Modifier.width(64.dp).aspectRatio(16f / 9f).clip(MaterialTheme.shapes.small),
                fallback = episode.artworkFile,
            )
            Column(Modifier.weight(1f).padding(horizontal = 12.dp)) {
                Text(episode.title, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                episode.show?.let {
                    Text(it, style = MaterialTheme.typography.bodySmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
            IconButton(onClick = { host.setPaused(!state.paused) }) {
                Icon(
                    if (state.paused) Icons.Default.PlayArrow else Icons.Default.Pause,
                    contentDescription = if (state.paused) "Play" else "Pause",
                )
            }
            IconButton(onClick = onClose) {
                Icon(Icons.Default.Close, contentDescription = "Stop playback")
            }
        }
    }
}

/**
 * What the app is busy with, for as long as it is: a spinner and one line.
 * Not dismissible and not timed — it goes when the work does.
 *
 * A slim strip, the width of its line rather than of the window, so it covers
 * as little of the page as it can. [compact] is the television's: a pill for a
 * top corner, out of the way of the rows and the player's controls.
 */
@Composable
internal fun ActivityBanner(
    activity: String?,
    onStop: (() -> Unit)?,
    modifier: Modifier = Modifier,
    compact: Boolean = false,
    progress: Float? = null,
) {
    AnimatedVisibility(
        visible = activity != null,
        modifier = modifier,
        enter = fadeIn() + if (compact) slideInVertically { -it } else slideInVertically { it },
        exit = fadeOut() + if (compact) slideOutVertically { -it } else slideOutVertically { it },
    ) {
        // Held through the exit, so the line does not blank before it fades.
        var shown by remember { mutableStateOf(activity.orEmpty()) }
        if (activity != null) shown = activity
        val colors = MaterialTheme.colorScheme
        Row(
            Modifier
                .padding(horizontal = 12.dp)
                .widthIn(max = if (compact) 420.dp else 560.dp)
                .shadow(6.dp, CircleShape)
                .background(colors.surfaceContainerHigh.copy(alpha = 0.94f), CircleShape)
                .padding(start = 14.dp, end = if (onStop != null) 4.dp else 16.dp, top = 4.dp, bottom = 4.dp)
                .heightIn(min = 36.dp)
                .semantics { liveRegion = LiveRegionMode.Polite },
            horizontalArrangement = Arrangement.spacedBy(10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            if (progress != null) {
                CircularProgressIndicator(
                    progress = { progress.coerceIn(0f, 1f) },
                    modifier = Modifier.size(14.dp),
                    strokeWidth = 2.dp,
                    color = colors.primary,
                    trackColor = colors.primary.copy(alpha = 0.25f),
                )
            } else if (compact) {
                SteppedSyncIcon(colors.primary)
            } else {
                CircularProgressIndicator(Modifier.size(14.dp), strokeWidth = 2.dp, color = colors.primary)
            }
            Text(
                shown,
                style = MaterialTheme.typography.labelLarge,
                color = colors.onSurface,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f, fill = false),
            )
            // A crawl of a large share can take minutes, and is the viewer's
            // to call off; what it has read so far stays.
            onStop?.let { QuietButton(onClick = it) { Text("Stop") } }
        }
    }
}

/**
 * A sync icon that turns in steps of 30°, a few times a second.
 *
 * On a TV's GPU a spinner redraws the banner every frame for as long as a
 * crawl runs, CPU the crawl wants. Eight redraws a second still read as
 * busy, at a fraction of the cost. The rotation is read in the draw phase,
 * so a step redraws the icon and recomposes nothing.
 */
@Composable
private fun SteppedSyncIcon(tint: Color) {
    var step by remember { mutableIntStateOf(0) }
    LaunchedEffect(Unit) {
        while (true) {
            delay(125)
            step = (step + 1) % 12
        }
    }
    Icon(
        Icons.Default.Sync,
        contentDescription = null,
        // The arrows turn the other way round from the clock, like the glyph.
        modifier = Modifier.size(16.dp).graphicsLayer { rotationZ = -30f * step },
        tint = tint,
    )
}
