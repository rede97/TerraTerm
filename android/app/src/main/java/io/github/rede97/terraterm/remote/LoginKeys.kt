// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.remote

import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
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

    fun devicePublicKey(create: Boolean = false): SshPublicKey? = access {
        getCertificate(DEVICE_ALIAS)?.let { return@access SshPublicKey(it.publicKey.p256()) }
        // Generating under an existing alias would replace its private key, even if its certificate is unreadable.
        if (containsAlias(DEVICE_ALIAS)) throw RemoteError(Failure.LocalKey)
        if (!create) return@access null

        val generator = KeyPairGenerator.getInstance(KeyProperties.KEY_ALGORITHM_EC, STORE)
        generator.initialize(KeyGenParameterSpec.Builder(DEVICE_ALIAS, KeyProperties.PURPOSE_SIGN)
            .setAlgorithmParameterSpec(ECGenParameterSpec("secp256r1"))
            .setDigests(KeyProperties.DIGEST_SHA256).build())
        SshPublicKey(generator.generateKeyPair().public.p256())
    }

    private fun identity(alias: String): SshIdentity = access {
        val entry = getEntry(alias, null) as? KeyStore.PrivateKeyEntry ?: throw RemoteError(Failure.LocalKey)
        SshIdentity(entry.certificate.publicKey.p256(), entry.privateKey)
    }

    fun deviceIdentity(): SshIdentity = identity(DEVICE_ALIAS)

    fun identity(host: Host): SshIdentity {
        if (!host.keyInstalled || host.keyFingerprint == null || host.pin == null) throw RemoteError(Failure.LocalKey)
        val identity = identity(alias(host))
        if (host.keyFingerprint != identity.sshKey.fingerprint) throw RemoteError(Failure.LocalKey)
        return identity
    }

    fun remove(host: Host) = access { deleteEntry(alias(host)) }
}
