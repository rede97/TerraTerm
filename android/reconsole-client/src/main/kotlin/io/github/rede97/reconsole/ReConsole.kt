// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.reconsole

import com.google.gson.JsonArray
import com.google.gson.JsonObject
import java.io.DataInputStream
import java.io.DataOutputStream
import java.io.EOFException
import java.io.InputStream

private const val MAX_HELLO = 4096
private const val MAX_FRAME = 16 * 1024 * 1024

/**
 * Blocking client for authenticated ReConsole channels. Supply a fresh [Bridge] for each operation.
 * The caller owns the channel; closing it interrupts a blocking watch or terminal read.
 * Client labels are not credentials. Only the hello offer is shared between channels.
 */
class ReConsole(name: String, app: String, platform: String) {
    private val hello = JsonObject().apply {
        require(validIdentifier(name) && validIdentifier(app) && validIdentifier(platform))
        addProperty("op", "hello")
        add("client", JsonObject().apply {
            addProperty("name", name)
            addProperty("app", app)
            addProperty("platform", platform)
        })
        add("protocol", JsonObject().apply {
            addProperty("major", ProtocolVersion.CURRENT.major)
            addProperty("minor", ProtocolVersion.CURRENT.minor)
        })
        add("capabilities", JsonArray().apply { for (feature in Feature.entries) add(feature.wire) })
    }.toString().encodeToByteArray()

    private fun DataOutputStream.send(payload: ByteArray, max: Int) {
        if (payload.size > max) throw RemoteError(Failure.Protocol)
        writeInt(Integer.reverseBytes(payload.size))
        write(payload)
        flush()
    }

    internal class Reply(val input: DataInputStream, val server: Negotiated, private val acceptZstd: Boolean) {
        fun dataFrame(max: Int = MAX_FRAME) = input.frame(max, acceptZstd)
    }

    internal fun request(
        bridge: Bridge,
        operation: String,
        compression: Compression = Compression.Auto,
        sshCompressed: Boolean = false,
        fields: JsonObject.(Negotiated) -> Unit = {},
    ): Reply {
        val out = DataOutputStream(bridge.output)
        val input = DataInputStream(bridge.input)
        out.send(hello, MAX_HELLO)
        val server = try {
            ReConsoleJson.hello(input.frame(MAX_HELLO))
        } catch (_: EOFException) {
            throw RemoteError(if (bridge.transportConnected) Failure.Legacy else Failure.Network)
        } catch (e: RemoteError) {
            if (e.failure == Failure.Protocol) throw RemoteError(Failure.InvalidHello)
            throw e
        }
        val acceptZstd = when (operation) {
            "list", "watch", "history.page" -> Feature.ZstdFrames in server.features &&
                (compression == Compression.On || compression == Compression.Auto && !sshCompressed)
            "start", "profile.start", "recent.start", "attach_for" -> {
                // Check before creating a process we know we cannot attach to.
                if (compression == Compression.On && Feature.Zstd !in server.features) {
                    throw RemoteError(Failure.Missing(Feature.Zstd))
                }
                false
            }
            else -> false
        }
        val required = when (operation) {
            "ssh.install_key" -> Feature.InstallKey
            "status.watch" -> Feature.Status
            "history.page", "history.get", "history.set" -> Feature.Scrollback
            "observe", "snapshot" -> Feature.Observe
            else -> if (operation.startsWith("recent.")) Feature.Recent else null
        }
        if (required != null && required !in server.features) throw RemoteError(Failure.Missing(required))
        val payload = JsonObject().apply {
            fields(server)
            if (acceptZstd) addProperty("accept_zstd", true)
            addProperty("op", operation)
        }.toString().encodeToByteArray()
        out.send(payload, 65536)
        return Reply(input, server, acceptZstd)
    }

    fun installKey(bridge: Bridge, key: OpenSshPublicKey): Boolean {
        val reply = request(bridge, "ssh.install_key") { addProperty("public_key", key.line) }.input.frame(64 * 1024)
        return ReConsoleJson.installation(reply, key.fingerprint)
    }

    fun labels(
        bridge: Bridge,
        compression: Compression = Compression.Auto,
        sshCompressed: Boolean = false,
    ) = ReConsoleJson.labels(request(bridge, "list", compression, sshCompressed).dataFrame())

    fun watch(
        bridge: Bridge,
        onRows: (List<RemoteSession>, HostPlatform?, Negotiated) -> Unit,
        onPulse: () -> Unit,
        platformHint: HostPlatform? = null,
        compression: Compression = Compression.Auto,
        sshCompressed: Boolean = false,
    ) {
        val reply = request(bridge, "watch", compression, sshCompressed)
        ReConsoleJson.acknowledge(reply.input.frame(64 * 1024))
        val platform = HostPlatform.parse(reply.server.platform)
        val state = ReConsoleJson.Watch(if (platform == HostPlatform.Linux && platformHint?.distro != null) {
            platformHint
        } else platform ?: platformHint)
        while (true) {
            val event = reply.dataFrame()
            if (event.isEmpty()) {
                onPulse()
            } else {
                val rows = state.apply(event)
                onPulse()
                onRows(rows, state.platform, reply.server)
            }
        }
    }
}

internal fun DataInputStream.frame(max: Int = MAX_FRAME, acceptZstd: Boolean = false): ByteArray {
    val size = Integer.reverseBytes(readInt())
    if (size in 0..max) return ByteArray(size).also { readFully(it) }
    val body = size and Int.MAX_VALUE
    if (!acceptZstd || size >= 0 || body !in 5 until max) throw RemoteError(Failure.Protocol)
    try {
        val decoded = Integer.reverseBytes(readInt())
        if (decoded !in 1024..max || body >= decoded) throw RemoteError(Failure.Protocol)
        val source = DataInputStream(FrameBody(this, body - 4))
        ZstdTerminalInput(source).use { decoder ->
            val payload = ByteArray(decoded)
            DataInputStream(decoder).readFully(payload)
            // Drive the checksum and frame-end checks even when the last output buffer filled exactly.
            if (decoder.read() != -1) throw RemoteError(Failure.Protocol)
            return payload
        }
    } catch (_: EOFException) {
        throw RemoteError(Failure.Protocol)
    }
}

// Give the single-frame decoder EOF at this boundary, never the next event's prefix.
// An earlier transport EOF is truncation, even if a complete Zstd frame preceded it.
private class FrameBody(private val input: DataInputStream, private var remaining: Int) : InputStream() {
    override fun read(): Int {
        if (remaining == 0) return -1
        remaining--
        return input.readUnsignedByte()
    }

    override fun read(bytes: ByteArray, offset: Int, length: Int): Int {
        if (length == 0) return 0
        if (remaining == 0) return -1
        val count = input.read(bytes, offset, minOf(remaining, length))
        if (count < 0) throw EOFException()
        remaining -= count
        return count
    }
}
