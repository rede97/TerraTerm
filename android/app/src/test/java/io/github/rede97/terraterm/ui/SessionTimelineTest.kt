// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.ui

import io.github.rede97.reconsole.RemoteSession
import org.junit.Assert.assertEquals
import org.junit.Test

class SessionTimelineTest {
    @Test fun newestRunningSessionsFirstWithoutGuessingUnknownTimes() {
        val rows = listOf(
            RemoteSession("unknown", "attached", null, 42),
            RemoteSession("idle", "detached", null, 1, startedAtMs = 1000),
            RemoteSession("gone", "exited", null, null),
            RemoteSession("busy", "attached", null, 2, startedAtMs = 2000),
            RemoteSession("blocked", "unavailable", null, null),
            RemoteSession("same-time", "detached", null, 3, startedAtMs = 2000),
        )
        assertEquals(listOf("busy", "same-time", "idle", "unknown"), liveTimeline(rows).map { it.name })
    }

    @Test fun remoteClockSkewAndDurationRolloverNeverRoundUp() {
        val start = 1_790_000_000_000L
        fun shown(elapsedMs: Long) = displayedAgeSeconds(start, start + elapsedMs)
        assertEquals(0L, shown(-40_000))
        assertEquals(59L, shown(59_999))
        assertEquals(60L, shown(60_000))
        assertEquals(3599L, shown(3_599_999))
        assertEquals(3600L, shown(3_659_999))
        assertEquals(3660L, shown(3_660_000))
        assertEquals(86340L, shown(86_399_999))
        assertEquals(86400L, shown(89_999_999))
        assertEquals(90000L, shown(90_000_000))
    }
}
