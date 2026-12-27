// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.remote

import com.google.gson.JsonParser
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.nio.ByteBuffer
import java.nio.ByteOrder.LITTLE_ENDIAN
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertSame
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

class TerminalWireTest {
    private val service = ReConsole("phone-7")
    private val started = """{"ok":{"name":"run-ab","host":{"pid":4294967295,"shell_pid":8},"status":"detached"}}"""
    private val target = SessionRef("run-ab", 4294967295L)

    private class Channel(json: String, tail: ByteArray = byteArrayOf()) : Bridge {
        override val input = ByteArrayInputStream(json.encodeToByteArray().let { payload ->
            ByteBuffer.allocate(4 + payload.size + tail.size).order(LITTLE_ENDIAN)
                .putInt(payload.size).put(payload).put(tail).array()
        })
        override val output = ByteArrayOutputStream()
        var closed = false
        override fun close() { closed = true }

        fun expect(fields: String) {
            val data = ByteBuffer.wrap(output.toByteArray()).order(LITTLE_ENDIAN)
            assertEquals(data.int, data.remaining())
            val sent = ByteArray(data.remaining()).also { data.get(it) }.decodeToString(throwOnInvalidSequence = true)
            val client = """{"name":"phone-7","app":"terraterm","platform":"android"}"""
            assertEquals(JsonParser.parseString("""{"client":$client,$fields}"""), JsonParser.parseString(sent))
        }
    }

    private fun fails(failure: Failure, action: () -> Unit) {
        val error = assertThrows(RemoteError::class.java) { action() }
        assertEquals(failure, error.failure)
    }

    @Test fun catalogKeepsDistinctAliasesAndLaunchesExactArgumentsOnlyForDirectCommands() {
        val channel = Channel("""{"ok":{
            "discovered":[{"name":"Tool","command":["/apps/tool x","--flag","a b","","a\"b","a\nb"]}],
            "saved":[{"name":"Bash","command":["zsh","-l"]},
                     {"name":"Board","command":["reconsole:serial-profile:v1","{}"]},
                     {"name":"Port","command":["reconsole:serial:v1","{}"]},
                     {"name":"Old","command":["C:\\utils\\TerraTerm-Serial.exe","{}"]},
                     {"name":"Another shell","command":["zsh","-l"]}],
            "home":"/home/A B","history":false,"login":{"name":"Bash","command":["/bin/bash"]}}}""")
        val catalog = service.catalog { channel }
        assertTrue(channel.closed)
        channel.expect(""""op":"profile.list","launcher":true""")
        assertEquals("/home/A B", catalog.home)
        assertFalse(catalog.history)
        assertEquals(listOf("Bash", "Bash", "Another shell", "Tool"), catalog.profiles.map { it.name })
        assertEquals(listOf(ProfileKind.Login, ProfileKind.Saved, ProfileKind.Saved, ProfileKind.Discovered),
            catalog.profiles.map { it.kind })
        val expected = listOf(
            """"op":"start","command":["/bin/bash"]""",
            """"op":"profile.start","alias":"Bash"""",
            """"op":"profile.start","alias":"Another shell"""",
            """"op":"start","command":["/apps/tool x","--flag","a b","","a\"b","a\nb"]""",
        )
        catalog.profiles.forEachIndexed { index, profile ->
            val launch = Channel(started)
            assertEquals(target, service.launch({ launch }, catalog, profile, "/srv/项目 A; & "))
            assertTrue(launch.closed)
            launch.expect("""${expected[index]},"cwd":"/srv/项目 A; & ","history":"0"""")
        }
        val changed = catalog.profiles.first().copy(command = listOf("/other"))
        assertThrows(IllegalArgumentException::class.java) {
            service.launch({ error("Started a command outside the catalog") }, catalog, changed, catalog.home)
        }
    }

    @Test fun discoveryUsesTheExactWindowsExecutableRatherThanAnAliasOrSearchPath() {
        val command = """["D:\\Program Files\\PowerShell\\7\\pwsh.exe","-NoLogo"]"""
        val channel = Channel("""{"ok":{"home":"C:\\Users\\A","history":true,"login":null,"saved":[],
            "discovered":[{"name":"PowerShell","command":$command}]}}""")
        val catalog = service.catalog { channel }
        val launch = Channel(started)
        service.launch({ launch }, catalog, catalog.profiles.single(), catalog.home)
        launch.expect(""""op":"start","command":$command,"history":"0","cwd":"C:\\Users\\A"""")
    }

    private fun legacy(profiles: String, path: String): ShellCatalog {
        val list = Channel("""{"ok":$profiles}""")
        val home = Channel("""{"ok":{"path":"$path"}}""")
        val channels = listOf(list, home).iterator()
        val catalog = service.catalog { channels.next().also { if (it === home) assertTrue(list.closed) } }
        assertTrue(home.closed)
        list.expect(""""op":"profile.list","launcher":true""")
        home.expect(""""op":"fs.home"""")
        return catalog
    }

    @Test fun legacyUsesSeparateHomeChannelAndOnlyDefaultsWhenNoSavedShellIsAvailable() {
        val linux = legacy("[]", "/home/user")
        assertFalse(linux.history)
        assertEquals(listOf("/bin/sh"), linux.profiles.single().command)
        val windows = legacy("""[{"name":"COM","command":["reconsole:serial-profile:v1","{}"]}]""",
            """C:\\Users\\User Name""")
        assertTrue(windows.history)
        assertEquals("""C:\Users\User Name""", windows.home)
        assertEquals(listOf("""C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe"""), windows.profiles.single().command)
        val saved = legacy("""[{"name":"dev","command":["pwsh"]}]""", """D:\\work""")
        assertEquals(ShellProfile("dev", listOf("pwsh"), ProfileKind.Saved), saved.profiles.single())
    }

    @Test fun malformedCatalogNeverTriggersLegacyLookupOrLaunch() {
        val valid = """{"ok":{"home":"/a","history":false,"login":null,"saved":[],"discovered":[]}}"""
        val command = """{"name":"x","command":["/bin/sh"]}"""
        for (bad in listOf(
            valid.replace("/a", "./a"), valid.replace("false", "\"false\""), valid.replace("login", "unknown"),
            valid.replace("null", command.replace("/bin/sh", "sh")),
            valid.replace("null", command.replace("x", "x\\u202e")),
            valid.replace("null", command.replace("/bin/sh", "/a\\u0000b")),
            valid.replace("null", command.replace("/bin/sh", "/a\\ud800")),
            valid.replace("null", command.replace("[\"/bin/sh\"]", "[]")),
            valid.replace("null", command.replace("[\"/bin/sh\"]", "[12]")),
            valid.replace("null", command.replace("/bin/sh", "/" + "a".repeat(30 * 1024))),
            """{"ok":[$command,$command]}""", """{"ok":[]}{}""", """{"ok":[],"ok":[]}""",
        )) {
            val channel = Channel(bad)
            fails(Failure.Protocol) { service.catalog { check(!channel.closed); channel } }
            assertTrue(channel.closed)
            channel.expect(""""op":"profile.list","launcher":true""")
        }
        fails(Failure.Protocol) { legacy("[]", "relative") }
    }

    @Test fun ambiguousStartNeverRetriesOrGuessesTheHostPid() {
        val profile = ShellProfile("pwsh", listOf("pwsh.exe"), ProfileKind.Saved)
        val catalog = ShellCatalog("""C:\Users\A""", true, listOf(profile))
        for ((reply, failure) in listOf(
            started.replace("4294967295", "0") to Failure.Protocol,
            started.replace("\"pid\"", "\"other\"") to Failure.Protocol,
            """{"ok":{"name":"run-ab","status":"exited"}}""" to Failure.Service,
            """{"error":"refused"}""" to Failure.Service,
        )) {
            val channel = Channel(reply)
            fails(failure) { service.launch({ check(!channel.closed); channel }, catalog, profile, catalog.home) }
            assertTrue(channel.closed)
            channel.expect(""""op":"profile.start","alias":"pwsh","cwd":"C:\\Users\\A","history":"0"""")
        }
    }

    @Test fun protectedAttachLeavesRawOutputAndChannelOwnershipIntactEvenOnRefusal() {
        val vt = byteArrayOf(0, 0, 0, 0, 27, 91, 65, -1)
        val fields = """"op":"attach_for","name":"run-ab","pid":4294967295,"cols":500,"rows":300"""
        val channel = Channel("""{"ok":true}""", vt)
        val stream = service.attach(channel, target, 500, 300)
        assertSame(channel.input, stream)
        assertArrayEquals(vt, stream.readBytes())
        assertFalse(channel.closed)
        channel.expect(fields)
        for ((reply, failure) in listOf(
            """{"error":"seat occupied"}""" to Failure.Service,
            """{"error":"host changed"}""" to Failure.Service,
            """{"ok":false}""" to Failure.Protocol,
            """{"ok":"true"}""" to Failure.Protocol,
        )) {
            val refused = Channel(reply, vt)
            fails(failure) { service.attach(refused, target, 500, 300) }
            assertFalse(refused.closed)
            assertArrayEquals(vt, refused.input.readBytes())
            refused.expect(fields)
        }
    }

    @Test fun invalidGridOrIdentityWritesNothing() {
        val channel = Channel("""{"ok":true}""")
        val writer = TerminalWriter(channel.output)
        for ((cols, rows) in listOf(1 to 2, 2 to 1, 501 to 300, 500 to 301)) {
            assertThrows(IllegalArgumentException::class.java) { service.attach(channel, target, cols, rows) }
            assertThrows(IllegalArgumentException::class.java) { writer.resize(cols, rows) }
        }
        for (bad in listOf(target.copy(pid = 0), target.copy(pid = 4294967296), target.copy(name = "../x"))) {
            assertThrows(IllegalArgumentException::class.java) { service.attach(channel, bad, 2, 2) }
        }
        assertEquals(0, channel.output.size())
    }

    @Test fun inputSplitsAtTagInclusiveLimitAndOnlyDetachWritesAnEmptyFrame() {
        val out = ByteArrayOutputStream()
        val writer = TerminalWriter(out)
        val bytes = ByteArray(65535 * 2 + 1) { it.toByte() }
        writer.resize(500, 300)
        writer.input(byteArrayOf())
        writer.input(bytes)
        writer.resize(2, 2)
        writer.detach()
        val wire = ByteBuffer.wrap(out.toByteArray()).order(LITTLE_ENDIAN)
        fun resize(cols: Int, rows: Int) {
            assertEquals(5, wire.int)
            assertEquals(1, wire.get().toInt())
            assertEquals(cols, wire.short.toInt())
            assertEquals(rows, wire.short.toInt())
        }
        resize(500, 300)
        val decoded = ByteArray(bytes.size)
        var offset = 0
        for (size in listOf(65535, 65535, 1)) {
            assertEquals(size + 1, wire.int)
            assertEquals(0, wire.get().toInt())
            wire.get(decoded, offset, size)
            offset += size
        }
        assertArrayEquals(bytes, decoded)
        resize(2, 2)
        assertEquals(0, wire.int)
        assertFalse(wire.hasRemaining())
    }
}
