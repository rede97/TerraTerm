// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.remote

import com.google.gson.JsonObject
import com.google.gson.JsonParser
import io.github.rede97.terraterm.HostPlatform
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.EOFException
import java.nio.ByteBuffer
import java.nio.ByteOrder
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
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

class ReConsoleTest {
    private val service = ReConsole("Pixel_7-test")
    private val ack = """{"ok":true}"""
    private val baseline = """{"event":"initial","sessions":[],"removed":[]}"""
    private fun length(n: Int) = ByteBuffer.allocate(4).order(ByteOrder.LITTLE_ENDIAN).putInt(n).array()

    private inner class Channel(vararg frames: Any, tail: ByteArray = byteArrayOf()) : Bridge {
        override val input = ByteArrayInputStream(ByteArrayOutputStream().apply {
            for (frame in frames) {
                val payload = if (frame is String) frame.encodeToByteArray() else frame as ByteArray
                write(length(payload.size))
                write(payload)
            }
            write(tail)
        }.toByteArray())
        override val output = ByteArrayOutputStream()
        override fun close() = error("Only the caller owns the channel")

        fun request(operation: String): JsonObject {
            val frame = ByteBuffer.wrap(output.toByteArray()).order(ByteOrder.LITTLE_ENDIAN)
            assertEquals(frame.int, frame.remaining())
            val obj = JsonParser.parseString(ByteArray(frame.remaining()).also { frame.get(it) }.decodeToString()).asJsonObject
            assertEquals(operation, obj["op"].asString)
            assertEquals(JsonParser.parseString("""{"name":"Pixel_7-test","app":"terraterm","platform":"android"}"""), obj["client"])
            return obj
        }
    }

    private fun fails(failure: Failure, action: () -> Unit) {
        val error = assertThrows(RemoteError::class.java) { action() }
        assertEquals(failure, error.failure)
        assertNull(error.message)
        assertNull(error.cause)
    }

    private fun newKey() = KeyPairGenerator.getInstance("EC").apply {
        initialize(ECGenParameterSpec("secp256r1"))
    }.generateKeyPair()

    private fun ByteBuffer.field(): ByteArray = ByteArray(int).also { get(it) }

    @Test fun sshIdentityUsesStandardPublicBlobAndVerifiableSignatures() {
        val pair = newKey()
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

    @Test fun installingSendsOnlyThePublicKeyAndRequiresAMatchingReceipt() {
        val key = SshPublicKey(newKey().public as ECPublicKey)
        for (added in listOf(true, false)) {
            val channel = Channel("""{"ok":{"added":$added,"fingerprint":"${key.fingerprint}"}}""")
            assertEquals(added, service.installKey(channel, key))
            val request = channel.request("ssh.install_key")
            assertEquals(setOf("client", "op", "public_key"), request.keySet())
            val line = request["public_key"].asString.split(' ')
            assertEquals(2, line.size)
            assertEquals("ecdsa-sha2-nistp256", line.first())
            assertArrayEquals(key.blob, Base64.getDecoder().decode(line.last()))
        }
        for (wrong in listOf("""{"added":true,"fingerprint":"another"}""", """{"added":true}""",
            """{"fingerprint":"${key.fingerprint}"}""", """{"added":"true","fingerprint":"${key.fingerprint}"}""")) {
            fails(Failure.Protocol) { service.installKey(Channel("""{"ok":$wrong}"""), key) }
        }
    }

    @Test fun unsupportedBridgeOrRefusedRequestDoesNotRetryOrStartASecondHandshake() {
        val old = Channel()
        assertThrows(EOFException::class.java) { watchWithoutUpdates(old) }
        assertEquals(setOf("op", "client"), old.request("watch").keySet())
        for (error in listOf("""{"error":"service refused"}""", """{"code":"refused","error":"private server text"}""")) {
            val channel = Channel(error)
            fails(Failure.Service) { watchWithoutUpdates(channel) }
            assertEquals(setOf("op", "client"), channel.request("watch").keySet())
        }
        for (invalid in listOf("", "a b", "a/host", "设备", "x".repeat(65))) {
            assertThrows(IllegalArgumentException::class.java) { ReConsole(invalid) }
        }
    }

    @Test fun historyPreservesArgumentBoundariesButNotDisplayControls() {
        val channel = Channel("""{"ok":[{"id":"A_b-2","cwd":"/a\u001bdir","command":["tool","a b","","x\u202ey"]}]}""")
        assertEquals(listOf(Recent("/a dir", listOf("tool", "a b", "", "x y"))), service.history(channel))
        assertEquals(setOf("op", "client"), channel.request("recent.list").keySet())
        for (command in listOf("[12]", "[]", "[\"\"]", "[\"ok\",null]")) {
            fails(Failure.Protocol) {
                service.history(Channel("""{"ok":[{"id":"a","cwd":"/","command":$command}]}"""))
            }
        }
    }

    @Test fun watchPublishesOnlySnapshotsAndReplacesWholeRows() {
        val channel = Channel(ack, "",
            """{"event":"initial","sessions":[{"name":"old","status":"unavailable"},
                {"name":"job","status":"attached","host":{"title":"ab\u001bcd","pid":4294967295}}],"removed":[]}""",
            "", """{"sessions":[{"name":"job","status":"detached","host":{"pid":7}}],"removed":["old"],"event":"change"}""",
            """{"event":"change","sessions":[{"name":"job","status":"exited"}],"removed":[]}""",
            baseline, """{"error":"service stopped"}""")
        var pulses = 0
        val snapshots = mutableListOf<List<RemoteSession>>()
        fails(Failure.Service) { service.watch(channel, { rows, _ -> snapshots.add(rows) }, { pulses++ }) }
        assertEquals(6, pulses)
        assertEquals(listOf(
            listOf(RemoteSession("job", "attached", "ab cd", 4294967295L), RemoteSession("old", "unavailable", null, null)),
            listOf(RemoteSession("job", "detached", null, 7L)),
            listOf(RemoteSession("job", "exited", null, null)),
            emptyList(),
        ), snapshots)
        assertEquals(setOf("op", "client"), channel.request("watch").keySet())
    }

    @Test fun onlyValidBaselinesIdentifyTheRemoteSystemEvenWithNoSessions() {
        fun initial(os: String) = """{"platform":"$os","event":"initial","sessions":[],"removed":[]}"""
        val channel = Channel(ack, initial("linux"),
            """{"event":"change","platform":"windows","sessions":[{"name":"job","status":"exited"}],"removed":[]}""",
            initial("windows"), baseline, initial("macos"), initial("other"),
            """{"event":"initial","platform":null,"client":{"platform":"android"},"sessions":[],"removed":[]}""",
            """{"event":"initial","platform":"windows","sessions":[]}""")
        val systems = mutableListOf<HostPlatform?>()
        fails(Failure.Protocol) { service.watch(channel, { _, platform -> systems.add(platform) }, {}) }
        assertEquals(listOf(HostPlatform.Linux, HostPlatform.Linux, HostPlatform.Windows, null,
            HostPlatform.MacOS, null, null), systems)
    }

    @Test fun aLegacyBannerCannotOverrideTheManagerOrMisidentifyAnUnknownDistribution() {
        fun event(fields: String) = """{"event":"initial","sessions":[],"removed":[],$fields}"""
        val state = ReConsoleJson.Watch(HostPlatform.Ubuntu)
        state.apply(baseline.encodeToByteArray())
        assertEquals(HostPlatform.Ubuntu, state.platform)
        for ((fields, expected) in listOf(
            """"platform":"windows"""" to HostPlatform.Windows,
            """"distro":"arch","platform":"linux"""" to HostPlatform.Arch,
            """"platform":"linux","distro":"opensuse-leap"""" to HostPlatform.OpenSUSE,
            """"platform":"linux","distro":"unrecognized"""" to HostPlatform.Linux,
            """"platform":"macos","distro":"ubuntu"""" to HostPlatform.MacOS,
            """"platform":"other"""" to null,
        )) {
            state.apply(event(fields).encodeToByteArray())
            assertEquals(expected, state.platform)
        }
    }

    @Test fun labelsFollowTheLiveProcessNotItsIdentifierOrArguments() {
        val channel = Channel("""{"ok":[
            {"name":"run-abc","command":["/usr/bin/bash","--secret"],"cwd":"/start","host":{"pid":17,"profile":"Work","title":"stale"}},
            {"name":"job","command":["C:\\Tools\\pwsh.exe","token"],"cwd":"D:\\a\u001bpath","host":{"pid":21}},
            {"name":"gone","status":"exited","command":["/bin/sh"]}]}""")
        val labels = service.labels(channel)
        assertEquals(2, labels.size)
        val state = ReConsoleJson.Watch()
        fun update(event: String, pid: Int, extra: String = ""): SessionLabel {
            val frame = """{"event":"$event","removed":[],"sessions":[
                {"name":"run-abc","status":"attached","host":{"pid":$pid$extra}}]}"""
            return state.apply(frame.encodeToByteArray()).single().label(labels)
        }
        val live = update("initial", 17, ""","title":"editor","cwd":"/project"""")
        assertEquals(SessionLabel("editor", "Work", "/project"), live)
        assertEquals("Work", live.subtitleProfile)
        val cleared = update("change", 17)
        assertEquals("Work", cleared.heading)
        assertNull(cleared.subtitleProfile)
        assertEquals("/start", cleared.directory)
        assertTrue(cleared.launchDirectory)
        assertEquals(SessionLabel(), update("change", 18))
        val windows = RemoteSession("job", "attached", null, 21).label(labels)
        assertEquals(SessionLabel(profile = "pwsh.exe", directory = "D:\\a path", launchDirectory = true), windows)
        assertNull(ReConsoleJson.windowTitle("""C:\Tools\OpenConsole.exe"""))
        assertEquals("OpenConsole.exe", ReConsoleJson.windowTitle("OpenConsole.exe"))
    }

    private fun watchWithoutUpdates(channel: Channel) = service.watch(channel,
        { _, _ -> error("Published invalid rows") }, { error("Counted invalid frame as a pulse") })

    @Test fun watchRejectsIncompleteOrAmbiguousFramesWithoutPublishing() {
        for (bad in listOf("""{"ok":"true"}""", """{"ok":false}""", """{"ok":true,"ok":true}""",
            "{ok:true}", "$ack{}", """{"ok":true,"error":null}""")) {
            fails(Failure.Protocol) { watchWithoutUpdates(Channel(bad, baseline)) }
        }
        val live = """{"name":"a","status":"attached","host":{"pid":1}}"""
        val initial = baseline.replace("\"sessions\":[]", "\"sessions\":[$live]")
        for (bad in listOf(
            baseline.replace("initial", "change"), baseline.replace("removed", "missing"),
            baseline.replace("[]", "null"), initial.replace("attached", "other"),
            initial.replace("\"a\"", "\"a/1\""), initial.replace(live, "$live,$live"),
            initial.replace("pid", "shell_pid"), initial.replace(":1", ":0"), initial.replace(":1", ":4294967296"),
            initial.replace(":1", ":1.0"), initial.replace(":1", ":\"1\""), "$initial trailing",
        )) {
            fails(Failure.Protocol) { watchWithoutUpdates(Channel(ack, bad)) }
        }
        fails(Failure.Service) { watchWithoutUpdates(Channel(ack, """{"error":"private\u001btext"}""")) }
    }

    @Test fun rejectedDeltaDoesNotPublishPartialChangesOrExtendTheIdleDeadline() {
        val initial = """{"event":"initial","sessions":[{"name":"old","status":"exited"}],"removed":[]}"""
        val delta = """{"event":"change","removed":["old"],"sessions":[
            {"name":"new","status":"exited"},{"name":"bad","status":"attached","host":{"pid":-1}}]}"""
        var pulses = 0
        val snapshots = mutableListOf<List<RemoteSession>>()
        fails(Failure.Protocol) {
            service.watch(Channel(ack, initial, delta), { rows, _ -> snapshots.add(rows) }, { pulses++ })
        }
        assertEquals(listOf(listOf(RemoteSession("old", "exited", null, null))), snapshots)
        assertEquals(1, pulses)
    }

    @Test fun framesAreBoundedAndTruncationCannotPublishABaseline() {
        for (size in listOf(-1, 16 * 1024 * 1024 + 1)) {
            fails(Failure.Protocol) { watchWithoutUpdates(Channel(ack, tail = length(size))) }
        }
        val truncated = length(baseline.length + 1) + baseline.encodeToByteArray()
        assertThrows(EOFException::class.java) { watchWithoutUpdates(Channel(ack, tail = truncated)) }
        val deep = "[".repeat(64) + "]".repeat(64)
        val huge = "x".repeat(256 * 1024 + 1)
        for (value in listOf(deep, "\"$huge\"")) {
            val bad = baseline.dropLast(1) + ""","extra":$value}"""
            fails(Failure.Protocol) { watchWithoutUpdates(Channel(ack, bad)) }
        }
        val malformed = """{"ok":true,"extra":"""".encodeToByteArray() + 0xff.toByte() + "\"}".encodeToByteArray()
        fails(Failure.Protocol) { watchWithoutUpdates(Channel(malformed)) }
    }
}
