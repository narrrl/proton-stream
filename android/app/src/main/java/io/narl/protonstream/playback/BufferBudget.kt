package io.narl.protonstream.playback

import android.app.ActivityManager
import android.content.Context

private const val MIB = 1024L * 1024
private const val GIB = 1024L * MIB

/**
 * How many bytes mpv's demuxer may read ahead on this device.
 *
 * The player aims for 30 seconds of buffer. At 4K and 40 Mbps that is about
 * 150 MB, and a fixed 48 MiB held only 10 seconds of it, so one slow fetch
 * showed as a stall. A phone with RAM to spare gets the full 30 seconds; a
 * small or low-RAM phone keeps the old 48 MiB.
 */
internal fun demuxerBudgetBytes(totalMemory: Long, lowRam: Boolean): Long = when {
    lowRam -> 48 * MIB
    // Below the nominal 6 and 4 GB: the kernel and firmware keep part of it,
    // so a 6 GB phone reports about 5.5 GiB.
    totalMemory >= 5 * GIB -> 192 * MIB
    totalMemory >= 3 * GIB -> 96 * MIB
    else -> 48 * MIB
}

/** [demuxerBudgetBytes] for the device this runs on. */
internal fun demuxerBudgetBytes(context: Context): Long {
    val activities = context.getSystemService(ActivityManager::class.java)
        ?: return demuxerBudgetBytes(0, lowRam = true)
    val memory = ActivityManager.MemoryInfo().also(activities::getMemoryInfo)
    return demuxerBudgetBytes(memory.totalMem, activities.isLowRamDevice)
}
