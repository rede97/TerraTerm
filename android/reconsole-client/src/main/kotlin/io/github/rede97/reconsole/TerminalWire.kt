// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.reconsole

import com.google.gson.JsonArray
import com.google.gson.JsonObject
import java.io.OutputStream
import java.nio.ByteBuffer
import java.nio.ByteOrder

enum class ProfileKind { Login, Saved, Discovered }

// Expanded registrations and the legacy COM helper carry settings, not shell arguments.
internal fun String.serialRegistration(): Boolean {
    if (this == "reconsole:serial:v1") return true
    val helper = "terraterm-serial.exe"
    if (!endsWith(helper, ignoreCase = true)) return false
    val start = length - helper.length
    return start == 0 || this[start - 1] == '/' || this[start - 1] == '\\'
}

internal const val SERIAL_PROFILE = "reconsole:serial-profile:v1"

data class ShellProfile(val name: String, val command: List<String>, val kind: ProfileKind) {
    internal val serial get() = command.first() == SERIAL_PROFILE || command.first().serialRegistration()

    override fun toString() = "ShellProfile(name=$name, kind=$kind)"
}

fun ShellProfile.validTemplate() = kind == ProfileKind.Saved && ReConsoleJson.profileBytes(this) != null && !serial

private fun ShellProfile.argv() = JsonArray(command.size).apply {
    for (arg in command) add(arg)
}

private fun ShellProfile.template(): JsonObject {
    require(validTemplate())
    return JsonObject().apply {
        addProperty("name", name)
        add("command", argv())
    }
}

data class ShellCatalog(val home: String, val history: Boolean, val profiles: List<ShellProfile>) {
    fun validDirectory(path: String) = ReConsoleJson.validPath(path) && path.startsWith('/') == home.startsWith('/')
}

data class SessionRef(val name: String, val pid: Long)

/** Display metadata only. Replay uses the opaque ID, never the program or directory. */
data class RecentLaunch(val id: String, val program: String, val directory: String, val lastUsedMs: Long?)

/** Opens and closes each channel itself, including a separate home lookup for older catalogs. */
fun ReConsole.catalog(open: () -> Bridge): ShellCatalog {
    val reply = open().use { bridge ->
        request(bridge, "profile.list") { addProperty("launcher", true) }.input.frame()
    }
    return ReConsoleJson.catalog(reply) {
        open().use { bridge -> ReConsoleJson.home(request(bridge, "fs.home").input.frame(64 * 1024)) }
    }
}

/** Send the observed snapshot verbatim; a conflict requires refreshing the catalog. */
fun ReConsole.saveProfile(bridge: Bridge, original: ShellProfile?, replacement: ShellProfile) {
    val old = original?.template()
    val profile = replacement.template()
    val reply = request(bridge, if (old == null) "profile.create" else "profile.update") {
        if (old != null) add("old", old)
        add("profile", profile)
    }
    ReConsoleJson.acknowledge(reply.input.frame(64 * 1024))
}

fun ReConsole.removeProfile(bridge: Bridge, original: ShellProfile) {
    val old = original.template()
    val reply = request(bridge, "profile.remove") { add("old", old) }
    ReConsoleJson.acknowledge(reply.input.frame(64 * 1024))
}

fun ReConsole.recent(bridge: Bridge): List<RecentLaunch> =
    ReConsoleJson.recent(request(bridge, "recent.list").input.frame(ReConsoleJson.MAX_RECENT_REPLY))

fun ReConsole.replay(bridge: Bridge, id: String, compression: Compression = Compression.Auto): SessionRef {
    require(validIdentifier(id))
    val reply = request(bridge, "recent.start", compression) { addProperty("id", id) }
    return ReConsoleJson.launched(reply.input.frame())
}

fun ReConsole.launch(
    bridge: Bridge,
    catalog: ShellCatalog,
    profile: ShellProfile,
    cwd: String,
    compression: Compression = Compression.Auto,
): SessionRef {
    require(profile in catalog.profiles && !profile.serial)
    require(catalog.validDirectory(cwd))
    val saved = profile.kind == ProfileKind.Saved
    val reply = request(bridge, if (saved) "profile.start" else "start", compression) {
        addProperty("history_default", true)
        addProperty("history", "0")
        addProperty("cwd", cwd)
        if (saved) {
            addProperty("alias", profile.name)
        } else {
            add("command", profile.argv())
        }
    }
    return ReConsoleJson.launched(reply.input.frame())
}

private fun requireGrid(cols: Int, rows: Int) = require(cols in 2..500 && rows in 2..300)

internal fun SessionRef.validate() = require(validIdentifier(name) && pid in 1..0xffff_ffffL)

/** The caller retains the interactive channel. Never infer record framing from the first VT bytes. */
fun ReConsole.attach(
    bridge: Bridge,
    target: SessionRef,
    cols: Int,
    rows: Int,
    compression: Compression = Compression.Auto,
    sshCompressed: Boolean = false,
): TerminalReader {
    target.validate()
    requireGrid(cols, rows)
    var compressed = false
    val reply = request(bridge, "attach_for", compression) { server ->
        addProperty("name", target.name)
        addProperty("pid", target.pid)
        addProperty("cols", cols)
        addProperty("rows", rows)
        if (Feature.Scrollback in server.features) addProperty("view", 1)
        compressed = when (compression) {
            Compression.Off -> false
            Compression.Auto -> !sshCompressed && Feature.Zstd in server.features
            Compression.On -> true
        }
        if (compressed) addProperty("compression", Feature.Zstd.wire)
    }
    val ack = reply.input.frame(64 * 1024)
    val view = ReConsoleJson.view(ack, Feature.Scrollback in reply.server.features, compressed)
    return TerminalReader(reply.input, view, compressed)
}

fun ReConsole.historyPage(
    bridge: Bridge,
    target: SessionRef,
    query: HistoryQuery,
    compression: Compression = Compression.Auto,
    sshCompressed: Boolean = false,
): List<HistoryLine> {
    target.validate()
    require(ReConsoleJson.validSessionId(query.sessionId))
    val reply = request(bridge, "history.page", compression, sshCompressed) {
        addProperty("name", target.name)
        addProperty("pid", target.pid)
        addProperty("session_id", query.sessionId)
        addProperty("generation", query.generation.toString().toBigInteger())
        addProperty("before", query.before.toString().toBigInteger())
        addProperty("rows", PAGE_ROWS)
    }
    return ReConsoleJson.history(reply.dataFrame(ReConsoleJson.MAX_HISTORY_REPLY), query)
}

/** Single writer for an attached channel. The 64 KiB frame limit includes the input tag. */
class TerminalWriter(private val out: OutputStream) {
    private val header = ByteBuffer.allocate(9).order(ByteOrder.LITTLE_ENDIAN)

    fun input(bytes: ByteArray) {
        var offset = 0
        while (offset < bytes.size) {
            val count = minOf(65535, bytes.size - offset)
            header.putInt(0, count + 1).put(4, 0)
            out.write(header.array(), 0, 5)
            out.write(bytes, offset, count)
            out.flush()
            offset += count
        }
    }

    fun resize(cols: Int, rows: Int) {
        requireGrid(cols, rows)
        header.putInt(0, 5).put(4, 1).putShort(5, cols.toShort()).putShort(7, rows.toShort())
        out.write(header.array())
        out.flush()
    }

    fun detach() {
        header.putInt(0, 0)
        out.write(header.array(), 0, 4)
        out.flush()
    }
}
