package io.narl.protonstream.ui

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Download
import androidx.compose.material.icons.filled.DownloadDone
import androidx.compose.material.icons.filled.ErrorOutline
import androidx.compose.material.icons.filled.Pause
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import io.narl.protonstream.download.RetainedDownload
import io.narl.protonstream.ui.theme.AccentButton
import io.narl.protonstream.ui.theme.TonalButton

/**
 * Where an episode's download stands: the one answer the title page's row
 * and the Downloads page both draw, so a download reads the same in each.
 */
internal enum class OfflineState { None, Queued, Running, Paused, Failed, Available }

internal fun offlineState(offline: Boolean, download: RetainedDownload?): OfflineState = when {
    offline -> OfflineState.Available
    download == null -> OfflineState.None
    else -> when (download.status) {
        RetainedDownload.STATUS_QUEUED -> OfflineState.Queued
        RetainedDownload.STATUS_RUNNING -> OfflineState.Running
        RetainedDownload.STATUS_PAUSED -> OfflineState.Paused
        RetainedDownload.STATUS_FAILED -> OfflineState.Failed
        // Cancelled is a download taken back: as if never asked for.
        else -> OfflineState.None
    }
}

/** Why a download stopped, in words, for a failed one. */
internal fun failureReason(download: RetainedDownload): String =
    download.error?.takeIf { it.isNotBlank() } ?: "The download stopped before it finished."

/**
 * An episode's download control, one slot wide whatever its state: start it,
 * a ring of its progress with pause while it runs or waits, resume once
 * paused, a warning that explains the failure and retries, and a tick once
 * the episode is saved.
 */
@Composable
internal fun DownloadSlot(
    state: OfflineState,
    download: RetainedDownload?,
    onDownload: () -> Unit,
    onPause: (RetainedDownload) -> Unit,
    onResume: (RetainedDownload) -> Unit,
    modifier: Modifier = Modifier,
) {
    var explaining by remember { mutableStateOf(false) }
    Box(modifier.size(48.dp), contentAlignment = Alignment.Center) {
        when (state) {
            OfflineState.Available -> Icon(
                Icons.Default.DownloadDone,
                contentDescription = "Saved offline",
                tint = MaterialTheme.colorScheme.tertiary,
            )
            OfflineState.Queued, OfflineState.Running -> {
                val total = download?.total ?: 0L
                if (state == OfflineState.Running && total > 0L) {
                    CircularProgressIndicator(
                        progress = { (download!!.downloaded.toFloat() / total).coerceIn(0f, 1f) },
                        modifier = Modifier.size(36.dp),
                        color = MaterialTheme.colorScheme.tertiary,
                        strokeWidth = 2.dp,
                    )
                } else {
                    CircularProgressIndicator(
                        modifier = Modifier.size(36.dp),
                        color = MaterialTheme.colorScheme.tertiary,
                        strokeWidth = 2.dp,
                    )
                }
                IconButton(onClick = { download?.let(onPause) }) {
                    Icon(
                        Icons.Default.Pause,
                        contentDescription = if (state == OfflineState.Queued) "Queued. Pause download" else "Pause download",
                    )
                }
            }
            OfflineState.Paused -> IconButton(onClick = { download?.let(onResume) }) {
                Icon(Icons.Default.Download, contentDescription = "Paused. Resume download")
            }
            OfflineState.Failed -> IconButton(onClick = { explaining = true }) {
                Icon(
                    Icons.Default.ErrorOutline,
                    contentDescription = "Download failed. Show why",
                    tint = MaterialTheme.colorScheme.error,
                )
            }
            OfflineState.None -> IconButton(onClick = onDownload) {
                Icon(Icons.Default.Download, contentDescription = "Download")
            }
        }
    }
    if (explaining && download != null) {
        AlertDialog(
            onDismissRequest = { explaining = false },
            title = { Text("Download failed") },
            text = { Text(failureReason(download)) },
            confirmButton = {
                AccentButton(onClick = {
                    explaining = false
                    onResume(download)
                }) { Text("Retry") }
            },
            dismissButton = { TonalButton(onClick = { explaining = false }) { Text("Not now") } },
        )
    }
}
