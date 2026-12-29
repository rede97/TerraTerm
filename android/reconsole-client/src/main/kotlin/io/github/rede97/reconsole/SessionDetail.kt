// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.reconsole

/** The interactive SSH channel's self-reported display labels, never an authenticated identity. */
data class SessionOccupant(val name: String, val app: String, val platform: String)

/** Missing measurements are unknown. A zero budget disables history. */
data class SessionHistory(
    val budgetRows: Long?,
    val storedRows: Long?,
    val budgetBytes: Long?,
    val storedBytes: Long?,
)

/**
 * One live process, not a launch recipe. [directory] is the current directory hint,
 * [launchDirectory] is the original working directory. Neither should be executed.
 * [command] includes the executable and the exact arguments, which can contain secrets.
 * Keep this snapshot only while showing the detail view. Never log or persist it.
 */
class SessionDetail internal constructor(
    val target: SessionRef,
    val status: String,
    val startedAtMs: Long?,
    val cols: Int,
    val rows: Int,
    val title: String?,
    val directory: String?,
    val launchDirectory: String?,
    val named: Boolean?,
    val profile: String?,
    command: List<String>,
    val occupant: SessionOccupant?,
    val history: SessionHistory?,
    val canObserve: Boolean,
    val observers: Int?,
) {
    val attached: Boolean get() = status == "attached"
    val command: List<String> = Arguments(command)

    override fun toString() = "SessionDetail(pid=${target.pid}, status=$status)"

    private class Arguments(private val values: List<String>) : AbstractList<String>(), RandomAccess {
        override val size: Int get() = values.size
        override fun get(index: Int) = values[index]
        override fun toString() = "[redacted]"
    }
}

/** Request one snapshot over a fresh channel. Older managers may ignore the PID selector,
 * so the reply is always checked against the selected name and host PID before publication. */
fun ReConsole.info(bridge: Bridge, target: SessionRef): SessionDetail {
    target.validate()
    val reply = request(bridge, "info") {
        addProperty("name", target.name)
        addProperty("pid", target.pid)
    }
    return ReConsoleJson.detail(reply.input.frame(), target, Feature.Observe in reply.server.features)
}

/** Use exactly the target and seat state the user confirmed. On any failure refresh
 * the details and ask again; never retry by name. An ACK does not prove process exit. */
fun ReConsole.killFor(bridge: Bridge, target: SessionRef, expectedAttached: Boolean, confirmed: Boolean) {
    require(confirmed) { "Stopping a session requires confirmation" }
    target.validate()
    val reply = request(bridge, "kill_for") {
        addProperty("name", target.name)
        addProperty("pid", target.pid)
        addProperty("attached", expectedAttached)
    }
    ReConsoleJson.acknowledge(reply.input.frame(64 * 1024))
}
