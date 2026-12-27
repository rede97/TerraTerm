// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.remote

import com.google.gson.JsonArray
import io.github.rede97.terraterm.validDeviceName
import java.io.InputStream
import java.io.OutputStream
import java.nio.ByteBuffer
import java.nio.ByteOrder

internal enum class ProfileKind { Login, Saved, Discovered }

internal data class ShellProfile(val name: String, val command: List<String>, val kind: ProfileKind) {
    // Current templates, expanded registrations and the legacy COM helper all require a port.
    val serial: Boolean get() {
        val program = command.first()
        if (program == "reconsole:serial-profile:v1" || program == "reconsole:serial:v1") return true
        val helper = "terraterm-serial.exe"
        if (!program.endsWith(helper, ignoreCase = true)) return false
        val start = program.length - helper.length
        return start == 0 || program[start - 1] == '/' || program[start - 1] == '\\'
    }

    override fun toString() = "ShellProfile(name=$name, kind=$kind)"
}

internal data class ShellCatalog(val home: String, val history: Boolean, val profiles: List<ShellProfile>)
internal data class SessionRef(val name: String, val pid: Long)

internal fun ReConsole.catalog(open: () -> Bridge): ShellCatalog {
    val reply = open().use { bridge ->
        request(bridge, "profile.list") { addProperty("launcher", true) }.frame()
    }
    return ReConsoleJson.catalog(reply) {
        open().use { bridge -> ReConsoleJson.home(request(bridge, "fs.home").frame(64 * 1024)) }
    }
}

internal fun ReConsole.launch(
    open: () -> Bridge,
    catalog: ShellCatalog,
    profile: ShellProfile,
    cwd: String,
): SessionRef {
    require(profile in catalog.profiles && !profile.serial)
    require(ReConsoleJson.validPath(cwd) && cwd.startsWith('/') == catalog.home.startsWith('/'))
    val saved = profile.kind == ProfileKind.Saved
    return open().use { bridge ->
        val input = request(bridge, if (saved) "profile.start" else "start") {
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
        ReConsoleJson.launched(input.frame())
    }
}

private fun requireGrid(cols: Int, rows: Int) = require(cols in 2..500 && rows in 2..300)

/** The caller retains the channel. Only the acknowledgement is framed; VT starts immediately. */
internal fun ReConsole.attach(bridge: Bridge, target: SessionRef, cols: Int, rows: Int): InputStream {
    require(validDeviceName(target.name) && target.pid in 1..0xffff_ffffL)
    requireGrid(cols, rows)
    val input = request(bridge, "attach_for") {
        addProperty("name", target.name)
        addProperty("pid", target.pid)
        addProperty("cols", cols)
        addProperty("rows", rows)
    }
    ReConsoleJson.acknowledge(input.frame(64 * 1024))
    return bridge.input
}

/** Single writer for an attached channel. The 64 KiB frame limit includes the input tag. */
internal class TerminalWriter(private val out: OutputStream) {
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
