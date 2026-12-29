// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.remote

import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import io.github.rede97.reconsole.Failure
import io.github.rede97.reconsole.RemoteError
import io.github.rede97.terraterm.Host
import java.io.IOException
import java.security.GeneralSecurityException
import java.security.KeyPairGenerator
import java.security.KeyStore
import java.security.ProviderException
import java.security.PublicKey
import java.security.interfaces.ECPublicKey
import java.security.spec.ECGenParameterSpec

/** The shared signing key and existing per-host keys have disjoint Keystore aliases. */
internal object LoginKeys {
    private const val STORE = "AndroidKeyStore"
    private const val DEVICE_ALIAS = "terraterm.ssh.device"
    private const val SECOND_SLOT = "terraterm.ssh.device.2"

    private fun alias(host: Host): String {
        val target = listOf(host.id, host.address, host.port, host.user, host.service, host.program,
            requireNotNull(host.pin)).joinToString("\u0000")
        return "terraterm.ssh." + sshFingerprint(target.encodeToByteArray())
    }

    @Synchronized
    private fun <T> access(action: KeyStore.() -> T): T {
        try {
            return KeyStore.getInstance(STORE).apply { load(null) }.action()
        } catch (_: GeneralSecurityException) {
            throw RemoteError(Failure.LocalKey)
        } catch (_: ProviderException) {
            throw RemoteError(Failure.LocalKey)
        } catch (_: SecurityException) {
            throw RemoteError(Failure.LocalKey)
        } catch (_: IOException) {
            throw RemoteError(Failure.LocalKey)
        }
    }

    private fun PublicKey.p256(): ECPublicKey {
        if (this !is ECPublicKey || params.curve.field.fieldSize != 256) throw RemoteError(Failure.LocalKey)
        return this
    }

    private fun KeyStore.identityAt(name: String): SshIdentity {
        val entry = getEntry(name, null) as? KeyStore.PrivateKeyEntry ?: throw RemoteError(Failure.LocalKey)
        return SshIdentity(entry.certificate.publicKey.p256(), entry.privateKey)
    }

    private fun KeyStore.deviceAlias() = when {
        containsAlias(DEVICE_ALIAS) -> DEVICE_ALIAS
        containsAlias(SECOND_SLOT) -> SECOND_SLOT
        else -> null
    }

    private fun KeyStore.publicKeyAt(name: String): SshPublicKey {
        val certificate = getCertificate(name) ?: throw RemoteError(Failure.LocalKey)
        return SshPublicKey(certificate.publicKey.p256())
    }

    // First launch prepares the key. Display and installation need only its certificate.
    fun devicePublicKey(replace: Boolean = false): SshPublicKey = access {
        val current = deviceAlias()
        if (!replace && current != null) return@access publicKeyAt(current)

        // Verify the new certificate before removing the old key on explicit rotation.
        val next = if (current == DEVICE_ALIAS) SECOND_SLOT else DEVICE_ALIAS
        val generator = KeyPairGenerator.getInstance(KeyProperties.KEY_ALGORITHM_EC, STORE)
        generator.initialize(KeyGenParameterSpec.Builder(next, KeyProperties.PURPOSE_SIGN)
            .setAlgorithmParameterSpec(ECGenParameterSpec("secp256r1"))
            .setDigests(KeyProperties.DIGEST_SHA256).build())
        generator.generateKeyPair()
        val key = publicKeyAt(next)
        if (current != null) deleteEntry(current)
        key
    }

    // A login can use the opaque handle, never generate a replacement as a side effect.
    fun deviceIdentity(): SshIdentity = access {
        identityAt(deviceAlias() ?: throw RemoteError(Failure.LocalKey))
    }

    fun identity(host: Host): SshIdentity {
        if (!host.keyInstalled || host.keyFingerprint == null || host.pin == null) throw RemoteError(Failure.LocalKey)
        val identity = access { identityAt(alias(host)) }
        if (host.keyFingerprint != identity.sshKey.fingerprint) throw RemoteError(Failure.LocalKey)
        return identity
    }

    fun remove(host: Host) = access { deleteEntry(alias(host)) }
}
