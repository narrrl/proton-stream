package io.narl.protonstream.ui

import io.narl.protonstream.ui.theme.LocalBrand
import kotlinx.coroutines.launch
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.window.DialogProperties
import androidx.compose.ui.window.SecureFlagPolicy
import androidx.compose.ui.unit.dp
import io.narl.protonstream.ui.theme.AccentButton
import uniffi.pstr_android.ShareHandoff
import io.narl.protonstream.ui.theme.DangerButton
import io.narl.protonstream.ui.theme.TonalButton
import androidx.compose.material.icons.filled.Edit
import uniffi.pstr_android.AccountState
import uniffi.pstr_android.ShareRecord
import uniffi.pstr_android.InviteRecord
import uniffi.pstr_android.InvitedShareRecord
import io.narl.protonstream.isInviteLink
import androidx.compose.material.icons.filled.Share
import androidx.compose.foundation.layout.Box
import androidx.compose.material3.ExtendedFloatingActionButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.Key
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.FolderShared
import androidx.compose.material.icons.filled.Visibility
import androidx.compose.material.icons.filled.VisibilityOff
import androidx.compose.ui.graphics.Color

@Composable
internal fun SharesScreen(
    shares: List<ShareRecord>,
    /** Resolves to why the link was refused, or null once it is added. */
    onAdd: suspend (String, String, String?) -> String?,
    onRepair: (String, String, String?) -> Unit,
    onRefresh: (String) -> Unit,
    onRemove: (String) -> Unit,
    incomingLink: String?,
    onIncomingLinkTaken: () -> Unit,
    padding: PaddingValues,
    account: AccountUiState = AccountUiState(),
    accountActions: AccountActions? = null,
    onRename: (String, String) -> Unit = { _, _ -> },
    /**
     * Where typing a link is a chore — a TV — Add share first offers to take
     * it from a phone (`PhoneHandoffDialog`). Null on a phone.
     */
    startHandoff: (suspend () -> Result<ShareHandoff>)? = null,
    /** The shares a `pstr://` invite adds; see [IncomingInviteDialog]. */
    decodeInvite: suspend (String) -> Result<List<InvitedShareRecord>> = { Result.failure(UnsupportedOperationException()) },
    /** Add a confirmed invite's shares; resolves to why any were refused. */
    onAddInvited: suspend (List<InvitedShareRecord>) -> String? = { null },
    /** The invite for these shares, or for every share when empty. */
    inviteLink: (suspend (List<String>) -> Result<InviteRecord>)? = null,
    /** Accounts a build adds below the Proton one; none in the Proton build. */
    moreAccounts: @Composable () -> Unit = {},
) {
    var showAdd by remember { mutableStateOf(false) }
    var typing by remember { mutableStateOf(false) }
    // A TV, where a link comes from a phone: with nothing added yet, that is
    // the page's first action, large and with the focus, rather than the
    // corner button a remote has to find.
    val fromPhone = startHandoff != null && shares.isEmpty()
    var renaming by remember { mutableStateOf<ShareRecord?>(null) }
    var signingIn by remember { mutableStateOf(false) }
    var browsing by remember { mutableStateOf(false) }
    var repairing by remember { mutableStateOf<ShareRecord?>(null) }
    var removing by remember { mutableStateOf<ShareRecord?>(null) }
    var inviting by remember { mutableStateOf<List<String>?>(null) }
    TabPage("Shares", padding) { body ->
        Box(Modifier.fillMaxSize().padding(body)) {
            if (shares.isEmpty() && account.state == null) {
                if (fromPhone) {
                    EmptyState(
                        "No shares yet",
                        "Add a Proton Drive public link to build your library. Your phone can send it here.",
                        action = "Add a share from your phone" to { showAdd = true },
                        focusAction = true,
                    )
                } else {
                    EmptyState("No shares yet", "Add a Proton Drive public link to build your library.")
                }
            } else {
                LazyColumn(contentPadding = PaddingValues(top = 8.dp, bottom = 96.dp)) {
                    if (accountActions != null) {
                        item(key = "account") {
                            AccountCard(
                                account,
                                accountActions,
                                onSignIn = { signingIn = true },
                                onBrowse = { browsing = true },
                            )
                        }
                        item(key = "more-accounts") { moreAccounts() }
                    }
                    if (shares.isEmpty()) {
                        item(key = "empty") {
                            Text(
                                "No shares yet. Add a public link, or a folder of your Drive once signed in.",
                                style = MaterialTheme.typography.bodyMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                modifier = Modifier.padding(16.dp),
                            )
                            if (fromPhone) {
                                AccentButton(
                                    onClick = { showAdd = true },
                                    modifier = Modifier.padding(horizontal = 16.dp),
                                ) { Text("Add a share from your phone") }
                            }
                        }
                    }
                    items(shares, key = { it.id }) { share ->
                        ShareRow(
                            share = share,
                            onRefresh = { onRefresh(share.id) },
                            onRepair = { repairing = share },
                            onRemove = { removing = share },
                            onRename = { renaming = share },
                            onInvite = if (inviteLink != null && !share.fromAccount) {
                                { inviting = listOf(share.id) }
                            } else {
                                null
                            },
                        )
                    }
                    // Two or more links make a library worth handing on whole.
                    if (inviteLink != null && shares.count { !it.fromAccount } > 1) {
                        item(key = "invite-all") {
                            TonalButton(
                                onClick = { inviting = emptyList() },
                                modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
                            ) {
                                Icon(Icons.Default.Share, contentDescription = null)
                                Text("Share the whole library", Modifier.padding(start = 8.dp))
                            }
                        }
                    }
                }
            }
            // Where a thumb is, and the one thing this page is for. The share
            // sheet and a tapped link land in the same form.
            ExtendedFloatingActionButton(
                onClick = { showAdd = true },
                icon = { Icon(Icons.Default.Add, contentDescription = null) },
                text = { Text("Add share") },
                containerColor = MaterialTheme.colorScheme.primary,
                contentColor = MaterialTheme.colorScheme.onPrimary,
                modifier = Modifier.align(Alignment.BottomEnd).padding(16.dp),
            )
        }
    }
    // An empty incoming link is a request for the form, not a link.
    val adding = showAdd || incomingLink != null
    val closeAdding = { showAdd = false; typing = false; onIncomingLinkTaken() }
    if (adding && startHandoff != null && incomingLink.isNullOrEmpty() && !typing) {
        PhoneHandoffDialog(
            start = startHandoff,
            onAdd = onAdd,
            onTypeInstead = { typing = true },
            onDismiss = closeAdding,
        )
    } else if (adding && incomingLink != null && isInviteLink(incomingLink)) {
        IncomingInviteDialog(
            link = incomingLink,
            decode = decodeInvite,
            onAdd = onAddInvited,
            onDismiss = closeAdding,
        )
    } else if (adding) {
        AddShareDialog(
            initialUrl = incomingLink.orEmpty(),
            onDismiss = closeAdding,
            onAdd = onAdd,
        )
    }
    if (accountActions != null && (signingIn || account.state == AccountState.SecondFactor ||
            account.state == AccountState.MailboxPassword)
    ) {
        SignInDialog(account, accountActions, onDismiss = { signingIn = false })
    }
    if (accountActions != null && browsing) {
        DriveBrowserDialog(accountActions, onDismiss = { browsing = false })
    }
    if (inviteLink != null) {
        inviting?.let { ids ->
            OutgoingInviteDialog(ids, inviteLink, onDismiss = { inviting = null })
        }
    }
    repairing?.let { share ->
        RepairShareDialog(
            share = share,
            onDismiss = { repairing = null },
            onRepair = { url, password -> onRepair(share.id, url, password) },
        )
    }
    renaming?.let { share ->
        var name by remember(share.id) { mutableStateOf(share.name) }
        AlertDialog(
            onDismissRequest = { renaming = null },
            title = { Text("Rename ${share.name}") },
            text = { RemoteTextField(name, { name = it }, label = { Text("Name") }, singleLine = true) },
            confirmButton = {
                AccentButton(enabled = name.isNotBlank(), onClick = {
                    renaming = null
                    onRename(share.id, name.trim())
                }) { Text("Save") }
            },
            dismissButton = { TonalButton(onClick = { renaming = null }) { Text("Cancel") } },
        )
    }
    removing?.let { share ->
        // Asked, because it cannot be undone: the link's secret and its
        // offline files go. Watch positions stay (`Catalog::remove_share`).
        AlertDialog(
            onDismissRequest = { removing = null },
            title = { Text("Remove ${share.name}?") },
            text = {
                Text(
                    "Its titles leave the library and its offline episodes are deleted. " +
                        "Watch progress is kept, so adding the link again picks up where you left off.",
                )
            },
            confirmButton = {
                DangerButton(onClick = { removing = null; onRemove(share.id) }) { Text("Remove") }
            },
            dismissButton = { TonalButton(onClick = { removing = null }) { Text("Cancel") } },
        )
    }
}

/**
 * One share: its name, how it is unlocked, and its actions behind a menu.
 *
 * Three differently styled controls beside the name squeezed it into a column
 * a word wide; one icon leaves the row its width.
 */
/** "120 files · crawled 2 h ago", or that it has not been yet. */
internal fun crawlLine(share: ShareRecord, now: Long = System.currentTimeMillis() / 1_000): String {
    val at = share.crawledAt ?: return "Not crawled yet"
    val files = share.crawlFiles?.toLong()?.let { if (it == 1L) "1 file" else "$it files" }
    return listOfNotNull(files, "crawled ${ago(at, now)}").joinToString(" · ")
}

/** "just now", "5 min ago", "3 h ago", "2 days ago" — the desktop's `ui::ago`. */
internal fun ago(at: Long, now: Long): String {
    val seconds = (now - at).coerceAtLeast(0)
    return when {
        seconds < 60 -> "just now"
        seconds < 3_600 -> "${seconds / 60} min ago"
        seconds < 86_400 -> "${seconds / 3_600} h ago"
        seconds < 172_800 -> "1 day ago"
        else -> "${seconds / 86_400} days ago"
    }
}

@Composable
private fun ShareRow(
    share: ShareRecord,
    onRefresh: () -> Unit,
    onRepair: () -> Unit,
    onRemove: () -> Unit,
    onRename: () -> Unit = {},
    onInvite: (() -> Unit)? = null,
) {
    var menu by remember { mutableStateOf(false) }
    ListItem(
        headlineContent = { Text(share.name, fontWeight = FontWeight.SemiBold) },
        supportingContent = {
            Column {
                Text(
                    when {
                        share.fromAccount -> "Folder of your Drive"
                        share.hasCustomPassword -> "Link and custom password"
                        else -> "Public link"
                    },
                )
                Text(crawlLine(share), style = MaterialTheme.typography.bodySmall)
                // Until a crawl succeeds: a link revoked upstream otherwise
                // just stops growing.
                share.crawlError?.let {
                    Text(
                        "Last crawl failed: $it",
                        color = MaterialTheme.colorScheme.error,
                        style = MaterialTheme.typography.bodySmall,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        },
        leadingContent = {
            Icon(
                Icons.Default.FolderShared,
                contentDescription = null,
                tint = LocalBrand.current.accentInk,
            )
        },
        trailingContent = {
            Box {
                IconButton(onClick = { menu = true }) {
                    Icon(Icons.Default.MoreVert, contentDescription = "Actions for ${share.name}")
                }
                DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                    // One share, not the library: a link that has just had files
                    // added should not cost a walk of every other one.
                    DropdownMenuItem(
                        text = { Text("Refresh") },
                        leadingIcon = { Icon(Icons.Default.Refresh, contentDescription = null) },
                        onClick = { menu = false; onRefresh() },
                    )
                    onInvite?.let { invite ->
                        DropdownMenuItem(
                            text = { Text("Invite…") },
                            leadingIcon = { Icon(Icons.Default.Share, contentDescription = null) },
                            onClick = { menu = false; invite() },
                        )
                    }
                    DropdownMenuItem(
                        text = { Text("Rename") },
                        leadingIcon = { Icon(Icons.Default.Edit, contentDescription = null) },
                        onClick = { menu = false; onRename() },
                    )
                    // Not a remove: a share whose secret has become unreadable
                    // cannot be removed either, since removal deletes a secret
                    // the store can no longer touch.
                    if (!share.fromAccount) {
                        DropdownMenuItem(
                            text = { Text("Re-enter link") },
                            leadingIcon = { Icon(Icons.Default.Key, contentDescription = null) },
                            onClick = { menu = false; onRepair() },
                        )
                    }
                    DropdownMenuItem(
                        text = { Text("Remove") },
                        leadingIcon = { Icon(Icons.Default.Delete, contentDescription = null) },
                        onClick = { menu = false; onRemove() },
                    )
                }
            }
        },
        colors = ListItemDefaults.colors(containerColor = Color.Transparent),
    )
}

/**
 * Re-enter the link for a share the app can no longer decrypt its secret for.
 *
 * It has to be the *same* link — a different token is a different share, and
 * repointing this one at it would leave every catalog row and every offline file
 * describing something that is not there. Rust enforces that; this only says so.
 */
@Composable
private fun RepairShareDialog(
    share: ShareRecord,
    onDismiss: () -> Unit,
    onRepair: (String, String?) -> Unit,
) {
    var url by remember { mutableStateOf("") }
    var password by remember { mutableStateOf("") }
    AlertDialog(
        onDismissRequest = onDismiss,
        properties = DialogProperties(securePolicy = SecureFlagPolicy.SecureOn),
        title = { Text("Re-enter link for ${share.name}") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(
                    "The stored credentials for this share cannot be read — usually after a " +
                        "screen-lock change or a device restore. Entering the same link again " +
                        "restores access without losing the library or anything downloaded.",
                    style = MaterialTheme.typography.bodySmall,
                )
                RemoteTextField(
                    url,
                    { url = it },
                    label = { Text("Public share URL") },
                    singleLine = true,
                    visualTransformation = PasswordVisualTransformation(),
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
                )
                RemoteTextField(
                    password,
                    { password = it },
                    label = { Text("Custom password (optional)") },
                    singleLine = true,
                    visualTransformation = PasswordVisualTransformation(),
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
                )
            }
        },
        confirmButton = {
            AccentButton(
                onClick = { onRepair(url.trim(), password); onDismiss() },
                enabled = url.isNotBlank(),
            ) { Text("Restore") }
        },
        dismissButton = { TonalButton(onClick = onDismiss) { Text("Cancel") } },
    )
}

/**
 * Add a link. The form stays up while the link is opened, and with the reason
 * under it when the link is refused, so fixing a typo is a retry rather than
 * starting over.
 */
@Composable
private fun AddShareDialog(
    initialUrl: String,
    onDismiss: () -> Unit,
    onAdd: suspend (String, String, String?) -> String?,
) {
    var name by remember { mutableStateOf("") }
    var url by remember(initialUrl) { mutableStateOf(initialUrl) }
    var showLink by remember { mutableStateOf(false) }
    var password by remember { mutableStateOf("") }
    var adding by remember { mutableStateOf(false) }
    var refusal by remember { mutableStateOf<String?>(null) }
    val scope = rememberCoroutineScope()
    AlertDialog(
        onDismissRequest = { if (!adding) onDismiss() },
        properties = DialogProperties(securePolicy = SecureFlagPolicy.SecureOn),
        title = { Text("Add Proton Drive share") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                RemoteTextField(
                    url,
                    { url = it },
                    label = { Text("Share link") },
                    singleLine = true,
                    // The URL fragment is a secret. Password input disables
                    // IME learning/suggestions while normal long-press paste
                    // remains available; the eye shows what was pasted.
                    visualTransformation = if (showLink) VisualTransformation.None else PasswordVisualTransformation(),
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
                    trailingIcon = {
                        IconButton(onClick = { showLink = !showLink }) {
                            Icon(
                                if (showLink) Icons.Default.VisibilityOff else Icons.Default.Visibility,
                                contentDescription = if (showLink) "Hide link" else "Show link",
                            )
                        }
                    },
                )
                RemoteTextField(
                    name,
                    { name = it },
                    label = { Text("Name (optional)") },
                    supportingText = { Text("Defaults to the shared folder's name") },
                    singleLine = true,
                )
                RemoteTextField(
                    password,
                    { password = it },
                    label = { Text("Custom password (optional)") },
                    singleLine = true,
                    visualTransformation = PasswordVisualTransformation(),
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
                )
                if (adding) {
                    Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
                        CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
                        Text("Opening the link…")
                    }
                } else {
                    refusal?.let { Text(it, color = MaterialTheme.colorScheme.error) }
                }
            }
        },
        confirmButton = {
            AccentButton(
                onClick = {
                    adding = true
                    refusal = null
                    scope.launch {
                        refusal = onAdd(name.trim(), url.trim(), password)
                        adding = false
                        if (refusal == null) onDismiss()
                    }
                },
                enabled = url.isNotBlank() && !adding,
            ) { Text(if (adding) "Adding…" else "Add") }
        },
        dismissButton = { TonalButton(onClick = onDismiss, enabled = !adding) { Text("Cancel") } },
    )
}
