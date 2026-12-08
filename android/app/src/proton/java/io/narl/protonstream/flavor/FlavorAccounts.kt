package io.narl.protonstream.flavor

import androidx.compose.runtime.Composable
import io.narl.protonstream.ui.AppViewModel

/**
 * Accounts this build adds below the Proton one on the shares page. The
 * Proton build adds none; the Axion build's own copy of this file adds the
 * self-hosted server's account.
 */
@Suppress("UNUSED_PARAMETER")
@Composable
internal fun FlavorAccounts(model: AppViewModel) = Unit
