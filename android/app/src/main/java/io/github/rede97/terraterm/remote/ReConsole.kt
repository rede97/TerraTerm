// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.remote

import com.google.gson.JsonObject
import io.github.rede97.terraterm.HostPlatform
import io.github.rede97.terraterm.validDeviceName
import java.io.DataInputStream
import java.io.DataOutputStream

/** One request per non-PTY exec channel. SSH authenticates the account, not this label. */
internal class ReConsole(name: String) {
    private val client = JsonObject().apply {
        require(validDeviceName(name))
        addProperty("name", name)
        addProperty("app", "terraterm")
        addProperty("platform", "android")
    }

    internal fun request(bridge: Bridge, operation: String, fields: JsonObject.() -> Unit = {}): DataInputStream {
        val payload = JsonObject().apply {
            fields()
            addProperty("op", operation)
            add("client", client)
        }.toString().encodeToByteArray()
        if (payload.size > 65536) throw RemoteError(Failure.Protocol)
        val out = DataOutputStream(bridge.output)
        out.writeInt(Integer.reverseBytes(payload.size))
        out.write(payload)
        out.flush()
        return DataInputStream(bridge.input)
    }

    fun history(bridge: Bridge): List<Recent> = ReConsoleJson.history(request(bridge, "recent.list").frame())

    fun installKey(bridge: Bridge, key: SshPublicKey): Boolean {
        val reply = request(bridge, "ssh.install_key") { addProperty("public_key", key.line) }.frame(64 * 1024)
        return ReConsoleJson.installation(reply, key.fingerprint)
    }

    fun labels(bridge: Bridge) = ReConsoleJson.labels(request(bridge, "list").frame())

    fun watch(
        bridge: Bridge,
        onRows: (List<RemoteSession>, HostPlatform?) -> Unit,
        onPulse: () -> Unit,
        platformHint: HostPlatform? = null,
    ) {
        val input = request(bridge, "watch")
        ReConsoleJson.acknowledge(input.frame(64 * 1024))
        val state = ReConsoleJson.Watch(platformHint)
        while (true) {
            val event = input.frame()
            if (event.isEmpty()) {
                onPulse()
            } else {
                val rows = state.apply(event)
                onPulse()
                onRows(rows, state.platform)
            }
        }
    }
}

internal fun DataInputStream.frame(max: Int = 16 * 1024 * 1024): ByteArray {
    val size = Integer.reverseBytes(readInt())
    if (size !in 0..max) throw RemoteError(Failure.Protocol)
    return ByteArray(size).also { readFully(it) }
}
