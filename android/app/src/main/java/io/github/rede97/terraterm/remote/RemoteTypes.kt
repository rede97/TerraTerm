// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.remote

import java.io.Closeable
import java.io.IOException
import java.io.InputStream
import java.io.OutputStream

internal enum class Failure {
    Network, Login, BadPrivateKey, Bridge, Protocol, Denied, Revoked, Service, LocalKey, Timeout,
}

internal class RemoteError(val failure: Failure) : IOException()
internal class Untrusted(val fingerprint: String) : IOException()

/** One non-PTY exec channel. Closing it does not close the SSH session. */
internal interface Bridge : Closeable {
    val input: InputStream
    val output: OutputStream
}

internal data class RemoteSession(val name: String, val status: String, val title: String?, val pid: Long?)
internal data class Recent(val cwd: String, val command: List<String>)
