// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.remote

import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.EOFException
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.security.KeyFactory
import java.security.MessageDigest
import java.security.Signature
import java.security.spec.X509EncodedKeySpec
import java.util.Base64
import org.bouncycastle.util.encoders.Hex
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

class ReConsoleTest {
    // RFC 8032 section 7.1, test 1. Verify the actual signed wire bytes with the JDK provider.
    private val seed = Hex.decode("9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60")
    private val publicKey = Hex.decode("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a")
    private val nonce = ByteArray(32) { it.toByte() }
    private val wake = "ReConsole/wake/v1".encodeToByteArray()
    private val hello = "ReConsole/device/v1".encodeToByteArray()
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

        fun sent(): ByteBuffer = ByteBuffer.wrap(output.toByteArray()).order(ByteOrder.LITTLE_ENDIAN).apply {
            assertEquals(hello.size, int)
            assertArrayEquals(hello, ByteArray(hello.size).also { get(it) })
        }
    }

    private fun ByteBuffer.proof(scope: String, challenge: ByteArray, request: String) {
        val data = request.encodeToByteArray()
        assertEquals(96 + data.size, int)
        assertArrayEquals(publicKey, ByteArray(32).also { get(it) })
        val signature = ByteArray(64).also { get(it) }
        assertArrayEquals(data, ByteArray(data.size).also { get(it) })
        val key = X509EncodedKeySpec(Hex.decode("302a300506032b6570032100") + publicKey)
        val verifier = Signature.getInstance("Ed25519")
        verifier.initVerify(KeyFactory.getInstance("Ed25519").generatePublic(key))
        verifier.update("ReConsole/device/v1\u0000$scope\u0000".encodeToByteArray())
        verifier.update(challenge)
        verifier.update(data)
        assertTrue(verifier.verify(signature))
    }

    private fun fails(failure: Failure, action: () -> Unit) {
        val error = assertThrows(RemoteError::class.java) { action() }
        assertEquals(failure, error.failure)
        assertNull(error.message)
        assertNull(error.cause)
    }

    @Test fun inviteMustBeExactAndBoundToTheNormalizedInstance() {
        val key = "reconsole:pair:v1:lab-2:0123456789ABCDEF0123456789abcdef"
        assertTrue(validInvite("00001234", "lab-2"))
        assertTrue(validInvite(key, "Lab-2"))
        assertFalse(validInvite(key, "other"))
        for (bad in listOf("", "1234567", "012345678", "１２３４５６７８", "12345678\n", "+1234567",
            key.replace("lab", "Lab"), key.replace('0', 'g'), key.dropLast(1), "$key ", "$key:other")) {
            assertFalse(validInvite(bad, "lab-2"))
        }
        for (bad in listOf("", "-lab", "wake/lab", "lab;exit", "x".repeat(65))) {
            assertFalse(validInvite(key.replace("lab-2", bad), bad))
        }
    }

    @Test fun submitSignsBothScopesAndUsesTheLocalFingerprint() {
        val first = ByteArray(32) { 9 }
        val channel = Channel(wake + first, nonce,
            """{"ok":{"pending":"phone_a","role":"manage","session":null,"fingerprint":"not ours"}}""")
        ReConsole.submit(channel, "Lab", seed, "Phone_A", "00001234")
        val request = """{"op":"pair.submit","name":"phone_a","invite":"00001234"}"""
        with(channel.sent()) {
            proof("wake/lab", first, request)
            proof("lab", nonce, request)
            assertFalse(hasRemaining())
        }
        val digest = MessageDigest.getInstance("SHA-256").digest(publicKey)
        assertEquals("SHA256:" + Base64.getEncoder().withoutPadding().encodeToString(digest), ReConsole.fingerprint(seed))
    }

    @Test fun submitRejectsWrongNameRoleOrMissingExplicitNullScope() {
        for (body in listOf(
            """{"pending":"other","role":"manage","session":null}""",
            """{"pending":"phone","role":"control","session":null}""",
            """{"pending":"phone","role":"manage"}""",
            """{"pending":"phone","role":"manage","session":"null"}""",
        )) {
            fails(Failure.Protocol) {
                ReConsole.submit(Channel(nonce, """{"ok":$body}"""), "lab", seed, "phone", "01234567")
            }
        }
    }

    @Test fun preflightIsNeverASubstituteForTheManagerChallenge() {
        val denied = """{"error":"device access denied"}""" // exactly 32 bytes
        for (bad in listOf(nonce.copyOf(31), nonce.copyOf(33), wake + nonce.copyOf(31))) {
            val channel = Channel(bad)
            fails(Failure.Protocol) { ReConsole.history(channel, "lab", seed) }
            assertFalse(channel.sent().hasRemaining())
        }
        for (prefix in listOf(byteArrayOf(), wake)) {
            val channel = Channel(prefix + denied.encodeToByteArray())
            fails(Failure.Denied) { ReConsole.history(channel, "lab", seed) }
            assertFalse(channel.sent().hasRemaining())
        }
        val channel = Channel(wake + nonce, wake + nonce)
        fails(Failure.Protocol) { ReConsole.history(channel, "lab", seed) }
        with(channel.sent()) {
            proof("wake/lab", nonce, """{"op":"recent.list"}""")
            assertFalse(hasRemaining())
        }
    }

    @Test fun historyPreservesArgumentBoundariesButNotDisplayControls() {
        val challenge = nonce.clone().also { it[0] = '{'.code.toByte() }
        val channel = Channel(challenge,
            """{"ok":[{"id":"A_b-2","cwd":"/a\u001bdir","command":["tool","a b","","x\u202ey"]}]}""")
        assertEquals(listOf(Recent("/a dir", listOf("tool", "a b", "", "x y"))),
            ReConsole.history(channel, "lab", seed))
        with(channel.sent()) {
            proof("lab", challenge, """{"op":"recent.list"}""")
            assertFalse(hasRemaining())
        }
        for (command in listOf("[12]", "[]", "[\"\"]", "[\"ok\",null]")) {
            fails(Failure.Protocol) {
                ReConsole.history(Channel(nonce, """{"ok":[{"id":"a","cwd":"/","command":$command}]}"""), "lab", seed)
            }
        }
    }

    @Test fun watchPublishesOnlySnapshotsAndReplacesWholeRows() {
        val channel = Channel(nonce, ack, "",
            """{"event":"initial","sessions":[{"name":"old","status":"unavailable"},
                {"name":"job","status":"attached","host":{"title":"ab\u001bcd","pid":4294967295}}],"removed":[]}""",
            "", """{"sessions":[{"name":"job","status":"detached","host":{"pid":7}}],"removed":["old"],"event":"change"}""",
            """{"event":"change","sessions":[{"name":"job","status":"exited"}],"removed":[]}""",
            baseline, """{"error":"device access revoked"}""")
        var pulses = 0
        val snapshots = mutableListOf<List<RemoteSession>>()
        fails(Failure.Revoked) {
            ReConsole.watch(ReConsole.subscribe(channel, "lab", seed), { snapshots.add(it) }, { pulses++ })
        }
        assertEquals(6, pulses)
        assertEquals(listOf(
            listOf(RemoteSession("job", "attached", "ab cd", 4294967295L), RemoteSession("old", "unavailable", null, null)),
            listOf(RemoteSession("job", "detached", null, 7L)),
            listOf(RemoteSession("job", "exited", null, null)),
            emptyList(),
        ), snapshots)
        with(channel.sent()) {
            proof("lab", nonce, """{"op":"watch"}""")
            assertFalse(hasRemaining())
        }
    }

    private fun watchWithoutUpdates(channel: Channel) = ReConsole.watch(ReConsole.subscribe(channel, "lab", seed),
        { error("Published invalid rows") }, { error("Counted invalid frame as a pulse") })

    @Test fun watchRejectsIncompleteOrAmbiguousFramesWithoutPublishing() {
        for (bad in listOf("""{"ok":"true"}""", """{"ok":false}""", """{"ok":true,"ok":true}""",
            "{ok:true}", "$ack{}", """{"ok":true,"error":null}""")) {
            fails(Failure.Protocol) { watchWithoutUpdates(Channel(nonce, bad, baseline)) }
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
            fails(Failure.Protocol) { watchWithoutUpdates(Channel(nonce, ack, bad)) }
        }
        fails(Failure.Service) { watchWithoutUpdates(Channel(nonce, ack, """{"error":"private\u001btext"}""")) }
    }

    @Test fun rejectedDeltaDoesNotPublishPartialChangesOrExtendTheIdleDeadline() {
        val initial = """{"event":"initial","sessions":[{"name":"old","status":"exited"}],"removed":[]}"""
        val delta = """{"event":"change","removed":["old"],"sessions":[
            {"name":"new","status":"exited"},{"name":"bad","status":"attached","host":{"pid":-1}}]}"""
        val snapshots = mutableListOf<List<RemoteSession>>()
        var pulses = 0
        fails(Failure.Protocol) {
            val input = ReConsole.subscribe(Channel(nonce, ack, initial, delta), "lab", seed)
            ReConsole.watch(input, { snapshots.add(it) }, { pulses++ })
        }
        assertEquals(listOf(listOf(RemoteSession("old", "exited", null, null))), snapshots)
        assertEquals(1, pulses)
    }

    @Test fun framesAreBoundedAndTruncationCannotPublishABaseline() {
        for (size in listOf(-1, 16 * 1024 * 1024 + 1)) {
            fails(Failure.Protocol) { watchWithoutUpdates(Channel(nonce, ack, tail = length(size))) }
        }
        val truncated = length(baseline.length + 1) + baseline.encodeToByteArray()
        assertThrows(EOFException::class.java) { watchWithoutUpdates(Channel(nonce, ack, tail = truncated)) }
        val deep = "[".repeat(64) + "]".repeat(64)
        val huge = "x".repeat(256 * 1024 + 1)
        for (value in listOf(deep, "\"$huge\"")) {
            val bad = baseline.dropLast(1) + ""","extra":$value}"""
            fails(Failure.Protocol) { watchWithoutUpdates(Channel(nonce, ack, bad)) }
        }
        val malformed = """{"ok":true,"extra":"""".encodeToByteArray() + 0xff.toByte() + "\"}".encodeToByteArray()
        fails(Failure.Protocol) { watchWithoutUpdates(Channel(nonce, malformed)) }
    }
}
