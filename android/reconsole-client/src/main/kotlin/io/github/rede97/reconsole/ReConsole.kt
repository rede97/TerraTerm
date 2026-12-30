// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.reconsole

import com.google.gson.JsonArray
import com.google.gson.JsonObject
import java.io.DataInputStream
import java.io.DataOutputStream
import java.io.EOFException

private const val MAX_HELLO = 4096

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

    internal class Reply(val input: DataInputStream, val server: Negotiated)

    internal fun request(
        bridge: Bridge,
        operation: String,
        compression: Compression = Compression.Auto,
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
        // Check on the launch channel too, before creating a process we know we cannot attach to.
        if (compression == Compression.On && Feature.Zstd !in server.features) {
            throw RemoteError(Failure.Missing(Feature.Zstd))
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
            addProperty("op", operation)
        }.toString().encodeToByteArray()
        out.send(payload, 65536)
        return Reply(input, server)
    }

    fun installKey(bridge: Bridge, key: OpenSshPublicKey): Boolean {
        val reply = request(bridge, "ssh.install_key") { addProperty("public_key", key.line) }.input.frame(64 * 1024)
        return ReConsoleJson.installation(reply, key.fingerprint)
    }

    fun labels(bridge: Bridge) = ReConsoleJson.labels(request(bridge, "list").input.frame())

    fun watch(
        bridge: Bridge,
        onRows: (List<RemoteSession>, HostPlatform?, Negotiated) -> Unit,
        onPulse: () -> Unit,
        platformHint: HostPlatform? = null,
    ) {
        val reply = request(bridge, "watch")
        val input = reply.input
        ReConsoleJson.acknowledge(input.frame(64 * 1024))
        val platform = HostPlatform.parse(reply.server.platform)
        val state = ReConsoleJson.Watch(if (platform == HostPlatform.Linux && platformHint?.distro != null) {
            platformHint
        } else platform ?: platformHint)
        while (true) {
            val event = input.frame()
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

internal fun DataInputStream.frame(max: Int = 16 * 1024 * 1024): ByteArray {
    val size = Integer.reverseBytes(readInt())
    if (size !in 0..max) throw RemoteError(Failure.Protocol)
    return ByteArray(size).also { readFully(it) }
}
