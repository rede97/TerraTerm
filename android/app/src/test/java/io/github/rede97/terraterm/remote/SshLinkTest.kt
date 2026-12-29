// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.remote

import com.jcraft.jsch.HostKeyRepository
import com.jcraft.jsch.JSch
import io.github.rede97.reconsole.Failure
import io.github.rede97.reconsole.HostPlatform
import io.github.rede97.reconsole.RemoteError
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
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

    @Test fun legacyHostHintsRequireAnExplicitSshProductOrVendor() {
        assertEquals(HostPlatform.Ubuntu, sshPlatformHint("SSH-2.0-OpenSSH_8.2p1 Ubuntu-4ubuntu0.13"))
        assertEquals(HostPlatform.Debian, sshPlatformHint("SSH-2.0-OpenSSH_9.2p1 Debian-2+deb12u5"))
        assertEquals(HostPlatform.Windows, sshPlatformHint("SSH-2.0-OpenSSH_for_Windows_9.5"))
        assertEquals(HostPlatform.MacOS, sshPlatformHint("SSH-2.0-OpenSSH_9.9 Darwin"))
        assertNull(sshPlatformHint("SSH-2.0-OpenSSH_9.9"))
        assertNull(sshPlatformHint("SSH-2.0-OpenSSH_9.9 NotUbuntu"))
    }

    @Test fun nonInteractiveSshAcceptsOnlyAReConsoleExecutableNotAShellFragment() {
        val path = "/home/alice/.local/bin/reconsole"
        assertEquals("$path bridge default", sshBridgeCommand(path, "default"))
        assertEquals("C:\\Tools\\reconsole.exe bridge lab", sshBridgeCommand("C:/Tools/reconsole.exe", "lab"))
        for (bad in listOf("reconsole;id", "bin/reconsole", "~/reconsole", "/bin/sh", "/../reconsole",
            "//tmp/reconsole", "/a b/reconsole", "/a\\b/reconsole", "/a\nb/reconsole", "/$(id)/reconsole",
            "C:/Tools/../reconsole.exe", "C:/%TEMP%/reconsole.exe", "C:/Tools/reconsole.exe & dir")) {
            assertEquals(Failure.Bridge, assertThrows(RemoteError::class.java) {
                sshBridgeCommand(bad, "default")
            }.failure)
        }
    }

    @Test fun serviceIsCheckedBeforeCaseFoldingOrCommandConstruction() {
        assertEquals("reconsole bridge lab_2-us", sshBridgeCommand("reconsole", "LAB_2-US"))
        for (bad in listOf("-x", "\u212A", "x\nwhoami", "$(id)", "%PATH%", "a".repeat(65))) {
            val error = assertThrows(RemoteError::class.java) { sshBridgeCommand("reconsole", bad) }
            assertEquals(Failure.Bridge, error.failure)
        }
    }
}
