// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.reconsole

const val PAGE_ROWS = 128

/** Request the lines immediately preceding [before] in the active view's generation. */
data class HistoryQuery(val sessionId: String, val generation: ULong, val before: ULong)

/** [start] is a UTF-16 string index, converted from a validated UTF-8 byte boundary. */
class HistoryRun internal constructor(start: Int, val flags: Int, val fg: Int, val bg: Int, val underline: Int) {
    var start: Int = start
        internal set
}

/** A host row, not a VT stream. Wrapping to the current grid belongs to the renderer. */
class HistoryLine(val id: ULong, val text: String, val wrapped: Boolean, val runs: List<HistoryRun>)
