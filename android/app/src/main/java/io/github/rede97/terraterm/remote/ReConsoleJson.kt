// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.remote

import com.google.gson.Strictness
import com.google.gson.stream.JsonReader
import com.google.gson.stream.JsonToken
import io.github.rede97.terraterm.validDeviceName
import java.io.ByteArrayInputStream
import java.io.IOException
import java.io.InputStreamReader

/** Parse complete frames, never a Reader backed directly by the SSH stream. */
internal object ReConsoleJson {
    private const val MAX_SESSIONS = 4096
    private const val MAX_RECENT = 100
    private const val MAX_ARGS = 4096
    private const val MAX_STRING_BYTES = 256 * 1024

    private fun invalid(): Nothing = throw RemoteError(Failure.Protocol)

    private inline fun <T> decode(bytes: ByteArray, offset: Int = 0, read: JsonReader.() -> T): T {
        if (bytes.size > MAX_STRING_BYTES) boundStrings(bytes)
        val input = ByteArrayInputStream(bytes, offset, bytes.size - offset)
        val json = JsonReader(InputStreamReader(input, Charsets.UTF_8.newDecoder()))
        json.strictness = Strictness.STRICT
        json.nestingLimit = 32
        try {
            val result = json.read()
            if (json.peek() != JsonToken.END_DOCUMENT) invalid()
            return result
        } catch (e: RemoteError) {
            throw e
        } catch (_: IOException) {
            // Includes bad UTF-8, malformed JSON and an unfinished value inside a complete frame.
            invalid()
        } catch (_: IllegalStateException) {
            invalid()
        } catch (_: NumberFormatException) {
            invalid()
        }
    }

    // JsonReader bounds nesting but not a single token's StringBuilder. On large frames
    // limit quoted tokens before decoding (including keys and escaped characters).
    private fun boundStrings(bytes: ByteArray) {
        var start = -1
        var i = 0
        while (i < bytes.size) {
            if (start >= 0 && i - start > MAX_STRING_BYTES) invalid()
            when (bytes[i].toInt()) {
                '"'.code -> start = if (start < 0) i + 1 else -1
                '\\'.code -> if (start >= 0) i++
            }
            i++
        }
    }

    private inline fun JsonReader.fields(read: (String) -> Unit) {
        beginObject()
        val seen = HashSet<String>()
        while (hasNext()) {
            val key = nextName()
            if (key.length > 128 || seen.size >= 64 || !seen.add(key)) invalid()
            read(key)
        }
        endObject()
    }

    private inline fun <T> JsonReader.array(limit: Int, item: JsonReader.() -> T): List<T> {
        beginArray()
        val values = ArrayList<T>()
        while (hasNext()) {
            if (values.size >= limit) invalid()
            values.add(item())
        }
        endArray()
        return values
    }

    private fun JsonReader.text(): String {
        if (peek() != JsonToken.STRING) invalid() // nextString alone also accepts numbers.
        return nextString()
    }

    private fun JsonReader.identifier() = text().also { if (!validDeviceName(it)) invalid() }

    private fun JsonReader.reject(): Nothing = throw RemoteError(
        when (text()) {
            "device access denied" -> Failure.Denied
            "device access revoked" -> Failure.Revoked
            else -> Failure.Service
        },
    )

    fun checkChallenge(bytes: ByteArray, offset: Int) {
        // A JSON denial can be exactly 32 bytes. Conversely, a binary nonce may start with '{'.
        var first = offset
        while (first < bytes.size && bytes[first].toInt().toChar() in " \t\r\n") first++
        if (first < bytes.size && bytes[first].toInt() == '{'.code) {
            try {
                decode(bytes, offset) {
                    fields {
                        if (it == "error" && peek() == JsonToken.STRING) reject()
                        else skipValue()
                    }
                }
            } catch (e: RemoteError) {
                if (e.failure != Failure.Protocol || bytes.size - offset != 32) throw e
                return // Not a JSON object; the challenge is opaque binary.
            }
            invalid()
        }
        if (bytes.size - offset != 32) invalid()
    }

    private inline fun <T : Any> reply(bytes: ByteArray, read: JsonReader.() -> T): T = decode(bytes) {
        var result: T? = null
        fields {
            when (it) {
                "error" -> reject()
                "ok" -> result = read()
                else -> skipValue()
            }
        }
        result ?: invalid()
    }

    fun pending(bytes: ByteArray, name: String): Unit = reply(bytes) {
        var pending = false
        var manage = false
        var unscoped = false
        fields {
            when (it) {
                "pending" -> pending = text() == name
                "role" -> manage = text() == "manage"
                "session" -> { nextNull(); unscoped = true }
                else -> skipValue() // In particular, never use the service's fingerprint.
            }
        }
        if (!pending || !manage || !unscoped) invalid()
    }

    fun acknowledge(bytes: ByteArray): Unit = reply(bytes) {
        if (!nextBoolean()) invalid()
    }

    fun history(bytes: ByteArray): List<Recent> = reply(bytes) {
        val ids = HashSet<String>()
        array(MAX_RECENT) {
            var id: String? = null
            var cwd: String? = null
            var command: List<String>? = null
            fields {
                when (it) {
                    "id" -> id = identifier()
                    "cwd" -> cwd = text().display(1024)
                    "command" -> command = array(MAX_ARGS) { text().display(1024) }
                    else -> skipValue()
                }
            }
            if (!ids.add(id ?: invalid())) invalid()
            val directory = cwd?.takeUnless { it.isBlank() } ?: invalid()
            val argv = command?.takeUnless { it.firstOrNull().isNullOrBlank() } ?: invalid()
            Recent(directory, argv)
        }
    }

    class Watch {
        private val rows = sortedMapOf<String, RemoteSession>()
        private var initialized = false

        fun apply(bytes: ByteArray): List<RemoteSession> {
            var event: String? = null
            var removed: List<String>? = null
            var sessions: List<RemoteSession>? = null
            decode(bytes) {
                fields {
                    when (it) {
                        "error" -> reject()
                        "event" -> event = text()
                        "removed" -> removed = array(MAX_SESSIONS) { identifier() }
                        "sessions" -> sessions = array(MAX_SESSIONS) { row() }
                        else -> skipValue()
                    }
                }
            }
            val deleted = removed ?: invalid()
            val updates = sessions ?: invalid()
            when (event) {
                "initial" -> {
                    if (deleted.isNotEmpty()) invalid()
                    rows.clear()
                }
                "change" -> if (!initialized) invalid()
                else -> invalid()
            }
            // Invalid events terminate the subscription; no partial state is published.
            val seen = HashSet<String>()
            for (name in deleted) {
                if (!seen.add(name)) invalid()
                rows.remove(name)
            }
            for (row in updates) {
                if (!seen.add(row.name)) invalid()
                rows[row.name] = row
                if (rows.size > MAX_SESSIONS) invalid()
            }
            initialized = true
            return rows.values.toList()
        }
    }

    private fun JsonReader.row(): RemoteSession {
        var name: String? = null
        var status: String? = null
        var pid: Long? = null
        var title: String? = null
        fields {
            when (it) {
                "name" -> name = identifier()
                "status" -> status = text()
                "host" -> fields { key ->
                    when (key) {
                        "pid" -> {
                            if (peek() != JsonToken.NUMBER) invalid()
                            pid = nextString().toLongOrNull()?.takeIf { it in 1..0xffff_ffffL } ?: invalid()
                        }
                        "title" -> if (peek() == JsonToken.NULL) nextNull() else {
                            title = text().display(512).trim().ifEmpty { null }
                        }
                        else -> skipValue()
                    }
                }
                else -> skipValue()
            }
        }
        val state = status ?: invalid()
        when (state) {
            "attached", "detached" -> if (pid == null) invalid()
            "exited", "unavailable" -> if (pid != null || title != null) invalid()
            else -> invalid()
        }
        return RemoteSession(name ?: invalid(), state, title, pid)
    }

    // Display metadata is never a command or a path to send back to the host.
    private val controls = Regex("[\\p{Cc}\\p{Cs}\u061c\u200e\u200f\u2028-\u202e\u2066-\u2069\ufeff]")

    private fun String.display(max: Int): String {
        val end = if (length > max && this[max - 1].isHighSurrogate()) max - 1 else minOf(length, max)
        return controls.replace(substring(0, end), " ")
    }
}
