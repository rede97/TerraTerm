// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.ui

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import io.github.rede97.reconsole.GpuStatus
import io.github.rede97.reconsole.HostStatus

/** A minute of full samples, shared by all the charts on one page. Indexed oldest first. */
internal class StatusHistory {
    private val frames = arrayOfNulls<HostStatus>(61)
    private var head = 0
    var size = 0
        private set
    var latest by mutableStateOf<HostStatus?>(null)
        private set

    operator fun get(index: Int): HostStatus = checkNotNull(frames[(head + index) % frames.size])

    fun add(frame: HostStatus) {
        val previous = latest
        if (previous != null) {
            if (previous.manager.pid != frame.manager.pid || frame.sampledAtMs < previous.sampledAtMs) {
                clear()
            } else if (previous.sampledAtMs == frame.sampledAtMs) {
                size--
            }
        }
        while (size == frames.size || size > 0 && frame.sampledAtMs - get(0).sampledAtMs > 60_000) {
            frames[head] = null
            head = (head + 1) % frames.size
            size--
        }
        frames[(head + size) % frames.size] = frame
        size++
        latest = frame
    }

    fun clear() {
        frames.fill(null)
        size = 0
        head = 0
        latest = null
    }
}

internal fun usedPercent(usedBytes: Long?, totalBytes: Long?): Double? =
    if (usedBytes != null && totalBytes != null && totalBytes > 0) usedBytes * 100.0 / totalBytes else null

// The service lists adapters in stable order. A different name in this slot starts a new trace.
internal fun HostStatus.adapter(index: Int, name: String): GpuStatus? = gpus.getOrNull(index)?.takeIf { it.name == name }
