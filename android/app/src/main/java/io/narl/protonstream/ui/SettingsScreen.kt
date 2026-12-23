package io.narl.protonstream.ui

import androidx.compose.ui.res.stringResource
import io.narl.protonstream.R
import io.narl.protonstream.flavor.label
import io.narl.protonstream.native.reason
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.ManageSearch
import androidx.compose.material.icons.filled.Info
import androidx.compose.material.icons.filled.Palette
import androidx.compose.material.icons.filled.PlayCircle
import androidx.compose.material.icons.filled.Storage
import androidx.compose.material.icons.filled.Subtitles
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.foundation.border
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.foundation.focusGroup
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.window.DialogProperties
import androidx.compose.ui.window.SecureFlagPolicy
import androidx.compose.ui.unit.dp
import io.narl.protonstream.settings.SettingsStore
import io.narl.protonstream.settings.VideoDecoder
import io.narl.protonstream.sync.NewEpisodesWorker
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import io.narl.protonstream.download.DownloadCoordinator
import io.narl.protonstream.native.NativeRuntime
import io.narl.protonstream.ui.theme.AccentButton
import io.narl.protonstream.ui.theme.DangerButton
import io.narl.protonstream.ui.theme.AppearanceState
import io.narl.protonstream.ui.theme.EdgedButton
import io.narl.protonstream.ui.theme.TonalButton
import uniffi.pstr_android.MetadataProvider
import uniffi.pstr_android.FlavorChoice
import uniffi.pstr_android.AppearanceRecord
import uniffi.pstr_android.TitleNamesChoice
import uniffi.pstr_android.AccentChoice
import uniffi.pstr_android.PlaybackPrefsRecord
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.FilterChip
import androidx.compose.foundation.selection.toggleable
import androidx.compose.ui.semantics.Role
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.height
import io.narl.protonstream.ui.theme.AccentProgress

@Composable
internal fun SettingsScreen(
    state: AppUiState,
    /** Resolves to why the settings were not stored, or null once they are. */
    onSaveMetadata: suspend (Boolean, MetadataProvider, String, String) -> String?,
    onMatchAgain: () -> Unit,
    onClearCache: () -> Unit,
    onRemoveAllOffline: () -> Unit,
    padding: PaddingValues,
    initialPage: SettingsPage? = null,
    // A parameter so the screenshot tests can pin it: read from the package,
    // every version bump changed the committed image of this page.
    version: String = appVersion(),
    /** The library's names changed, and it has to be read again to show them. */
    onNamesChanged: () -> Unit = {},
    /** A television's: Continue watching on its home screen, on or off. Null hides the switch. */
    onWatchNextChanged: ((Boolean) -> Unit)? = null,
    /** A television's: open the phone remote's code. Null hides the row. */
    onPhoneRemote: (() -> Unit)? = null,
    phoneRemoteOn: Boolean = false,
    /** Count what the downloads and the cache hold, for the storage lines. */
    onRefreshStorage: () -> Unit = {},
) {
    val context = LocalContext.current
    val settings = remember { SettingsStore(context) }
    // Counted on opening rather than with every reload of the library: it
    // walks the cache directories, and only this page shows the totals.
    LaunchedEffect(Unit) { onRefreshStorage() }
    var wifiOnly by remember { mutableStateOf(settings.wifiOnly) }
    var backgroundAudio by remember { mutableStateOf(settings.backgroundAudio) }
    var newEpisodes by remember { mutableStateOf(settings.newEpisodeNotifications) }
    var watchNext by remember { mutableStateOf(settings.watchNext) }
    var videoDecoder by remember { mutableStateOf(settings.videoDecoder) }
    var cacheBudgetGib by remember { mutableStateOf(settings.cacheBudgetGib) }
    var readFiles by remember { mutableStateOf(settings.readFiles) }
    // Playback preferences are the shared store's, not this app's: they are the
    // same file the desktop client reads, so a language chosen on one is the
    // language the other starts in.
    var prefs by remember { mutableStateOf<PlaybackPrefsRecord?>(null) }
    val scope = rememberCoroutineScope()
    fun update(change: (PlaybackPrefsRecord) -> PlaybackPrefsRecord) {
        val next = change(prefs ?: return)
        prefs = next
        scope.launch(Dispatchers.IO) {
            runCatching { NativeRuntime.engine().setPlaybackPrefs(next) }
        }
    }
    LaunchedEffect(Unit) {
        runCatching { withContext(Dispatchers.IO) { NativeRuntime.engine().playbackPrefs() } }
            .onSuccess { prefs = it }
    }
    var confirmDelete by remember { mutableStateOf(false) }
    var showMetadata by remember { mutableStateOf(false) }
    var legalDocument by remember { mutableStateOf<LegalDocument?>(null) }
    val uriHandler = LocalUriHandler.current
    // One row per area on the first page, each opening its own page: grouped
    // on one page, the storage controls sat a long scroll below playback, and
    // every setting added made the rest harder to find.
    //
    // A television shows the areas beside the open one instead, the way its
    // own settings do: a list of pages to move down and a page to move right
    // into, rather than a page to open and a Back to leave it.
    val television = isTelevision()
    var page by rememberSaveable { mutableStateOf(initialPage ?: SettingsPage.Playback.takeIf { television }) }
    BackHandler(enabled = page != null && !television) { page = null }
    val pick: (SettingsPage) -> Unit = { page = it }
    val back: @Composable () -> Unit = {
        IconButton(onClick = { page = null }) {
            Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "Back to settings")
        }
    }
    // Not inside a page: a rail rebuilt with every page it opened lost the
    // focus it held, which fell to the app's own drawer.
    val pages: @Composable () -> Unit = {
        when (page) {
            null -> TabPage("Settings", padding) { body ->
                Column(Modifier.fillMaxSize().padding(body).verticalScroll(rememberScrollState())) {
                    SettingsPage.entries.forEach { entry ->
                        ListItem(
                            headlineContent = { Text(entry.title) },
                            supportingContent = {
                                Text(
                                    when (entry) {
                                        SettingsPage.Playback -> "Autoplay, languages and decoding"
                                        SettingsPage.Storage -> "${formatBytes(state.storage.cacheBytes)} cached · " +
                                            "${state.storage.offlineCount} offline"
                                        SettingsPage.Subtitles -> "Size, colour and background"
                                        SettingsPage.Appearance -> "Palette, accent and gradient"
                                        SettingsPage.Metadata -> if (state.metadataSettings.enabled) {
                                            "On · ${state.metadataSettings.provider.displayName()}"
                                        } else {
                                            "Off"
                                        }
                                        SettingsPage.About -> "Version $version · licences"
                                    },
                                )
                            },
                            leadingContent = { Icon(entry.icon, contentDescription = null) },
                            colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                            modifier = Modifier.clickable { page = entry },
                        )
                    }
                }
            }
            SettingsPage.Playback -> SettingsSubPage(SettingsPage.Playback, padding, back) {
                onPhoneRemote?.let { open ->
                    SettingAction(
                        "Phone remote",
                        if (phoneRemoteOn) "On · show the code again or turn it off" else "Control the TV from any phone's browser",
                        onClick = open,
                    )
                }
                prefs?.let { current ->
                    SettingSwitch(
                        "Autoplay next episode",
                        "Starts the next episode when the credits begin",
                        current.autoplayNext,
                    ) { on -> update { it.copy(autoplayNext = on) } }
                    // Off is the safer default: a mis-named chapter then costs a tap on
                    // Skip rather than a scene.
                    SettingSwitch(
                        "Skip openings and endings",
                        "Uses the release's chapters; off shows a Skip button instead",
                        current.autoSkip,
                    ) { on -> update { it.copy(autoSkip = on) } }
                    SettingSwitch("Subtitles", "Shown by default where a file has them", current.subtitles) { on ->
                        update { it.copy(subtitles = on) }
                    }
                    // Preferences, not filters: a file with nothing in the language
                    // plays its own default track. A show that has been given its
                    // own choice keeps it.
                    LanguageSetting("Audio language", current.audioLanguage) { tag ->
                        update { it.copy(audioLanguage = tag) }
                    }
                    LanguageSetting("Subtitle language", current.subtitleLanguage) { tag ->
                        update { it.copy(subtitleLanguage = tag) }
                    }
                }
                // A choice rather than a switch: a box whose zero-copy frames come
                // out green may decode fine on the copy path, which keeps the
                // hardware decoder, and software is the last way out.
                Column(Modifier.padding(horizontal = 16.dp, vertical = 8.dp)) {
                    Text("Video decoder")
                    Text(
                        "Try another if video shows green or torn frames. Applies from the next video.",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    FlowRow(
                        Modifier.padding(top = 8.dp),
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        VideoDecoder.entries.forEach { choice ->
                            FilterChip(
                                selected = choice == videoDecoder,
                                onClick = {
                                    videoDecoder = choice
                                    settings.videoDecoder = choice
                                },
                                label = { Text(choice.label) },
                            )
                        }
                    }
                }
                // Not on a television, where playback always stops with the app
                // (`SettingsStore.backgroundAudio`).
                if (!isTelevision()) {
                    SettingSwitch(
                        "Background audio",
                        "Keeps playing with the app closed, from the notification",
                        backgroundAudio,
                    ) {
                        backgroundAudio = it
                        settings.backgroundAudio = it
                    }
                }
                SettingSwitch(
                    "New episode notifications",
                    "Looks at your shares every few hours and says when a show gains episodes",
                    newEpisodes,
                ) {
                    newEpisodes = it
                    settings.newEpisodeNotifications = it
                    NewEpisodesWorker.schedule(context)
                }
                onWatchNextChanged?.let { changed ->
                    SettingSwitch(
                        "Continue watching on the home screen",
                        "Shows what you are watching in the TV's Watch Next row",
                        watchNext,
                    ) {
                        watchNext = it
                        changed(it)
                    }
                }
            }
            SettingsPage.Storage -> SettingsSubPage(SettingsPage.Storage, padding, back) {
                SettingSwitch("Download on Wi-Fi only", "Mobile data is never used for downloads", wifiOnly) {
                    wifiOnly = it
                    settings.wifiOnly = it
                    // Constraints are baked in at enqueue time, so a queue that already
                    // exists keeps the policy it was queued under until it is re-issued.
                    DownloadCoordinator.applyNetworkPolicy(context)
                }
                Column(Modifier.padding(horizontal = 16.dp, vertical = 8.dp)) {
                    Text("Streaming cache")
                    Text(
                        "${formatBytes(state.storage.cacheBytes)} of $cacheBudgetGib GiB used",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    AccentProgress(
                        progress = {
                            (state.storage.cacheBytes.toDouble() / SettingsStore.gibToBytes(cacheBudgetGib).toDouble())
                                .toFloat().coerceIn(0f, 1f)
                        },
                        modifier = Modifier.fillMaxWidth().padding(vertical = 8.dp),
                    )
                    // What has been watched is kept up to this much, so going back over
                    // a scene costs no download. A lower choice frees the difference at
                    // once. Wrapping, so five chips survive a narrow phone at a large
                    // font scale.
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        SettingsStore.CACHE_BUDGET_CHOICES.forEach { gib ->
                            FilterChip(
                                selected = gib == cacheBudgetGib,
                                onClick = {
                                    cacheBudgetGib = gib
                                    settings.cacheBudgetGib = gib
                                    scope.launch(Dispatchers.IO) {
                                        runCatching {
                                            NativeRuntime.engine().setStreamCacheBudget(SettingsStore.gibToBytes(gib))
                                        }
                                    }
                                },
                                label = { Text("$gib GiB") },
                            )
                        }
                    }
                }
                // The cache is rebuildable, so it goes without asking. Offline episodes
                // are a choice the viewer made, so that one asks.
                SettingAction("Clear streaming cache", "Frees ${formatBytes(state.storage.cacheBytes)}", onClick = onClearCache)
                SettingAction(
                    "Delete all offline episodes",
                    "${state.storage.offlineCount} " + (if (state.storage.offlineCount == 1uL) "episode" else "episodes") +
                        " · ${formatBytes(state.storage.offlineBytes)}" +
                        (
                            state.storage.partialBytes.takeIf { it > 0uL }
                                ?.let { " · ${formatBytes(it)} unfinished" }
                                .orEmpty()
                            ),
                    enabled = state.storage.offlineCount > 0uL || state.storage.partialBytes > 0uL,
                    onClick = { confirmDelete = true },
                )
            }
            SettingsPage.Subtitles -> SettingsSubPage(SettingsPage.Subtitles, padding, back) {
                Column(Modifier.padding(horizontal = 16.dp)) { SubtitleStylePicker() }
            }
            SettingsPage.Appearance -> SettingsSubPage(SettingsPage.Appearance, padding, back) {
                Column(Modifier.padding(horizontal = 16.dp)) { AppearancePicker(onNamesChanged) }
            }
            SettingsPage.Metadata -> SettingsSubPage(SettingsPage.Metadata, padding, back) {
                SettingAction(
                    "Metadata enrichment",
                    if (state.metadataSettings.enabled) {
                        "On · ${state.metadataSettings.provider.displayName()} · sends title names to it"
                    } else {
                        "Off, the privacy default"
                    },
                    onClick = { showMetadata = true },
                )
                // Every title looked up again, matched ones included: the way out of a
                // library the provider answered wrong, which otherwise stays wrong for
                // as long as the match is remembered.
                SettingAction(
                    "Match everything again",
                    "Looks every title up again, hand-picked matches excepted",
                    enabled = state.metadataSettings.enabled && !state.refreshing,
                    onClick = onMatchAgain,
                )
                SettingSwitch(
                    "Use what the videos contain",
                    "Pictures and details read from your own files where nothing else describes them. Sends nothing to anyone but Proton, and waits for an unmetered connection",
                    readFiles,
                ) {
                    readFiles = it
                    settings.readFiles = it
                    if (it) forgetMissingArtwork()
                    scope.launch(Dispatchers.IO) { runCatching { NativeRuntime.fileReadingChanged() } }
                }
            }
            SettingsPage.About -> SettingsSubPage(SettingsPage.About, padding, back) {
                ListItem(
                    leadingContent = { BrandMark(56.dp) },
                    headlineContent = { Text(stringResource(R.string.app_name), style = MaterialTheme.typography.titleLarge) },
                    supportingContent = { Text("Version $version") },
                    colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                )
                SettingAction("The suite", "Proton Drive for Linux and Proton Gallery wear the same colours") {
                    uriHandler.openUri("https://proton-stream.narl.io")
                }
                SettingAction("Licence", "GPL-3.0-or-later. Comes with absolutely no warranty.") {
                    legalDocument = LegalDocument("GNU GPL v3", "licenses/GPL-3.0.txt")
                }
                SettingAction("Third-party notices", "libmpv, Inter and the other components bundled") {
                    legalDocument = LegalDocument("Third-party notices", "licenses/THIRD_PARTY_NOTICES.md")
                }
            }
        }
    }
    if (television) {
        val entries = remember { SettingsPage.entries.associateWith { FocusRequester() } }
        // Back closes the deepest surface: from inside a page it returns to
        // that page's entry, and only from the list does it leave Settings.
        var inPage by remember { mutableStateOf(false) }
        BackHandler(enabled = inPage) {
            runCatching { entries.getValue(page ?: SettingsPage.Playback).requestFocus() }
        }
        Row(Modifier.fillMaxSize().padding(padding)) {
            SettingsRail(page ?: SettingsPage.Playback, entries, pick)
            Box(Modifier.weight(1f).fillMaxHeight().onFocusChanged { inPage = it.hasFocus }) { pages() }
        }
    } else {
        pages()
    }
    if (confirmDelete) {
        AlertDialog(
            onDismissRequest = { confirmDelete = false },
            title = { Text("Delete all offline episodes?") },
            text = {
                Text(
                    "${state.storage.offlineCount} episodes (${formatBytes(state.storage.offlineBytes)}) " +
                        "will be removed from this device. Watch history is kept, and anything " +
                        "deleted can be downloaded again.",
                )
            },
            confirmButton = {
                DangerButton(onClick = { confirmDelete = false; onRemoveAllOffline() }) { Text("Delete") }
            },
            dismissButton = { TonalButton(onClick = { confirmDelete = false }) { Text("Cancel") } },
        )
    }
    legalDocument?.let { document ->
        LegalDocumentDialog(document, onDismiss = { legalDocument = null })
    }
    if (showMetadata) {
        MetadataSettingsDialog(
            current = state.metadataSettings,
            onDismiss = { showMetadata = false },
            onSave = onSaveMetadata,
        )
    }
}

/** The areas the first page lists, each a page of its own. */
internal enum class SettingsPage(val title: String, val icon: ImageVector) {
    Playback("Playback", Icons.Default.PlayCircle),
    Storage("Downloads and storage", Icons.Default.Storage),
    Subtitles("Subtitles", Icons.Default.Subtitles),
    Appearance("Appearance", Icons.Default.Palette),
    Metadata("Metadata", Icons.AutoMirrored.Filled.ManageSearch),
    About("About", Icons.Default.Info),
}

/** One area's page: its name, a way back, and its rows. */
@Composable
private fun SettingsSubPage(
    page: SettingsPage,
    padding: PaddingValues,
    back: @Composable () -> Unit,
    rows: @Composable ColumnScope.() -> Unit,
) {
    if (isTelevision()) {
        // The rail beside it is the screen's; this is the page alone.
        Column(
            Modifier
                .fillMaxSize()
                .verticalScroll(rememberScrollState())
                .padding(start = 24.dp, end = 16.dp, top = 16.dp),
        ) {
            Text(page.title, style = MaterialTheme.typography.headlineSmall, modifier = Modifier.padding(bottom = 8.dp))
            rows()
            Spacer(Modifier.height(24.dp))
        }
        return
    }
    TabPage(page.title, padding, navigationIcon = back) { body ->
        Column(Modifier.fillMaxSize().padding(body).verticalScroll(rememberScrollState())) {
            rows()
            Spacer(Modifier.height(24.dp))
        }
    }
}

/**
 * A television's list of settings pages, beside the open one. Moving onto an
 * entry opens its page; Right moves into it.
 *
 * Left from anywhere on the page, or Back, comes back to the open page's own
 * entry.
 * Without that, the focus search took the entry level with wherever the
 * focus was — Left from the accent row landed on Metadata, and opened it.
 */
@Composable
private fun SettingsRail(open: SettingsPage, entries: Map<SettingsPage, FocusRequester>, pick: (SettingsPage) -> Unit) {
    Column(
        Modifier
            .width(248.dp)
            .fillMaxHeight()
            .verticalScroll(rememberScrollState())
            .padding(vertical = 16.dp)
            .focusProperties { onEnter = { entries.getValue(open).requestFocus() } }
            .focusGroup()
            .selectableGroup(),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        SettingsPage.entries.forEach { entry ->
            val chosen = entry == open
            ListItem(
                headlineContent = { Text(entry.title) },
                leadingContent = { Icon(entry.icon, contentDescription = null) },
                colors = ListItemDefaults.colors(
                    containerColor = if (chosen) MaterialTheme.colorScheme.secondaryContainer else Color.Transparent,
                    headlineColor = if (chosen) MaterialTheme.colorScheme.onSecondaryContainer else MaterialTheme.colorScheme.onSurface,
                    leadingIconColor = if (chosen) MaterialTheme.colorScheme.onSecondaryContainer else MaterialTheme.colorScheme.onSurfaceVariant,
                ),
                modifier = Modifier
                    .focusRequester(entries.getValue(entry))
                    .clip(MaterialTheme.shapes.medium)
                    .focusHighlight(MaterialTheme.shapes.medium)
                    .onFocusChanged { if (it.isFocused) pick(entry) }
                    .selectable(selected = chosen, role = Role.Tab, onClick = { pick(entry) }),
            )
        }
    }
}

/** The installed version, as the launcher and the store show it. */
@Composable
private fun appVersion(): String {
    val context = LocalContext.current
    return remember {
        runCatching { context.packageManager.getPackageInfo(context.packageName, 0).versionName }
            .getOrNull() ?: "unknown"
    }
}

/** A switch with its one line of explanation; the whole row toggles it. */
@Composable
private fun SettingSwitch(headline: String, supporting: String, checked: Boolean, onChecked: (Boolean) -> Unit) {
    ListItem(
        headlineContent = { Text(headline) },
        supportingContent = { Text(supporting) },
        trailingContent = { Switch(checked = checked, onCheckedChange = null) },
        colors = ListItemDefaults.colors(containerColor = Color.Transparent),
        modifier = Modifier.toggleable(value = checked, role = Role.Switch, onValueChange = onChecked),
    )
}

/** A row that does something when tapped: opens a dialog, clears a cache. */
@Composable
private fun SettingAction(
    headline: String,
    supporting: String,
    enabled: Boolean = true,
    onClick: () -> Unit,
) {
    val colors = ListItemDefaults.colors(containerColor = Color.Transparent)
    ListItem(
        headlineContent = { Text(headline) },
        supportingContent = { Text(supporting) },
        colors = if (enabled) {
            colors
        } else {
            ListItemDefaults.colors(
                containerColor = Color.Transparent,
                headlineColor = MaterialTheme.colorScheme.onSurface.copy(alpha = 0.38f),
                supportingColor = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.38f),
            )
        },
        modifier = Modifier.focusHighlight(MaterialTheme.shapes.medium).clickable(enabled = enabled, onClick = onClick),
    )
}

@Composable
private fun MetadataSettingsDialog(
    current: uniffi.pstr_android.MetadataSettingsRecord,
    onDismiss: () -> Unit,
    onSave: suspend (Boolean, MetadataProvider, String, String) -> String?,
) {
    var enabled by remember { mutableStateOf(current.enabled) }
    var provider by remember { mutableStateOf(current.provider) }
    var language by remember { mutableStateOf(current.language) }
    var apiKey by remember { mutableStateOf("") }
    var saving by remember { mutableStateOf(false) }
    var refusal by remember { mutableStateOf<String?>(null) }
    val scope = rememberCoroutineScope()
    val needsKey = enabled && provider == MetadataProvider.TMDB && !current.ready && apiKey.isBlank()
    val forgets = current.enabled && (!enabled || provider != current.provider)
    AlertDialog(
        onDismissRequest = { if (!saving) onDismiss() },
        properties = DialogProperties(securePolicy = SecureFlagPolicy.SecureOn),
        title = { Text("Metadata enrichment") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text("Off by default: enabling sends the titles in your library to a third party, associated with your IP address and subject to their privacy policy. With AniList, a title it has nothing for is then sent to TVmaze, and the matched ids go to ani.zip for episode names and wide artwork.")
                SettingToggle("Enable enrichment", enabled) { enabled = it }
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    listOf(MetadataProvider.ANI_LIST, MetadataProvider.TMDB).forEach { option ->
                        if (option == provider) AccentButton(onClick = { provider = option }) { Text(option.displayName()) }
                        else EdgedButton(onClick = { provider = option }) { Text(option.displayName()) }
                    }
                }
                Text(
                    if (provider == MetadataProvider.ANI_LIST) {
                        "Anime, and television from TVmaze; no account or API key required. " +
                            "With a TMDB API key, films get TMDB's backdrops and logos, asked for by id alone."
                    } else {
                        "Film and television; requires a free TMDB API key."
                    },
                    style = MaterialTheme.typography.bodySmall,
                )
                if (provider == MetadataProvider.TMDB) {
                    RemoteTextField(language, { language = it }, label = { Text("Language") }, singleLine = true)
                }
                RemoteTextField(
                    apiKey,
                    { apiKey = it },
                    label = {
                        Text(
                            when {
                                provider == MetadataProvider.ANI_LIST -> "TMDB API key (optional)"
                                current.ready -> "TMDB API key (leave blank to keep)"
                                else -> "TMDB API key"
                            },
                        )
                    },
                    visualTransformation = PasswordVisualTransformation(),
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
                    singleLine = true,
                )
                if (needsKey) Text("Enter a TMDB API key to save.", color = MaterialTheme.colorScheme.error)
                // Said before Save rather than after: what is forgotten
                // includes matches chosen by hand, which no look-up redoes.
                if (forgets) {
                    Text(
                        "Saving forgets every poster, description and match stored now, " +
                            "including ones you chose by hand.",
                        color = MaterialTheme.colorScheme.error,
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
                refusal?.let { Text(it, color = MaterialTheme.colorScheme.error) }
            }
        },
        confirmButton = {
            AccentButton(
                enabled = !needsKey && !saving,
                onClick = {
                    saving = true
                    refusal = null
                    scope.launch {
                        refusal = onSave(enabled, provider, language.ifBlank { "en" }, apiKey)
                        saving = false
                        if (refusal == null) onDismiss()
                    }
                },
            ) { Text(if (saving) "Saving…" else "Save") }
        },
        dismissButton = { TonalButton(onClick = onDismiss, enabled = !saving) { Text("Cancel") } },
    )
}

internal fun MetadataProvider.displayName(): String = when (this) {
    MetadataProvider.ANI_LIST -> "AniList"
    MetadataProvider.TMDB -> "TMDB"
    MetadataProvider.TV_MAZE -> "TVmaze"
}

private data class LegalDocument(val title: String, val assetPath: String)

@Composable
private fun LegalDocumentDialog(document: LegalDocument, onDismiss: () -> Unit) {
    val context = LocalContext.current
    var contents by remember(document.assetPath) { mutableStateOf("Loading…") }
    LaunchedEffect(document.assetPath) {
        contents = runCatching {
            withContext(Dispatchers.IO) {
                context.assets.open(document.assetPath).bufferedReader().use { it.readText() }
            }
        }.getOrElse { error -> "Unable to load this document: ${error.reason}" }
    }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(document.title) },
        text = {
            LazyColumn(Modifier.fillMaxWidth().heightIn(max = 520.dp)) {
                item { Text(contents, style = MaterialTheme.typography.bodySmall) }
            }
        },
        confirmButton = { AccentButton(onClick = onDismiss) { Text("Close") } },
    )
}

@Composable
internal fun SettingToggle(label: String, checked: Boolean, onChecked: (Boolean) -> Unit) {
    Row(Modifier.fillMaxWidth().padding(vertical = 14.dp), verticalAlignment = Alignment.CenterVertically) {
        Text(label, Modifier.weight(1f))
        Switch(checked = checked, onCheckedChange = onChecked)
    }
}

/**
 * Flavour, accent and gradients — the same three the desktop client offers.
 *
 * Every colour is resolved by Rust, so a swatch here is the colour the app will
 * actually paint rather than an approximation of it, and the choice is stored in
 * the file both clients read.
 */
@Composable
private fun AppearancePicker(onNamesChanged: () -> Unit) {
    val scope = rememberCoroutineScope()
    var choice by remember { mutableStateOf<AppearanceRecord?>(null) }
    var swatches by remember { mutableStateOf<Map<AccentChoice, Color>>(emptyMap()) }

    suspend fun repaint(next: AppearanceRecord, store: Boolean) {
        runCatching {
            withContext(Dispatchers.IO) {
                val engine = NativeRuntime.engine()
                if (store) engine.setAppearance(next)
                val palette = engine.previewPalette(next)
                // Every accent as it would look in *this* flavour: a swatch row
                // that keeps Mocha's pastels while Latte is selected is a row
                // that lies about what the next tap does.
                val row = AccentChoice.entries.associateWith { accent ->
                    Color(engine.previewPalette(next.copy(accent = accent)).accent.toInt())
                }
                palette to row
            }
        }.onSuccess { (palette, row) ->
            choice = next
            swatches = row
            AppearanceState.apply(palette)
        }
    }

    LaunchedEffect(Unit) {
        runCatching { withContext(Dispatchers.IO) { NativeRuntime.engine().appearance() } }
            .onSuccess { repaint(it, store = false) }
    }

    val current = choice ?: return
    Text("Palette", style = MaterialTheme.typography.bodyMedium, modifier = Modifier.padding(top = 8.dp))
    LazyRow(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.padding(vertical = 8.dp)) {
        items(FlavorChoice.entries.toList(), key = { it.name }) { flavor ->
            val selected = flavor == current.flavor
            if (selected) {
                AccentButton(onClick = {}) { Text(flavor.label()) }
            } else {
                EdgedButton(onClick = {
                    scope.launch { repaint(current.copy(flavor = flavor), store = true) }
                }) { Text(flavor.label()) }
            }
        }
    }
    Text("Accent", style = MaterialTheme.typography.bodyMedium)
    LazyRow(horizontalArrangement = Arrangement.spacedBy(10.dp), modifier = Modifier.padding(vertical = 8.dp)) {
        items(AccentChoice.entries.toList(), key = { it.name }) { accent ->
            val swatch = swatches[accent] ?: MaterialTheme.colorScheme.surfaceVariant
            Box(
                Modifier
                    .size(36.dp)
                    .clip(CircleShape)
                    .background(swatch)
                    .border(
                        width = if (accent == current.accent) 3.dp else 1.dp,
                        color = if (accent == current.accent) {
                            MaterialTheme.colorScheme.onBackground
                        } else {
                            MaterialTheme.colorScheme.outline
                        },
                        shape = CircleShape,
                    )
                    .focusHighlight(CircleShape, grow = true)
                    .clickable {
                        scope.launch { repaint(current.copy(accent = accent), store = true) }
                    },
            )
        }
    }
    Text("Title names", style = MaterialTheme.typography.bodyMedium)
    LazyRow(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.padding(vertical = 8.dp)) {
        items(TitleNamesChoice.entries.toList(), key = { it.name }) { names ->
            if (names == current.names) {
                AccentButton(onClick = {}) { Text(names.label()) }
            } else {
                EdgedButton(onClick = {
                    scope.launch {
                        repaint(current.copy(names = names), store = true)
                        onNamesChanged()
                    }
                }) { Text(names.label()) }
            }
        }
    }
    Text(
        "What a matched title is called. Its other names still find it in search.",
        style = MaterialTheme.typography.bodySmall,
        modifier = Modifier.padding(bottom = 8.dp),
    )
    SettingToggle("Paint the accent as a gradient", current.gradients) { on ->
        scope.launch { repaint(current.copy(gradients = on), store = true) }
    }
    Text(
        "Off is the safer setting on a panel that bands: a slow ramp across a wide bar " +
            "shows every step it is drawn from, and flat is better than striped.",
        style = MaterialTheme.typography.bodySmall,
        modifier = Modifier.padding(bottom = 14.dp),
    )
}

/** What each name setting is called. The desktop client says the same. */
private fun TitleNamesChoice.label() = when (this) {
    TitleNamesChoice.LIBRARY -> "As in the share"
    TitleNamesChoice.ENGLISH -> "English"
    TitleNamesChoice.ROMAJI -> "Romaji"
}
