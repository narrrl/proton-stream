package io.narl.protonstream.playback

import androidx.compose.runtime.Composable
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.remember
import uniffi.pstr_android.EpisodeRecord

/**
 * The playlist the player is handed and where in it the playing episode is.
 *
 * Found by the episode's identity — its share and link — and never by the
 * position it had when it started: a reload that adds E2 to a library holding
 * E1 and E3 moves E3 from index 1 to index 2, and an index kept across that
 * reload would quietly switch the viewer to E2 and save their progress there.
 */
internal data class PlayingEpisode(
    val episodes: List<EpisodeRecord>,
    val index: Int,
    /** The episode has left the library and plays on its own; see [resolvePlaying]. */
    val gone: Boolean = false,
) {
    val episode: EpisodeRecord? get() = episodes.getOrNull(index)
}

/**
 * Where [media] is in [playlist].
 *
 * An episode that has left the library since it started keeps playing on its
 * own — [lastKnown], as a playlist of one, so there is no neighbour to step
 * to — rather than being replaced by whatever now sits where it was. With no
 * record of it either, as after the process was recreated, the playlist is
 * empty, which the player shows as nothing to play.
 */
internal fun resolvePlaying(playlist: List<EpisodeRecord>, media: String?, lastKnown: EpisodeRecord?): PlayingEpisode {
    if (media == null) return PlayingEpisode(emptyList(), 0)
    val found = playlist.indexOfFirst { mediaKey(it) == media }
    if (found >= 0) return PlayingEpisode(playlist, found)
    if (lastKnown != null && mediaKey(lastKnown) == media) return PlayingEpisode(listOf(lastKnown), 0, gone = true)
    return PlayingEpisode(emptyList(), 0)
}

/** The identity of the episode at [index] in [playlist], an index past either end taken as that end. */
internal fun mediaKeyAt(playlist: List<EpisodeRecord>, index: Int): String? =
    playlist.getOrNull(index.coerceIn(0, (playlist.size - 1).coerceAtLeast(0)))?.let(::mediaKey)

private class LastKnown {
    var episode: EpisodeRecord? = null
}

/** [resolvePlaying], remembering the last record it found for when the episode leaves the library. */
@Composable
internal fun rememberPlaying(playlist: List<EpisodeRecord>, media: String?): PlayingEpisode {
    val last = remember { LastKnown() }
    val playing = resolvePlaying(playlist, media, last.episode)
    SideEffect { last.episode = playing.episode }
    return playing
}
