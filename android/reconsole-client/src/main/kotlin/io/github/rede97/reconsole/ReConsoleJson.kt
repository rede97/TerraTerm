// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.reconsole

import com.google.gson.Strictness
import com.google.gson.stream.JsonReader
import com.google.gson.stream.JsonToken
import java.io.ByteArrayInputStream
import java.io.IOException
import java.io.InputStreamReader
import java.io.Reader
import java.io.StringReader

/** Parse complete frames, never a Reader backed directly by the SSH stream. */
internal object ReConsoleJson {
    private const val MAX_SESSIONS = 4096
    private const val MAX_PROFILES = 4096
    private const val MAX_PROFILE_BYTES = 30 * 1024
    private const val MAX_CATALOG_BYTES = 8 * 1024 * 1024
    const val MAX_RECENT_REPLY = MAX_CATALOG_BYTES + 7 // {"ok":...}
    private const val MAX_CATALOG_ARGS = 128 * 1024
    private const val MAX_ARGS = 4096
    private const val MAX_STRING_BYTES = 256 * 1024
    private const val MAX_HISTORY_PAGE = 4 * 1024 * 1024
    const val MAX_HISTORY_REPLY = MAX_HISTORY_PAGE + 7 // {"ok":...}

    private fun invalid(): Nothing = throw RemoteError(Failure.Protocol)

    private inline fun <T> decode(bytes: ByteArray, maxString: Int = MAX_STRING_BYTES, read: JsonReader.() -> T): T {
        if (bytes.size > maxString) boundStrings(bytes, maxString)
        return decode(InputStreamReader(ByteArrayInputStream(bytes), Charsets.UTF_8.newDecoder()), read)
    }

    private inline fun <T> decode(input: Reader, read: JsonReader.() -> T): T {
        val json = JsonReader(input)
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
    private fun boundStrings(bytes: ByteArray, maxString: Int) {
        var start = -1
        var i = 0
        while (i < bytes.size) {
            if (start >= 0 && i - start > maxString) invalid()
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

    private fun JsonReader.identifier() = text().also { if (!validIdentifier(it)) invalid() }

    private inline fun <T : Any> reply(
        bytes: ByteArray, maxString: Int = MAX_STRING_BYTES, read: JsonReader.() -> T,
    ): T = decode(bytes, maxString) {
        var result: T? = null
        fields {
            when (it) {
                "error" -> {
                    if (peek() != JsonToken.STRING) invalid()
                    throw RemoteError(Failure.Service)
                }
                "ok" -> result = read()
                "compression" -> invalid() // Only inside the attach_for ok object.
                else -> skipValue()
            }
        }
        result ?: invalid()
    }

    private val softwareVersion = Regex("[A-Za-z0-9.+-]{1,64}")

    private fun JsonReader.protocolVersion(): ProtocolVersion {
        var major: Int? = null
        var minor: Int? = null
        fields {
            when (it) {
                "major" -> major = unsigned().takeIf { n -> n in 1uL..65535uL }?.toInt() ?: invalid()
                "minor" -> minor = unsigned().takeIf { n -> n <= 65535uL }?.toInt() ?: invalid()
                else -> skipValue()
            }
        }
        return ProtocolVersion(major ?: invalid(), minor ?: invalid())
    }

    private fun JsonReader.readServer(): Negotiated {
        var version: String? = null
        var platform: String? = null
        var protocol: ProtocolVersion? = null
        var capabilities = false
        val names = HashSet<String>()
        fields {
            when (it) {
                "version" -> version = text().takeIf(softwareVersion::matches) ?: invalid()
                "platform" -> platform = identifier()
                "protocol" -> protocol = protocolVersion()
                "capabilities" -> {
                    beginArray()
                    while (hasNext()) if (names.size >= 64 || !names.add(identifier())) invalid()
                    endArray()
                    capabilities = true
                }
                else -> skipValue()
            }
        }
        if (!capabilities) invalid()
        val os = platform ?: invalid()
        val features = Feature.entries.filterTo(mutableSetOf()) { it.wire in names && it.appliesTo(os) }
        return Negotiated(version ?: invalid(), os, protocol ?: invalid(), features)
    }

    fun hello(bytes: ByteArray): Negotiated = decode(bytes) {
        var server: Negotiated? = null
        var error = false
        var code: String? = null
        var remote: ProtocolVersion? = null
        fields {
            when (it) {
                "ok" -> server = readServer()
                "error" -> {
                    if (peek() != JsonToken.STRING) invalid()
                    skipValue() // Never surface text supplied by the server.
                    error = true
                }
                "code" -> code = text()
                "protocol" -> remote = protocolVersion()
                else -> skipValue()
            }
        }
        if (error) {
            if (server != null) invalid()
            if (code == "manager_unavailable") throw RemoteError(Failure.ManagerUnavailable)
            if (code != "protocol_mismatch" && code != "protocol_required") throw RemoteError(Failure.Legacy)
            val offered = remote ?: invalid()
            if (offered.major == ProtocolVersion.CURRENT.major) invalid()
            throw RemoteError(Failure.Incompatible(offered))
        }
        if (code != null || remote != null) invalid()
        val result = server ?: invalid()
        if (result.remote.major != ProtocolVersion.CURRENT.major) throw RemoteError(Failure.Incompatible(result.remote))
        result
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

    fun validSessionId(id: String) = id.length == 32 && id.all { it in '0'..'9' || it in 'a'..'f' || it in 'A'..'F' }

    private fun JsonReader.number(): String {
        if (peek() != JsonToken.NUMBER) invalid()
        return nextString()
    }

    private fun JsonReader.unsigned() = number().toULongOrNull() ?: invalid()
    private fun JsonReader.integer() = number().toIntOrNull() ?: invalid()

    private inline fun <T> JsonReader.optional(read: JsonReader.() -> T): T? {
        if (peek() != JsonToken.NULL) return read()
        nextNull()
        return null
    }

    private fun JsonReader.nonnegativeLong() = optional {
        unsigned().toLong().takeIf { it >= 0 } ?: invalid()
    }

    private fun JsonReader.statusText(): String {
        val value = text()
        if (value.isBlank() || value.codePointCount(0, value.length) > 256 || controls.containsMatchIn(value)) invalid()
        return value
    }

    private fun JsonReader.percent() = optional {
        number().toDouble().takeIf { it in 0.0..100.0 } ?: invalid()
    }

    private fun JsonReader.count(minimum: Int = 0) = optional {
        integer().takeIf { it >= minimum } ?: invalid()
    }

    private fun JsonReader.cpuStatus(): CpuStatus {
        var model: String? = null
        var physical: Int? = null
        var logical: Int? = null
        var usage: Double? = null
        fields {
            when (it) {
                "model" -> model = optional { statusText() }
                "physical_cores" -> physical = count(1)
                "logical_cores" -> logical = count(1)
                "usage_percent" -> usage = percent()
                else -> skipValue()
            }
        }
        return CpuStatus(model, physical, logical, usage)
    }

    private inline fun <T> JsonReader.storage(
        extra: (String) -> Unit,
        build: (Long?, Long?) -> T,
    ): T {
        var used: Long? = null
        var total: Long? = null
        fields {
            when (it) {
                "used_bytes" -> used = nonnegativeLong()
                "total_bytes" -> total = nonnegativeLong()
                else -> extra(it)
            }
        }
        val capacity = total
        if (capacity != null && (used ?: 0L) > capacity) invalid()
        return build(used, capacity)
    }

    private fun JsonReader.gpuStatus(): GpuStatus {
        var name: String? = null
        var usage: Double? = null
        return storage({
            when (it) {
                "name" -> name = statusText()
                "usage_percent" -> usage = percent()
                else -> skipValue()
            }
        }) { used, total -> GpuStatus(name ?: invalid(), usage, used, total) }
    }

    private fun JsonReader.managerStatus(): ManagerStatus {
        var namespace: String? = null
        var version: String? = null
        var pid: Long? = null
        var uptime: Long? = null
        var sessions: Int? = null
        var attached: Int? = null
        var detached: Int? = null
        fields {
            when (it) {
                "namespace" -> namespace = identifier()
                "version" -> version = text().takeIf(softwareVersion::matches) ?: invalid()
                "pid" -> pid = readPid()
                "uptime_seconds" -> uptime = nonnegativeLong()
                "sessions" -> sessions = count()
                "attached" -> attached = count()
                "detached" -> detached = count()
                else -> skipValue()
            }
        }
        if (sessions == null) {
            if (attached != null || detached != null) invalid()
        } else if (sessions?.toLong() != (attached ?: invalid()).toLong() + (detached ?: invalid())) invalid()
        return ManagerStatus(namespace ?: invalid(), version ?: invalid(), pid ?: invalid(),
            uptime ?: invalid(), sessions, attached, detached)
    }

    fun status(bytes: ByteArray): HostStatus = decode(bytes) {
        var event = false
        var sampled: Long? = null
        var hostname: String? = null
        var os: String? = null
        var arch: String? = null
        var uptime: Long? = null
        var cpu: CpuStatus? = null
        var memory: MemoryStatus? = null
        var gpus: List<GpuStatus>? = null
        var manager: ManagerStatus? = null
        fields {
            when (it) {
                "event" -> event = text() == "status"
                "sampled_at_ms" -> sampled = nonnegativeLong()
                "hostname" -> hostname = optional { statusText() }
                "os" -> os = optional { statusText() }
                "arch" -> arch = optional { statusText() }
                "uptime_seconds" -> uptime = nonnegativeLong()
                "cpu" -> cpu = cpuStatus()
                "memory" -> memory = storage({ skipValue() }, ::MemoryStatus)
                "gpus" -> gpus = array(64) { gpuStatus() }
                "manager" -> manager = managerStatus()
                "error", "ok" -> invalid()
                else -> skipValue()
            }
        }
        if (!event) invalid()
        HostStatus(sampled ?: invalid(), hostname, os, arch, uptime, cpu ?: invalid(),
            memory ?: invalid(), gpus ?: invalid(), manager ?: invalid())
    }

    fun view(bytes: ByteArray, requestedView: Boolean, compressed: Boolean): ViewCapabilities = reply(bytes) {
        if (peek() == JsonToken.BOOLEAN) {
            if (compressed || !nextBoolean()) invalid()
            return@reply ViewCapabilities()
        }
        var id: String? = null
        var activity = false
        var zstd = false
        fields {
            when (it) {
                "compression" -> {
                    if (text() != Feature.Zstd.wire) invalid()
                    zstd = true
                }
                "scrollback" -> {
                    var version: Int? = null
                    fields { field ->
                        when (field) {
                            "version" -> version = integer()
                            "session_id" -> id = text()
                            else -> skipValue()
                        }
                    }
                    if (version != 1 || !validSessionId(id ?: invalid())) invalid()
                }
                "activity" -> {
                    if (integer() != 1) invalid()
                    activity = true
                }
                else -> skipValue()
            }
        }
        val framed = id != null || activity
        if (zstd != compressed || (framed && !requestedView) || (!framed && !zstd)) invalid()
        ViewCapabilities(id, activity)
    }

    private fun JsonReader.historyColor(): Int {
        val value = integer()
        if (value !in -1..255 && value !in 0x01000000..0x01ffffff) invalid()
        return value
    }

    private fun JsonReader.historyLine(charge: (Int) -> Unit): HistoryLine {
        var id: ULong? = null
        var content: String? = null
        var wrapped: Boolean? = null
        var runs: List<HistoryRun> = emptyList()
        fields {
            when (it) {
                "line_id" -> id = unsigned()
                "text" -> content = text()
                "wrapped" -> wrapped = nextBoolean()
                "runs" -> runs = array(MAX_HISTORY_PAGE / 12) {
                    beginArray()
                    val offset = integer()
                    val flags = integer()
                    if (offset < 0 || flags !in 0..0x5ff) invalid()
                    val run = HistoryRun(offset, flags, historyColor(), historyColor(), historyColor())
                    endArray()
                    run
                }
                else -> skipValue()
            }
        }
        val text = content ?: invalid()
        var run = 0
        var bytes = 0
        var i = 0
        while (i < text.length) {
            val point = text.codePointAt(i)
            if (Character.isISOControl(point) || point in 0xd800..0xdfff) invalid()
            if (run < runs.size && runs[run].start == bytes) runs[run++].start = i
            bytes += when {
                point < 0x80 -> 1
                point < 0x800 -> 2
                point < 0x10000 -> 3
                else -> 4
            }
            i += Character.charCount(point)
        }
        // Duplicates, out-of-order changes and offsets inside a scalar cannot all have matched.
        if (run != runs.size) invalid()
        charge(bytes + runs.size * 20)
        return HistoryLine(id ?: invalid(), text, wrapped ?: invalid(), runs)
    }

    // A single oversized row is allowed to guarantee forward progress, within the frame cap.
    fun history(bytes: ByteArray, query: HistoryQuery): List<HistoryLine> = reply(bytes, MAX_HISTORY_PAGE) {
        var session: String? = null
        var sequence: ULong? = null
        var generation: ULong? = null
        var first: ULong? = null
        var next: ULong? = null
        var lines: List<HistoryLine>? = null
        var payload = 0
        var count = 0
        fields {
            when (it) {
                "session_id" -> session = text()
                "sequence" -> sequence = unsigned()
                "generation" -> generation = unsigned()
                "oldest_line_id" -> first = unsigned()
                "next_line_id" -> next = unsigned()
                "lines" -> lines = array(PAGE_ROWS) {
                    historyLine { size ->
                        payload += size
                        if (++count > 1 && payload > 128 * 1024) invalid()
                    }
                }
                else -> skipValue()
            }
        }
        val oldest = first ?: invalid()
        val end = next ?: invalid()
        val page = lines ?: invalid()
        if (session != query.sessionId || sequence == null || generation == null || oldest > end) invalid()
        val stale = generation != query.generation || query.before <= oldest || query.before > end
        if (page.isEmpty() != stale) invalid()
        var cursor = query.before
        for (i in page.indices.reversed()) {
            if (cursor <= oldest || page[i].id != --cursor) invalid()
        }
        page
    }

    // These strings are sent back verbatim. Reject unsafe values instead of applying display().
    private val unpairedSurrogate = Regex("\\p{Cs}")

    fun validPath(path: String): Boolean =
        (path.startsWith('/') || drive.containsMatchIn(path)) && !controls.containsMatchIn(path)

    private fun JsonReader.pathText() = text().also { if (!validPath(it)) invalid() }

    fun home(bytes: ByteArray): String = reply(bytes) {
        var path: String? = null
        fields { if (it == "path") path = pathText() else skipValue() }
        path ?: invalid()
    }

    private fun String.validArgument() = '\u0000' !in this && !unpairedSurrogate.containsMatchIn(this)

    // UTF-8 bytes inside a JSON string, including escapes. Don't build and encode a second
    // copy of every profile while reading a catalog or checking an edit.
    private fun String.escapedBytes(): Int {
        var bytes = 0
        for (c in this) bytes += when (c) {
            '"', '\\', '\b', '\u000c', '\n', '\r', '\t' -> 2
            in '\u0000'..'\u001f', '\u2028', '\u2029' -> 6
            in '\u0020'..'\u007f' -> 1
            in '\u0080'..'\u07ff', in '\ud800'..'\udfff' -> 2 // Four bytes per surrogate pair.
            else -> 3
        }
        return bytes
    }

    fun profileBytes(profile: ShellProfile): Int? {
        val alias = profile.name
        if (alias.isEmpty() || alias.length > 128 || alias.first().isWhitespace() || alias.last().isWhitespace() ||
            alias.codePointCount(0, alias.length) > 64 || controls.containsMatchIn(alias)) return null
        val argv = profile.command
        if (argv.size !in 1..MAX_ARGS) return null
        val program = argv.first()
        if (program.length > MAX_PROFILE_BYTES || program.isBlank() || controls.containsMatchIn(program)) return null
        var bytes = """{"name":"","command":[]}""".length + alias.escapedBytes() - 1
        for (arg in argv) {
            if (arg.length > MAX_PROFILE_BYTES - bytes || !arg.validArgument()) return null
            bytes += arg.escapedBytes() + 3 // Quoted value and comma, except before the first value.
            if (bytes > MAX_PROFILE_BYTES) return null
        }
        return bytes
    }

    private fun JsonReader.profile(kind: ProfileKind): ShellProfile {
        var name: String? = null
        var command: List<String>? = null
        fields {
            when (it) {
                "name" -> name = text()
                "command" -> command = array(MAX_ARGS) { text() }
                else -> skipValue()
            }
        }
        return ShellProfile(name ?: invalid(), command ?: invalid(), kind)
    }

    fun catalog(bytes: ByteArray, legacyHome: () -> String): ShellCatalog {
        var home: String? = null
        var history: Boolean? = null
        var remaining = MAX_PROFILES
        var args = MAX_CATALOG_ARGS
        var savedBytes = 1 // Opening bracket; count a separator or the closing bracket per entry.
        fun JsonReader.entry(kind: ProfileKind): ShellProfile {
            if (remaining == 0) invalid()
            remaining--
            val entry = profile(kind)
            val bytes = profileBytes(entry) ?: invalid()
            if (kind == ProfileKind.Saved) {
                savedBytes += bytes + 1
                if (savedBytes > MAX_CATALOG_BYTES) invalid()
            }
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

    private val portName = Regex("[Cc][Oo][Mm][1-9][0-9]{0,4}")

    // The registration's second argument is private JSON. Retain only a validated COM name.
    private fun serialPort(settings: String): String = decode(StringReader(settings)) {
        var port: String? = null
        fields { if (it == "port") port = text() else skipValue() }
        val name = port ?: invalid()
        if (!portName.matches(name) || name.substring(3).toInt() > 65535) invalid()
        name.uppercase()
    }

    private fun JsonReader.recentProgram(): String {
        beginArray()
        val first = text()
        if (first == SERIAL_PROFILE || !first.validArgument()) invalid()
        val program = if (first.serialRegistration()) {
            serialPort(text())
        } else {
            var count = 1
            while (hasNext()) if (++count > MAX_ARGS || !text().validArgument()) invalid()
            first.display(4096).trim().ifEmpty { invalid() }
        }
        endArray()
        return program
    }

    fun recent(bytes: ByteArray): List<RecentLaunch> = reply(bytes) {
        val ids = HashSet<String>()
        array(100) {
            var id: String? = null
            var program: String? = null
            var directory: String? = null
            var lastUsed: Long? = null
            fields {
                when (it) {
                    "id" -> id = identifier().also { key -> if (!ids.add(key)) invalid() }
                    "command" -> program = recentProgram()
                    "cwd" -> {
                        val path = text()
                        if (!path.startsWith('/') && !path.startsWith("\\\\") && !drive.containsMatchIn(path)) invalid()
                        directory = path.display(4096)
                    }
                    "history" -> unsigned()
                    "last_used_ms" -> lastUsed = nonnegativeLong()
                    else -> skipValue()
                }
            }
            RecentLaunch(id ?: invalid(), program ?: invalid(), directory ?: invalid(), lastUsed)
        }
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
            var named: Boolean? = null
            fields {
                when (it) {
                    "name" -> name = identifier()
                    "auto_remove" -> named = !nextBoolean()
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
            val label = SessionLabel(profile = profile ?: program, directory = directory,
                launchDirectory = directory != null, named = named)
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

    // Only the explicit, one-shot info parser allocates these fields. Neither watch
    // nor launch acknowledgements should retain an argv or a client's identity.
    private class DetailFields {
        var cols: Int? = null
        var rows: Int? = null
        var attached: Boolean? = null
        var history: SessionHistory? = null
        var launchDirectory: String? = null
        var named: Boolean? = null
        var command: List<String>? = null
        var occupant: SessionOccupant? = null
        var observers: Int? = null
    }

    private fun JsonReader.sessionHistory(): SessionHistory {
        var budgetRows: Long? = null
        var storedRows: Long? = null
        var budgetBytes: Long? = null
        var storedBytes: Long? = null
        fields {
            when (it) {
                "budget_rows" -> budgetRows = nonnegativeLong()
                "stored_rows" -> storedRows = nonnegativeLong()
                "budget_bytes" -> budgetBytes = nonnegativeLong()
                "stored_bytes" -> storedBytes = nonnegativeLong()
                else -> skipValue()
            }
        }
        return SessionHistory(budgetRows, storedRows, budgetBytes, storedBytes)
    }

    private fun JsonReader.occupant(): SessionOccupant {
        var name: String? = null
        var app: String? = null
        var platform: String? = null
        fields {
            when (it) {
                "name" -> name = identifier()
                "app" -> app = identifier()
                "platform" -> platform = identifier()
                else -> skipValue()
            }
        }
        return SessionOccupant(name ?: invalid(), app ?: invalid(), platform ?: invalid())
    }

    private fun JsonReader.detailField(key: String, detail: DetailFields) {
        when (key) {
            "cwd" -> detail.launchDirectory = hint(4096)
            "auto_remove" -> detail.named = !nextBoolean()
            "command" -> {
                // A launch request can contain more arguments than a saved profile.
                val argv = array(65536) { text().also { if (!it.validArgument()) invalid() } }
                if (argv.firstOrNull().isNullOrEmpty()) invalid()
                detail.command = argv
            }
            "occupant" -> detail.occupant = optional { occupant() }
            "observers" -> detail.observers = count()
            else -> skipValue()
        }
    }

    fun detail(bytes: ByteArray, target: SessionRef, canObserve: Boolean): SessionDetail = reply(bytes) {
        val d = DetailFields()
        val session = row(d)
        if (session.name != target.name || session.pid != target.pid) throw RemoteError(Failure.Service)
        val occupied = session.status == "attached"
        if (d.attached?.let { it != occupied } == true || (!occupied && d.occupant != null)) invalid()
        SessionDetail(target, session.status, session.startedAtMs, d.cols ?: invalid(), d.rows ?: invalid(),
            session.title, session.directory, d.launchDirectory, d.named, session.profile,
            d.command ?: invalid(), d.occupant, d.history, canObserve, d.observers)
    }

    private fun JsonReader.row(detail: DetailFields? = null): RemoteSession {
        var name: String? = null
        var status: String? = null
        var pid: Long? = null
        var title: String? = null
        var directory: String? = null
        var profile: String? = null
        var startedAtMs: Long? = null
        var hostName: String? = null
        fields {
            when (it) {
                "name" -> name = identifier()
                "status" -> status = text()
                "host" -> fields { key ->
                    when (key) {
                        "pid" -> pid = readPid()
                        "started_at_ms" -> startedAtMs = nonnegativeLong()
                        "title" -> if (peek() == JsonToken.NULL) nextNull() else title = windowTitle(text())
                        "cwd" -> directory = hint(4096)
                        "profile" -> profile = hint(128)
                        else -> if (detail == null) skipValue() else when (key) {
                            "name" -> hostName = identifier()
                            "attached" -> detail.attached = nextBoolean()
                            "cols" -> detail.cols = integer().takeIf { n -> n in 2..500 } ?: invalid()
                            "rows" -> detail.rows = integer().takeIf { n -> n in 2..300 } ?: invalid()
                            "history" -> detail.history = optional { sessionHistory() }
                            else -> skipValue()
                        }
                    }
                }
                else -> if (detail == null) skipValue() else detailField(it, detail)
            }
        }
        if (hostName != null && hostName != name) invalid()
        val state = status ?: invalid()
        when (state) {
            "attached", "detached" -> if (pid == null) invalid()
            "exited", "unavailable" -> if (pid != null || title != null || directory != null ||
                profile != null || startedAtMs != null) invalid()
            else -> invalid()
        }
        return RemoteSession(name ?: invalid(), state, title, pid, directory, profile, startedAtMs)
    }

}

// Display metadata is never a command or a path to send back to the host.
private val controls = Regex("[\\p{Cc}\\p{Cs}\u061c\u200e\u200f\u2028-\u202e\u2066-\u2069\ufeff]")
private val drive = Regex("^[a-zA-Z]:[/\\\\]")

private fun String.display(max: Int): String {
    val end = if (length > max && this[max - 1].isHighSurrogate()) max - 1 else minOf(length, max)
    return controls.replace(substring(0, end), " ")
}

/** Sanitize a terminal title and suppress the initial Windows host executable path. */
fun windowTitle(value: String?): String? {
    val title = value?.display(512)?.trim()?.takeIf { it.isNotEmpty() } ?: return null
    return title.takeUnless {
        (drive.containsMatchIn(it) || it.startsWith("\\\\")) &&
            it.substringAfterLast('\\').substringAfterLast('/').equals("OpenConsole.exe", ignoreCase = true)
    }
}
