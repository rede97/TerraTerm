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

internal enum class Authentication { Password, PrivateKey }

internal data class Device(
    val name: String,
    val fingerprint: String,
    val sealedSeed: String,
    val approved: Boolean = false,
    val submitted: Boolean = approved,
)

/** A pin authenticates SSH. A device key separately identifies this client to one service. */
internal data class Host(
    val id: String,
    val alias: String,
    val address: String,
    val port: Int,
    val user: String,
    val service: String,
    val authentication: Authentication = Authentication.Password,
    val pin: String? = null,
    val device: Device? = null,
) {
    val title get() = alias.ifEmpty { address }
    val destination: String get() = if (':' in address) "$user@[$address]:$port" else "$user@$address:$port"

    fun sameTarget(other: Host) = address.equals(other.address, ignoreCase = true) &&
        port == other.port && user == other.user && service.equals(other.service, ignoreCase = true)

    fun edited(original: Host): Host = if (id == original.id && sameTarget(original)) {
        copy(address = original.address, service = original.service, pin = original.pin, device = original.device)
    } else copy(pin = null, device = null)

    enum class Problem { Address, Port, User, Service, Duplicate }

    fun problem(others: List<Host>): Problem? = when {
        !validAddress(address) -> Problem.Address
        port !in 1..65535 -> Problem.Port
        user.isEmpty() || user.any { it.isWhitespace() || it.isISOControl() || it in "@:" } -> Problem.User
        !identifier.matches(service) || service.startsWith('-') -> Problem.Service
        others.any { it.id != id && sameTarget(it) } -> Problem.Duplicate
        else -> null
    }
}
