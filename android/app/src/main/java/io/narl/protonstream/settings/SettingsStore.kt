package io.narl.protonstream.settings

import android.content.Context
import androidx.core.content.edit
import io.narl.protonstream.ui.isTelevision

/**
 * The settings that are Android's alone.
 *
 * Playback preferences — volume, languages, autoplay, auto-skip — deliberately
 * do *not* live here: they are `pstr_core::prefs`, reached over the bridge, so
 * there is one definition of them rather than one per front end.
 */
class SettingsStore(context: Context) {
    private val preferences = context.getSharedPreferences(NAME, Context.MODE_PRIVATE)
    private val television = isTelevision(context.resources.configuration)

    var wifiOnly: Boolean
        get() = preferences.getBoolean(KEY_WIFI_ONLY, true)
        set(value) { preferences.edit().putBoolean(KEY_WIFI_ONLY, value).apply() }

    /**
     * Whether playback goes on with the app in the background. Never on a
     * television: leaving the app there with the Home key means watching
     * something else, and an episode that keeps playing under it is in the way.
     */
    var backgroundAudio: Boolean
        get() = !television && preferences.getBoolean(KEY_BACKGROUND_AUDIO, true)
        set(value) { preferences.edit().putBoolean(KEY_BACKGROUND_AUDIO, value).apply() }

    /**
     * How mpv decodes video. Another choice than [VideoDecoder.Auto] is the
     * way out for a device whose MediaCodec decoder shows green or torn
     * frames. Read at each load, so a change applies from the next file.
     *
     * Before the choice there was an on/off switch for hardware decoding: off
     * still reads as [VideoDecoder.Software].
     */
    var videoDecoder: VideoDecoder
        get() = preferences.getString(KEY_VIDEO_DECODER, null)?.let(VideoDecoder::parse)
            ?: if (preferences.getBoolean(KEY_HARDWARE_DECODING, true)) VideoDecoder.Auto else VideoDecoder.Software
        set(value) { preferences.edit().putString(KEY_VIDEO_DECODER, value.name).remove(KEY_HARDWARE_DECODING).apply() }

    /**
     * Whether pictures and details are read out of the videos themselves for
     * what no provider described. Only ever on an unmetered connection.
     */
    var readFiles: Boolean
        get() = preferences.getBoolean(KEY_READ_FILES, true)
        set(value) { preferences.edit { putBoolean(KEY_READ_FILES, value) } }

    /** The streaming cache's budget, in GiB. See [CACHE_BUDGET_CHOICES]. */
    var cacheBudgetGib: Int
        get() = preferences.getInt(KEY_CACHE_BUDGET_GIB, DEFAULT_CACHE_BUDGET_GIB)
        set(value) { preferences.edit().putInt(KEY_CACHE_BUDGET_GIB, value).apply() }

    /** How the library was last sorted, as a `LibrarySort` name; null for the default. */
    var librarySort: String?
        get() = preferences.getString(KEY_LIBRARY_SORT, null)
        set(value) { preferences.edit { putString(KEY_LIBRARY_SORT, value) } }

    /** The library's offer of posters and synopses was turned down. */
    var metadataOfferDismissed: Boolean
        get() = preferences.getBoolean(KEY_METADATA_OFFER_DISMISSED, false)
        set(value) { preferences.edit { putBoolean(KEY_METADATA_OFFER_DISMISSED, value) } }

    /** Which titles the library last showed, as a `LibraryFilter` name; null for all. */
    var libraryFilter: String?
        get() = preferences.getString(KEY_LIBRARY_FILTER, null)
        set(value) { preferences.edit { putString(KEY_LIBRARY_FILTER, value) } }

    /** Whether the library folds each franchise into one tile. */
    var libraryGrouped: Boolean
        get() = preferences.getBoolean(KEY_LIBRARY_GROUPED, true)
        set(value) { preferences.edit { putBoolean(KEY_LIBRARY_GROUPED, value) } }

    /** Whether a background crawl may say that a show gained episodes. */
    var newEpisodeNotifications: Boolean
        get() = preferences.getBoolean(KEY_NEW_EPISODE_NOTIFICATIONS, true)
        set(value) { preferences.edit { putBoolean(KEY_NEW_EPISODE_NOTIFICATIONS, value) } }

    /**
     * Whether a television's home screen shows Continue watching in its Watch
     * Next row. The launcher sees the shows and episodes that row lists.
     */
    var watchNext: Boolean
        get() = preferences.getBoolean(KEY_WATCH_NEXT, true)
        set(value) { preferences.edit { putBoolean(KEY_WATCH_NEXT, value) } }

    companion object {
        /** The desktop's range, in the steps a phone's storage is bought in. */
        val CACHE_BUDGET_CHOICES = listOf(1, 2, 4, 8, 16)

        /** `DiskCacheConfig::DEFAULT_BUDGET_BYTES`, so an unset choice changes nothing. */
        const val DEFAULT_CACHE_BUDGET_GIB = 4

        fun gibToBytes(gib: Int): ULong = gib.toULong() * 1024uL * 1024uL * 1024uL

        /** Load the file into memory, so no later read waits on the disk. */
        fun preload(context: Context) {
            context.getSharedPreferences(NAME, Context.MODE_PRIVATE).all
        }

        private const val NAME = "proton_stream_settings"
        private const val KEY_WIFI_ONLY = "wifi_only"
        private const val KEY_BACKGROUND_AUDIO = "background_audio"
        private const val KEY_WATCH_NEXT = "watch_next"
        private const val KEY_HARDWARE_DECODING = "hardware_decoding"
        private const val KEY_VIDEO_DECODER = "video_decoder"
        private const val KEY_CACHE_BUDGET_GIB = "cache_budget_gib"
        private const val KEY_READ_FILES = "read_files"
        private const val KEY_LIBRARY_SORT = "library_sort"
        private const val KEY_LIBRARY_GROUPED = "library_grouped"
        private const val KEY_LIBRARY_FILTER = "library_filter"
        private const val KEY_NEW_EPISODE_NOTIFICATIONS = "new_episode_notifications"
        private const val KEY_METADATA_OFFER_DISMISSED = "metadata_offer_dismissed"
    }
}
