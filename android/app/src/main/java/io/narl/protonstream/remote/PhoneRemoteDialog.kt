package io.narl.protonstream.remote

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.compose.ui.window.SecureFlagPolicy
import io.narl.protonstream.ui.QrCode
import io.narl.protonstream.ui.theme.AccentButton
import io.narl.protonstream.ui.theme.CORNER_SHEET
import io.narl.protonstream.ui.theme.TonalButton
import uniffi.pstr_android.PhoneRemote

/**
 * The phone remote's code, and the way to turn it off.
 *
 * The remote stays on when this closes: it is the TV's to keep, until it is
 * turned off here or the app ends. [remote] is null while it starts, and
 * [failure] says why it could not.
 */
@Composable
fun PhoneRemoteDialog(
    remote: PhoneRemote?,
    failure: String?,
    onTurnOff: () -> Unit,
    onDismiss: () -> Unit,
) {
    val qr = remember(remote) { remote?.let { runCatching { it.qr() }.getOrNull() } }
    val url = remember(remote) { remote?.url() }
    val first = remember { FocusRequester() }
    Dialog(
        onDismissRequest = onDismiss,
        properties = DialogProperties(
            // The code is a key to this TV for as long as the remote is on.
            securePolicy = SecureFlagPolicy.SecureOn,
            usePlatformDefaultWidth = false,
        ),
    ) {
        Surface(
            shape = RoundedCornerShape(CORNER_SHEET.dp),
            color = MaterialTheme.colorScheme.surfaceContainerHigh,
            modifier = Modifier.padding(24.dp).widthIn(max = 760.dp),
        ) {
            Row(
                Modifier.padding(28.dp),
                horizontalArrangement = Arrangement.spacedBy(28.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Box(Modifier.size(220.dp), contentAlignment = Alignment.Center) {
                    if (qr != null && url != null) {
                        QrCode(qr, url, Modifier.size(220.dp))
                    } else if (failure == null) {
                        CircularProgressIndicator()
                    }
                }
                Column(Modifier.width(420.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    Text("Use your phone as a remote", style = MaterialTheme.typography.headlineSmall)
                    when {
                        failure != null -> Text(failure, color = MaterialTheme.colorScheme.error)
                        url == null -> Text("Starting…")
                        else -> {
                            Text(
                                "Point your phone's camera at the code. Any phone on this network works, " +
                                    "iPhone too, with nothing to install.",
                            )
                            Text(
                                "Type searches on the phone's keyboard, drag through an episode, and pick " +
                                    "audio and subtitles there.",
                            )
                            Text(
                                "Or open $url in a browser. The remote stays on until you turn it off " +
                                    "or close the app; turning it off shuts every phone out.",
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                    Row(horizontalArrangement = Arrangement.spacedBy(12.dp), modifier = Modifier.padding(top = 8.dp)) {
                        AccentButton(onClick = onDismiss, modifier = Modifier.focusRequester(first)) { Text("Done") }
                        if (remote != null) TonalButton(onClick = onTurnOff) { Text("Turn off") }
                    }
                }
            }
        }
    }
    // A D-pad needs somewhere to start.
    LaunchedEffect(Unit) { runCatching { first.requestFocus() } }
}
