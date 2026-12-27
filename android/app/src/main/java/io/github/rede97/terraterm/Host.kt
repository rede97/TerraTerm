// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm

import java.net.URI
import java.net.URISyntaxException

private val identifier = Regex("[A-Za-z0-9_-]{1,64}")
private val dnsLabel = Regex("[A-Za-z0-9_](?:[A-Za-z0-9_-]{0,61}[A-Za-z0-9_])?")

internal fun validDeviceName(value: String) = identifier.matches(value)

internal fun defaultDeviceName(model: String, suffix: String): String {
    val readable = model.replace(Regex("[^A-Za-z0-9_-]+"), "-").trim('-').ifEmpty { "phone" }
    return "android-${readable.take(38)}-$suffix-terraterm"
}

private fun validAddress(address: String): Boolean {
    if (':' in address) {
        // Parse the literal locally. Do not resolve a name while the user is typing.
        return try {
            URI("ssh://[$address]").host == "[$address]"
        } catch (_: URISyntaxException) {
            false
        }
    }
    val labels = address.removeSuffix(".").split('.')
    if (labels.size == 4 && labels.all { part -> part.all(Char::isDigit) }) {
        return labels.all { it.toIntOrNull() in 0..255 }
    }
    return address.length <= 254 && labels.all(dnsLabel::matches)
}

// SSH exec takes a shell command, not argv. Match the CLI's restricted --remote paths.
private val programComponent = Regex("[A-Za-z0-9._-]+")
internal fun validProgram(program: String): Boolean {
    if (program == "reconsole" || program.equals("reconsole.exe", ignoreCase = true)) return true
    val unix = program.startsWith('/')
    if (!unix && (program.length < 4 || program[0] !in 'A'..'Z' && program[0] !in 'a'..'z' ||
            program[1] != ':' || program[2] !in "/\\")) return false
    val parts = if (unix) program.drop(1).split('/') else program.drop(3).split('/', '\\')
    if (unix && parts.last() != "reconsole" ||
        !unix && !parts.last().equals("reconsole.exe", ignoreCase = true)) return false
    return parts.all { programComponent.matches(it) && !it.endsWith('.') }
}

internal enum class Authentication { Password, PrivateKey }

/** The pin identifies the server. The optional key fingerprint identifies this phone's SSH key. */
internal data class Host(
    val id: String,
    val alias: String,
    val address: String,
    val port: Int,
    val user: String,
    val service: String,
    val authentication: Authentication = Authentication.Password,
    val pin: String? = null,
    val program: String = "reconsole",
    val keyFingerprint: String? = null,
    val keyInstalled: Boolean = false,
) {
    val title get() = alias.ifEmpty { address }
    val destination: String get() = if (':' in address) "$user@[$address]:$port" else "$user@$address:$port"

    private fun sameService(other: Host) = address.equals(other.address, ignoreCase = true) &&
        port == other.port && user == other.user && service.equals(other.service, ignoreCase = true)

    fun sameTarget(other: Host) = sameService(other) && program == other.program

    fun edited(original: Host): Host = if (id == original.id && sameTarget(original)) {
        copy(address = original.address, service = original.service, pin = original.pin,
            keyFingerprint = original.keyFingerprint, keyInstalled = original.keyInstalled)
    } else copy(pin = null, keyFingerprint = null, keyInstalled = false)

    enum class Problem { Address, Port, User, Service, Program, Duplicate }

    fun problem(others: List<Host>): Problem? = when {
        !validAddress(address) -> Problem.Address
        port !in 1..65535 -> Problem.Port
        user.isEmpty() || user.any { it.isWhitespace() || it.isISOControl() || it in "@:" } -> Problem.User
        !identifier.matches(service) || service.startsWith('-') -> Problem.Service
        !validProgram(program) -> Problem.Program
        others.any { it.id != id && sameService(it) } -> Problem.Duplicate
        else -> null
    }
}
