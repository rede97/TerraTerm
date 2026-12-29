// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.remote

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import io.github.rede97.reconsole.RemoteSession
import io.github.rede97.reconsole.SessionRef

/** Never retarget a detail page or a confirmation to a restarted registration. */
internal data class SessionSelection(val target: SessionRef, val startedAtMs: Long?) {
    constructor(row: RemoteSession) : this(requireNotNull(row.target), row.startedAtMs)

    fun matches(row: RemoteSession) =
        row.target == target && (startedAtMs == null || startedAtMs == row.startedAtMs)

    fun find(rows: List<RemoteSession>) = rows.firstOrNull(::matches)
}

internal enum class SessionSeat { Available, Opening, Local, Occupied }

internal fun sessionSeat(row: RemoteSession, local: ShellTab?): SessionSeat = when {
    local?.state == ShellState.Attached -> SessionSeat.Local
    local != null -> SessionSeat.Opening
    row.status == "attached" -> SessionSeat.Occupied
    else -> SessionSeat.Available
}

internal class SessionTermination(row: RemoteSession, val seat: SessionSeat, val title: String?) {
    val selection = SessionSelection(row)
    val attached = row.status == "attached"
    enum class Phase { Confirm, Changed, Sending, Failed, Ended }
    var phase by mutableStateOf(Phase.Confirm)

    fun matches(current: RemoteSession, currentSeat: SessionSeat): Boolean =
        selection.matches(current) && currentSeat == seat && (current.status == "attached") == attached &&
            (seat != SessionSeat.Local || attached)
}
