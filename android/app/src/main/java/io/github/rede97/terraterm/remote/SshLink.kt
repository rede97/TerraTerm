// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.remote

import com.jcraft.jsch.ChannelExec
import com.jcraft.jsch.HostKeyRepository
import com.jcraft.jsch.JSch
import com.jcraft.jsch.JSchException
import com.jcraft.jsch.JSchSessionDisconnectException
import com.jcraft.jsch.Session
import com.jcraft.jsch.SocketFactory
import io.github.rede97.terraterm.Authentication
import io.github.rede97.terraterm.Host
import io.github.rede97.terraterm.HostPlatform
import io.github.rede97.terraterm.validDeviceName
import io.github.rede97.terraterm.validProgram
import java.io.Closeable
import java.io.IOException
import java.net.InetSocketAddress
import java.net.Socket
import java.net.SocketTimeoutException
import java.util.concurrent.atomic.AtomicReference

private const val CONNECT_MS = 10_000

// Legacy managers don't identify their OS. Use only explicit SSH product/vendor
// markers, never the host alias, username, home path or a generic OpenSSH version.
internal fun sshPlatformHint(version: String): HostPlatform? {
    if (!version.startsWith("SSH-2.0-")) return null
    if (version.startsWith("SSH-2.0-OpenSSH_for_Windows_")) return HostPlatform.Windows
    val vendor = version.substringAfter(' ', "").substringBefore(' ').substringBefore('-').lowercase()
    return when (vendor) {
        "windows" -> HostPlatform.Windows
        "darwin", "macos" -> HostPlatform.MacOS
        "linux" -> HostPlatform.Linux
        else -> HostPlatform.linux(vendor).takeUnless { it == HostPlatform.Linux }
    }
}

internal fun sshBridgeCommand(program: String, service: String): String {
    if (!validProgram(program) || !validDeviceName(service) || service.startsWith('-')) {
        throw RemoteError(Failure.Bridge)
    }
    val executable = if (program.startsWith('/')) program else program.replace('/', '\\')
    return "$executable bridge ${service.lowercase()}"
}

/** One destination, one connection attempt, no shared or writable known_hosts file. */
internal class SshHostKeys(client: JSch, private val expected: String?) :
    HostKeyRepository by client.hostKeyRepository {
    var rejected: String? = null
        private set
    var loadCredentials: (() -> Unit)? = null

    override fun check(host: String, key: ByteArray): Int {
        val actual = sshFingerprint(key)
        if (actual != expected) {
            rejected = actual
            return if (expected == null) HostKeyRepository.NOT_INCLUDED else HostKeyRepository.CHANGED
        }
        loadCredentials?.invoke()
        loadCredentials = null
        return HostKeyRepository.OK
    }
}

/** Own the socket before JSch starts connecting: Session.disconnect() alone is too late for dial cancellation. */
private class Transport : SocketFactory, Closeable {
    private val socket = Socket()
    val closed get() = socket.isClosed

    override fun createSocket(host: String, port: Int): Socket {
        socket.connect(InetSocketAddress(host, port), CONNECT_MS)
        return socket
    }

    override fun getInputStream(socket: Socket) = socket.getInputStream()
    override fun getOutputStream(socket: Socket) = socket.getOutputStream()
    override fun close() = socket.close()
}

internal class SshLink(private val host: Host) : Closeable {
    private val transport = Transport()
    private val established = AtomicReference<Session>()

    val platformHint get() = established.get()?.serverVersion?.let(::sshPlatformHint)

    fun connect(
        expected: String?, password: ByteArray?, privateKey: ByteArray?,
        method: Authentication = Authentication.Password,
    ) {
        val client = JSch()
        val keys = SshHostKeys(client, expected)
        client.hostKeyRepository = keys
        var connected = false
        try {
            if (transport.closed) throw RemoteError(Failure.Network)
            val session = client.getSession(host.user, host.address, host.port)
            session.setSocketFactory(transport)
            session.setConfig("StrictHostKeyChecking", "yes")
            // Pin raw host keys, not a certificate authority or a certificate fallback.
            session.setConfig("server_host_key", "ssh-ed25519,ecdsa-sha2-nistp256,ecdsa-sha2-nistp384," +
                "ecdsa-sha2-nistp521,rsa-sha2-512,rsa-sha2-256")
            session.setConfig("enable_auth_none", "no")
            session.setConfig("PreferredAuthentications", if (method == Authentication.Password) "password" else "publickey")
            session.serverAliveInterval = 15_000
            session.serverAliveCountMax = 3
            if (expected != null) {
                keys.loadCredentials = {
                    if (transport.closed) throw RemoteError(Failure.Network)
                    when (method) {
                        Authentication.Password -> session.setPassword(password ?: throw RemoteError(Failure.Login))
                        Authentication.DeviceKey -> client.addIdentity(LoginKeys.deviceIdentity(), null)
                        Authentication.PrivateKey -> client.loadIdentity(privateKey ?: throw RemoteError(Failure.BadPrivateKey), password)
                        Authentication.HostKey -> client.addIdentity(LoginKeys.identity(host), null)
                    }
                }
            }
            session.connect(CONNECT_MS)
            established.set(session)
            if (transport.closed || !session.isConnected) throw RemoteError(Failure.Network)
            connected = true
        } catch (e: JSchException) {
            keys.rejected?.let { throw Untrusted(it) }
            throw e.asRemoteError(Failure.Network)
        } finally {
            // JSch copies and clears Session.password in connect's finally. Never retain the
            // caller's arrays in the repository or a decrypted identity for later execs.
            keys.loadCredentials = null
            client.removeAllIdentity()
            if (!connected) close()
        }
    }

    fun openBridge(): Bridge {
        val session = established.get() ?: throw RemoteError(Failure.Network)
        val command = sshBridgeCommand(host.program, host.service)
        var channel: ChannelExec? = null
        var opened = false
        val start = System.nanoTime()
        try {
            channel = session.openChannel("exec") as? ChannelExec ?: throw RemoteError(Failure.Bridge)
            channel.setPty(false)
            channel.setAgentForwarding(false)
            channel.setXForwarding(false)
            channel.setCommand(command)
            // Register stdout before the server can write. Leave the separate stderr sink unset.
            val bridge = ExecBridge(channel)
            channel.connect(CONNECT_MS)
            if (!session.isConnected) throw RemoteError(Failure.Network)
            opened = true
            return bridge
        } catch (e: JSchException) {
            // JSch reports both a refused channel and an unanswered open as "channel is not opened.".
            val failure = when {
                !session.isConnected -> Failure.Network
                System.nanoTime() - start >= CONNECT_MS * 1_000_000L -> Failure.Timeout
                else -> Failure.Bridge
            }
            throw e.asRemoteError(failure)
        } catch (e: IOException) {
            throw if (e is RemoteError) e else RemoteError(Failure.Bridge)
        } finally {
            if (!opened) channel?.disconnect()
        }
    }

    override fun close() {
        try {
            transport.close()
        } finally {
            // Closes every channel's pipe writer, waking readers even on an idle watch.
            established.getAndSet(null)?.disconnect()
        }
    }
}

private fun JSch.loadIdentity(key: ByteArray, passphrase: ByteArray?) {
    try {
        addIdentity("ssh", key, null, passphrase)
        if (passphrase == null && identityRepository.identities.single().isEncrypted) {
            throw RemoteError(Failure.BadPrivateKey)
        }
    } catch (_: JSchException) {
        throw RemoteError(Failure.BadPrivateKey)
    } catch (_: IndexOutOfBoundsException) {
        // A truncated SSH agent blob can fail before JSch's PEM parser wraps malformed input.
        throw RemoteError(Failure.BadPrivateKey)
    }
}

private fun JSchException.asRemoteError(otherwise: Failure): RemoteError {
    val nested = cause
    if (nested is RemoteError) return nested
    return RemoteError(when {
        nested is SocketTimeoutException || message == "channel request: timeout" -> Failure.Timeout
        this is JSchSessionDisconnectException && reasonCode in 13..15 -> Failure.Login
        message?.startsWith("Auth fail for methods '") == true ||
            message?.startsWith("Auth cancel for methods '") == true -> Failure.Login
        else -> otherwise
    })
}

private class ExecBridge(private val channel: ChannelExec) : Bridge {
    override val input = channel.inputStream
    override val output = channel.outputStream

    override fun close() = channel.disconnect()
}
