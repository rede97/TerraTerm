// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.reconsole

import java.io.Closeable
import java.io.DataInputStream
import java.io.EOFException
import java.io.IOException
import java.nio.ByteBuffer
import java.nio.ByteOrder.LITTLE_ENDIAN

data class ViewCapabilities(val sessionId: String? = null, val activity: Boolean = false)
data class HistoryMark(val sequence: ULong, val generation: ULong, val first: ULong, val next: ULong)

/** One decoder per seat. Closing releases the decoder; close [Bridge] to interrupt a blocking read. */
class TerminalReader internal constructor(
    source: DataInputStream,
    val capabilities: ViewCapabilities,
    compressed: Boolean = false,
) : Closeable {
    private val decoder = if (compressed) ZstdTerminalInput(source) else null
    private val input = if (decoder == null) source else DataInputStream(decoder)
    private val record = if (capabilities.sessionId != null || capabilities.activity) {
        ByteBuffer.allocate(32).order(LITTLE_ENDIAN)
    } else null
    private var remaining = 0
    var mark = HistoryMark(0uL, 0uL, 0uL, 0uL)
        private set

    override fun close() {
        decoder?.close()
    }

    /** Only positive reads are VT; zero publishes a commit, -1 is clean EOF. */
    fun read(bytes: ByteArray): Int {
        require(bytes.isNotEmpty())
        try {
            val count = readRecord(bytes)
            if (count < 0) close()
            return count
        } catch (e: IOException) {
            close()
            throw e
        }
    }

    private fun readRecord(bytes: ByteArray): Int {
        val buffer = record ?: return input.read(bytes)
        while (remaining == 0) {
            val first = input.read()
            if (first == -1) return -1
            buffer.put(0, first.toByte())
            input.readFully(buffer.array(), 1, 3)
            when (val length = buffer.getInt(0)) {
                in 1..(16 shl 20) -> remaining = length
                0 -> {
                    if (capabilities.sessionId == null) invalid()
                    input.readFully(buffer.array())
                    val next = HistoryMark(buffer.getLong(0).toULong(), buffer.getLong(8).toULong(),
                        buffer.getLong(16).toULong(), buffer.getLong(24).toULong())
                    if (next.first > next.next || next.sequence < mark.sequence || next.generation < mark.generation ||
                        next.first < mark.first || next.next < mark.next) invalid()
                    mark = next
                    return 0
                }
                -1 -> {
                    if (!capabilities.activity) invalid()
                    // Consume display hints independently of history. They are not terminal input or titles.
                    val kind = input.readUnsignedByte()
                    val value = input.readUnsignedByte()
                    val valid = when (kind) {
                        1, 2, 4 -> value <= 100
                        0, 3, 5, 6, 7 -> value == 0
                        else -> false
                    }
                    if (!valid || input.readUnsignedByte() > 1 || input.readUnsignedByte() != 0) invalid()
                }
                else -> invalid()
            }
        }
        val count = input.read(bytes, 0, minOf(remaining, bytes.size))
        if (count < 0) throw EOFException()
        remaining -= count
        return count
    }

    private fun invalid(): Nothing = throw RemoteError(Failure.Protocol)
}
