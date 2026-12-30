// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.reconsole

import com.github.luben.zstd.ZstdDecompressCtx
import com.github.luben.zstd.ZstdException
import java.io.DataInputStream
import java.io.EOFException
import java.io.InputStream
import java.nio.ByteBuffer
import java.nio.ByteOrder.LITTLE_ENDIAN

/** Exactly one checksummed frame. The bridge, not this decoder, owns the SSH stream. */
internal class ZstdTerminalInput(private val input: DataInputStream) : InputStream() {
    private val bytes = ByteArray(16 * 1024)
    private val encoded = ByteBuffer.allocateDirect(bytes.size).order(LITTLE_ENDIAN)
    private val decoded = ByteBuffer.allocateDirect(bytes.size).apply { limit(0) }
    private val context = ZstdDecompressCtx()
    private var first = true
    private var needInput = true
    private var finished = false
    private var closed = false

    override fun close() {
        closed = true
        context.close()
    }

    override fun read(): Int = if (fill()) decoded.get().toInt() and 0xff else -1

    override fun read(dst: ByteArray, offset: Int, length: Int): Int {
        if (length == 0) return 0
        if (!fill()) return -1
        val count = minOf(length, decoded.remaining())
        decoded.get(dst, offset, count)
        return count
    }

    private fun fill(): Boolean {
        if (closed) return false
        while (!decoded.hasRemaining()) {
            if (finished) {
                if (encoded.hasRemaining() || input.read() != -1) invalid()
                return false
            }
            if (needInput) {
                encoded.clear()
                if (first) {
                    readHeader()
                    first = false
                } else {
                    val count = input.read(bytes)
                    if (count < 0) invalid()
                    encoded.put(bytes, 0, count)
                }
                encoded.flip()
            }
            decoded.clear()
            finished = try {
                context.decompressDirectByteBufferStream(decoded, encoded)
            } catch (_: ZstdException) {
                invalid()
            }
            // A full destination can leave output inside zstd even after all input was consumed.
            // Drain it before blocking for the next key echo, and return any output immediately.
            needInput = !encoded.hasRemaining() && decoded.hasRemaining()
            decoded.flip()
        }
        return true
    }

    // Bound the window before libzstd can allocate it. RFC 8878 §3.1.1.1: in a single
    // segment the window is the content size; otherwise its descriptor increases monotonically.
    private fun readHeader() {
        try {
            input.readFully(bytes, 0, 6)
            encoded.put(bytes, 0, 6)
            val flags = bytes[4].toInt() and 0xff
            // Standard magic, reserved bit clear, checksum required, no dictionary ID.
            if (encoded.getInt(0) != 0xfd2fb528.toInt() || flags and 0x0f != 0x04) invalid()
            if (flags and 0x20 == 0) {
                if ((bytes[5].toInt() and 0xff) > ((20 - 10) shl 3)) invalid()
            } else {
                val width = 1 shl (flags ushr 6)
                if (width <= 2) return // At most 65,791 bytes, including the two-byte bias.
                input.readFully(bytes, 6, width - 1)
                encoded.put(bytes, 6, width - 1)
                val size = if (width == 4) encoded.getInt(5).toLong() else encoded.getLong(5)
                if (size !in 0L..1_048_576L) invalid()
            }
        } catch (_: EOFException) {
            invalid()
        }
    }

    private fun invalid(): Nothing = throw RemoteError(Failure.Protocol)
}
