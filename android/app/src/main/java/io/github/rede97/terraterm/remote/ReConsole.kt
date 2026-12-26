// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.remote

import io.github.rede97.terraterm.validDeviceName
import org.bouncycastle.math.ec.rfc8032.Ed25519
import java.io.DataInputStream
import java.io.DataOutputStream
import java.nio.ByteBuffer
import java.security.MessageDigest
import java.util.Base64

private fun validService(service: String) = validDeviceName(service) && !service.startsWith('-')

internal fun validInvite(invite: String, service: String): Boolean {
    if (!validService(service)) return false
    if (invite.length == 8) return invite.all { it in '0'..'9' }
    val prefix = "reconsole:pair:v1:${service.lowercase()}:"
    return invite.length == prefix.length + 32 && invite.startsWith(prefix) &&
        (prefix.length until invite.length).all { invite[it] in "0123456789abcdefABCDEF" }
}

/** One request on a caller-owned, already authenticated SSH exec channel. */
internal object ReConsole {
    private val hello = "ReConsole/device/v1".encodeToByteArray()
    private val wake = "ReConsole/wake/v1".encodeToByteArray()
    private val subscribe = """{"op":"watch"}""".encodeToByteArray()
    private val recent = """{"op":"recent.list"}""".encodeToByteArray()
    private const val MAX_REPLY = 16 * 1024 * 1024
    private const val MAX_CONTROL = 64 * 1024

    private fun publicKey(seed: ByteArray): ByteArray {
        if (seed.size != Ed25519.SECRET_KEY_SIZE) throw RemoteError(Failure.LocalKey)
        return ByteArray(Ed25519.PUBLIC_KEY_SIZE).also { Ed25519.generatePublicKey(seed, 0, it, 0) }
    }

    fun fingerprint(seed: ByteArray): String {
        val digest = MessageDigest.getInstance("SHA-256").digest(publicKey(seed))
        return "SHA256:" + Base64.getEncoder().withoutPadding().encodeToString(digest)
    }

    fun submit(bridge: Bridge, service: String, seed: ByteArray, deviceName: String, invite: String) {
        if (!validDeviceName(deviceName) || !validInvite(invite, service)) throw RemoteError(Failure.Protocol)
        val name = deviceName.lowercase()
        // Both values are restricted to JSON-safe ASCII. Keep the invite out of intermediate Strings.
        val prefix = """{"op":"pair.submit","name":"$name","invite":"""".encodeToByteArray()
        val request = prefix.copyOf(prefix.size + invite.length + 2)
        try {
            invite.forEachIndexed { index, c -> request[prefix.size + index] = c.code.toByte() }
            request[request.lastIndex - 1] = '"'.code.toByte()
            request[request.lastIndex] = '}'.code.toByte()
            val input = begin(bridge, service, seed, request)
            ReConsoleJson.pending(input.frame(MAX_CONTROL), name)
        } finally {
            request.fill(0)
        }
    }

    fun history(bridge: Bridge, service: String, seed: ByteArray): List<Recent> {
        val input = begin(bridge, service, seed, recent)
        return ReConsoleJson.history(input.frame(MAX_REPLY))
    }

    fun subscribe(bridge: Bridge, service: String, seed: ByteArray): DataInputStream {
        val input = begin(bridge, service, seed, subscribe)
        ReConsoleJson.acknowledge(input.frame(MAX_CONTROL))
        return input
    }

    // No signing material is needed for the lifetime of the stream.
    fun watch(input: DataInputStream, onRows: (List<RemoteSession>) -> Unit, onPulse: () -> Unit) {
        val state = ReConsoleJson.Watch()
        while (true) {
            val event = input.frame(MAX_REPLY)
            if (event.isEmpty()) {
                onPulse()
            } else {
                val rows = state.apply(event)
                onPulse()
                onRows(rows)
            }
        }
    }

    private fun begin(bridge: Bridge, service: String, seed: ByteArray, request: ByteArray): DataInputStream {
        if (!validService(service) || request.size > MAX_CONTROL) throw RemoteError(Failure.Protocol)
        val scope = service.lowercase()
        val key = publicKey(seed)
        val input = DataInputStream(bridge.input)
        val output = DataOutputStream(bridge.output)
        output.writeInt(Integer.reverseBytes(hello.size))
        output.write(hello)
        output.flush()
        var nonce = input.frame(MAX_CONTROL)
        if (nonce.size >= wake.size && wake.indices.all { nonce[it] == wake[it] }) {
            output.prove(seed, key, "wake/$scope", nonce, wake.size, request)
            nonce = input.frame(MAX_CONTROL)
        }
        output.prove(seed, key, scope, nonce, 0, request)
        return input
    }

    private fun DataOutputStream.prove(
        seed: ByteArray, key: ByteArray, scope: String, nonce: ByteArray, offset: Int, request: ByteArray,
    ) {
        ReConsoleJson.checkChallenge(nonce, offset)
        // v1 signs HELLO || NUL || scope || NUL || raw nonce || exact request bytes.
        val message = ByteBuffer.allocate(hello.size + 2 + scope.length + 32 + request.size)
            .put(hello).put(0).put(scope.encodeToByteArray()).put(0).put(nonce, offset, 32).put(request).array()
        val signature = ByteArray(Ed25519.SIGNATURE_SIZE)
        try {
            Ed25519.sign(seed, 0, key, 0, message, 0, message.size, signature, 0)
        } finally {
            message.fill(0)
        }
        writeInt(Integer.reverseBytes(key.size + signature.size + request.size))
        write(key)
        write(signature)
        write(request)
        flush()
    }

    private fun DataInputStream.frame(max: Int): ByteArray {
        val size = Integer.reverseBytes(readInt())
        if (size !in 0..max) throw RemoteError(Failure.Protocol)
        return ByteArray(size).also { readFully(it) }
    }
}
