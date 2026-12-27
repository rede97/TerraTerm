// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.remote

import java.io.Closeable
import java.io.IOException
import java.io.InputStream
import java.io.OutputStream

internal enum class Failure {
    Network, Login, BadPrivateKey, Bridge, Protocol, Service, LocalKey, Timeout,
}

internal class RemoteError(val failure: Failure) : IOException()
internal class Untrusted(val fingerprint: String) : IOException()

/** One non-PTY exec channel. Closing it does not close the SSH session. */
internal interface Bridge : Closeable {
    val input: InputStream
    val output: OutputStream
}

/** Display hints only. An observed directory must never become a launch path. */
internal data class SessionLabel(
    val title: String? = null,
    val profile: String? = null,
    val directory: String? = null,
    val launchDirectory: Boolean = false,
) {
    val heading get() = title ?: profile
    val subtitleProfile get() = profile?.takeIf { title != null && !it.equals(title, ignoreCase = true) }
}

internal data class RemoteSession(
    val name: String,
    val status: String,
    val title: String?,
    val pid: Long?,
    val directory: String? = null,
    val profile: String? = null,
) {
    val target = pid?.let { SessionRef(name, it) }

    fun label(details: Map<SessionRef, SessionLabel>): SessionLabel {
        val launch = target?.let(details::get)
        return SessionLabel(title, profile ?: launch?.profile, directory ?: launch?.directory,
            launchDirectory = directory == null && launch?.directory != null)
    }
}

internal data class Recent(val cwd: String, val command: List<String>)
