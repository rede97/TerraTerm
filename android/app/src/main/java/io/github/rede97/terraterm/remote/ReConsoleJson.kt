// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.remote

import com.google.gson.Strictness
import com.google.gson.stream.JsonReader
import com.google.gson.stream.JsonToken
import io.github.rede97.terraterm.HostPlatform
import io.github.rede97.terraterm.validDeviceName
import java.io.ByteArrayInputStream
import java.io.IOException
import java.io.InputStreamReader

/** Parse complete frames, never a Reader backed directly by the SSH stream. */
internal object ReConsoleJson {
    private const val MAX_SESSIONS = 4096
    private const val MAX_RECENT = 100
    private const val MAX_PROFILES = 4096
    private const val MAX_CATALOG_ARGS = 128 * 1024
    private const val MAX_ARGS = 4096
    private const val MAX_STRING_BYTES = 256 * 1024

    private fun invalid(): Nothing = throw RemoteError(Failure.Protocol)

    private inline fun <T> decode(bytes: ByteArray, read: JsonReader.() -> T): T {
        if (bytes.size > MAX_STRING_BYTES) boundStrings(bytes)
        val input = ByteArrayInputStream(bytes)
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

    private inline fun <T : Any> reply(bytes: ByteArray, read: JsonReader.() -> T): T = decode(bytes) {
        var result: T? = null
        fields {
            when (it) {
                "error" -> {
                    if (peek() != JsonToken.STRING) invalid()
                    throw RemoteError(Failure.Service)
                }
                "ok" -> result = read()
                else -> skipValue()
            }
        }
        result ?: invalid()
    }

    fun installation(bytes: ByteArray, fingerprint: String): Boolean = reply(bytes) {
        var added: Boolean? = null
        var matches = false
        fields {
            when (it) {
                "added" -> added = nextBoolean()
                "fingerprint" -> matches = text() == fingerprint
                else -> skipValue()
            }
        }
        if (!matches) invalid()
        added ?: invalid()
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

    // These strings are sent back verbatim. Reject unsafe values instead of applying display().
    private val drive = Regex("^[a-zA-Z]:[/\\\\]")
    private val unpairedSurrogate = Regex("\\p{Cs}")

    fun validPath(path: String): Boolean =
        (path.startsWith('/') || drive.containsMatchIn(path)) && !controls.containsMatchIn(path)

    private fun JsonReader.pathText() = text().also { if (!validPath(it)) invalid() }

    fun home(bytes: ByteArray): String = reply(bytes) {
        var path: String? = null
        fields { if (it == "path") path = pathText() else skipValue() }
        path ?: invalid()
    }

    private fun JsonReader.profile(kind: ProfileKind): ShellProfile {
        var name: String? = null
        var command: List<String>? = null
        fields {
            when (it) {
                "name" -> name = text()
                "command" -> command = array(MAX_ARGS) {
                    text().also { if ('\u0000' in it || unpairedSurrogate.containsMatchIn(it)) invalid() }
                }
                else -> skipValue()
            }
        }
        val alias = name ?: invalid()
        if (alias.isEmpty() || alias.trim() != alias || alias.codePointCount(0, alias.length) > 64 ||
            controls.containsMatchIn(alias)) invalid()
        val argv = command ?: invalid()
        val program = argv.firstOrNull() ?: invalid()
        if (program.isBlank() || controls.containsMatchIn(program) ||
            argv.sumOf { it.length + 3 } > 30 * 1024) invalid()
        return ShellProfile(alias, argv, kind)
    }

    fun catalog(bytes: ByteArray, legacyHome: () -> String): ShellCatalog {
        var home: String? = null
        var history: Boolean? = null
        var remaining = MAX_PROFILES
        var args = MAX_CATALOG_ARGS
        fun JsonReader.entry(kind: ProfileKind): ShellProfile {
            if (remaining == 0) invalid()
            remaining--
            val entry = profile(kind)
            args -= entry.command.size
            if (args < 0) invalid()
            return entry
        }
        fun JsonReader.group(kind: ProfileKind): List<ShellProfile> {
            val aliases = HashSet<String>()
            return array(remaining) {
                entry(kind).also { if (!aliases.add(it.name.lowercase())) invalid() }
            }
        }

        val profiles = reply(bytes) {
            if (peek() == JsonToken.BEGIN_ARRAY) return@reply group(ProfileKind.Saved).filterNot { it.serial }
            var hasLogin = false
            var login: ShellProfile? = null
            var saved: List<ShellProfile>? = null
            var discovered: List<ShellProfile>? = null
            fields {
                when (it) {
                    "home" -> home = pathText()
                    "history" -> history = nextBoolean()
                    "login" -> {
                        hasLogin = true
                        if (peek() == JsonToken.NULL) nextNull() else login = entry(ProfileKind.Login)
                    }
                    "saved" -> saved = group(ProfileKind.Saved)
                    "discovered" -> discovered = group(ProfileKind.Discovered)
                    else -> skipValue()
                }
            }
            val directory = home ?: invalid()
            if (!hasLogin || history == null) invalid()
            buildList<ShellProfile> {
                login?.takeUnless { it.serial }?.let { add(it) }
                (saved ?: invalid()).filterNotTo(this) { it.serial }
                (discovered ?: invalid()).filterNotTo(this) { it.serial }
                for (entry in this) {
                    if (entry.kind == ProfileKind.Saved) continue
                    val program = entry.command.first()
                    if (!validPath(program) || program.startsWith('/') != directory.startsWith('/')) invalid()
                }
            }
        }
        // Only a complete, valid array response permits a second request, outside decode().
        val directory = home ?: legacyHome()
        val windows = !directory.startsWith('/')
        val shells = if (home == null && profiles.isEmpty()) {
            listOf(if (windows) {
                ShellProfile("PowerShell", listOf("""C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe"""),
                    ProfileKind.Discovered)
            } else {
                ShellProfile("sh", listOf("/bin/sh"), ProfileKind.Login)
            })
        } else profiles
        return ShellCatalog(directory, history ?: windows, shells)
    }

    fun launched(bytes: ByteArray): SessionRef = reply(bytes) {
        val session = row()
        SessionRef(session.name, session.pid ?: throw RemoteError(Failure.Service))
    }

    private fun JsonReader.readPid(): Long {
        if (peek() != JsonToken.NUMBER) invalid()
        return nextString().toLongOrNull()?.takeIf { it in 1..0xffff_ffffL } ?: invalid()
    }

    private fun JsonReader.hint(limit: Int): String? {
        if (peek() == JsonToken.NULL) {
            nextNull()
            return null
        }
        return text().display(limit).trim().ifEmpty { null }
    }

    // A Windows console initially reports its host executable until the shell sets a real title.
    fun windowTitle(value: String?): String? {
        val title = value?.display(512)?.trim()?.takeIf { it.isNotEmpty() } ?: return null
        return title.takeUnless {
            (drive.containsMatchIn(it) || it.startsWith("\\\\")) &&
                it.substringAfterLast('\\').substringAfterLast('/').equals("OpenConsole.exe", ignoreCase = true)
        }
    }

    /** Only retain launch labels. Never cache command arguments or a stale window title from list. */
    fun labels(bytes: ByteArray): Map<SessionRef, SessionLabel> = reply(bytes) {
        val entries = mutableMapOf<SessionRef, SessionLabel>()
        beginArray()
        var count = 0
        while (hasNext()) {
            if (++count > MAX_SESSIONS) invalid()
            var name: String? = null
            var pid: Long? = null
            var profile: String? = null
            var program: String? = null
            var directory: String? = null
            fields {
                when (it) {
                    "name" -> name = identifier()
                    "cwd" -> directory = hint(4096)
                    "command" -> {
                        beginArray()
                        if (hasNext()) {
                            program = text().substringAfterLast('/').substringAfterLast('\\')
                                .display(128).trim().ifEmpty { null }
                        }
                        while (hasNext()) skipValue()
                        endArray()
                    }
                    "host" -> if (peek() == JsonToken.NULL) nextNull() else fields { key ->
                        when (key) {
                            "pid" -> pid = readPid()
                            "profile" -> profile = hint(128)
                            else -> skipValue()
                        }
                    }
                    else -> skipValue()
                }
            }
            val target = SessionRef(name ?: invalid(), pid ?: continue)
            val label = SessionLabel(profile = profile ?: program, directory = directory, launchDirectory = directory != null)
            if (entries.put(target, label) != null) invalid()
        }
        endArray()
        entries
    }

    class Watch(private val platformHint: HostPlatform? = null) {
        private val rows = sortedMapOf<String, RemoteSession>()
        private var initialized = false
        var platform: HostPlatform? = null
            private set

        fun apply(bytes: ByteArray): List<RemoteSession> {
            var event: String? = null
            var reportedPlatform = platformHint
            var distro: String? = null
            var removed: List<String>? = null
            var sessions: List<RemoteSession>? = null
            decode(bytes) {
                fields {
                    when (it) {
                        "error" -> throw RemoteError(Failure.Service)
                        "event" -> event = text()
                        "platform" -> reportedPlatform = if (peek() == JsonToken.STRING) {
                            HostPlatform.parse(text())
                        } else {
                            skipValue()
                            null
                        }
                        "distro" -> if (peek() == JsonToken.STRING) distro = text() else skipValue()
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
            if (event == "initial") {
                platform = if (reportedPlatform == HostPlatform.Linux) {
                    distro?.let(HostPlatform::linux)
                        ?: platformHint?.takeIf { it.distro != null } ?: HostPlatform.Linux
                } else reportedPlatform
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
        var directory: String? = null
        var profile: String? = null
        fields {
            when (it) {
                "name" -> name = identifier()
                "status" -> status = text()
                "host" -> fields { key ->
                    when (key) {
                        "pid" -> pid = readPid()
                        "title" -> if (peek() == JsonToken.NULL) nextNull() else title = windowTitle(text())
                        "cwd" -> directory = hint(4096)
                        "profile" -> profile = hint(128)
                        else -> skipValue()
                    }
                }
                else -> skipValue()
            }
        }
        val state = status ?: invalid()
        when (state) {
            "attached", "detached" -> if (pid == null) invalid()
            "exited", "unavailable" -> if (pid != null || title != null || directory != null || profile != null) invalid()
            else -> invalid()
        }
        return RemoteSession(name ?: invalid(), state, title, pid, directory, profile)
    }

    // Display metadata is never a command or a path to send back to the host.
    private val controls = Regex("[\\p{Cc}\\p{Cs}\u061c\u200e\u200f\u2028-\u202e\u2066-\u2069\ufeff]")

    private fun String.display(max: Int): String {
        val end = if (length > max && this[max - 1].isHighSurrogate()) max - 1 else minOf(length, max)
        return controls.replace(substring(0, end), " ")
    }
}
