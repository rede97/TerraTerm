// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.remote

import java.nio.ByteBuffer
import java.security.KeyPairGenerator
import java.security.Signature
import java.security.interfaces.ECPublicKey
import java.security.spec.ECGenParameterSpec
import java.util.Base64
import org.bouncycastle.crypto.signers.StandardDSAEncoding
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SshIdentityTest {
    private fun ByteBuffer.field(): ByteArray = ByteArray(int).also { get(it) }

    @Test fun sshIdentityUsesStandardPublicBlobAndVerifiableSignatures() {
        val pair = KeyPairGenerator.getInstance("EC").apply {
            initialize(ECGenParameterSpec("secp256r1"))
        }.generateKeyPair()
        val pub = pair.public as ECPublicKey
        val identity = SshIdentity(pub, pair.private)
        val blob = ByteBuffer.wrap(identity.publicKeyBlob)
        assertEquals("ecdsa-sha2-nistp256", blob.field().decodeToString())
        assertEquals("nistp256", blob.field().decodeToString())
        val point = blob.field()
        assertEquals(65, point.size)
        assertEquals(4, point[0].toInt())
        assertEquals(pub.w.affineX, java.math.BigInteger(1, point.copyOfRange(1, 33)))
        assertEquals(pub.w.affineY, java.math.BigInteger(1, point.copyOfRange(33, 65)))
        assertFalse(blob.hasRemaining())
        val line = identity.sshKey.line.split(' ')
        assertEquals(2, line.size)
        assertEquals(identity.algName, line.first())
        assertArrayEquals(identity.publicKeyBlob, Base64.getDecoder().decode(line.last()))
        val data = "session challenge".encodeToByteArray()
        val signature = ByteBuffer.wrap(identity.getSignature(data, identity.algName)!!)
        assertEquals(identity.algName, signature.field().decodeToString())
        val parts = ByteBuffer.wrap(signature.field())
        val der = StandardDSAEncoding.INSTANCE.encode(pub.params.order,
            java.math.BigInteger(parts.field()), java.math.BigInteger(parts.field()))
        val verifier = Signature.getInstance("SHA256withECDSA")
        verifier.initVerify(pub)
        verifier.update(data)
        assertTrue(verifier.verify(der))
        assertNull(identity.getSignature(data, "ssh-rsa"))
        identity.clear()
        assertNull(identity.getSignature(data))
    }
}
