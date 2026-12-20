package io.narl.protonstream.flavor

import uniffi.pstr_android.FlavorChoice
import uniffi.pstr_android.PaletteRecord

/**
 * The palette before the first read: Axion's, the Axion build's default, so
 * Axion Stream never opens in Proton's colours. The values are
 * `pstr_core::appearance::Palette::AXION`, through `palette_record`.
 */
internal val FlavorFallback = PaletteRecord(
    background = 0xFF100E10u,
    surface = 0xFF191719u,
    sunken = 0xFF0C0B0Cu,
    card = 0xFF242124u,
    cardHover = 0xFF383337u,
    border = 0xFF383337u,
    text = 0xFFF6F2F5u,
    muted = 0xFFBFB5BCu,
    accent = 0xFFFF5CAAu,
    accentAlt = 0xFFFF5CAAu,
    accentDim = 0xFF9A3666u,
    accentInk = 0xFFFF88BBu,
    onAccent = 0xFF0C0B0Cu,
    danger = 0xFFFF8CA4u,
    elevated = 0xFF464045u,
    dangerDim = 0xFF914E5Cu,
    highlight = 0xFFC9CCD3u,
    light = false,
)

/** What each palette family is called. The desktop client says the same. */
internal fun FlavorChoice.label() = when (this) {
    FlavorChoice.AXION -> "Axion"
    FlavorChoice.AXION_LIGHT -> "Axion Light"
    FlavorChoice.PROTON -> "Proton"
    FlavorChoice.PROTON_LIGHT -> "Proton Light"
    FlavorChoice.LATTE -> "Catppuccin Latte"
    FlavorChoice.FRAPPE -> "Catppuccin Frappé"
    FlavorChoice.MACCHIATO -> "Catppuccin Macchiato"
    FlavorChoice.MOCHA -> "Catppuccin Mocha"
}
