package io.narl.protonstream.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import io.narl.protonstream.native.NativeRuntime
import io.narl.protonstream.ui.theme.AccentButton
import io.narl.protonstream.ui.theme.EdgedButton
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.pstr_android.SubtitleStyleRecord

/**
 * How subtitles look: the style the desktop client shares, in the choices a
 * remote can make. Every row is a set of buttons rather than a slider or a
 * text field, so moving down the page never opens a keyboard or grabs Left
 * and Right. Applies from the next file played.
 */
@Composable
internal fun SubtitleStylePicker() {
    val scope = rememberCoroutineScope()
    var style by remember { mutableStateOf<SubtitleStyleRecord?>(null) }

    LaunchedEffect(Unit) {
        runCatching { withContext(Dispatchers.IO) { NativeRuntime.engine().subtitleStyle() } }
            .onSuccess { style = it }
    }

    fun store(next: SubtitleStyleRecord) {
        style = next
        scope.launch {
            runCatching { withContext(Dispatchers.IO) { NativeRuntime.engine().setSubtitleStyle(next) } }
        }
    }

    val current = style ?: return
    Choices("Size", SIZES, current.scale, { "${(it * 100).toInt()} %" }) { store(current.copy(scale = it)) }
    Choices("Colour", COLOURS.map { it.second }, current.colour, { value ->
        COLOURS.first { it.second == value }.first
    }) { store(current.copy(colour = it)) }
    Choices("Background", listOf(false, true), current.boxed, { if (it) "Box" else "Outline" }) {
        store(current.copy(boxed = it))
    }
    Text(
        "A box holds up on snow, sky and white walls; an outline hides less of the picture.",
        style = MaterialTheme.typography.bodySmall,
        modifier = Modifier.padding(bottom = 8.dp),
    )
    Choices("Height", POSITIONS.map { it.second }, current.position, { value ->
        POSITIONS.first { it.second == value }.first
    }) { store(current.copy(position = it)) }
    SettingToggle("Bold", current.bold) { store(current.copy(bold = it)) }
    SettingToggle("Restyle styled (ASS) subtitles too", current.restyleStyled) {
        store(current.copy(restyleStyled = it))
    }
    Text(
        "Off keeps the look a styled track was typeset in, signs and karaoke included.",
        style = MaterialTheme.typography.bodySmall,
        modifier = Modifier.padding(bottom = 8.dp),
    )
}

/** One row of mutually exclusive buttons; the chosen one is filled. */
@Composable
private fun <T> Choices(title: String, values: List<T>, chosen: T, label: (T) -> String, onChoose: (T) -> Unit) {
    // A stored value no button holds still shows: as its own, chosen, button.
    val all = if (chosen in values) values else values + chosen
    Text(title, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.padding(top = 8.dp))
    LazyRow(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.padding(vertical = 8.dp)) {
        items(all) { value ->
            if (value == chosen) {
                AccentButton(onClick = {}) { Text(label(value)) }
            } else {
                EdgedButton(onClick = { onChoose(value) }) { Text(label(value)) }
            }
        }
    }
}

private val SIZES = listOf(0.75, 1.0, 1.25, 1.5, 2.0)

private val COLOURS = listOf(
    "White" to 0xFFFFFFFFu,
    "Yellow" to 0xFFE14DFFu,
    "Cyan" to 0x7FE8F5FFu,
    "Grey" to 0xD0D0D0FFu,
)

private val POSITIONS = listOf(
    "Bottom" to 100.0,
    "Raised" to 92.0,
    "Higher" to 85.0,
)
