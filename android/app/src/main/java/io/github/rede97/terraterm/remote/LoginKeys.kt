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
import java.security.interfaces.ECPublicKey
import java.security.spec.ECGenParameterSpec

/** One non-exportable SSH signing key for each explicitly trusted destination. */
internal object LoginKeys {
    private const val STORE = "AndroidKeyStore"

    private fun alias(host: Host): String {
        val target = listOf(host.id, host.address, host.port, host.user, host.service, host.program,
            requireNotNull(host.pin)).joinToString("\u0000")
        return "terraterm.ssh." + sshFingerprint(target.encodeToByteArray())
    }

    @Synchronized
    private fun <T> access(host: Host, action: (KeyStore, String) -> T): T {
        try {
            val store = KeyStore.getInstance(STORE).apply { load(null) }
            return action(store, alias(host))
        } catch (_: GeneralSecurityException) {
            throw RemoteError(Failure.LocalKey)
        } catch (_: ProviderException) {
            throw RemoteError(Failure.LocalKey)
        } catch (_: IOException) {
            throw RemoteError(Failure.LocalKey)
        }
    }

    fun publicKey(host: Host): SshPublicKey = access(host) { store, alias ->
        val existing = store.getCertificate(alias)?.publicKey
        if (existing != null) {
            val key = SshPublicKey(existing as ECPublicKey)
            if (host.keyFingerprint != null && key.fingerprint != host.keyFingerprint) throw RemoteError(Failure.LocalKey)
            return@access key
        }
        if (host.keyFingerprint != null) throw RemoteError(Failure.LocalKey)
        val generator = KeyPairGenerator.getInstance(KeyProperties.KEY_ALGORITHM_EC, STORE)
        generator.initialize(KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_SIGN)
            .setAlgorithmParameterSpec(ECGenParameterSpec("secp256r1"))
            .setDigests(KeyProperties.DIGEST_SHA256).build())
        SshPublicKey(generator.generateKeyPair().public as ECPublicKey)
    }

    fun identity(host: Host): SshIdentity = access(host) { store, alias ->
        val entry = store.getEntry(alias, null) as? KeyStore.PrivateKeyEntry ?: throw RemoteError(Failure.LocalKey)
        val identity = SshIdentity(entry.certificate.publicKey as ECPublicKey, entry.privateKey)
        if (host.keyFingerprint != identity.sshKey.fingerprint) throw RemoteError(Failure.LocalKey)
        identity
    }

    fun remove(host: Host) = access(host) { store, alias -> store.deleteEntry(alias) }
}
