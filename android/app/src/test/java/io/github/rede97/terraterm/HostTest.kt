// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm

import io.github.rede97.reconsole.Compression
import io.github.rede97.reconsole.Feature
import io.github.rede97.reconsole.HostPlatform
import io.github.rede97.reconsole.Negotiated
import io.github.rede97.reconsole.ProtocolVersion
import io.github.rede97.reconsole.validIdentifier
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class HostTest {
    private val lab = Host("one", "Lab", "work.example", 22, "user", "lab")

    @Test fun serviceIsPartOfIdentityButAliasAndCaseAreNot() {
        val hosts = listOf(lab)
        val second = lab.copy(id = "two", alias = "Desktop", address = "WORK.example", service = "LAB")
        assertEquals(Host.Problem.Duplicate, second.problem(hosts))
        assertNull(second.copy(service = "default").problem(hosts))
        assertNull(second.copy(user = "other").problem(hosts))
        assertNull(lab.copy(alias = "New name").problem(hosts))
    }

    @Test fun oldHostsUseAutoAndCompressionEditsKeepTrustAndDedicatedKeys() {
        val trusted = lab.copy(authentication = Authentication.HostKey, pin = "SSH", keyFingerprint = "dedicated",
            keyInstalled = true, platform = HostPlatform.Linux)
        assertEquals(Compression.Auto, restoreCompression(""))
        assertEquals(Compression.Auto, restoreCompression("unknown"))
        for (mode in Compression.entries) {
            val draft = lab.copy(authentication = trusted.authentication, compression = restoreCompression(mode.name))
            val edited = draft.edited(trusted)
            assertEquals(trusted.copy(compression = mode), edited)
            assertTrue(edited.sameTarget(trusted))
            assertEquals(Host.Problem.Duplicate, edited.copy(id = "other").problem(listOf(trusted)))
        }
    }

    @Test fun optionalCompressionDoesNotMakeOlderHostsLookLimited() {
        val supported = Negotiated("test", "windows", ProtocolVersion.CURRENT, Feature.entries.toSet())
        val terminalOnly = supported.copy(features = supported.features - Feature.ZstdFrames)
        val older = terminalOnly.copy(features = terminalOnly.features - Feature.Zstd)
        for (mode in Compression.entries) {
            val host = lab.copy(compression = mode)
            assertFalse(supported.limitedFor(host))
            assertFalse(terminalOnly.limitedFor(host))
            assertFalse(terminalOnly.missingFor(host, Feature.ZstdFrames))
            assertEquals(mode == Compression.On, older.limitedFor(host))
            assertEquals(mode == Compression.On, older.missingFor(host, Feature.Zstd))
            assertTrue(older.copy(features = older.features - Feature.Recent).limitedFor(host))
        }
    }

    @Test fun changingTheTargetNeverTransfersAnSshIdentity() {
        val trusted = lab.copy(pin = "SHA256:host", keyFingerprint = "SHA256:phone", keyInstalled = true,
            platform = HostPlatform.Linux)
        val renamed = lab.copy(alias = "Renamed").edited(trusted)
        assertEquals(HostPlatform.Linux, renamed.platform)
        assertNull(trusted.forgetServer().platform)
        assertEquals(trusted.keyFingerprint, renamed.keyFingerprint)
        assertTrue(renamed.keyInstalled)
        assertEquals(trusted.pin, renamed.pin)
        for (changed in listOf(trusted.copy(id = "other"), trusted.copy(user = "root"),
            trusted.copy(program = "/opt/reconsole"),
            trusted.copy(address = "other.example"), trusted.copy(port = 2222), trusted.copy(service = "new"))) {
            val updated = changed.edited(trusted)
            assertNull(updated.pin)
            assertNull(updated.platform)
            assertNull(updated.keyFingerprint)
            assertFalse(updated.keyInstalled)
        }
    }

    @Test fun renamingAnExistingPasswordHostKeepsItsLoginAndTrust() {
        val existing = lab.copy(authentication = Authentication.restore(null, "Password", installed = false),
            pin = "server")
        val renamed = existing.copy(alias = "Work").edited(existing)
        assertEquals(Authentication.Password, renamed.authentication)
        assertEquals("server", renamed.pin)
        assertNull(renamed.keyFingerprint)
    }

    @Test fun editingAnAdbHostCannotPromoteItToASavedConnection() {
        val temporary = lab.copy(temporary = true, pin = "verified")
        val renamed = lab.copy(alias = "New label").edited(temporary)
        assertTrue(renamed.temporary)
        assertEquals("verified", renamed.pin)
        val moved = lab.copy(service = "another").edited(temporary)
        assertTrue(moved.temporary)
        assertNull(moved.pin)
    }

    @Test fun retiredFileLoginsPromptWithoutOfferingAnyKeystoreIdentity() {
        for (installed in listOf(false, true)) {
            val explicitFile = Authentication.restore("PrivateKey", "Password", installed)
            assertEquals(Authentication.Password, explicitFile)
            assertFalse(explicitFile.storedKey)
        }
        assertEquals(Authentication.Password, Authentication.restore(null, "PrivateKey", installed = false))
    }

    @Test fun previouslyInstalledKeysKeepTheirOwnKeystoreIdentity() {
        val legacy = Authentication.restore(null, "PrivateKey", installed = true)
        assertEquals(Authentication.HostKey, legacy)
        assertEquals(Authentication.HostKey, Authentication.restore("HostKey", "PrivateKey", installed = true))
        assertEquals(Authentication.DeviceKey, Authentication.restore("DeviceKey", "Password", installed = true))
        val host = lab.copy(authentication = legacy, pin = "SSH", keyFingerprint = "dedicated", keyInstalled = true)
        assertEquals(Authentication.Password, host.withoutHostKey().authentication)
        assertEquals("SSH", host.withoutHostKey().pin)
        assertEquals(Authentication.Password, host.copy(user = "another").edited(host).authentication)
        assertEquals(Authentication.DeviceKey, host.copy(authentication = Authentication.DeviceKey).forgetServer().authentication)
    }

    @Test fun endpointKeepsThePortSeparateFromTheAddress() {
        val ipv6 = lab.copy(address = "2001:db8::1", port = 65535)
        assertNull(ipv6.problem(emptyList()))
        assertEquals("user@[2001:db8::1]:65535", ipv6.destination)
        for (bad in listOf("", "user@lab", "lab:22", "ssh://work", "10.1.1.256", "::1:invalid")) {
            assertEquals(bad, Host.Problem.Address, lab.copy(address = bad).problem(emptyList()))
        }
        for (port in listOf(0, 65536)) assertEquals(Host.Problem.Port, lab.copy(port = port).problem(emptyList()))
        assertNull(lab.copy(port = 1).problem(emptyList()))
    }

    @Test fun bridgeNamesAreNotCommandLines() {
        for (bad in listOf("-option", "x;echo", "svc a", "a".repeat(65))) {
            assertEquals(Host.Problem.Service, lab.copy(service = bad).problem(emptyList()))
        }
        assertNull(lab.copy(service = "a".repeat(64)).problem(emptyList()))
    }

    @Test fun defaultNamePreservesTheInstallationSuffixOnLongOrNonAsciiModels() {
        val name = defaultDeviceName("Model ".repeat(30), "a91cf2")
        assertTrue(validIdentifier(name))
        assertTrue(name.endsWith("-a91cf2-terraterm"))
        assertEquals("android-phone-a91cf2-terraterm", defaultDeviceName("手机", "a91cf2"))
        assertFalse(validIdentifier("my phone"))
        assertFalse(validIdentifier("-".repeat(65)))
    }
}
