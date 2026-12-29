// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.ui

import io.github.rede97.reconsole.CpuStatus
import io.github.rede97.reconsole.GpuStatus
import io.github.rede97.reconsole.HostStatus
import io.github.rede97.reconsole.ManagerStatus
import io.github.rede97.reconsole.MemoryStatus
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import java.util.Locale

class StatusHistoryTest {
    private fun frame(ms: Long, pid: Long = 1) = HostStatus(
        ms, "test", "Linux", "x86_64", 1000, CpuStatus(null, null, 8, null),
        MemoryStatus(0, 8192), emptyList(), ManagerStatus("lab", "1", pid, 200, 0, 0, 0),
    )

    @Test fun minuteWindowSurvivesWrapAndDropsStalePointsAfterAGap() {
        val samples = StatusHistory()
        for (i in 0L..80) samples.add(frame(1000 * i))
        assertEquals(20_000L, samples[0].sampledAtMs)
        assertEquals(80_000L, samples[samples.size - 1].sampledAtMs)
        samples.add(frame(80_000).copy(memory = MemoryStatus(1, 8192)))
        assertEquals(61, samples.size)
        assertEquals(1L, samples[samples.size - 1].memory.usedBytes)
        samples.add(frame(141_000))
        assertEquals(1, samples.size)
        assertEquals(141_000L, samples[0].sampledAtMs)
    }

    @Test fun timeReversalOrManagerRestartCannotJoinTwoTraces() {
        val samples = StatusHistory()
        samples.add(frame(30_000))
        samples.add(frame(10_000))
        assertEquals(1, samples.size)
        assertEquals(10_000L, samples[0].sampledAtMs)
        samples.add(frame(11_000, pid = 2))
        assertEquals(1, samples.size)
        assertEquals(2L, samples[0].manager.pid)
        samples.clear()
        assertNull(samples.latest)
    }

    @Test fun unavailableUsageIsNotZeroAndIdenticalAdaptersStaySeparate() {
        val first = GpuStatus("Discrete", 0.0, null, 2048)
        val other = GpuStatus("Discrete", null, 1536, 2048)
        val sample = frame(1).copy(gpus = listOf(first, other))
        assertEquals(0.0, sample.adapter(0, "Discrete")?.usagePercent)
        assertNull(sample.adapter(1, "Discrete")?.usagePercent)
        assertNull(sample.adapter(0, "Integrated"))
        assertNull(sample.adapter(2, "Discrete"))
        assertNull(usedPercent(first.usedBytes, first.totalBytes))
        assertNull(usedPercent(10, null))
        assertNull(usedPercent(0, 0))
        assertEquals(75.0, usedPercent(other.usedBytes, other.totalBytes))
        assertEquals("1.5 GiB", formatCapacity(1_610_612_736, Locale.US))
        assertEquals("0 B", formatCapacity(0, Locale.US))
    }
}
