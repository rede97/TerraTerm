// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.remote

import com.jcraft.jsch.HostKeyRepository
import com.jcraft.jsch.JSch
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertThrows
import org.junit.Test

class SshLinkTest {
    private val blob = "abc".encodeToByteArray()
    private val fingerprint = "SHA256:ungWv48Bz+pBQUDeXa4iI7ADYaOWF3qctBD/YfIAFa0"

    @Test fun probeAndChangedKeyExposeOnlyTheRawBlobFingerprintBeforeAuthentication() {
        for (pin in listOf(null, fingerprint.lowercase())) {
            var loaded = false
            val keys = SshHostKeys(JSch(), pin)
            keys.loadCredentials = { loaded = true }
            val result = keys.check("[example.org]:2222", blob)
            assertEquals(if (pin == null) HostKeyRepository.NOT_INCLUDED else HostKeyRepository.CHANGED, result)
            assertEquals(fingerprint, keys.rejected)
            assertFalse(loaded)
        }
    }

    @Test fun matchingPinLoadsCredentialsOnceButNeverApprovesAnotherKey() {
        val keys = SshHostKeys(JSch(), fingerprint)
        var loads = 0
        keys.loadCredentials = { loads++ }
        repeat(2) { assertEquals(HostKeyRepository.OK, keys.check("example.org", blob)) }
        assertEquals(HostKeyRepository.CHANGED, keys.check("example.org", byteArrayOf(0, 1, 2)))
        assertEquals(1, loads)
    }

    @Test fun serviceIsCheckedBeforeCaseFoldingOrCommandConstruction() {
        assertEquals("reconsole bridge lab_2-us", sshBridgeCommand("LAB_2-US"))
        for (bad in listOf("-x", "\u212A", "x\nwhoami", "$(id)", "%PATH%", "a".repeat(65))) {
            val error = assertThrows(RemoteError::class.java) { sshBridgeCommand(bad) }
            assertEquals(Failure.Bridge, error.failure)
        }
    }
}
