package io.narl.protonstream.ui

import androidx.compose.runtime.compositionLocalOf
import androidx.compose.foundation.border
import androidx.compose.runtime.collectAsState
import io.narl.protonstream.playback.rememberTouchExploration
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.Lifecycle
import android.animation.ValueAnimator
import io.narl.protonstream.ui.theme.TileShape
import io.narl.protonstream.ui.theme.verticalScrim
import io.narl.protonstream.ui.theme.LocalBrand
import androidx.compose.foundation.background
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.interaction.collectIsDraggedAsState
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.grid.LazyGridState
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.unit.Dp
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.filled.Home
import androidx.compose.material.icons.filled.VideoLibrary
import androidx.compose.material3.LargeTopAppBar
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Row
import io.narl.protonstream.ui.theme.AccentButton
import io.narl.protonstream.ui.theme.TonalButton
import androidx.compose.material3.Surface
import androidx.compose.ui.platform.LocalContext
import io.narl.protonstream.settings.SettingsStore
import io.narl.protonstream.ui.theme.QuietButton
import java.time.LocalDate
import androidx.compose.foundation.combinedClickable
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.CheckCircle
import androidx.compose.material.icons.filled.Download
import androidx.compose.material.icons.filled.Edit
import androidx.compose.material.icons.filled.Info
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.RemoveCircleOutline
import androidx.compose.material.icons.outlined.CheckCircle
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Search
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextField
import androidx.compose.material3.TextFieldDefaults
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.narl.protonstream.ui.theme.AccentProgress
import androidx.compose.material.icons.automirrored.filled.Sort
import androidx.compose.material.icons.filled.Check
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import uniffi.pstr_android.BrowseFacet
import androidx.compose.foundation.lazy.grid.LazyGridScope
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.material.icons.filled.History
import uniffi.pstr_android.FacetCountRecord
import uniffi.pstr_android.SearchExtrasRecord
import uniffi.pstr_android.EpisodeRecord
import uniffi.pstr_android.LibraryFilter
import uniffi.pstr_android.LibrarySort
import uniffi.pstr_android.SeasonRecord
import uniffi.pstr_android.TitleRecord
import uniffi.pstr_android.TitleType
import uniffi.pstr_android.airingCountdown
import uniffi.pstr_android.facetKind

/**
 * How many shows the continue-watching shelf holds.
 *
 * A shelf is a shortcut, not a second library: past about this many it is
 * quicker to search for the thing than to scroll the shelf looking for it.
 */
private const val CONTINUE_WATCHING_MAX = 12

/** One row of the continue-watching shelf: which episode, and where it sits. */
internal data class Resumable(
    val title: TitleRecord,
    val episode: EpisodeRecord,
    val index: Int,
    /** When the title was last played, which orders the shelf. */
    val lastPlayed: Long,
)

/**
 * The Continue watching shelf: most recently played first, one episode per
 * show — a shelf that lists four episodes of the same series is a shelf with
 * room for nothing else. What to go on with is the engine's call
 * (`continueIndex`): the part-watched episode, or the one after the episode
 * finished last.
 */
internal fun continueWatching(titles: List<TitleRecord>): List<Resumable> = titles.mapNotNull { title ->
    val index = title.continueIndex?.toInt() ?: return@mapNotNull null
    val playlist = title.seasons.flatMap(SeasonRecord::episodes)
    playlist.getOrNull(index)?.let { episode ->
        Resumable(title, episode, index, playlist.maxOf { it.lastPlayed })
    }
}.sortedByDescending { it.lastPlayed }.take(CONTINUE_WATCHING_MAX)

/** One tile of the grid: the title drawn, and how many more of its franchise it stands for. */
private data class Tile(val title: TitleRecord, val folded: Int)

/** The desktop's names for the filters, from `browse::Filter::label`. */
internal fun LibraryFilter.label(): String = when (this) {
    LibraryFilter.ALL -> "All"
    LibraryFilter.SERIES -> "Series"
    LibraryFilter.FILMS -> "Films"
    LibraryFilter.WATCHING -> "Watching"
    LibraryFilter.UNWATCHED -> "Not started"
    LibraryFilter.DOWNLOADED -> "Downloaded"
    LibraryFilter.MY_LIST -> "My List"
}

/** The offer of posters and synopses, and its two answers. */
internal class MetadataOffer(val onOpenSettings: () -> Unit, val onDismiss: () -> Unit)

@Composable
private fun MetadataOfferCard(offer: MetadataOffer) {
    Surface(color = MaterialTheme.colorScheme.surfaceContainer, shape = MaterialTheme.shapes.medium) {
        Column(Modifier.fillMaxWidth().padding(start = 16.dp, end = 8.dp, top = 12.dp, bottom = 4.dp)) {
            Text("Add posters and synopses?", style = MaterialTheme.typography.titleSmall)
            Text(
                "Turning it on in Settings sends the titles in your library — not your files, and " +
                    "nothing about what you have watched — to AniList or TMDB.",
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(top = 4.dp, end = 8.dp),
            )
            Row(Modifier.align(Alignment.End)) {
                QuietButton(onClick = offer.onDismiss) { Text("Not now") }
                QuietButton(onClick = offer.onOpenSettings) { Text("Open settings") }
            }
        }
    }
}

/** A row above the grid: titles that share a director, a studio or a genre. */
private data class Shelf(val label: String, val titles: List<TitleRecord>)

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun LibraryScreen(
    state: AppUiState,
    onSearch: (String) -> Unit,
    onResume: (TitleRecord, Int) -> Unit,
    onTitle: (TitleRecord) -> Unit,
    onRefresh: () -> Unit,
    onSetTitleWatched: (TitleRecord, Boolean) -> Unit,
    onForgetPosition: (TitleRecord, EpisodeRecord) -> Unit,
    padding: PaddingValues,
    onMatchChanged: () -> Unit = {},
    onError: (Throwable) -> Unit = {},
    onArrange: (LibrarySort, Boolean) -> Unit = { _, _ -> },
    onAddShare: () -> Unit = {},
    onOpenSettings: () -> Unit = {},
    onFilter: (LibraryFilter) -> Unit = {},
    onSetOnList: (TitleRecord, Boolean) -> Unit = { _, _ -> },
    /** Open every title sharing a genre, studio or director a search named. */
    onBrowse: (BrowseFacet) -> Unit = {},
    onForgetSearches: () -> Unit = {},
) {
    val download = rememberDownload()
    val context = LocalContext.current
    // Posters and synopses, offered once there is a library to put them on
    // and never turned on unasked: switching them on sends title names out.
    var offerDismissed by remember { mutableStateOf(SettingsStore(context).metadataOfferDismissed) }
    // What a long press opened a menu for: a title, or a Continue watching card.
    var menuFor by remember { mutableStateOf<TitleRecord?>(null) }
    var menuResume by remember { mutableStateOf<Resumable?>(null) }
    var matching by remember { mutableStateOf<TitleRecord?>(null) }
    val resumable = remember(state.titles) { continueWatching(state.titles) }
    // Search is an icon until it is wanted: a permanent field above the
    // library spent a band of every visit on something used in few of them.
    var searching by rememberSaveable { mutableStateOf(state.query.isNotEmpty()) }
    val closeSearch = {
        searching = false
        onSearch("")
    }
    BackHandler(enabled = searching, onBack = closeSearch)
    // The banner turns through these. Worked out here rather than in the grid,
    // because whether there is one decides the shape of the whole page.
    val featured = remember(state.titles, resumable) { featured(state.titles, resumable) }
    // With a banner, the bar lies over it, clear, and fills in as the banner
    // scrolls away; without one, the large title folds into the bar as the
    // grid scrolls and comes back only at the top.
    var catalog by rememberSaveable { mutableStateOf(false) }
    BackHandler(enabled = catalog && !searching) { catalog = false }
    val overBanner = !catalog && !searching && !state.loading && state.query.isBlank() && featured.isNotEmpty()
    val scroll = TopAppBarDefaults.exitUntilCollapsedScrollBehavior()
    val homeGrid = rememberLazyGridState()
    val catalogGrid = rememberLazyGridState()
    val grid = if (catalog) catalogGrid else homeGrid
    // The filter chips scroll away with the heading over the grid; past it, the
    // bar says what the grid is filtered by, and one tap shows everything again.
    val filterOutOfSight by remember(grid) {
        derivedStateOf { grid.layoutInfo.visibleItemsInfo.none { it.key == "library-heading" } }
    }
    val actions: @Composable RowScope.() -> Unit = {
        if (state.titles.isNotEmpty()) {
            IconButton(onClick = { catalog = !catalog }) {
                Icon(if (catalog) Icons.Default.Home else Icons.Default.VideoLibrary, if (catalog) "Home" else "All titles")
            }
        }
        IconButton(onClick = { searching = true }) {
            Icon(Icons.Default.Search, contentDescription = "Search library")
        }
        ArrangeMenu(state.sort, state.grouped, onArrange)
        if (state.filter != LibraryFilter.ALL && state.query.isBlank() && filterOutOfSight) {
            IconButton(onClick = { onFilter(LibraryFilter.ALL) }) {
                Icon(Icons.Default.Close, contentDescription = "Show every title")
            }
        } else {
            IconButton(onClick = onRefresh, enabled = !state.refreshing) {
                Icon(Icons.Default.Refresh, contentDescription = "Refresh")
            }
        }
    }
    Box(Modifier.fillMaxSize()) {
        Column(Modifier.fillMaxSize().then(if (overBanner) Modifier else Modifier.nestedScroll(scroll.nestedScrollConnection))) {
            if (searching) {
                SearchBar(state.query, onSearch, closeSearch)
            } else if (!overBanner) {
                LargeTopAppBar(
                    title = {
                        BrandTitle(
                            when {
                                state.filter != LibraryFilter.ALL && filterOutOfSight -> state.filter.label()
                                catalog -> "All titles"
                                else -> "Library"
                            },
                        )
                    },
                    actions = actions,
                    colors = pageBarColors(),
                    scrollBehavior = scroll,
                )
            }
            PullToRefreshBox(
                isRefreshing = state.refreshing,
                onRefresh = onRefresh,
                modifier = Modifier.weight(1f).padding(padding),
            ) {
                when {
                    state.loading -> LibrarySkeleton()
                    // Empty and with the field open: the last few searches.
                    searching && state.query.isBlank() && state.recentSearches.isNotEmpty() -> RecentSearches(
                        state.recentSearches,
                        onPick = onSearch,
                        onForget = onForgetSearches,
                    )
                    state.query.isNotBlank() &&
                        state.arrangement?.tiles?.isEmpty() == true &&
                        state.searchExtras?.isEmpty() != false -> EmptyState(
                        "Nothing matches",
                        "Nothing in the library is called “${state.query.trim()}”.",
                    )
                    // A share just added: say it is being looked through, rather
                    // than offer to add the one that is already filling the page.
                    state.titles.isEmpty() && state.activity != null -> EmptyState(
                        "Looking through the share",
                        "${state.activity} Its titles appear here once it has been listed.",
                    )
                    state.titles.isEmpty() -> EmptyState(
                        "Your library is empty",
                        "Add a Proton Drive share link, and everything playable behind it shows up here.",
                        action = "Add a share" to onAddShare,
                    )
                    else -> LibraryGrid(
                        state,
                        resumable,
                        onResume,
                        onTitle,
                        onTitleMenu = { menuFor = it },
                        onResumeMenu = { menuResume = it },
                        onFilter = onFilter,
                        catalog = catalog,
                        metadataOffer = if (catalog || state.metadataSettings.enabled || offerDismissed) {
                            null
                        } else {
                            MetadataOffer(onOpenSettings) {
                                offerDismissed = true
                                SettingsStore(context).metadataOfferDismissed = true
                            }
                        },
                        featured = if (overBanner) featured else emptyList(),
                        grid = grid,
                        onSetOnList = onSetOnList,
                        onBrowse = onBrowse,
                    )
                }
            }
        }
        if (overBanner) BarOverBanner(grid, state.filter, actions)
    }
    menuFor?.let { title ->
        val playlist = title.seasons.flatMap(SeasonRecord::episodes)
        val allWatched = title.episodeCount > 0uL && title.watchedCount == title.episodeCount
        TileMenu(title.displayName, title.caption(), onDismiss = { menuFor = null }) {
            MenuRow(Icons.Default.PlayArrow, if (playlist.any { it.resumeAt != null }) "Resume" else "Play") {
                onResume(title, nextUpIndex(playlist, title.continueIndex))
            }
            MenuRow(Icons.Default.Info, "Open") { onTitle(title) }
            MenuRow(
                if (title.onList) Icons.Default.Check else Icons.Default.Add,
                if (title.onList) "Remove from My List" else "Add to My List",
            ) { onSetOnList(title, !title.onList) }
            MenuRow(Icons.Default.Download, "Download all") { download(playlist, title.displayName) }
            MenuRow(
                if (allWatched) Icons.Outlined.CheckCircle else Icons.Default.CheckCircle,
                if (allWatched) "Mark unwatched" else "Mark watched",
            ) { onSetTitleWatched(title, !allWatched) }
            // The same search the title page offers, for the tile that is
            // plainly wrong — the wrong poster is what the grid shows.
            MenuRow(Icons.Default.Edit, "Change match") { matching = title }
        }
    }
    matching?.let { title ->
        ChangeMatchDialog(
            title = title,
            onDismiss = { matching = null },
            onChanged = {
                matching = null
                onMatchChanged()
            },
            onError = onError,
        )
    }
    menuResume?.let { entry ->
        TileMenu(
            entry.title.displayName,
            entry.episode.label,
            onDismiss = { menuResume = null },
        ) {
            MenuRow(Icons.Default.PlayArrow, "Resume") { onResume(entry.title, entry.index) }
            MenuRow(Icons.Default.Info, "Open") { onTitle(entry.title) }
            MenuRow(Icons.Default.RemoveCircleOutline, "Remove from Continue watching") {
                onForgetPosition(entry.title, entry.episode)
            }
        }
    }
}

/**
 * The grid's order, and whether a franchise is one tile or one per title —
 * the same choices the desktop offers beside its grid, behind one icon here
 * to leave room for search and the catalog shortcut.
 */
@Composable
private fun ArrangeMenu(sort: LibrarySort, grouped: Boolean, onArrange: (LibrarySort, Boolean) -> Unit) {
    var open by remember { mutableStateOf(false) }
    Box {
        IconButton(onClick = { open = true }) {
            Icon(Icons.AutoMirrored.Filled.Sort, contentDescription = "Sort library")
        }
        DropdownMenu(expanded = open, onDismissRequest = { open = false }) {
            LibrarySort.entries.forEach { option ->
                DropdownMenuItem(
                    text = { Text(option.label()) },
                    leadingIcon = {
                        if (option == sort) Icon(Icons.Default.Check, contentDescription = null)
                    },
                    onClick = {
                        open = false
                        onArrange(option, grouped)
                    },
                )
            }
            HorizontalDivider()
            DropdownMenuItem(
                text = { Text("One tile per franchise") },
                leadingIcon = {
                    if (grouped) Icon(Icons.Default.Check, contentDescription = null)
                },
                onClick = {
                    open = false
                    onArrange(sort, !grouped)
                },
            )
        }
    }
}

/** What each order is called. The desktop says the same. */
private fun LibrarySort.label() = when (this) {
    LibrarySort.NAME -> "A – Z"
    LibrarySort.RECENT -> "Recently watched"
    LibrarySort.ADDED -> "Recently added"
    LibrarySort.RELEASE -> "Newest"
    LibrarySort.RATING -> "Highest rated"
    LibrarySort.POPULARITY -> "Most popular"
}

/**
 * The bar while searching: back closes the search and clears it, and the field
 * takes the keyboard as soon as it opens, since opening it is asking to type.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun SearchBar(query: String, onSearch: (String) -> Unit, onClose: () -> Unit) {
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { focus.requestFocus() }
    TopAppBar(
        navigationIcon = {
            IconButton(onClick = onClose) {
                Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "Close search")
            }
        },
        title = {
            // A filled pill rather than an outlined form field: search is how
            // the page is navigated, not a value being entered.
            TextField(
                value = query,
                onValueChange = onSearch,
                modifier = Modifier.fillMaxWidth().padding(end = 8.dp).focusRequester(focus),
                singleLine = true,
                shape = CircleShape,
                placeholder = { Text("Search library") },
                trailingIcon = {
                    if (query.isNotEmpty()) {
                        IconButton(onClick = { onSearch("") }) {
                            Icon(Icons.Default.Close, contentDescription = "Clear search")
                        }
                    }
                },
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                colors = TextFieldDefaults.colors(
                    focusedIndicatorColor = Color.Transparent,
                    unfocusedIndicatorColor = Color.Transparent,
                    disabledIndicatorColor = Color.Transparent,
                ),
            )
        },
        colors = pageBarColors(),
    )
}

/**
 * A long press's menu, from the bottom of the screen where the thumb already
 * is. Each row closes it before doing its thing.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun TileMenu(
    heading: String,
    caption: String,
    onDismiss: () -> Unit,
    rows: @Composable MenuScope.() -> Unit,
) {
    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(Modifier.padding(bottom = 24.dp)) {
            Text(
                heading,
                style = MaterialTheme.typography.titleMedium,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.padding(horizontal = 24.dp),
            )
            Text(
                caption,
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(start = 24.dp, end = 24.dp, bottom = 8.dp),
            )
            MenuScope(onDismiss).rows()
        }
    }
}

private class MenuScope(val dismiss: () -> Unit)

@Composable
private fun MenuScope.MenuRow(icon: ImageVector, label: String, onClick: () -> Unit) {
    ListItem(
        headlineContent = { Text(label) },
        leadingContent = { Icon(icon, contentDescription = null) },
        colors = ListItemDefaults.colors(containerColor = Color.Transparent),
        modifier = Modifier.clickable { dismiss(); onClick() }.padding(horizontal = 8.dp),
    )
}

private class LibraryLayout(val gutter: Dp, val columns: GridCells)

@Composable
private fun libraryLayout(): LibraryLayout {
    val wide = with(LocalDensity.current) { LocalWindowInfo.current.containerSize.width.toDp() >= 600.dp }
    val largeText = LocalDensity.current.fontScale > 1.3f
    return remember(wide, largeText) {
        LibraryLayout(
            gutter = if (wide) 24.dp else 16.dp,
            columns = GridCells.Adaptive(if (wide || largeText) 136.dp else 108.dp),
        )
    }
}

@Composable
private fun LibraryGrid(
    state: AppUiState,
    resumable: List<Resumable>,
    onResume: (TitleRecord, Int) -> Unit,
    onTitle: (TitleRecord) -> Unit,
    onTitleMenu: (TitleRecord) -> Unit,
    onResumeMenu: (Resumable) -> Unit,
    onFilter: (LibraryFilter) -> Unit = {},
    catalog: Boolean,
    metadataOffer: MetadataOffer? = null,
    featured: List<TitleRecord> = emptyList(),
    grid: LazyGridState = rememberLazyGridState(),
    onSetOnList: (TitleRecord, Boolean) -> Unit = { _, _ -> },
    onBrowse: (BrowseFacet) -> Unit = {},
) {
    // The arrangement names titles by key; before it has arrived, the titles
    // as they came are the grid.
    val byKey = state.byKey
    val tiles = remember(state.titles, state.arrangement) {
        state.arrangement?.tiles?.mapNotNull { tile -> byKey[tile.key]?.let { Tile(it, tile.folded.toInt()) } }
            ?: state.titles.map { Tile(it, 0) }
    }
    val shelves = remember(state.titles, state.arrangement) {
        state.arrangement?.shelves.orEmpty()
            .map { shelf -> Shelf(shelf.label, shelf.keys.mapNotNull(byKey::get)) }
            .filter { it.titles.isNotEmpty() }
    }
    // Measured on the last layout: the grid's height, and what lies between
    // the banner and the end of Continue watching. The banner leaves room for
    // that whole row above the bottom bar, so the episode to resume is in
    // reach of a thumb without a scroll.
    val density = LocalDensity.current
    val viewport by remember(grid) { derivedStateOf { grid.layoutInfo.viewportSize.height } }
    var offerHeight by remember { mutableIntStateOf(0) }
    var resumeHeight by remember { mutableIntStateOf(0) }
    val layout = libraryLayout()
    val screenHeight = with(density) { LocalWindowInfo.current.containerSize.height.toDp() }
    val bannerHeight = with(density) {
        bannerHeight(
            screen = screenHeight,
            viewport = viewport.takeIf { it > 0 }?.toDp(),
            below = resumeHeight.takeIf { resumable.isNotEmpty() && it > 0 }?.let {
                // The grid's gap above each item, and a little air under
                // the caption so it does not sit on the bar.
                (it + offerHeight).toDp() + GRID_GAP * (if (offerHeight > 0) 2 else 1) + 8.dp
            },
            television = isTelevision(),
        )
    }
    // Posters, three across on a phone. Cropped backdrops at full width fitted
    // two titles to a screen, which is a library read one row at a time.
    LazyVerticalGrid(
        columns = layout.columns,
        modifier = Modifier.fillMaxSize(),
        state = grid,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalArrangement = Arrangement.spacedBy(GRID_GAP),
        // No room above a banner: it starts under the status bar, and the bar
        // lies over it.
        contentPadding = PaddingValues(start = layout.gutter, end = layout.gutter, top = if (featured.isEmpty()) 8.dp else 0.dp, bottom = 24.dp),
    ) {
        if (featured.isNotEmpty()) {
            item(key = "featured", span = { GridItemSpan(maxLineSpan) }) {
                FeaturedBanner(
                    featured,
                    resumable,
                    height = bannerHeight,
                    onPlay = onResume,
                    onOpen = onTitle,
                    onSetOnList = onSetOnList,
                    modifier = Modifier.bleed(layout.gutter),
                )
            }
        }
        // Above the grid, and only when there is something in it: what a viewer
        // opening the app wants is almost always the thing they were part way
        // through. Inside the grid rather than pinned over it, so the shelf
        // scrolls away with the rest.
        if (metadataOffer != null && state.query.isBlank()) {
            item(key = "metadata-offer", span = { GridItemSpan(maxLineSpan) }) {
                Box(Modifier.onSizeChanged { offerHeight = it.height }) { MetadataOfferCard(metadataOffer) }
            }
        }
        if (!catalog && state.query.isBlank() && resumable.isNotEmpty()) {
            item(key = "continue-watching", span = { GridItemSpan(maxLineSpan) }) {
                Column(Modifier.onSizeChanged { resumeHeight = it.height }) {
                    Text("Continue watching", style = MaterialTheme.typography.titleMedium)
                    LazyRow(
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                        contentPadding = PaddingValues(top = 10.dp),
                    ) {
                        items(resumable, key = { "${it.episode.shareId}/${it.episode.linkId}" }) { entry ->
                            ContinueCard(
                                entry,
                                onClick = { onResume(entry.title, entry.index) },
                                onLongClick = { onResumeMenu(entry) },
                            )
                        }
                    }
                }
            }
        }
        if (state.query.isBlank()) {
            // Only over the whole library: under a filter, a shelf of titles
            // the grid below is hiding reads as the filter not working. The
            // bridge leaves them out too; this covers the frame before it.
            shelves.takeIf { !catalog && state.filter == LibraryFilter.ALL }.orEmpty().forEach { shelf ->
                item(key = "shelf-${shelf.label}", span = { GridItemSpan(maxLineSpan) }) {
                    Column {
                        Text(shelf.label, style = MaterialTheme.typography.titleMedium)
                        LazyRow(
                            horizontalArrangement = Arrangement.spacedBy(12.dp),
                            contentPadding = PaddingValues(top = 10.dp),
                        ) {
                            items(shelf.titles, key = { it.key }) { title ->
                                PosterTile(
                                    title,
                                    onClick = { onTitle(title) },
                                    onLongClick = { onTitleMenu(title) },
                                    modifier = Modifier.width(SHELF_TILE_WIDTH),
                                    shared = false,
                                    // On a shelf, an airing show says when its
                                    // next episode is out.
                                    badge = title.badge ?: title.countdown(),
                                )
                            }
                        }
                    }
                }
            }
            item(key = "library-heading", span = { GridItemSpan(maxLineSpan) }) {
                Column {
                    if (!catalog && (resumable.isNotEmpty() || shelves.isNotEmpty())) {
                        Text("All titles", style = MaterialTheme.typography.titleMedium, modifier = Modifier.padding(top = 8.dp))
                    }
                    LazyRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        items(LibraryFilter.entries, key = { it.name }) { filter ->
                            FilterChip(
                                selected = filter == state.filter,
                                onClick = { onFilter(filter) },
                                label = { Text(filter.label()) },
                            )
                        }
                    }
                }
            }
            if (tiles.isEmpty() && state.filter != LibraryFilter.ALL) {
                item(key = "filtered-out", span = { GridItemSpan(maxLineSpan) }) {
                    Text(
                        "Nothing in the library fits that filter.",
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
        }
        // What the search found besides titles, above the titles it found.
        state.searchExtras?.takeIf { state.query.isNotBlank() }?.let { extras ->
            facetChips("People and studios", extras.people, onBrowse)
            facetChips("Genres", extras.genres, onBrowse)
            if (extras.episodes.isNotEmpty()) {
                item(key = "search-episodes", span = { GridItemSpan(maxLineSpan) }) {
                    Column {
                        Text("Episodes", style = MaterialTheme.typography.titleMedium)
                        extras.episodes.forEach { hit ->
                            val title = byKey[hit.titleKey] ?: return@forEach
                            val playlist = title.seasons.flatMap(SeasonRecord::episodes)
                            val index = playlist.indexOfFirst { it.linkId == hit.linkId }
                            if (index < 0) return@forEach
                            ListItem(
                                headlineContent = { Text(hit.name, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                                supportingContent = {
                                    Text("${title.displayName} · ${hit.label}", maxLines = 1, overflow = TextOverflow.Ellipsis)
                                },
                                leadingContent = { Icon(Icons.Default.PlayArrow, contentDescription = null) },
                                colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                                modifier = Modifier.clickable(onClickLabel = "Play") { onResume(title, index) },
                            )
                        }
                    }
                }
            }
            if (tiles.isNotEmpty() && !extras.isEmpty()) {
                item(key = "search-titles", span = { GridItemSpan(maxLineSpan) }) {
                    Text("Titles", style = MaterialTheme.typography.titleMedium)
                }
            }
        }
        items(tiles, key = { it.title.key }) { tile ->
            PosterTile(
                tile.title,
                onClick = { onTitle(tile.title) },
                onLongClick = { onTitleMenu(tile.title) },
                folded = tile.folded,
            )
        }
    }
}

/** Whether a search found nothing besides titles. */
internal fun SearchExtrasRecord.isEmpty(): Boolean = episodes.isEmpty() && people.isEmpty() && genres.isEmpty()

/** A row of the genres, studios or people a search named, each opening its page. */
private fun LazyGridScope.facetChips(heading: String, facets: List<FacetCountRecord>, onBrowse: (BrowseFacet) -> Unit) {
    if (facets.isEmpty()) return
    item(key = "search-$heading", span = { GridItemSpan(maxLineSpan) }) {
        Column {
            Text(heading, style = MaterialTheme.typography.titleMedium)
            FlowRow(
                Modifier.padding(top = 8.dp),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                facets.forEach { found ->
                    GenreChip("${found.facet.label} · ${found.count}") { onBrowse(found.facet) }
                }
            }
        }
    }
}

/** The last few searches, under an empty search field. */
@Composable
private fun RecentSearches(recent: List<String>, onPick: (String) -> Unit, onForget: () -> Unit) {
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(vertical = 8.dp)) {
        item(key = "heading") {
            Text(
                "Recent searches",
                style = MaterialTheme.typography.titleMedium,
                modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
            )
        }
        items(recent, key = { it }) { query ->
            ListItem(
                headlineContent = { Text(query) },
                leadingContent = { Icon(Icons.Default.History, contentDescription = null) },
                colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                modifier = Modifier.clickable { onPick(query) },
            )
        }
        item(key = "forget") {
            QuietButton(onClick = onForget, modifier = Modifier.padding(horizontal = 8.dp)) {
                Text("Clear recent searches")
            }
        }
    }
}

/**
 * The grid's shape before the catalog has answered: posters and their two
 * lines of text as blocks, so the page does not jump when the titles land.
 */
@Composable
private fun LibrarySkeleton() {
    val layout = libraryLayout()
    LazyVerticalGrid(
        columns = layout.columns,
        modifier = Modifier.fillMaxSize(),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp),
        contentPadding = PaddingValues(start = layout.gutter, end = layout.gutter, top = 8.dp, bottom = 24.dp),
        userScrollEnabled = false,
    ) {
        items(SKELETON_TILES) {
            Column {
                Skeleton(Modifier.fillMaxWidth().aspectRatio(2f / 3f).clip(MaterialTheme.shapes.medium))
                Spacer(Modifier.height(8.dp))
                Skeleton(Modifier.fillMaxWidth(0.8f).height(12.dp).clip(MaterialTheme.shapes.small))
                Spacer(Modifier.height(6.dp))
                Skeleton(Modifier.fillMaxWidth(0.5f).height(10.dp).clip(MaterialTheme.shapes.small))
            }
        }
    }
}

/** A shelf's covers: a little narrower than the grid's, so the row reads as a row. */
private val SHELF_TILE_WIDTH = 112.dp

/** Enough placeholder tiles to fill a tablet's first screen. */
private const val SKELETON_TILES = 18

/** How many titles the banner turns through: the desktop's `FEATURED`. */
private const val FEATURED_MAX = 5

/** How long each title holds the banner: the desktop's `HOLD`. */
private const val HOLD_MS = 8_000L

/** The gap between the grid's rows, and between the items above it. */
private val GRID_GAP = 16.dp

/** The banner's height on a phone with something to resume, at least. */
internal val BANNER_STRIP = 320.dp

/** The banner's height, at most: on a tablet, more of it is only more picture. */
internal val BANNER_MAX = 520.dp

/**
 * How tall the library's banner is on a [screen] this high.
 *
 * With something to resume, [below] is what lies between the banner and the
 * end of Continue watching, and the banner takes what the grid's [viewport]
 * leaves after it, so that row is whole above the bottom bar. Without, it is
 * most of a phone's first screen, but never so much of a tablet's that nothing
 * under it shows. A television's screen is 540dp high, and there the first row
 * under the banner has to show: it is where the D-pad goes next.
 */
internal fun bannerHeight(screen: Dp, viewport: Dp?, below: Dp?, television: Boolean): Dp = when {
    television -> screen * 0.55f
    viewport != null && below != null -> minOf(viewport - below, screen * 0.50f).coerceIn(BANNER_STRIP, BANNER_MAX)
    else -> (screen * 0.55f).coerceIn(360.dp, BANNER_MAX)
}

/** How long one title takes to give way to the next: the desktop's `TURN`. */
private const val TURN_MS = 600

/**
 * The titles the banner turns through: the one watched last first, then titles
 * the provider has a backdrop for, starting from a different one each day —
 * the desktop's `featured`.
 */
private fun featured(titles: List<TitleRecord>, resumable: List<Resumable>): List<TitleRecord> {
    val picked = listOfNotNull(resumable.firstOrNull()?.title).toMutableList()
    val pictured = titles.filter { it.backdropUrl != null }
    if (pictured.isEmpty()) return picked
    val start = (LocalDate.now().toEpochDay() % pictured.size).toInt()
    for (offset in pictured.indices) {
        if (picked.size == FEATURED_MAX) break
        val title = pictured[(start + offset) % pictured.size]
        if (picked.none { it.key == title.key }) picked += title
    }
    return picked
}

/**
 * Wider than the space it is given by [horizontal] on each side: for the
 * banner, which runs edge to edge inside a grid with a margin.
 */
private fun Modifier.bleed(horizontal: Dp): Modifier = layout { measurable, constraints ->
    val extra = horizontal.roundToPx() * 2
    val placeable = measurable.measure(
        constraints.copy(minWidth = constraints.minWidth + extra, maxWidth = constraints.maxWidth + extra),
    )
    layout(placeable.width - extra, placeable.height) { placeable.place(-extra / 2, 0) }
}

/**
 * The bar over the banner: clear at the top, with white icons over the
 * banner's own scrim, and filling in to the page's bar as the banner scrolls
 * away — at which point it is the page's bar, title and all.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun BarOverBanner(grid: LazyGridState, filter: LibraryFilter, actions: @Composable RowScope.() -> Unit) {
    val reveal = with(LocalDensity.current) { BAR_REVEAL.toPx() }
    val solid by remember(grid) {
        derivedStateOf {
            if (grid.firstVisibleItemIndex > 0) 1f else (grid.firstVisibleItemScrollOffset / reveal).coerceIn(0f, 1f)
        }
    }
    val scheme = MaterialTheme.colorScheme
    val ink = if (solid < 0.75f) Color.White else scheme.onSurface
    TopAppBar(
        // The mark stays over the picture, the way a streaming app signs its
        // home page; the page's name arrives with the bar.
        title = {
            Row(verticalAlignment = Alignment.CenterVertically) {
                BrandMark(28.dp)
                Text(
                    if (filter == LibraryFilter.ALL) "Library" else filter.label(),
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.padding(start = 10.dp).graphicsLayer { alpha = if (solid >= 0.75f || filter != LibraryFilter.ALL) 1f else 0f },
                )
            }
        },
        actions = actions,
        colors = TopAppBarDefaults.topAppBarColors(
            containerColor = if (solid < 0.75f) Color.Black.copy(alpha = 0.56f) else scheme.surfaceContainer,
            titleContentColor = ink,
            actionIconContentColor = ink,
        ),
    )
}

/** How far the banner scrolls before the bar over it is solid. */
private val BAR_REVEAL = 280.dp

/**
 * The banner at the top of the library: one title at a time, edge to edge
 * under the status bar, turning to the next every [HOLD_MS] unless a finger is
 * on it, animations are off, TalkBack is on or the app is not in front. Each
 * title's veil is tinted with its own picture's colour.
 */
@Composable
private fun FeaturedBanner(
    titles: List<TitleRecord>,
    resumable: List<Resumable>,
    onPlay: (TitleRecord, Int) -> Unit,
    onOpen: (TitleRecord) -> Unit,
    onSetOnList: (TitleRecord, Boolean) -> Unit,
    height: Dp,
    modifier: Modifier = Modifier,
) {
    val pager = rememberPagerState { titles.size }
    val dragged by pager.interactionSource.collectIsDraggedAsState()
    // Held while a remote is on one of its buttons, as while a finger is on
    // it: a turn would take the focused button away with its page.
    var focused by remember { mutableStateOf(false) }
    // Still, too, for someone who has turned animations off or listens with
    // TalkBack, where a page turning under the reader moves what is read
    // out; and while the app is not in front, where nobody sees it turn.
    val exploring = rememberTouchExploration()
    val animating = remember { ValueAnimator.areAnimatorsEnabled() }
    val lifecycle by LocalLifecycleOwner.current.lifecycle.currentStateFlow.collectAsState()
    val inFront = lifecycle.isAtLeast(Lifecycle.State.RESUMED)
    if (titles.size > 1 && !dragged && !focused && !exploring && animating && inFront) {
        // Keyed on the settled page, not the current one: the current page
        // flips half way through a turn, and restarting this effect there
        // cancelled the turn and left the banner stuck between two titles.
        LaunchedEffect(pager.settledPage, titles.size) {
            delay(HOLD_MS)
            pager.animateScrollToPage((pager.settledPage + 1) % titles.size, animationSpec = tween(TURN_MS))
        }
    }
    Box(modifier.fillMaxWidth().height(height).onFocusChanged { focused = it.hasFocus }) {
        HorizontalPager(pager, Modifier.fillMaxSize(), key = { titles[it].key }) { page ->
            val title = titles[page]
            FeaturedPage(
                title,
                resumable.firstOrNull { it.title.key == title.key },
                onPlay = { onPlay(title, it) },
                onOpen = { onOpen(title) },
                onSetOnList = { onSetOnList(title, it) },
            )
        }
        if (titles.size > 1) {
            val scope = rememberCoroutineScope()
            Row(
                Modifier.align(Alignment.BottomCenter).padding(bottom = 10.dp),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                titles.forEachIndexed { index, title ->
                    val shown = index == pager.currentPage
                    val width by animateDpAsState(if (shown) 18.dp else 6.dp, label = "dot")
                    Box(
                        Modifier
                            .size(width, 6.dp)
                            .focusHighlight(CircleShape)
                            .clip(CircleShape)
                            .background(MaterialTheme.colorScheme.onBackground.copy(alpha = if (shown) 1f else 0.4f))
                            .clickable(onClickLabel = "Show ${title.displayName}") {
                                scope.launch { pager.animateScrollToPage(index, animationSpec = tween(TURN_MS)) }
                            }
                            .semantics { selected = shown },
                    )
                }
            }
        }
    }
}

/** One title on the banner: its art, its veil, and what it is, from the bottom up. */
@Composable
private fun FeaturedPage(
    title: TitleRecord,
    resume: Resumable?,
    onPlay: (Int) -> Unit,
    onOpen: () -> Unit,
    onSetOnList: (Boolean) -> Unit,
) {
    val playlist = remember(title) { title.seasons.flatMap(SeasonRecord::episodes) }
    var mood by remember(title.key) { mutableStateOf<Color?>(null) }
    val background = MaterialTheme.colorScheme.background
    val veil = moodVeil(mood)
    val gutter = libraryLayout().gutter
    val ink = MaterialTheme.colorScheme.onBackground
    // A logo is lettering made for dark art, white as often as not; over a
    // light palette's veil it is gone, so the light palette keeps the name.
    val compact = LocalDensity.current.fontScale > 1.2f
    val dark = background.luminance() < 0.5f
    Box(
        Modifier
            .fillMaxSize()
            // Touch only: on a remote, "More info" is the same thing, and the
            // page itself as one more stop before its buttons was a press of
            // the D-pad that showed nothing.
            .focusProperties { canFocus = false }
            .clickable(onClickLabel = "Open ${title.displayName}", onClick = onOpen),
    ) {
        Backdrop(title, Modifier.fillMaxSize(), onMood = { mood = it })
        // Two eased scrims, each with one job: dark under the status bar's
        // white icons, and the picture's own colour under the text, ending in
        // the page it hands over to. They used to be one five-stop ramp, which
        // banded and put a muddy tint across the middle of the art.
        Box(Modifier.fillMaxSize().background(verticalScrim(Color.Black.copy(alpha = 0.45f), to = 0.25f, solidAtTop = true)))
        Box(Modifier.fillMaxSize().background(verticalScrim(veil, from = 0.15f, to = 0.65f)))
        Box(Modifier.fillMaxSize().background(verticalScrim(background, from = 0.85f, to = 1f)))
        Column(
            Modifier.align(Alignment.BottomStart).widthIn(max = 560.dp).padding(start = gutter, end = gutter, bottom = 28.dp),
        ) {
            if (dark) {
                RemoteLogo(
                    title.logoUrl,
                    title.displayName,
                    Modifier.fillMaxWidth(0.7f).heightIn(max = 88.dp).padding(bottom = 8.dp),
                ) { HeroName(title.displayName, ink) }
            } else {
                HeroName(title.displayName, ink)
            }
            Text(
                copperStar(
                    listOfNotNull(
                        title.rating?.let { "$STAR %.1f".format(it) },
                        title.genres.takeIf { it.isNotEmpty() }?.take(3)?.joinToString(", "),
                    ).joinToString("  ·  ").ifEmpty { title.caption() },
                ),
                inlineContent = starIcon(),
                style = MaterialTheme.typography.bodySmall,
                color = ink,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            title.overview?.takeUnless { compact || resume != null }?.let {
                Text(
                    it.trim(),
                    style = MaterialTheme.typography.bodySmall,
                    color = ink.copy(alpha = 0.8f),
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.padding(top = 6.dp),
                )
            }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.padding(top = 12.dp)) {
                AccentButton(onClick = { onPlay(resume?.index ?: nextUpIndex(playlist, title.continueIndex)) }) {
                    Icon(Icons.Default.PlayArrow, contentDescription = null)
                    Spacer(Modifier.width(6.dp))
                    Text(if (resume?.episode?.resumeAt != null) "Resume" else "Play")
                }
                TonalButton(onClick = onOpen, glass = ink) {
                    Icon(Icons.Default.Info, contentDescription = if (compact) "More info" else null)
                    if (!compact) {
                        Spacer(Modifier.width(6.dp))
                        Text("More info")
                    }
                }
                ListButton(title.onList, onSetOnList, compact = true, glass = ink)
            }
            val episode = resume?.episode
            val progress = episode?.progress?.takeIf { episode.resumeAt != null }
            if (progress != null) {
                Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.padding(top = 12.dp)) {
                    AccentProgress(
                        progress = { progress.toFloat().coerceIn(0f, 1f) },
                        modifier = Modifier.width(120.dp),
                    )
                    episode.timeLeft()?.let {
                        Text(
                            it,
                            style = MaterialTheme.typography.bodySmall,
                            color = ink.copy(alpha = 0.8f),
                            modifier = Modifier.padding(start = 8.dp),
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun HeroName(name: String, ink: Color) {
    Text(
        name,
        style = MaterialTheme.typography.displayLarge,
        color = ink,
        maxLines = 2,
        overflow = TextOverflow.Ellipsis,
        modifier = Modifier.padding(bottom = 4.dp),
    )
}

/** A part-watched episode: its still, where it was left, and what is left of it. */
@Composable
private fun ContinueCard(entry: Resumable, onClick: () -> Unit, onLongClick: () -> Unit) {
    Column(
        Modifier
            .width(220.dp)
            .focusHighlight(MaterialTheme.shapes.medium, grow = true)
            .onMenuKey(onLongClick)
            .clip(TileShape)
            .combinedClickable(onClick = onClick, onLongClick = onLongClick, onLongClickLabel = "More for this episode"),
    ) {
        Box(Modifier.fillMaxWidth().aspectRatio(16f / 9f).clip(MaterialTheme.shapes.medium)) {
            // Named by the text under it; read as well, the name came twice.
            RemoteArtwork(
                entry.episode.stillUrl ?: entry.title.backdropUrl,
                entry.title.displayName,
                Modifier.fillMaxSize().clearAndSetSemantics {},
                fallback = entry.episode.thumbnailSource,
                maxEdge = 220.dp,
            )
            entry.episode.progress?.let { progress ->
                AccentProgress(
                    progress = { progress.toFloat().coerceIn(0f, 1f) },
                    modifier = Modifier.fillMaxWidth().align(Alignment.BottomCenter),
                )
            }
        }
        Text(
            entry.title.displayName,
            fontWeight = FontWeight.SemiBold,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.padding(top = 8.dp),
        )
        Text(
            if (entry.episode.resumeAt == null) {
                "Next: ${entry.episode.label}"
            } else {
                listOfNotNull(entry.episode.label, entry.episode.timeLeft()).joinToString(" · ")
            },
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

/**
 * One title: its poster, and its name and size under it rather than in a card.
 *
 * [folded] is how many more titles of its franchise the tile stands for, said
 * in the corner. [shared] is whether the poster grows into the title page —
 * only one copy of a title on screen can, and a shelf may hold the same title
 * as the grid.
 */
/**
 * The title open beside the library on a tablet, whose tile is ringed so the
 * library pane shows where the page beside it came from. Null on a phone,
 * where the page covers the library.
 */
internal val LocalSelectedTitle = compositionLocalOf<String?> { null }

@Composable
private fun PosterTile(
    title: TitleRecord,
    onClick: () -> Unit,
    onLongClick: () -> Unit,
    modifier: Modifier = Modifier,
    folded: Int = 0,
    shared: Boolean = true,
    badge: String? = title.badge,
) {
    val chosen = LocalSelectedTitle.current?.let { it == title.key }
    Column(
        modifier
            .returnsFocus(title.key)
            .then(if (chosen != null) Modifier.semantics { selected = chosen } else Modifier)
            .focusHighlight(MaterialTheme.shapes.medium, grow = true)
            .onMenuKey(onLongClick)
            .clip(TileShape)
            .combinedClickable(onClick = onClick, onLongClick = onLongClick, onLongClickLabel = "More for this title"),
    ) {
        Box {
            RemoteArtwork(
                title.posterUrl ?: title.backdropUrl,
                title.displayName,
                (if (shared) Modifier.sharedArt(title.key) else Modifier)
                    .fillMaxWidth()
                    .aspectRatio(2f / 3f)
                    .clip(MaterialTheme.shapes.medium)
                    .then(
                        if (chosen == true) {
                            Modifier.border(3.dp, LocalBrand.current.accentInk, MaterialTheme.shapes.medium)
                        } else {
                            Modifier
                        },
                    )
                    .clearAndSetSemantics {},
                fallback = title.thumbnailSource,
                // The tile's height, at the widest a grid column gets.
                maxEdge = 280.dp,
            )
            if (folded > 0) {
                Text(
                    "+$folded",
                    style = MaterialTheme.typography.labelSmall,
                    color = Color.White,
                    modifier = Modifier
                        .align(Alignment.TopEnd)
                        .padding(6.dp)
                        .clip(MaterialTheme.shapes.small)
                        .background(Color.Black.copy(alpha = 0.7f))
                        .padding(horizontal = 6.dp, vertical = 2.dp)
                        .semantics { contentDescription = "and $folded more" },
                )
            }
            if (badge != null) {
                Text(
                    badge,
                    style = MaterialTheme.typography.labelSmall,
                    fontWeight = FontWeight.SemiBold,
                    // News wears the suite's copper rather than the accent,
                    // which already marks what can be pressed.
                    color = LocalBrand.current.onHighlight,
                    modifier = Modifier
                        .align(Alignment.TopStart)
                        .padding(6.dp)
                        .clip(MaterialTheme.shapes.extraSmall)
                        .background(LocalBrand.current.highlight)
                        .padding(horizontal = 6.dp, vertical = 2.dp),
                )
            }
        }
        Spacer(Modifier.height(6.dp))
        Text(
            title.displayName,
            style = MaterialTheme.typography.bodyMedium,
            fontWeight = FontWeight.SemiBold,
            minLines = 2,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
        )
        // Two lines, not one: at a large font scale "2023 · 7 episodes" does
        // not fit a poster's width, and one line cut it to "2023 · 7".
        Text(
            title.caption(),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

/** "2023 · 11 episodes", or "1988 · Film" — never "1 episodes". */
internal fun TitleRecord.caption(): String = listOfNotNull(
    (metadataYear ?: year)?.toString(),
    when {
        (metadataKind ?: kind) == TitleType.FILM && episodeCount == 1uL -> "Film"
        episodeCount == 1uL -> "1 episode"
        else -> "$episodeCount episodes"
    },
).joinToString(" · ")

/**
 * "12 min left", from where the episode was left and how far through that is.
 * Null when either is unknown — a guess would be worse than no figure.
 */
internal fun EpisodeRecord.timeLeft(): String? {
    val at = resumeAt ?: return null
    val fraction = progress?.takeIf { it > 0.0 && it < 1.0 } ?: return null
    val minutes = ((at / fraction - at) / 60).toInt()
    return if (minutes < 1) "under a minute left" else "$minutes min left"
}

/** `Ep 8 · in 2 d` for a show whose next episode is still to air. */
internal fun TitleRecord.countdown(now: Long = System.currentTimeMillis() / 1000): String? {
    val at = nextAiringAt?.takeIf { it > now } ?: return null
    val episode = nextEpisode ?: return null
    return airingCountdown(episode, at, now)
}

/**
 * Every title sharing a genre, a studio or a director: what a chip on a title
 * page opens. The desktop's `library::browse`.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun BrowseScreen(
    facet: BrowseFacet,
    titles: List<TitleRecord>,
    onBack: () -> Unit,
    onTitle: (TitleRecord) -> Unit,
    padding: PaddingValues,
) {
    BackHandler(onBack = onBack)
    Column(Modifier.fillMaxSize()) {
        TopAppBar(
            navigationIcon = {
                IconButton(onClick = onBack) {
                    Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "Back")
                }
            },
            title = {
                Column {
                    Text(
                        facetKind(facet),
                        style = MaterialTheme.typography.labelMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    Text(facet.label, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            },
            colors = pageBarColors(),
        )
        if (titles.isEmpty()) {
            // A recrawl or a new match took the last one away.
            Box(Modifier.padding(padding)) {
                EmptyState(facet.label, "Nothing in the library has this any more.")
            }
            return@Column
        }
        val layout = libraryLayout()
        LazyVerticalGrid(
            columns = layout.columns,
            modifier = Modifier.fillMaxSize().padding(padding),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
            contentPadding = PaddingValues(start = layout.gutter, end = layout.gutter, top = 8.dp, bottom = 24.dp),
        ) {
            item(key = "count", span = { GridItemSpan(maxLineSpan) }) {
                Text(
                    if (titles.size == 1) "1 title" else "${titles.size} titles",
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            items(titles, key = { it.key }) { title ->
                PosterTile(title, onClick = { onTitle(title) }, onLongClick = { onTitle(title) }, shared = false)
            }
        }
    }
}

/** The name a [BrowseFacet] stands for: the chip's text and its page's heading. */
internal val BrowseFacet.label: String
    get() = when (this) {
        is BrowseFacet.Genre -> name
        is BrowseFacet.Studio -> name
        is BrowseFacet.Person -> name
    }
