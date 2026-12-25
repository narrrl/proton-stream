package io.narl.protonstream.ui.tv

import io.narl.protonstream.ui.caption
import io.narl.protonstream.ui.theme.horizontalScrim
import io.narl.protonstream.ui.theme.verticalScrim
import io.narl.protonstream.ui.theme.CORNER_SHEET
import io.narl.protonstream.ui.theme.CORNER_TIGHT
import io.narl.protonstream.ui.theme.CORNER
import io.narl.protonstream.ui.theme.LocalBrand
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.zIndex
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.basicMarquee
import androidx.compose.foundation.gestures.BringIntoViewSpec
import androidx.compose.foundation.gestures.LocalBringIntoViewSpec
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.focusRestorer
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.tv.material3.Border
import androidx.tv.material3.Card
import androidx.tv.material3.CardDefaults
import androidx.tv.material3.Icon
import androidx.tv.material3.ListItem
import androidx.tv.material3.MaterialTheme
import androidx.tv.material3.Surface
import androidx.tv.material3.SurfaceDefaults
import androidx.tv.material3.Text
import io.narl.protonstream.ui.Backdrop
import io.narl.protonstream.ui.RemoteArtwork
import io.narl.protonstream.ui.onMenuKey
import io.narl.protonstream.ui.LocalFocusSection
import io.narl.protonstream.ui.returnsFocus
import io.narl.protonstream.ui.theme.AccentProgress
import io.narl.protonstream.ui.thumbnailSource
import io.narl.protonstream.ui.tryFocus
import uniffi.pstr_android.EpisodeRecord
import uniffi.pstr_android.TitleRecord

/**
 * Android TV's overscan-safe margins: five percent of a 960×540 dp screen.
 * A set may cut off its edges, so nothing that matters is drawn outside them.
 */
internal val TV_SIDE = 48.dp
internal val TV_TOP = 27.dp

/** Six to seven posters to a row on a 960 dp screen, a row being one glance. */
internal val POSTER_WIDTH = 124.dp

/**
 * What a poster is decoded for: its height, a half again its width, and the
 * room it grows into when focused. Decoded for its width, a 2:3 poster was
 * drawn half again larger than its pixels before the focus grew it further.
 */
private val POSTER_ART_EDGE = POSTER_WIDTH * 1.6f

/** Continue watching: a frame of the episode, wide enough to read across a room. */
internal val WIDE_WIDTH = 248.dp

/** The suite's card corners, given to tv-material's cards and to the outline that follows them. */
private val CARD_SHAPE = RoundedCornerShape(CORNER.dp)

/** How much a focused card grows: noticeable, without hiding its neighbours. */
private const val FOCUSED_SCALE = 1.05f

/**
 * The outline a focused card wears: the accent, solid, standing off the card,
 * as on the phone's D-pad focus and the desktop's keyboard focus. One focus
 * language across the suite; a gradient border read as decoration, not as
 * "this one".
 */
@Composable
internal fun focusBorder(shape: Shape = CARD_SHAPE) = Border(
    border = BorderStroke(3.dp, MaterialTheme.colorScheme.border),
    inset = (-3).dp,
    shape = shape,
)

/**
 * Grow a focused card and ring it, the ring scaled with the card.
 *
 * tv-material draws a card's own focus border at the card's resting size, so
 * the artwork, scaled up, stood past its outline. Here one layer scales both:
 * the ring sits a few points outside the artwork whatever the scale.
 */
@Composable
private fun Modifier.cardFocus(focused: Boolean): Modifier {
    val scale by animateFloatAsState(if (focused) FOCUSED_SCALE else 1f, label = "card focus")
    val ring = MaterialTheme.colorScheme.border
    return this
        .zIndex(if (focused) 1f else 0f)
        .graphicsLayer {
            scaleX = scale
            scaleY = scale
        }
        .drawWithContent {
            drawContent()
            if (focused) {
                val width = RING_WIDTH.toPx()
                val out = RING_GAP.toPx() + width / 2
                drawRoundRect(
                    color = ring,
                    topLeft = Offset(-out, -out),
                    size = Size(size.width + 2 * out, size.height + 2 * out),
                    cornerRadius = CornerRadius(CORNER.dp.toPx() + out),
                    style = Stroke(width),
                )
            }
        }
}

private val RING_WIDTH = 3.dp
private val RING_GAP = 2.dp

/**
 * One title as a poster, its name under it.
 *
 * [onFocus] tells the page which title is in front, which the backdrop follows.
 * Menu, or holding OK, opens [onMenu]: what a long press opens on a phone.
 */
@Composable
internal fun PosterCard(
    title: TitleRecord,
    onClick: () -> Unit,
    onMenu: () -> Unit,
    modifier: Modifier = Modifier,
    onFocus: (TitleRecord) -> Unit = {},
    badge: String? = null,
) {
    var focused by remember { mutableStateOf(false) }
    Column(modifier.width(POSTER_WIDTH)) {
        Card(
            onClick = onClick,
            onLongClick = onMenu,
            modifier = Modifier
                .fillMaxWidth()
                .aspectRatio(2f / 3f)
                .cardFocus(focused)
                .returnsFocus(title.key)
                .onMenuKey(onMenu)
                .onFocusChanged {
                    focused = it.isFocused
                    if (it.isFocused) onFocus(title)
                },
            shape = CardDefaults.shape(CARD_SHAPE),
            scale = CardDefaults.scale(focusedScale = 1f),
            border = CardDefaults.border(focusedBorder = Border.None),
        ) {
            Box(Modifier.fillMaxSize()) {
                RemoteArtwork(
                    title.posterUrl,
                    title.displayName,
                    Modifier.fillMaxSize().clearAndSetSemantics {},
                    fallback = title.thumbnailSource,
                    maxEdge = POSTER_ART_EDGE,
                )
                badge?.let { Badge(it, Modifier.align(Alignment.TopStart).padding(6.dp)) }
            }
        }
        // The name in full once the card has the focus, running across if it
        // is wider than the card, with what tells it from a title of a
        // similar name — its year and size — on a line of its own. Keep the caption visible before focus, too.
        Text(
            title.displayName,
            style = MaterialTheme.typography.labelLarge,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier
                .padding(top = 12.dp)
                .then(if (focused) Modifier.basicMarquee(initialDelayMillis = MARQUEE_DELAY_MS) else Modifier),
        )
        Text(
            title.caption(),
            style = MaterialTheme.typography.labelMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

/** How long a focused card's name waits before it runs across. */
private const val MARQUEE_DELAY_MS = 600

/**
 * A wide card: a frame of the episode, how far through it is, and its name.
 * Continue watching, where what is shown is an episode rather than a show.
 */
@Composable
internal fun EpisodeCard(
    title: TitleRecord,
    episode: EpisodeRecord,
    caption: String,
    onClick: () -> Unit,
    onMenu: () -> Unit,
    modifier: Modifier = Modifier,
    onFocus: (TitleRecord) -> Unit = {},
) {
    var focused by remember { mutableStateOf(false) }
    Column(modifier.width(WIDE_WIDTH)) {
        Card(
            onClick = onClick,
            onLongClick = onMenu,
            modifier = Modifier
                .fillMaxWidth()
                .aspectRatio(16f / 9f)
                .cardFocus(focused)
                .returnsFocus(title.key)
                .onMenuKey(onMenu)
                .onFocusChanged {
                    focused = it.isFocused
                    if (it.isFocused) onFocus(title)
                },
            shape = CardDefaults.shape(CARD_SHAPE),
            scale = CardDefaults.scale(focusedScale = 1f),
            border = CardDefaults.border(focusedBorder = Border.None),
        ) {
            Box(Modifier.fillMaxSize()) {
                RemoteArtwork(
                    episode.stillUrl ?: title.backdropUrl,
                    title.displayName,
                    Modifier.fillMaxSize().clearAndSetSemantics {},
                    fallback = episode.thumbnailSource,
                    maxEdge = WIDE_WIDTH,
                )
                episode.progress?.let { progress ->
                    AccentProgress(
                        progress = { progress.toFloat() },
                        modifier = Modifier.align(Alignment.BottomCenter).padding(horizontal = 8.dp, vertical = 8.dp),
                    )
                }
            }
        }
        Text(
            title.displayName,
            style = MaterialTheme.typography.labelLarge,
            fontWeight = FontWeight.SemiBold,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.padding(top = 12.dp).then(if (focused) Modifier.basicMarquee(initialDelayMillis = MARQUEE_DELAY_MS) else Modifier),
        )
        Text(
            caption,
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

/** A short label in a card's corner: "New", "Ep 8 · in 2 d". */
@Composable
private fun Badge(text: String, modifier: Modifier = Modifier) {
    Text(
        text,
        style = MaterialTheme.typography.labelSmall,
        // News wears the suite's copper, as on the phone.
        color = LocalBrand.current.onHighlight,
        maxLines = 1,
        modifier = modifier
            .background(LocalBrand.current.highlight, RoundedCornerShape(CORNER_TIGHT.dp))
            .padding(horizontal = 6.dp, vertical = 2.dp),
    )
}

/**
 * A heading and a row of cards under it.
 *
 * Coming back into the row, from above or below, lands on the card that last
 * had the focus rather than the first: the row remembers where it was, as a
 * television's own launcher does. [state] is kept by the caller so the row is
 * still scrolled where it was after a title page has been open over it. Coming
 * into it for the first time lands on [enter] where it is given.
 */
@OptIn(ExperimentalComposeUiApi::class)
@Composable
internal fun CardRow(
    heading: String,
    modifier: Modifier = Modifier,
    state: LazyListState = rememberLazyListState(),
    enter: FocusRequester = FocusRequester.Default,
    content: LazyListScope.() -> Unit,
) {
    Column(modifier) {
        Text(
            heading,
            style = MaterialTheme.typography.titleMedium,
            modifier = Modifier.padding(start = TV_SIDE, bottom = 4.dp),
        )
        // The row's cards give the focus back by their heading as well as
        // their title: see `returnsFocus`.
        CompositionLocalProvider(LocalFocusSection provides heading) {
            ScrollsTo(TV_SIDE) {
                LazyRow(
                    state = state,
                    modifier = Modifier.focusRestorer(enter),
                    // Room around the cards for one to grow into when it is focused.
                    contentPadding = PaddingValues(horizontal = TV_SIDE, vertical = 12.dp),
                    horizontalArrangement = Arrangement.spacedBy(20.dp),
                    content = content,
                )
            }
        }
    }
}

/**
 * Lists in [content] scroll what the focus moves to [lead] from their start, the
 * way a television's launcher lines its rows up: down the page, the focused row
 * sits under the top with its heading showing; along a row, the focused card
 * stays at the left margin.
 *
 * Compose's own choice on a television (`PivotBringIntoViewSpec`) puts it a third
 * of the way in instead, which on a page of rows leaves half of the row above
 * cut off between the top and the one focused.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
internal fun ScrollsTo(lead: Dp, content: @Composable () -> Unit) {
    val px = with(LocalDensity.current) { lead.toPx() }
    val spec = remember(px) {
        object : BringIntoViewSpec {
            override fun calculateScrollDistance(offset: Float, size: Float, containerSize: Float): Float = offset - px
        }
    }
    CompositionLocalProvider(LocalBringIntoViewSpec provides spec, content = content)
}

/**
 * Lists in [content] scroll only as far as it takes to show what the focus moved
 * to, and [margin] past it, so a poster's name under it and a glimpse of the next
 * row come into view too. For a page whose top must stay put while its first
 * control has the focus, as a title's page keeps its name over Play, and for a
 * grid, where lining every row up at the top would hide the one just left.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
internal fun ScrollsJustEnough(margin: Dp = SCROLL_MARGIN, content: @Composable () -> Unit) {
    val px = with(LocalDensity.current) { margin.toPx() }
    val spec = remember(px) { JustEnough(px) }
    CompositionLocalProvider(LocalBringIntoViewSpec provides spec, content = content)
}

@OptIn(ExperimentalFoundationApi::class)
private class JustEnough(private val margin: Float) : BringIntoViewSpec {
    override fun calculateScrollDistance(offset: Float, size: Float, containerSize: Float): Float {
        val start = offset - margin
        val end = offset + size + margin
        return when {
            start >= 0 && end <= containerSize -> 0f
            // Taller than the page with its margins, or above it: its top.
            end - start > containerSize || start < 0 -> start
            else -> end - containerSize
        }
    }
}

private val SCROLL_MARGIN = 72.dp

/** How far under the top of a page the focused row sits: room for its heading. */
internal val ROW_LEAD = 44.dp

/**
 * A title's backdrop behind a page, fading into the page's background to the
 * left, where the text is, and towards the bottom, where the rows are.
 */
@Composable
internal fun BoxScope.PageBackdrop(title: TitleRecord?, height: Float = 0.8f) {
    val background = MaterialTheme.colorScheme.background
    Box(
        Modifier
            .align(Alignment.TopEnd)
            .fillMaxWidth(0.78f)
            .fillMaxHeight(height),
    ) {
        title?.let { Backdrop(it, Modifier.fillMaxSize()) }
        Box(Modifier.fillMaxSize().background(horizontalScrim(background, from = 0.32f, to = 0.89f)))
        Box(Modifier.fillMaxSize().background(verticalScrim(background, from = 0.25f, to = 0.78f)))
    }
}

/** One entry of a [TvMenu]. */
internal class MenuEntry(val icon: ImageVector, val label: String, val onClick: () -> Unit)

/**
 * What a long press opens on a phone, as a list a remote can move through: the
 * first entry is focused when it opens, Back closes it.
 */
@Composable
internal fun TvMenu(heading: String, detail: String?, entries: List<MenuEntry>, onDismiss: () -> Unit) {
    Dialog(onDismissRequest = onDismiss) {
        Surface(
            shape = RoundedCornerShape(CORNER_SHEET.dp),
            colors = SurfaceDefaults.colors(containerColor = MaterialTheme.colorScheme.surfaceVariant),
            modifier = Modifier.width(MENU_WIDTH),
        ) {
            Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text(heading, style = MaterialTheme.typography.titleLarge, maxLines = 2, overflow = TextOverflow.Ellipsis)
                detail?.let {
                    Text(
                        it,
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.padding(bottom = 8.dp),
                    )
                }
                val first = remember { FocusRequester() }
                entries.forEachIndexed { index, entry ->
                    ListItem(
                        selected = false,
                        onClick = {
                            onDismiss()
                            entry.onClick()
                        },
                        headlineContent = { Text(entry.label) },
                        leadingContent = { Icon(entry.icon, contentDescription = null) },
                        modifier = if (index == 0) Modifier.focusRequester(first) else Modifier,
                    )
                }
                LaunchedEffect(Unit) { first.tryFocus() }
            }
        }
    }
}

private val MENU_WIDTH = 420.dp
