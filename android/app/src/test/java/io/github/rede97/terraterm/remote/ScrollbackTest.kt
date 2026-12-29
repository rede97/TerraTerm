// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.remote

import com.termux.terminal.TerminalEmulator
import com.termux.terminal.TerminalOutput
import io.github.rede97.reconsole.HistoryLine
import io.github.rede97.reconsole.HistoryMark
import io.github.rede97.reconsole.HistoryQuery
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ScrollbackTest {
    private val session = "0123456789abcdef0123456789abcdef"
    private val requests = mutableListOf<HistoryQuery>()
    private val history = Scrollback(2) { requests.add(it) }
    private val terminal = TerminalEmulator(object : TerminalOutput() {
        override fun write(data: ByteArray, offset: Int, count: Int) { error("Unexpected terminal reply") }
        override fun onColorsChanged() = Unit
        override fun titleChanged(oldTitle: String?, newTitle: String?) { error("Unexpected title") }
        override fun onCopyTextToClipboard(text: String?) { error("Unexpected copy") }
        override fun onPasteTextFromClipboard() { error("Unexpected paste") }
        override fun onBell() { error("Unexpected bell") }
    }, 12, 4, 8, 16, 300, null)

    private fun append(text: String) {
        val bytes = text.encodeToByteArray()
        terminal.append(bytes, bytes.size)
        history.sync(terminal)
    }

    private fun visible() = buildList<String?> {
        history.visible(terminal.mColumns, terminal.mRows) { _, line, start, end ->
            add(line?.text?.substring(start, end))
        }
    }

    private fun page(count: Int, query: HistoryQuery = requests.last()) {
        val rows = List(count) {
            val id = query.before - (count - it).toULong()
            val text = id.toString()
            HistoryLine(id, text, false, emptyList())
        }
        history.received(query, rows, terminal.mRows)
        history.sync(terminal)
    }

    @Test fun detachedRowsAreFetchedOnlyWhenVisibleAndAnchoredAcrossNewOutput() {
        history.attach(session)
        append("stale\r\n".repeat(10))
        history.scroll(-2, terminal)
        assertTrue(history.atBottom)
        history.commit(HistoryMark(4uL, 1uL, 98uL, 102uL))
        history.sync(terminal)
        assertTrue(requests.isEmpty())
        history.scroll(-2, terminal)
        history.sync(terminal)
        assertEquals(HistoryQuery(session, 1uL, 102uL), requests.single())
        assertEquals(listOf(null, null), visible())
        page(4)
        assertEquals(listOf("100", "101"), visible()) // Other two rows come from the live screen.
        history.commit(HistoryMark(5uL, 1uL, 99uL, 105uL))
        history.sync(terminal)
        assertEquals(105uL, requests.last().before)
        page(3)
        assertEquals(listOf("100", "101", "102", "103"), visible())
        history.commit(HistoryMark(6uL, 1uL, 103uL, 105uL))
        history.scroll(-20, terminal)
        assertEquals(listOf("103", "104"), visible())
        history.scroll(2, terminal)
        assertTrue(history.atBottom)
        assertEquals(0, history.localTop)
    }

    @Test fun shortPagesContinueBackwardsAndDistantRowsMustBeDownloadedAgain() {
        history.attach(session)
        history.commit(HistoryMark(1uL, 0uL, 0uL, 1024uL))
        history.scroll(-4, terminal)
        page(2)
        assertEquals(1022uL, requests.last().before)
        page(126)
        assertEquals(listOf("1020", "1021", "1022", "1023"), visible())
        repeat(5) {
            history.scroll(-128, terminal)
            page(128)
        }
        assertEquals(listOf("380", "381", "382", "383"), visible())
        history.bottom()
        history.scroll(-1, terminal)
        assertEquals(1024uL, requests.last().before)
        assertEquals(listOf(null), visible())
    }

    @Test fun scrollingBackDownFetchesTheNextPageRatherThanOneNewRowPerSwipe() {
        history.attach(session)
        history.commit(HistoryMark(1uL, 0uL, 0uL, 1200uL))
        history.scroll(-1200, terminal)
        assertEquals(128uL, requests.single().before)
        page(128)
        history.scroll(125, terminal)
        assertEquals(256uL, requests.last().before)
        page(128)
        repeat(50) { history.scroll(1, terminal) }
        assertEquals(2, requests.size)
        assertEquals(listOf("175", "176", "177", "178"), visible())
    }

    @Test fun latePagesCannotCrossClearsOrASecondAttachmentToTheSameHost() {
        history.attach(session)
        history.commit(HistoryMark(1uL, 0uL, 0uL, 8uL))
        history.scroll(-2, terminal)
        history.commit(HistoryMark(2uL, 1uL, 8uL, 9uL))
        assertTrue(history.atBottom)
        history.scroll(-1, terminal)
        page(8, requests.first())
        assertEquals(HistoryQuery(session, 1uL, 9uL), requests.last())
        val previous = requests.last()
        history.close()
        history.attach(session)
        history.commit(HistoryMark(3uL, 1uL, 8uL, 9uL))
        history.scroll(-1, terminal)
        page(1, previous)
        assertEquals(listOf(null), visible())
        page(1)
        assertEquals(listOf("8"), visible())
        history.close()
        assertTrue(history.atBottom)
        assertTrue(visible().isEmpty())
    }

    @Test fun widerRowsReflowAtCellBoundariesAndScrollOneVisualRowAtATime() {
        history.attach(session)
        history.commit(HistoryMark(1uL, 0uL, 0uL, 1uL))
        history.scroll(-1, terminal)
        val line = HistoryLine(0uL, "abcdefghijk界e\u0301z", true, emptyList())
        history.received(requests.single(), listOf(line), terminal.mRows)
        assertEquals(listOf("界e\u0301z"), visible())
        history.scroll(-1, terminal)
        assertEquals(listOf("abcdefghijk", "界e\u0301z"), visible())
        history.scroll(1, terminal)
        assertEquals(listOf("界e\u0301z"), visible())
        terminal.resize(20, 4, 8, 16)
        history.sync(terminal)
        assertEquals(listOf(line.text), visible())
        append("\u001b[?1049h")
        history.scroll(-1, terminal)
        assertTrue(history.atBottom)
        append("\u001b[?1049l")
        assertTrue(history.atBottom)
    }

    @Test fun failedPageShowsAGapWithoutRetryingOnEveryScreenChangeOrUsingLocalRows() {
        history.attach(session)
        append("local\r\n".repeat(10))
        history.commit(HistoryMark(1uL, 0uL, 0uL, 1uL))
        history.scroll(-1, terminal)
        history.received(requests.single(), null, terminal.mRows)
        repeat(4) { history.sync(terminal) }
        assertEquals(1, requests.size)
        assertEquals(listOf(null), visible())
        assertTrue(history.unavailable)
        assertEquals(0, history.localTop)
        history.scroll(-1, terminal)
        assertFalse(history.unavailable)
        assertEquals(2, requests.size)
    }

    @Test fun rawAndActivityOnlySeatsUseOnlyTheConfiguredLocalLimit() {
        history.attach(null)
        append("line\r\n".repeat(10))
        history.scroll(-20, terminal)
        assertEquals(-2, history.localTop)
        history.scroll(1, terminal)
        assertEquals(-1, history.localTop)
        append("next\r\n")
        assertEquals(-2, history.localTop)
        history.close()
        assertEquals(0, history.localTop)
        val disabled = Scrollback(0) { error("Unexpected query") }
        disabled.attach(null)
        disabled.scroll(-20, terminal)
        assertTrue(disabled.atBottom)
        assertTrue(requests.isEmpty())
    }
}
