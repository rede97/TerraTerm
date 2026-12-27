// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.remote

import java.nio.charset.CharacterCodingException

/** One observer per VT stream. Reports untrusted display text, never a path to open or replay. */
internal class TerminalDirectory(private val onChange: (String?) -> Unit) {
    private enum class State { Text, Osc, SkipOsc, OtherString }

    private var state = State.Text
    private var escaped = false
    private var continuations = 0
    private val data = ByteArray(8192)
    private var size = 0

    fun accept(bytes: ByteArray, count: Int) {
        for (i in 0 until count) {
            val byte = bytes[i]
            val c = if (byte >= 0 && continuations == 0) byte.toInt() else control(byte.toInt() and 255)
            if (state == State.Text) {
                if (escaped || c in 0x80..0x9f) {
                    // C1 controls are equivalent to ESC followed by the byte minus 0x40.
                    when (if (c >= 0x80) c - 0x40 else c) {
                        ']'.code -> {
                            state = State.Osc
                            size = 0
                        }
                        'P'.code, 'X'.code, '^'.code, '_'.code -> state = State.OtherString
                    }
                }
            } else {
                // A stray ESC invalidates an OSC, but must not start a nested command.
                if (escaped && c != '\\'.code && state == State.Osc) state = State.SkipOsc
                when {
                    c == 0x18 || c == 0x1a -> state = State.Text // CAN, SUB
                    c == 0x9c || escaped && c == '\\'.code || c == 7 && state != State.OtherString -> {
                        if (state == State.Osc) publish()
                        state = State.Text
                    }
                    state == State.Osc && c != 0x1b -> {
                        if (size == data.size || c in 0..31 || c == 127 ||
                            size == 0 && c != '7'.code && c != '9'.code) {
                            state = State.SkipOsc
                        } else {
                            data[size++] = byte
                        }
                    }
                }
            }
            escaped = c == 0x1b
        }
    }

    // A raw C1 introducer or ST can also be a continuation byte, even across reads.
    private fun control(c: Int): Int {
        if (continuations > 0 && c in 0x80..0xbf) {
            continuations--
            return -1
        }
        continuations = when (c) {
            in 0xc2..0xdf -> 1
            in 0xe0..0xef -> 2
            in 0xf0..0xf4 -> 3
            else -> 0
        }
        return c
    }

    private fun startsWith(prefix: String) = size >= prefix.length &&
        prefix.indices.all { data[it].toInt() == prefix[it].code }

    private fun publish() {
        val file = startsWith("7;file://")
        var start = when {
            file -> {
                var path = "7;file://".length
                if (!driveAt(path)) {
                    while (path < size && data[path].toInt() != '/'.code) path++
                    if (path == size) return
                }
                unescape(path)
                if (driveAt(path + 1)) path++ // file:///C:/...
                path
            }
            startsWith("9;9;") -> 4
            size == 2 && startsWith("7;") -> 2
            else -> return
        }
        if (size - start >= 2 && data[start].toInt() == '"'.code && data[size - 1].toInt() == '"'.code) {
            start++
            size--
        }
        if (start == size) {
            onChange(null)
            return
        }
        val path = try {
            data.decodeToString(start, size, throwOnInvalidSequence = true)
        } catch (_: CharacterCodingException) {
            return
        }
        if ((path.startsWith('/') || path.startsWith("\\\\") || driveAt(start)) &&
            !controls.containsMatchIn(path)) onChange(path)
    }

    private fun driveAt(i: Int): Boolean = i + 2 < size &&
        (data[i].toInt() in 'A'.code..'Z'.code || data[i].toInt() in 'a'.code..'z'.code) &&
        data[i + 1].toInt() == ':'.code && (data[i + 2].toInt() == '/'.code || data[i + 2].toInt() == '\\'.code)

    // Decode once in our private buffer. '+' and literal '%' are not form encoding.
    private fun unescape(start: Int) {
        var read = start
        var write = start
        while (read < size) {
            val byte = data[read++]
            if (byte.toInt() == '%'.code && read + 1 < size) {
                val high = Character.digit(data[read].toInt(), 16)
                val low = Character.digit(data[read + 1].toInt(), 16)
                if (high >= 0 && low >= 0) {
                    data[write++] = (high * 16 + low).toByte()
                    read += 2
                    continue
                }
            }
            data[write++] = byte
        }
        size = write
    }

    private companion object {
        val controls = Regex("[\\p{Cc}\u061c\u200e\u200f\u2028-\u202e\u2066-\u2069\ufeff]")
    }
}
