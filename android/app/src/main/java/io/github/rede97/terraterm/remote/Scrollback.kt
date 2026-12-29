// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.remote

import com.termux.terminal.TerminalEmulator
import com.termux.terminal.WcWidth
import io.github.rede97.reconsole.HistoryLine
import io.github.rede97.reconsole.HistoryMark
import io.github.rede97.reconsole.HistoryQuery
import io.github.rede97.reconsole.PAGE_ROWS

private const val CACHE_ROWS = 512

/** Only visible rows need Termux cell metrics. Never split a wide glyph across two segments. */
private class CachedLine(val line: HistoryLine) {
    private var width = 0
    private var starts: IntArray? = null
    private var count = 1

    fun segments(columns: Int): Int {
        if (width == columns) return count
        width = columns
        count = 1
        val text = line.text
        if (text.length * 2 > columns) {
            var breaks: IntArray? = null
            var col = 0
            var i = 0
            while (i < text.length) {
                val point = text.codePointAt(i)
                val size = WcWidth.width(point)
                if (col + size > columns) {
                    // At most two cells per UTF-16 unit; each full segment uses at least columns - 1.
                    if (breaks == null) breaks = IntArray(text.length * 2 / (columns - 1) + 1)
                    breaks[count++] = i
                    col = 0
                }
                col += size
                i += Character.charCount(point)
            }
            starts = breaks
        } else starts = null
        return count
    }

    fun offset(segment: Int): Int = when (segment) {
        0 -> 0
        count -> line.text.length
        else -> checkNotNull(starts)[segment]
    }
}

/** Main-thread view of a single attachment. Host line IDs never share coordinates with Termux's transcript. */
internal class Scrollback(private val fallbackRows: Int, private val load: (HistoryQuery) -> Unit) {
    private var sessionId: String? = null
    val remote get() = sessionId != null
    private var mark: HistoryMark? = null
    private var cache: Array<CachedLine?>? = null
    private var window = 0uL
    private var pending: HistoryQuery? = null
    private var missing = 0uL
    var unavailable = false
        private set
    private var top = 0uL
    // -1 anchors to the end of an older row whose width may not yet be known.
    private var segment = 0
    var localLimit = 0
        private set
    var localTop = 0
        private set
    val atBottom get() = localTop == 0 && top == (mark?.next ?: 0uL)

    private fun slot(id: ULong) = id.toInt() and (CACHE_ROWS - 1)
    private fun lineAt(id: ULong) = cache?.get(slot(id))?.takeIf { it.line.id == id }

    // Each ID occupies one slot in a power-of-two ring. Moving either end of the window
    // reuses exactly the slots between the old and new starts, modulo the capacity.
    private fun moveWindow(first: ULong) {
        val lines = cache ?: return
        if (first == window) return
        val start = minOf(first, window)
        val count = maxOf(first, window) - start
        if (count >= CACHE_ROWS.toULong()) lines.fill(null)
        else repeat(count.toInt()) { lines[slot(start + it.toULong())] = null }
        window = first
    }

    private fun tailWindow(range: HistoryMark) =
        range.next - minOf(range.next - range.first, CACHE_ROWS.toULong())

    fun attach(id: String?) {
        sessionId = id
        localLimit = if (id == null) fallbackRows else 0
    }

    fun close() {
        sessionId = null
        localLimit = 0
        mark = null
        pending = null
        cache = null
        bottom()
    }

    fun commit(next: HistoryMark) {
        if (sessionId == null) return
        val previous = mark
        if (next == previous) return
        mark = next
        if (previous == null || previous.generation != next.generation) {
            cache = null
            bottom()
        } else if (top == previous.next) {
            bottom()
        } else {
            if (top < next.first) {
                top = next.first
                segment = 0
            }
            if (window < next.first) moveWindow(next.first)
        }
    }

    fun bottom() {
        top = mark?.next ?: 0uL
        segment = 0
        localTop = 0
        unavailable = false
        if (cache != null) mark?.let { moveWindow(tailWindow(it)) }
    }

    fun sync(emulator: TerminalEmulator) {
        if (emulator.isAlternateBufferActive) bottom()
        else if (localTop < 0) {
            localTop = (localTop - emulator.scrollCounter).coerceAtLeast(-localRows(emulator))
        }
        emulator.clearScrollCounter()
        if (!atBottom) requestMissing(emulator.mColumns, emulator.mRows)
    }

    private fun localRows(emulator: TerminalEmulator) = minOf(localLimit, emulator.screen.activeTranscriptRows)

    fun scroll(lines: Int, emulator: TerminalEmulator) {
        if (lines == 0 || emulator.isAlternateBufferActive) return
        val range = mark
        if (range == null) {
            localTop = (localTop + lines).coerceIn(-localRows(emulator), 0)
            return
        }
        unavailable = false
        var delta = lines
        while (delta < 0) {
            val part = currentSegment(lineAt(top)?.segments(emulator.mColumns) ?: 1)
            if (part > 0) segment = part - 1
            else {
                if (top == range.first) break
                top--
                segment = -1
            }
            delta++
        }
        while (delta > 0 && top < range.next) {
            val parts = lineAt(top)?.segments(emulator.mColumns) ?: 1
            val part = currentSegment(parts)
            if (part + 1 < parts) segment = part + 1
            else {
                top++
                segment = 0
            }
            delta--
        }
        if (top == range.next) bottom() else requestMissing(emulator.mColumns, emulator.mRows)
    }

    private fun currentSegment(count: Int) = if (segment < 0) count - 1 else minOf(segment, count - 1)

    /** Emit history only. The rest of the viewport starts at row zero of the live main screen. */
    fun visible(columns: Int, rows: Int, draw: (row: Int, line: HistoryLine?, start: Int, end: Int) -> Unit): Int {
        val next = mark?.next ?: return 0
        var id = top
        var row = 0
        while (id < next && row < rows) {
            val line = lineAt(id)
            if (line == null) draw(row++, null, 0, 0)
            else {
                val count = line.segments(columns)
                var part = if (id == top) currentSegment(count) else 0
                while (part < count && row < rows) {
                    draw(row++, line.line, line.offset(part), line.offset(part + 1))
                    part++
                }
            }
            id++
        }
        return row
    }

    private fun requestMissing(columns: Int, rows: Int) {
        val range = mark ?: return
        if (pending != null) return
        var id = top
        var left = rows
        while (id < range.next && left > 0) {
            val line = lineAt(id)
            if (line == null) {
                if (unavailable && missing == id) return
                unavailable = false
                missing = id
                // Fill towards newer rows too, rather than re-downloading 127 overlapping rows
                // for every one-row swipe back down. Stop at the first cached row or page edge.
                val room = minOf(PAGE_ROWS, left + (CACHE_ROWS - rows) / 2)
                val end = id + minOf(range.next - id, room.toULong())
                var before = id + 1uL
                while (before < end && lineAt(before) == null) before++
                val query = HistoryQuery(checkNotNull(sessionId), range.generation, before)
                pending = query
                load(query)
                return
            }
            val count = line.segments(columns)
            left -= count - if (id == top) currentSegment(count) else 0
            id++
        }
    }

    /** A download can race output. Only the ordered commit stream may move the live boundary. */
    fun received(query: HistoryQuery, lines: List<HistoryLine>?, rows: Int) {
        if (pending !== query) return
        pending = null
        val range = mark ?: return
        if (query.sessionId != sessionId || query.generation != range.generation) return
        if (lines.isNullOrEmpty()) {
            if (query.before > range.first && top < query.before) unavailable = true
            return
        }
        // Center a bounded window around the viewport, using spare capacity at either edge.
        val older = minOf(top - range.first, ((CACHE_ROWS - rows) / 2).toULong())
        val first = minOf(top - older, tailWindow(range))
        val end = first + minOf(range.next - first, CACHE_ROWS.toULong())
        moveWindow(first)
        val saved = cache ?: arrayOfNulls<CachedLine>(CACHE_ROWS).also { cache = it; window = first }
        for (line in lines) if (line.id >= first && line.id < end) saved[slot(line.id)] = CachedLine(line)
    }
}
