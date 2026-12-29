// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.remote

import io.github.rede97.reconsole.RemoteSession
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SessionSelectionTest {
    private val active = RemoteSession("work", "attached", "Editor", 17, startedAtMs = 123)

    @Test fun detailsFollowLiveUpdatesButNeverAReplacementProcess() {
        val selected = SessionSelection(active)
        val moved = active.copy(title = "Tests", directory = "/src", status = "detached")
        assertEquals(moved, selected.find(listOf(active.copy(name = "other"), moved)))
        assertNull(selected.find(listOf(active.copy(pid = 18))))
        assertNull(selected.find(listOf(active.copy(startedAtMs = 456))))
        assertNull(selected.find(listOf(active.copy(status = "exited", pid = null))))
        assertNull(selected.find(emptyList()))
    }

    @Test fun confirmationIsBoundToTheSelectedPidAndOccupancyNotTheTitle() {
        val pending = SessionTermination(active, SessionSeat.Occupied, active.title)
        assertTrue(pending.matches(active.copy(title = "New title"), SessionSeat.Occupied))
        assertFalse(pending.matches(active.copy(pid = 18), SessionSeat.Occupied))
        assertFalse(pending.matches(active.copy(name = "other"), SessionSeat.Occupied))
        assertFalse(pending.matches(active.copy(startedAtMs = 456), SessionSeat.Occupied))
        assertFalse(pending.matches(active, SessionSeat.Local))
        assertFalse(pending.matches(active.copy(status = "detached"), SessionSeat.Available))
    }

    @Test fun staleAvailableSeatCannotAuthorizeStoppingAnAttachedSession() {
        val idle = active.copy(status = "detached", startedAtMs = null)
        val pending = SessionTermination(idle, SessionSeat.Available, idle.title)
        assertTrue(pending.matches(idle, SessionSeat.Available))
        assertFalse(pending.matches(active, SessionSeat.Occupied))
        assertFalse(pending.matches(idle, SessionSeat.Opening))
        assertFalse(SessionTermination(idle, SessionSeat.Local, idle.title).matches(idle, SessionSeat.Local))
    }
}
