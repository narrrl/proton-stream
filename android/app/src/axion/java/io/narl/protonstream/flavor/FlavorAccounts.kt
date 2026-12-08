package io.narl.protonstream.flavor

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Dns
import androidx.compose.material.icons.filled.Folder
import androidx.compose.material.icons.filled.Logout
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Card
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.DialogProperties
import androidx.compose.ui.window.SecureFlagPolicy
import io.narl.protonstream.native.NativeRuntime
import io.narl.protonstream.native.reason
import io.narl.protonstream.ui.AccountActions
import io.narl.protonstream.ui.AppViewModel
import io.narl.protonstream.ui.DriveBrowserDialog
import io.narl.protonstream.ui.PasswordField
import io.narl.protonstream.ui.SECURITY_KEY_NOTE
import io.narl.protonstream.ui.theme.AccentButton
import io.narl.protonstream.ui.theme.TonalButton
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.pstr_android.AxionAccountRecord
import uniffi.pstr_android.AxionServerRecord
import uniffi.pstr_android.SignInOutcome

/**
 * The Axion build's second account: one on a self-hosted Axion server, below
 * the Proton one and kept apart from it. Its folders, settings and watch
 * history sync through that server only. Axion is not Proton, and nothing
 * here says Proton: the server is called by the name it gives itself.
 */
@Composable
internal fun FlavorAccounts(model: AppViewModel) {
    val scope = rememberCoroutineScope()
    var account by remember { mutableStateOf<AxionAccountRecord?>(null) }
    var loaded by remember { mutableStateOf(false) }
    var signingIn by remember { mutableStateOf(false) }
    var browsing by remember { mutableStateOf(false) }
    val refresh: suspend () -> Unit = {
        account = runCatching { withContext(Dispatchers.IO) { NativeRuntime.engine().axionAccount() } }.getOrNull()
        loaded = true
    }
    LaunchedEffect(Unit) { refresh() }
    if (!loaded) return

    val signedIn = account
    val serverName = signedIn?.server?.name ?: "your server"
    Card(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp)) {
        if (signedIn != null) {
            var menu by remember { mutableStateOf(false) }
            ListItem(
                headlineContent = { Text(signedIn.username, fontWeight = FontWeight.SemiBold) },
                supportingContent = {
                    Text(
                        signedIn.server?.let { "${it.name} · ${it.host}" }
                            ?: "Library, settings and watch history sync through your server",
                    )
                },
                leadingContent = {
                    Icon(Icons.Default.Dns, contentDescription = null, tint = MaterialTheme.colorScheme.primary)
                },
                trailingContent = {
                    Box {
                        IconButton(onClick = { menu = true }) {
                            Icon(Icons.Default.MoreVert, contentDescription = "Server account actions")
                        }
                        DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                            DropdownMenuItem(
                                text = { Text("Sign out") },
                                leadingIcon = { Icon(Icons.Default.Logout, contentDescription = null) },
                                onClick = {
                                    menu = false
                                    scope.launch {
                                        runCatching { withContext(Dispatchers.IO) { NativeRuntime.engine().axionSignOut() } }
                                            .onFailure(model::reportError)
                                        refresh()
                                        model.accountsChanged()
                                    }
                                },
                            )
                        }
                    }
                },
                colors = ListItemDefaults.colors(containerColor = Color.Transparent),
            )
            TonalButton(
                onClick = { browsing = true },
                modifier = Modifier.padding(start = 16.dp, end = 16.dp, bottom = 16.dp),
            ) {
                Icon(Icons.Default.Folder, contentDescription = null)
                Text("Add from $serverName", Modifier.padding(start = 8.dp))
            }
        } else {
            Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text("Self-hosted server", style = MaterialTheme.typography.titleMedium)
                Text(
                    "Optional. An account on your own Axion server, kept apart from your Proton account: " +
                        "its folders, settings and watch history sync through that server only.",
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                TonalButton(onClick = { signingIn = true }) { Text("Sign in to a server") }
            }
        }
    }

    if (signingIn) {
        AxionSignInDialog(
            onDone = {
                signingIn = false
                scope.launch {
                    refresh()
                    model.accountsChanged()
                }
            },
            onDismiss = { signingIn = false },
        )
    }
    if (browsing) {
        DriveBrowserDialog(
            actions = AccountActions(
                signIn = { _, _, _ -> },
                submitSecondFactor = {},
                submitMailboxPassword = {},
                cancelSignIn = {},
                dismissVerification = {},
                signOut = {},
                syncNow = {},
                addFolder = { name, volumeId, linkId ->
                    scope.launch {
                        runCatching {
                            withContext(Dispatchers.IO) {
                                NativeRuntime.engine().axionAddFolder(name, volumeId, linkId)
                            }
                        }.onSuccess { share -> model.shareAdded(share.id) }
                            .onFailure(model::reportError)
                    }
                },
                onError = model::reportError,
            ),
            onDismiss = { browsing = false },
            title = serverName,
            listPlaces = { NativeRuntime.engine().axionDrivePlaces() },
            listFolder = { volumeId, linkId -> NativeRuntime.engine().axionDriveFolder(volumeId, linkId) },
        )
    }
}

/** Where a sign-in to a server stands. */
private enum class Step { ADDRESS, SECOND_FACTOR, MAILBOX_PASSWORD }

/**
 * Signing in to a self-hosted server: its address first, asked who it is
 * before any password is typed, then the same steps as any sign-in. There is
 * no CAPTCHA step: such a server's challenge is never sent to Proton's page.
 */
@Composable
private fun AxionSignInDialog(onDone: () -> Unit, onDismiss: () -> Unit) {
    val scope = rememberCoroutineScope()
    var address by remember { mutableStateOf("") }
    var server by remember { mutableStateOf<AxionServerRecord?>(null) }
    var username by remember { mutableStateOf("") }
    var password by remember { mutableStateOf("") }
    var code by remember { mutableStateOf("") }
    var mailbox by remember { mutableStateOf("") }
    var step by remember { mutableStateOf(Step.ADDRESS) }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }

    fun run(action: suspend () -> SignInOutcome) {
        busy = true
        error = null
        scope.launch {
            runCatching { withContext(Dispatchers.IO) { action() } }
                .onSuccess { outcome ->
                    when (outcome) {
                        is SignInOutcome.Done -> onDone()
                        SignInOutcome.SecondFactor -> step = Step.SECOND_FACTOR
                        SignInOutcome.MailboxPassword -> step = Step.MAILBOX_PASSWORD
                        is SignInOutcome.HumanVerification -> error =
                            "The server asked for a verification this app cannot show. Sign in on its web page once, then try again."
                    }
                }
                .onFailure { error = it.reason ?: "Sign-in failed" }
            busy = false
        }
    }

    val dismiss = {
        if (step != Step.ADDRESS) scope.launch { runCatching { NativeRuntime.engine().axionCancelSignIn() } }
        onDismiss()
    }
    AlertDialog(
        onDismissRequest = dismiss,
        properties = DialogProperties(securePolicy = SecureFlagPolicy.SecureOn),
        title = { Text(server?.let { "Sign in to ${it.name}" } ?: "Sign in to your server") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                when (step) {
                    Step.SECOND_FACTOR -> {
                        OutlinedTextField(
                            code,
                            { code = it },
                            label = { Text("Code from your authenticator app") },
                            singleLine = true,
                            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.NumberPassword),
                        )
                        Text(SECURITY_KEY_NOTE, style = MaterialTheme.typography.bodySmall)
                    }
                    Step.MAILBOX_PASSWORD -> {
                        Text(
                            "This account has a separate mailbox password. It unlocks your files.",
                            style = MaterialTheme.typography.bodySmall,
                        )
                        PasswordField(mailbox, { mailbox = it }, "Mailbox password")
                    }
                    Step.ADDRESS -> {
                        OutlinedTextField(
                            address,
                            {
                                address = it
                                server = null
                            },
                            label = { Text("Server address") },
                            placeholder = { Text("https://drive.example.org") },
                            singleLine = true,
                            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri),
                        )
                        val found = server
                        if (found != null) {
                            Text("${found.name} · ${found.host}", style = MaterialTheme.typography.bodySmall)
                            if (found.plaintext) {
                                Text(
                                    "Not encrypted in transit: your sign-in travels over plain http. " +
                                        "Your files stay end-to-end encrypted.",
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.error,
                                )
                            }
                            OutlinedTextField(
                                username,
                                { username = it },
                                label = { Text("Email or username") },
                                singleLine = true,
                                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Email),
                            )
                            PasswordField(password, { password = it }, "Password")
                        }
                    }
                }
                error?.let { Text(it, color = MaterialTheme.colorScheme.error) }
                if (busy) CircularProgressIndicator(Modifier.padding(top = 4.dp))
            }
        },
        confirmButton = {
            when {
                step == Step.SECOND_FACTOR -> AccentButton(
                    onClick = { run { NativeRuntime.engine().axionSubmitSecondFactor(code.trim()) } },
                    enabled = code.isNotBlank() && !busy,
                ) { Text("Continue") }
                step == Step.MAILBOX_PASSWORD -> AccentButton(
                    onClick = { run { NativeRuntime.engine().axionSubmitMailboxPassword(mailbox) } },
                    enabled = mailbox.isNotEmpty() && !busy,
                ) { Text("Unlock") }
                server == null -> AccentButton(
                    onClick = {
                        busy = true
                        error = null
                        scope.launch {
                            runCatching { withContext(Dispatchers.IO) { NativeRuntime.engine().axionProbe(address.trim()) } }
                                .onSuccess { server = it }
                                .onFailure { error = it.reason ?: "Not an Axion server" }
                            busy = false
                        }
                    },
                    enabled = address.isNotBlank() && !busy,
                ) { Text("Check") }
                else -> AccentButton(
                    onClick = { run { NativeRuntime.engine().axionSignIn(username.trim(), password) } },
                    enabled = username.isNotBlank() && password.isNotEmpty() && !busy,
                ) { Text("Sign in") }
            }
        },
        dismissButton = { TonalButton(onClick = dismiss) { Text("Cancel") } },
    )
}
