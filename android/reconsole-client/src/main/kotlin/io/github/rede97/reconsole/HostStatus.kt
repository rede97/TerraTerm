// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.reconsole

/** One complete sample. All byte counts are binary byte units; percentages range from 0 to 100.
 * A missing measurement is null, including counters that need a second reading. */
data class HostStatus(
    val sampledAtMs: Long,
    val hostname: String?,
    val os: String?,
    val arch: String?,
    val uptimeSeconds: Long?,
    val cpu: CpuStatus,
    val memory: MemoryStatus,
    val gpus: List<GpuStatus>,
    val manager: ManagerStatus,
)

data class CpuStatus(
    val model: String?,
    val physicalCores: Int?,
    val logicalCores: Int?,
    val usagePercent: Double?,
)

data class MemoryStatus(val usedBytes: Long?, val totalBytes: Long?)

/** One physical adapter. Do not combine equal names. Byte counts refer to dedicated VRAM. */
data class GpuStatus(
    val name: String,
    val usagePercent: Double?,
    val usedBytes: Long?,
    val totalBytes: Long?,
)

/** Live sessions only. All three counts are null if the namespace cannot be counted reliably. */
data class ManagerStatus(
    val namespace: String,
    val version: String,
    val pid: Long,
    val uptimeSeconds: Long,
    val sessions: Int?,
    val attached: Int?,
    val detached: Int?,
)

private const val MAX_STATUS_FRAME = 64 * 1024

/**
 * Blocking, read-only subscription on a fresh bridge. The callback runs on the calling thread.
 * Keep both halves of the channel open. Close [bridge] to unsubscribe, including on callback
 * failure, page exit or disconnect. EOF and invalid frames end the stream; no reconnect or fallback.
 */
fun ReConsole.watchStatus(bridge: Bridge, onStatus: (HostStatus) -> Unit) {
    val reply = request(bridge, "status.watch")
    ReConsoleJson.acknowledge(reply.input.frame(MAX_STATUS_FRAME))
    while (true) onStatus(ReConsoleJson.status(reply.input.frame(MAX_STATUS_FRAME)))
}
