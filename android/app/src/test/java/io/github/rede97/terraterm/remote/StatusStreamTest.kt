// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.remote

import io.github.rede97.reconsole.Bridge
import io.github.rede97.reconsole.ReConsole
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.DataInputStream
import java.net.InetAddress
import java.net.ServerSocket
import java.net.Socket

class StatusStreamTest {
    @Test fun leavingDuringABlockedHandshakeClosesTheStatusChannel() = runBlocking {
        val ip = InetAddress.getLoopbackAddress()
        ServerSocket(0, 1, ip).use { server ->
            Socket(ip, server.localPort).use { client ->
                server.accept().use { peer ->
                    peer.soTimeout = 3000
                    client.soTimeout = 5000
                    val stream = object : Bridge {
                        override val input = client.getInputStream()
                        override val output = client.getOutputStream()
                        override val transportConnected get() = !client.isClosed
                        override fun close() = client.close()
                    }
                    val watcher = launch(start = CoroutineStart.UNDISPATCHED) {
                        ReConsole("test", "terraterm", "android").collectStatus({ stream }) { error("Unexpected sample") }
                    }
                    val input = DataInputStream(peer.getInputStream())
                    val size = Integer.reverseBytes(input.readInt())
                    assertTrue(size in 1..4096)
                    input.readFully(ByteArray(size))
                    // No server reply: job cancellation must wake the reader without waiting for a frame.
                    withTimeout(3000) { watcher.cancelAndJoin() }
                    assertEquals(-1, input.read())
                }
            }
        }
    }
}
