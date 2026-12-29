// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.remote

import com.jcraft.jsch.Identity
import io.github.rede97.reconsole.Failure
import io.github.rede97.reconsole.OpenSshPublicKey
import io.github.rede97.reconsole.RemoteError
import org.bouncycastle.crypto.signers.StandardDSAEncoding
import org.bouncycastle.util.BigIntegers
import java.io.IOException
import java.nio.ByteBuffer
import java.security.GeneralSecurityException
import java.security.MessageDigest
import java.security.PrivateKey
import java.security.ProviderException
import java.security.Signature
import java.security.interfaces.ECPublicKey
import java.util.Base64

private const val ALGORITHM = "ecdsa-sha2-nistp256"
private val algorithmBytes = ALGORITHM.encodeToByteArray()

internal fun sshFingerprint(blob: ByteArray): String = "SHA256:" + Base64.getEncoder().withoutPadding()
    .encodeToString(MessageDigest.getInstance("SHA-256").digest(blob))

// SSH strings and positive mpints both use big-endian 32-bit lengths (RFC 4251).
private fun strings(vararg fields: ByteArray): ByteArray {
    val result = ByteBuffer.allocate(fields.sumOf { 4 + it.size })
    for (field in fields) result.putInt(field.size).put(field)
    return result.array()
}

/** Only this public representation crosses the ReConsole boundary. */
internal class SshPublicKey(publicKey: ECPublicKey) : OpenSshPublicKey {
    val blob: ByteArray
    override val fingerprint: String
    override val line: String

    init {
        require(publicKey.params.curve.field.fieldSize == 256)
        val point = ByteArray(65)
        point[0] = 4 // uncompressed SEC1 encoding
        BigIntegers.asUnsignedByteArray(publicKey.w.affineX, point, 1, 32)
        BigIntegers.asUnsignedByteArray(publicKey.w.affineY, point, 33, 32)
        blob = strings(algorithmBytes, "nistp256".encodeToByteArray(), point)
        fingerprint = sshFingerprint(blob)
        line = "$ALGORITHM ${Base64.getEncoder().encodeToString(blob)}"
    }
}

/** JSch identity backed by an opaque Android Keystore handle, never a private key export. */
internal class SshIdentity(publicKey: ECPublicKey, key: PrivateKey) : Identity {
    val sshKey = SshPublicKey(publicKey)
    private val order = publicKey.params.order
    private var handle: PrivateKey? = key

    override fun getName() = sshKey.fingerprint
    override fun getAlgName() = ALGORITHM
    override fun getPublicKeyBlob() = sshKey.blob
    override fun isEncrypted() = false
    override fun setPassphrase(passphrase: ByteArray?) = passphrase == null || passphrase.isEmpty()
    override fun clear() { handle = null }
    override fun getSignature(data: ByteArray, alg: String): ByteArray? =
        if (alg == ALGORITHM) getSignature(data) else null

    override fun getSignature(data: ByteArray): ByteArray? {
        val signingKey = handle ?: return null
        return try {
            val signer = Signature.getInstance("SHA256withECDSA")
            signer.initSign(signingKey)
            signer.update(data)
            val (r, s) = StandardDSAEncoding.INSTANCE.decode(order, signer.sign())
            strings(algorithmBytes, strings(r.toByteArray(), s.toByteArray()))
        } catch (_: GeneralSecurityException) {
            throw RemoteError(Failure.LocalKey)
        } catch (_: ProviderException) {
            throw RemoteError(Failure.LocalKey)
        } catch (_: IOException) {
            throw RemoteError(Failure.LocalKey)
        }
    }
}
