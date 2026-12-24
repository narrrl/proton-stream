package io.narl.protonstream.ui.tv

import io.narl.protonstream.ui.theme.InterDisplay
import io.narl.protonstream.ui.theme.Inter
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.TextStyle
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.remember
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.graphics.Shape
import androidx.tv.material3.Border
import androidx.compose.foundation.border
import androidx.compose.foundation.hoverable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsHoveredAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.tv.material3.ExperimentalTvMaterial3Api
import androidx.tv.material3.FilterChip
import androidx.tv.material3.FilterChipDefaults
import androidx.tv.material3.NavigationDrawerItemDefaults
import io.narl.protonstream.ui.theme.LocalBrand
import androidx.tv.material3.ColorScheme
import androidx.tv.material3.LocalContentColor
import androidx.tv.material3.MaterialTheme
import androidx.tv.material3.Typography
import androidx.tv.material3.darkColorScheme
import androidx.tv.material3.lightColorScheme
import androidx.compose.material3.ColorScheme as PhoneColorScheme
import androidx.compose.material3.MaterialTheme as PhoneTheme
import androidx.compose.material3.LocalContentColor as PhoneContentColor

/**
 * The television's theme: the app's own palette and accent, handed to
 * tv-material, whose cards, buttons and drawer read a colour scheme of their own.
 *
 * Goes inside `ProtonStreamTheme`, which it takes the colours from, so a palette
 * or accent picked in Settings repaints both. A focused card is outlined in the
 * accent (`border`), the cue tv-material draws for focus.
 */
@Composable
internal fun TvTheme(content: @Composable () -> Unit) {
    val phone = PhoneTheme.colorScheme
    val ring = LocalBrand.current.accentInk
    val scheme = remember(phone, ring) { tvColors(phone, ring) }
    // tv-material's own sizes, which are drawn for ten feet away, in Inter:
    // its default is the platform font, and the television would otherwise be
    // the one screen of the app, and of the suite, not set in it.
    val typography = remember { tvType() }
    // Text is black unless something says otherwise; a surface does, but a
    // page drawn straight on the background has none. Both libraries keep a
    // content colour of their own, and the settings and the activity banner
    // are the phone's Material, so each is set here.
    MaterialTheme(colorScheme = scheme, typography = typography) {
        CompositionLocalProvider(
            LocalContentColor provides scheme.onBackground,
            PhoneContentColor provides phone.onBackground,
            content = content,
        )
    }
}

private fun tvColors(c: PhoneColorScheme, ring: Color): ColorScheme = if (c.background.luminance() > 0.5f) {
    lightColorScheme(
        primary = c.primary,
        onPrimary = c.onPrimary,
        primaryContainer = c.primaryContainer,
        onPrimaryContainer = c.onPrimaryContainer,
        secondary = c.secondary,
        onSecondary = c.onSecondary,
        secondaryContainer = c.secondaryContainer,
        onSecondaryContainer = c.onSecondaryContainer,
        background = c.background,
        onBackground = c.onBackground,
        surface = c.surface,
        onSurface = c.onSurface,
        surfaceVariant = c.surfaceVariant,
        onSurfaceVariant = c.onSurfaceVariant,
        inverseSurface = c.inverseSurface,
        inverseOnSurface = c.inverseOnSurface,
        error = c.error,
        onError = c.onError,
        border = ring,
        borderVariant = c.outlineVariant,
        scrim = c.scrim,
    )
} else {
    darkColorScheme(
        primary = c.primary,
        onPrimary = c.onPrimary,
        primaryContainer = c.primaryContainer,
        onPrimaryContainer = c.onPrimaryContainer,
        secondary = c.secondary,
        onSecondary = c.onSecondary,
        secondaryContainer = c.secondaryContainer,
        onSecondaryContainer = c.onSecondaryContainer,
        background = c.background,
        onBackground = c.onBackground,
        surface = c.surface,
        onSurface = c.onSurface,
        surfaceVariant = c.surfaceVariant,
        onSurfaceVariant = c.onSurfaceVariant,
        inverseSurface = c.inverseSurface,
        inverseOnSurface = c.inverseOnSurface,
        error = c.error,
        onError = c.onError,
        border = ring,
        borderVariant = c.outlineVariant,
        scrim = c.scrim,
    )
}

private fun tvType(): Typography {
    val t = Typography()
    fun TextStyle.inter() = copy(fontFamily = Inter)
    return Typography(
        displayLarge = t.displayLarge.copy(fontFamily = InterDisplay, fontWeight = FontWeight.Bold),
        displayMedium = t.displayMedium.copy(fontFamily = InterDisplay, fontWeight = FontWeight.Bold),
        displaySmall = t.displaySmall.copy(fontFamily = InterDisplay, fontWeight = FontWeight.Bold),
        headlineLarge = t.headlineLarge.inter(),
        headlineMedium = t.headlineMedium.inter(),
        headlineSmall = t.headlineSmall.inter(),
        titleLarge = t.titleLarge.inter(),
        titleMedium = t.titleMedium.inter(),
        titleSmall = t.titleSmall.inter(),
        bodyLarge = t.bodyLarge.inter(),
        bodyMedium = t.bodyMedium.inter(),
        bodySmall = t.bodySmall.inter(),
        labelLarge = t.labelLarge.inter(),
        labelMedium = t.labelMedium.inter(),
        labelSmall = t.labelSmall.inter(),
    )
}

/** Leave a full ring of clear space at both ends and between neighbours. */
@Composable
internal fun TvFilterRow(
    modifier: Modifier = Modifier,
    state: LazyListState = rememberLazyListState(),
    content: LazyListScope.() -> Unit,
) {
    LazyRow(
        modifier = modifier,
        state = state,
        contentPadding = PaddingValues(horizontal = TV_SIDE, vertical = 12.dp),
        horizontalArrangement = Arrangement.spacedBy(16.dp),
        content = content,
    )
}

/** Pointer hover leaves the selected fill and the remote's focus untouched. */
@Composable
internal fun Modifier.tvHover(shape: Shape = CircleShape): Modifier {
    val source = remember { MutableInteractionSource() }
    val hovered = source.collectIsHoveredAsState().value
    return hoverable(source).then(
        if (hovered) Modifier.border(2.dp, MaterialTheme.colorScheme.onSurface, shape) else Modifier,
    )
}

/** Selection stays filled while focus travels independently around the controls. */
@OptIn(ExperimentalTvMaterial3Api::class)
@Composable
internal fun TvFilterChip(
    selected: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    label: @Composable () -> Unit,
) {
    val c = MaterialTheme.colorScheme
    val shape = RoundedCornerShape(8.dp)
    val ring = focusBorder(shape)
    FilterChip(
        modifier = modifier.tvHover(shape),
        shape = FilterChipDefaults.shape(shape = shape),
        selected = selected,
        onClick = onClick,
        colors = FilterChipDefaults.colors(
            containerColor = c.surface,
            contentColor = c.onSurface,
            selectedContainerColor = c.secondaryContainer,
            selectedContentColor = c.onSecondaryContainer,
            focusedContainerColor = c.surfaceVariant,
            focusedContentColor = c.onSurface,
            focusedSelectedContainerColor = c.secondaryContainer,
            focusedSelectedContentColor = c.onSecondaryContainer,
            pressedContainerColor = c.primary,
            pressedContentColor = c.onPrimary,
            pressedSelectedContainerColor = c.primary,
            pressedSelectedContentColor = c.onPrimary,
        ),
        border = FilterChipDefaults.border(
            border = Border.None,
            selectedBorder = Border.None,
            focusedBorder = ring,
            focusedSelectedBorder = ring,
        ),
        scale = FilterChipDefaults.scale(focusedScale = 1f, focusedSelectedScale = 1f),
    ) { label() }
}

@Composable
internal fun drawerColors() = with(MaterialTheme.colorScheme) {
    val c = this
    NavigationDrawerItemDefaults.colors(
        containerColor = c.surface,
        contentColor = c.onSurface,
        selectedContainerColor = c.secondaryContainer,
        selectedContentColor = c.onSecondaryContainer,
        focusedContainerColor = c.surfaceVariant,
        focusedContentColor = c.onSurface,
        focusedSelectedContainerColor = c.secondaryContainer,
        focusedSelectedContentColor = c.onSecondaryContainer,
        pressedContainerColor = c.primary,
        pressedContentColor = c.onPrimary,
        pressedSelectedContainerColor = c.primary,
        pressedSelectedContentColor = c.onPrimary,
        inactiveContentColor = c.onSurfaceVariant,
    )
}
