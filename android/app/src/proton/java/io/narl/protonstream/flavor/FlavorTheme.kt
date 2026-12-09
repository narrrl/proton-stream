package io.narl.protonstream.flavor

import io.narl.protonstream.ui.theme.ProtonFallback
import uniffi.pstr_android.FlavorChoice
import uniffi.pstr_android.PaletteRecord

/**
 * The palette before the first read: the one this build ships with. The Axion
 * build's own copy of this file answers with Axion's.
 */
internal val FlavorFallback: PaletteRecord = ProtonFallback

/**
 * What each palette family is called. The desktop client says the same. Here
 * rather than in `main`, because the Axion build's bindings have two more.
 */
internal fun FlavorChoice.label() = when (this) {
    FlavorChoice.PROTON -> "Proton"
    FlavorChoice.PROTON_LIGHT -> "Proton Light"
    FlavorChoice.LATTE -> "Catppuccin Latte"
    FlavorChoice.FRAPPE -> "Catppuccin Frappé"
    FlavorChoice.MACCHIATO -> "Catppuccin Macchiato"
    FlavorChoice.MOCHA -> "Catppuccin Mocha"
    FlavorChoice.PERSONA5 -> "Persona 5"
}
