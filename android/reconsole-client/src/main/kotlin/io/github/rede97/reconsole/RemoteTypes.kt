// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.reconsole

import java.io.Closeable
import java.io.IOException
import java.io.InputStream
import java.io.OutputStream

private val identifier = Regex("[A-Za-z0-9_-]{1,64}")

fun validIdentifier(value: String) = identifier.matches(value)

data class ProtocolVersion(val major: Int, val minor: Int) {
    companion object { val CURRENT = ProtocolVersion(2, 0) }
    override fun toString() = "v$major.$minor"
}

enum class Compression { Off, Auto, On }

enum class Feature(val wire: String) {
    Scrollback("scrollback"), Observe("observe"), Recent("recent"), InstallKey("install_key"), Status("status"),
    Zstd("zstd"), ZstdFrames("zstd_frames");

    internal fun appliesTo(platform: String) = this != Observe || platform == "windows"
}

data class Negotiated(
    val version: String,
    val platform: String,
    val remote: ProtocolVersion,
    val features: Set<Feature>,
) {
    val protocol = if (remote.minor < ProtocolVersion.CURRENT.minor) remote else ProtocolVersion.CURRENT
    fun missing(feature: Feature) = feature != Feature.ZstdFrames && feature.appliesTo(platform) && feature !in features
    val limited get() = protocol.minor < ProtocolVersion.CURRENT.minor ||
        Feature.entries.any { it != Feature.Zstd && missing(it) }
}

sealed interface Failure {
    data object Network : Failure
    data object Login : Failure
    data object Bridge : Failure
    data object Protocol : Failure
    data object Service : Failure
    data object LocalKey : Failure
    data object Timeout : Failure

    sealed interface Negotiation : Failure
    data object Legacy : Negotiation
    data object InvalidHello : Negotiation
    data object ManagerUnavailable : Negotiation
    data class Incompatible(val remote: ProtocolVersion) : Negotiation
    data class Missing(val feature: Feature) : Negotiation
}

class RemoteError(val failure: Failure) : IOException()

/** Public enrollment data only. SSH signing and key storage stay with the transport. */
interface OpenSshPublicKey {
    val line: String
    val fingerprint: String
}

/** One non-PTY exec channel. Closing it does not close the SSH session. */
interface Bridge : Closeable {
    val transportConnected: Boolean
    val input: InputStream
    val output: OutputStream
}

/** Display hints only. An observed directory must never become a launch path. */
data class SessionLabel(
    val title: String? = null,
    val profile: String? = null,
    val directory: String? = null,
    val launchDirectory: Boolean = false,
    /** Only show the registration name when the manager confirms it was chosen by the user. */
    val named: Boolean? = null,
) {
    val heading get() = title ?: profile
    val subtitleProfile get() = profile?.takeIf { title != null && !it.equals(title, ignoreCase = true) }
}

data class RemoteSession(
    val name: String,
    val status: String,
    val title: String?,
    val pid: Long?,
    val directory: String? = null,
    val profile: String? = null,
    val startedAtMs: Long? = null,
) {
    val target = pid?.let { SessionRef(name, it) }

    fun label(details: Map<SessionRef, SessionLabel>): SessionLabel {
        val launch = target?.let(details::get)
        return SessionLabel(title, profile ?: launch?.profile, directory ?: launch?.directory,
            launchDirectory = directory == null && launch?.directory != null, named = launch?.named)
    }
}
