package io.narl.protonstream.ui

import androidx.compose.ui.unit.em
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.PlaceholderVerticalAlign
import androidx.compose.ui.text.Placeholder
import androidx.compose.material.icons.filled.Star
import androidx.compose.foundation.text.appendInlineContent
import androidx.compose.foundation.text.InlineTextContent
import androidx.compose.ui.platform.LocalInputModeManager
import androidx.compose.ui.input.InputMode
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.AnnotatedString
import io.narl.protonstream.ui.theme.LocalBrand
import io.narl.protonstream.R
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.res.painterResource
import androidx.compose.foundation.Image
import android.net.ConnectivityManager
import androidx.compose.animation.AnimatedVisibilityScope
import androidx.compose.animation.ExperimentalSharedTransitionApi
import androidx.compose.animation.SharedTransitionScope
import androidx.compose.foundation.border
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.ui.draw.clip
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Check
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.ui.graphics.Color
import androidx.compose.material3.Icon
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarColors
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import io.narl.protonstream.download.DownloadCoordinator
import io.narl.protonstream.download.RetainedDownload
import io.narl.protonstream.settings.SettingsStore
import io.narl.protonstream.ui.theme.AccentButton
import io.narl.protonstream.ui.theme.TonalButton
import io.narl.protonstream.ui.theme.GLASS_ALPHA
import uniffi.pstr_android.EpisodeRecord

/**
 * A tab's page: its own name in an app bar, over whatever the page holds.
 *
 * One bar for the whole app said "proton-stream" on every page, which is a band
 * of height spent naming the app the viewer is already in. The bar draws under
 * the status bar itself, which is why the shell hands pages no top padding;
 * [content] gets the rest of [padding] (the navigation bar and the mini
 * transport) to apply as it scrolls.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun TabPage(
    title: String,
    padding: PaddingValues,
    navigationIcon: @Composable () -> Unit = {},
    actions: @Composable RowScope.() -> Unit = {},
    content: @Composable (PaddingValues) -> Unit,
) {
    // Pinned: the bar stays, and takes the container tint once the page has
    // scrolled under it, so the edge between the two is still visible.
    val scroll = TopAppBarDefaults.pinnedScrollBehavior()
    Column(Modifier.fillMaxSize().nestedScroll(scroll.nestedScrollConnection)) {
        TopAppBar(
            title = { Text(title) },
            navigationIcon = navigationIcon,
            actions = actions,
            colors = pageBarColors(),
            scrollBehavior = scroll,
        )
        Box(Modifier.weight(1f)) { content(padding) }
    }
}

/**
 * The page's own background until something scrolls under the bar, then the
 * container tint. A bar in `surface` from the start read as a band across the
 * top of a page drawn in `background`.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun pageBarColors(): TopAppBarColors = TopAppBarDefaults.topAppBarColors(
    containerColor = MaterialTheme.colorScheme.background,
    scrolledContainerColor = MaterialTheme.colorScheme.surfaceContainer,
)

/**
 * The shared-element scopes the library-to-title switch runs in, or null where
 * there is none — the two-pane layout, a screenshot, a preview. Locals rather
 * than parameters, because the poster that animates is three calls deep in the
 * grid and nothing between needs to know.
 */
@OptIn(ExperimentalSharedTransitionApi::class)
internal val LocalSharedTransition = staticCompositionLocalOf<SharedTransitionScope?> { null }
internal val LocalPaneVisibility = staticCompositionLocalOf<AnimatedVisibilityScope?> { null }

/**
 * A title's art as one element across the switch: the poster tapped in the
 * grid grows into the backdrop of the page it opens, and shrinks back on the
 * way out, so the page is visibly *that* title's rather than a new screen.
 */
@OptIn(ExperimentalSharedTransitionApi::class)
@Composable
internal fun Modifier.sharedArt(key: String): Modifier {
    val transition = LocalSharedTransition.current ?: return this
    val visibility = LocalPaneVisibility.current ?: return this
    return with(transition) {
        this@sharedArt.sharedBounds(rememberSharedContentState("art/$key"), visibility)
    }
}

/**
 * The app's mark, drawn from the same master as the launcher icon
 * (`images/logo.svg`, through `scripts/render-branding.py`).
 */
@Composable
internal fun BrandMark(size: Dp, modifier: Modifier = Modifier, alpha: Float = 1f) {
    Image(
        painterResource(R.drawable.ic_stream_mark),
        contentDescription = null,
        modifier = modifier.size(size),
        alpha = alpha,
    )
}

/** Stands for the rating star in a line of facts; [copperStar] draws it. */
internal const val STAR = '\u2605'

/**
 * A line of facts with its rating star in the suite's copper: the one warm
 * mark on a title, as on the desktop.
 *
 * Shown with [starIcon] as the text's inline content, an icon in place of the
 * character, which some televisions and phones draw as an emoji.
 */
internal fun copperStar(text: String): AnnotatedString = buildAnnotatedString {
    text.split(STAR).forEachIndexed { index, part ->
        if (index > 0) appendInlineContent(STAR_ID, STAR.toString())
        append(part)
    }
}

/** The star of [copperStar], as `Text`'s `inlineContent`. */
@Composable
internal fun starIcon(): Map<String, InlineTextContent> {
    val copper = LocalBrand.current.highlight
    return remember(copper) {
        mapOf(
            STAR_ID to InlineTextContent(Placeholder(1.1.em, 1.1.em, PlaceholderVerticalAlign.TextCenter)) {
                Icon(Icons.Default.Star, contentDescription = null, tint = copper, modifier = Modifier.fillMaxSize())
            },
        )
    }
}

private const val STAR_ID = "star"

/** A choice in a list of them, with a check before the one that is set. */
@Composable
internal fun ChoiceText(text: String, chosen: Boolean) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        if (chosen) {
            Icon(Icons.Default.Check, contentDescription = "Selected", modifier = Modifier.padding(end = 8.dp).size(18.dp))
        }
        Text(text, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

/** A page title with the mark before it: the Library's, which is the home page. */
@Composable
internal fun BrandTitle(title: String) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        BrandMark(32.dp)
        Text(title, modifier = Modifier.padding(start = 12.dp))
    }
}

@Composable
internal fun EmptyState(
    title: String,
    body: String,
    action: Pair<String, () -> Unit>? = null,
    /** Give [action] the focus, for a remote: it is the one thing to do here. */
    focusAction: Boolean = false,
) {
    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
        Column(Modifier.padding(horizontal = 32.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            // Faint: the page is empty, not broken, and it is still this app's.
            BrandMark(56.dp, Modifier.padding(bottom = 16.dp), alpha = 0.4f)
            Text(title, style = MaterialTheme.typography.titleMedium, textAlign = TextAlign.Center)
            Text(
                body,
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                textAlign = TextAlign.Center,
                modifier = Modifier.padding(top = 4.dp),
            )
            action?.let { (label, onClick) ->
                val first = remember { FocusRequester() }
                AccentButton(
                    onClick = onClick,
                    modifier = Modifier.padding(top = 16.dp).focusRequester(first),
                ) { Text(label) }
                // Once the D-pad is what is in use: under touch, nothing holds
                // the focus, and a remote's first press is what brings it in.
                val keys = LocalInputModeManager.current.inputMode == InputMode.Keyboard
                if (focusAction && keys) LaunchedEffect(Unit) { runCatching { first.requestFocus() } }
            }
        }
    }
}

/**
 * Where Play on a title lands: what Continue watching offers
 * ([TitleRecord.continueIndex]), else the most recently played part-watched
 * episode, else the first unwatched one, else the first — the desktop's
 * `next_up`.
 */
internal fun nextUpIndex(playlist: List<EpisodeRecord>, continueIndex: UInt? = null): Int =
    continueIndex?.toInt()?.takeIf { it in playlist.indices }
        ?: playlist.withIndex().filter { it.value.resumeAt != null }.maxByOrNull { it.value.lastPlayed }?.index
        ?: playlist.indexOfFirst { !it.watched }.takeIf { it >= 0 }
        ?: 0

/** `24 min`, `2 h 4 min`, `2 h`: a provider's running time in minutes. */
internal fun formatRuntime(minutes: UInt): String {
    val hours = minutes / 60u
    val rest = minutes % 60u
    return when {
        hours == 0u -> "$rest min"
        rest == 0u -> "$hours h"
        else -> "$hours h $rest min"
    }
}

internal fun formatBytes(bytes: ULong): String {
    val value = bytes.toDouble()
    return when {
        value >= 1024 * 1024 * 1024 -> "%.1f GiB".format(value / (1024 * 1024 * 1024))
        value >= 1024 * 1024 -> "%.1f MiB".format(value / (1024 * 1024))
        value >= 1024 -> "%.1f KiB".format(value / 1024)
        else -> "$bytes bytes"
    }
}

/**
 * Download episodes, asking first when it is more than one: a season or a
 * show is tens of gigabytes, and one tap should not fill a phone. The
 * question says how many and how big. Call it in composition; it draws the
 * dialog where it is called and returns what starts the download.
 */
@Composable
internal fun rememberDownload(): (List<EpisodeRecord>, String) -> Unit {
    val context = LocalContext.current
    var asking by remember { mutableStateOf<Pair<List<EpisodeRecord>, String>?>(null) }
    asking?.let { (episodes, what) ->
        val bytes = episodes.sumOf { it.size ?: 0uL }
        AlertDialog(
            onDismissRequest = { asking = null },
            title = { Text("Download ${episodes.size} episodes of $what?") },
            text = {
                Text(
                    "They are kept on this device for watching without a connection" +
                        (if (bytes > 0uL) " — about ${formatBytes(bytes)}" else "") +
                        ". Delete them from Downloads.",
                )
            },
            confirmButton = {
                AccentButton(onClick = {
                    asking = null
                    DownloadCoordinator.enqueue(context, episodes)
                }) { Text("Download") }
            },
            dismissButton = { TonalButton(onClick = { asking = null }) { Text("Cancel") } },
        )
    }
    return remember(context) {
        { episodes, what ->
            val wanted = episodes.filterNot(EpisodeRecord::offline)
            if (wanted.size > 1) asking = wanted to what else DownloadCoordinator.enqueue(context, wanted)
        }
    }
}

/**
 * One line under a download that has not finished: "Running · 120.0 MiB of
 * 1.2 GiB · 2.4 MiB/s", or "Queued" while it waits for a slot — or, given a
 * [waitingFor], what it is really waiting on.
 */
internal fun downloadStatusLine(download: RetainedDownload, waitingFor: String? = null): String = listOfNotNull(
    waitingFor?.takeIf { download.status == RetainedDownload.STATUS_QUEUED }
        ?: download.status.replaceFirstChar { it.uppercase() },
    download.total.takeIf { it > 0L && download.downloaded > 0L }?.let {
        "${formatBytes(download.downloaded.toULong())} of ${formatBytes(it.toULong())}"
    },
    download.bytesPerSecond
        .takeIf { it > 0L && download.status == RetainedDownload.STATUS_RUNNING }
        ?.let { "${formatBytes(it.toULong())}/s" },
).joinToString(" · ")

/**
 * Why a queued download is not running, when it is not merely a free slot:
 * WorkManager holds a Wi-Fi-only download back on mobile data without a word,
 * and "Queued" for an hour on the bus reads as stuck. Re-read whenever [key]
 * changes — the download's own updates are the clock.
 */
@Composable
internal fun rememberQueueReason(key: Any?): String? {
    val context = LocalContext.current
    return remember(key) {
        val network = context.getSystemService(ConnectivityManager::class.java)
        when {
            network?.activeNetwork == null -> "Waiting for a connection"
            SettingsStore(context).wifiOnly && network.isActiveNetworkMetered -> "Waiting for Wi-Fi"
            else -> null
        }
    }
}

/**
 * The episode's own name: the provider's, else the one the filename gave it.
 * `null` rather than the filename, which is a release group's tag and the
 * episode's numbering again.
 */
internal fun EpisodeRecord.shownName(): String? = providerName ?: detail.takeIf { it != name && it.isNotBlank() }

/**
 * What an episode row is headed with: "1. Mother and Children".
 *
 * The provider's name for the episode, else the name the filename gave it,
 * else "Episode 1". The bare filename only when none of those exist — a column
 * of `[Group] Show - S01E01.mkv` is forty rows that differ in two characters.
 */
internal fun EpisodeRecord.heading(position: Int): String {
    val named = shownName()
    val number = number?.toInt()
    return when {
        named != null && number != null -> "$number. $named"
        named != null -> named
        number != null -> "Episode $number"
        else -> name.substringBeforeLast('.').ifBlank { "Episode ${position + 1}" }
    }
}

/**
 * Something the title is filed under — a genre — as a small rounded label.
 * The desktop's `widgets::chip`.
 */
@Composable
internal fun GenreChip(text: String, onClick: (() -> Unit)? = null) {
    Text(
        text,
        style = MaterialTheme.typography.labelMedium,
        color = MaterialTheme.colorScheme.onSurface,
        modifier = Modifier
            .then(if (onClick != null) Modifier.focusHighlight(RoundedCornerShape(12.dp)) else Modifier)
            .clip(RoundedCornerShape(12.dp))
            .background(MaterialTheme.colorScheme.surfaceVariant)
            .then(if (onClick != null) Modifier.clickable(onClickLabel = "Browse $text", onClick = onClick) else Modifier)
            .padding(horizontal = 10.dp, vertical = 4.dp),
    )
}

/**
 * Where a title stands — "Airing · episode 8 Sat 1 Nov", "Finished" — as a
 * [GenreChip] with a dot in front: the accent while more is coming, muted once
 * it is all out. The desktop's `widgets::status_chip`.
 */
@Composable
internal fun StatusChip(text: String, live: Boolean, modifier: Modifier = Modifier) {
    val scheme = MaterialTheme.colorScheme
    Row(
        modifier
            .background(scheme.surfaceVariant, RoundedCornerShape(12.dp))
            .padding(horizontal = 10.dp, vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(
            Modifier
                .size(6.dp)
                .background(if (live) scheme.primary else scheme.onSurfaceVariant, CircleShape),
        )
        Spacer(Modifier.width(6.dp))
        Text(text, style = MaterialTheme.typography.labelMedium, color = scheme.onSurface)
    }
}

/**
 * A fact about the files rather than the title — 4K, HDR, Dual audio — as a
 * small outlined mark, the way a box prints them. Quieter than a [GenreChip].
 * The desktop's `widgets::spec_badge`.
 */
@Composable
internal fun SpecBadge(text: String) {
    val ink = MaterialTheme.colorScheme.onSurfaceVariant
    Text(
        text,
        style = MaterialTheme.typography.labelSmall,
        fontWeight = androidx.compose.ui.text.font.FontWeight.SemiBold,
        color = ink,
        modifier = Modifier
            .border(1.dp, ink.copy(alpha = 0.7f), MaterialTheme.shapes.extraSmall)
            .padding(horizontal = 5.dp, vertical = 1.dp),
    )
}

/**
 * My List's button: a plus to put the title on it, a tick once it is, which
 * takes it off again. [compact] is the icon alone, for the banner's row, where
 * a third labelled button does not fit a phone.
 */
@Composable
internal fun ListButton(
    onList: Boolean,
    onSet: (Boolean) -> Unit,
    compact: Boolean = false,
    glass: Color? = null,
) {
    val icon = if (onList) Icons.Default.Check else Icons.Default.Add
    val label = if (onList) "Remove from My List" else "Add to My List"
    if (compact) {
        // Round, beside pills: a rounded square read as a different kind of
        // control from the two buttons it sits with.
        FilledTonalIconButton(
            onClick = { onSet(!onList) },
            shape = CircleShape,
            colors = if (glass != null) {
                IconButtonDefaults.filledTonalIconButtonColors(
                    containerColor = glass.copy(alpha = GLASS_ALPHA),
                    contentColor = glass,
                )
            } else {
                IconButtonDefaults.filledTonalIconButtonColors()
            },
        ) {
            Icon(icon, contentDescription = label)
        }
    } else {
        TonalButton(
            onClick = { onSet(!onList) },
            modifier = Modifier.semantics { contentDescription = label },
            glass = glass,
        ) {
            Icon(icon, contentDescription = null)
            Spacer(Modifier.width(6.dp))
            Text("My List")
        }
    }
}
