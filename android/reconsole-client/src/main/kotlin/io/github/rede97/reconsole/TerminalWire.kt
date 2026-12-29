// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.reconsole

import com.google.gson.JsonArray
import java.io.OutputStream
import java.nio.ByteBuffer
import java.nio.ByteOrder

enum class ProfileKind { Login, Saved, Discovered }

data class ShellProfile(val name: String, val command: List<String>, val kind: ProfileKind) {
    // Current templates, expanded registrations and the legacy COM helper all require a port.
    internal val serial: Boolean get() {
        val program = command.first()
        if (program == "reconsole:serial-profile:v1" || program == "reconsole:serial:v1") return true
        val helper = "terraterm-serial.exe"
        if (!program.endsWith(helper, ignoreCase = true)) return false
        val start = program.length - helper.length
        return start == 0 || program[start - 1] == '/' || program[start - 1] == '\\'
    }

    override fun toString() = "ShellProfile(name=$name, kind=$kind)"
}

data class ShellCatalog(val home: String, val history: Boolean, val profiles: List<ShellProfile>) {
    fun validDirectory(path: String) = ReConsoleJson.validPath(path) && path.startsWith('/') == home.startsWith('/')
}

data class SessionRef(val name: String, val pid: Long)

/** Opens and closes each channel itself, including a separate home lookup for older catalogs. */
fun ReConsole.catalog(open: () -> Bridge): ShellCatalog {
    val reply = open().use { bridge ->
        request(bridge, "profile.list") { addProperty("launcher", true) }.input.frame()
    }
    return ReConsoleJson.catalog(reply) {
        open().use { bridge -> ReConsoleJson.home(request(bridge, "fs.home").input.frame(64 * 1024)) }
    }
}

fun ReConsole.launch(
    bridge: Bridge,
    catalog: ShellCatalog,
    profile: ShellProfile,
    cwd: String,
): SessionRef {
    require(profile in catalog.profiles && !profile.serial)
    require(catalog.validDirectory(cwd))
    val saved = profile.kind == ProfileKind.Saved
    val reply = request(bridge, if (saved) "profile.start" else "start") {
        addProperty("history_default", true)
        addProperty("history", "0")
        addProperty("cwd", cwd)
        if (saved) {
            addProperty("alias", profile.name)
        } else {
            val argv = JsonArray(profile.command.size)
            for (arg in profile.command) argv.add(arg)
            add("command", argv)
        }
    }
    return ReConsoleJson.launched(reply.input.frame())
}

private fun requireGrid(cols: Int, rows: Int) = require(cols in 2..500 && rows in 2..300)

private fun SessionRef.validate() = require(validIdentifier(name) && pid in 1..0xffff_ffffL)

/** The caller retains the interactive channel. Never infer record framing from the first VT bytes. */
fun ReConsole.attach(bridge: Bridge, target: SessionRef, cols: Int, rows: Int): TerminalReader {
    target.validate()
    requireGrid(cols, rows)
    val reply = request(bridge, "attach_for") { server ->
        addProperty("name", target.name)
        addProperty("pid", target.pid)
        addProperty("cols", cols)
        addProperty("rows", rows)
        if (Feature.Scrollback in server.features) addProperty("view", 1)
    }
    val ack = reply.input.frame(64 * 1024)
    val view = if (Feature.Scrollback in reply.server.features) ReConsoleJson.view(ack) else {
        ReConsoleJson.acknowledge(ack)
        ViewCapabilities()
    }
    return TerminalReader(reply.input, view)
}

fun ReConsole.historyPage(bridge: Bridge, target: SessionRef, query: HistoryQuery): List<HistoryLine> {
    target.validate()
    require(ReConsoleJson.validSessionId(query.sessionId))
    val reply = request(bridge, "history.page") {
        addProperty("name", target.name)
        addProperty("pid", target.pid)
        addProperty("session_id", query.sessionId)
        addProperty("generation", query.generation.toString().toBigInteger())
        addProperty("before", query.before.toString().toBigInteger())
        addProperty("rows", PAGE_ROWS)
    }
    return ReConsoleJson.history(reply.input.frame(ReConsoleJson.MAX_HISTORY_PAGE), query)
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
