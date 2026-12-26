// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.remote

import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import io.github.rede97.terraterm.Device
import io.github.rede97.terraterm.Host
import java.io.IOException
import java.security.GeneralSecurityException
import java.security.KeyStore
import java.security.ProviderException
import java.security.SecureRandom
import java.util.Base64
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/** API 30 cannot consistently sign Ed25519 in hardware. Only the wrapping key lives in Keystore. */
internal object DeviceVault {
    private const val ALIAS = "terraterm.reconsole.wrap.v1"
    private const val KEYSTORE = "AndroidKeyStore"
    private const val IV_SIZE = 12

    @Synchronized
    private fun wrappingKey(create: Boolean): SecretKey {
        val store = KeyStore.getInstance(KEYSTORE).apply { load(null) }
        val existing = store.getKey(ALIAS, null)
        if (existing is SecretKey) return existing
        if (!create) throw RemoteError(Failure.LocalKey)
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE)
        generator.init(KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setKeySize(256).setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE).build())
        return generator.generateKey()
    }

    private fun binding(host: Host, name: String) = listOf(
        ALIAS, host.id, host.address, host.port.toString(), host.user, host.service,
        requireNotNull(host.pin), name,
    ).joinToString("\u0000").encodeToByteArray()

    private inline fun <T> vaultOperation(block: () -> T): T = try {
        block()
    } catch (_: GeneralSecurityException) {
        throw RemoteError(Failure.LocalKey)
    } catch (_: ProviderException) {
        throw RemoteError(Failure.LocalKey)
    } catch (_: IllegalArgumentException) {
        throw RemoteError(Failure.LocalKey)
    } catch (_: IOException) {
        throw RemoteError(Failure.LocalKey)
    }

    fun create(host: Host, name: String): Device = vaultOperation {
        val seed = ByteArray(32).also(SecureRandom()::nextBytes)
        try {
            val cipher = Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(Cipher.ENCRYPT_MODE, wrappingKey(create = true))
            cipher.updateAAD(binding(host, name))
            val sealed = Base64.getEncoder().encodeToString(cipher.iv + cipher.doFinal(seed))
            Device(name, ReConsole.fingerprint(seed), sealed)
        } finally {
            seed.fill(0)
        }
    }

    fun <T> withSeed(host: Host, block: (ByteArray) -> T): T {
        val device = host.device ?: throw RemoteError(Failure.LocalKey)
        val seed = vaultOperation {
            val sealed = Base64.getDecoder().decode(device.sealedSeed)
            if (sealed.size != IV_SIZE + 32 + 16) throw RemoteError(Failure.LocalKey)
            val cipher = Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(Cipher.DECRYPT_MODE, wrappingKey(create = false), GCMParameterSpec(128, sealed, 0, IV_SIZE))
            cipher.updateAAD(binding(host, device.name))
            cipher.doFinal(sealed, IV_SIZE, sealed.size - IV_SIZE)
        }
        try {
            if (ReConsole.fingerprint(seed) != device.fingerprint) throw RemoteError(Failure.LocalKey)
            return block(seed)
        } finally {
            seed.fill(0)
        }
    }
}
