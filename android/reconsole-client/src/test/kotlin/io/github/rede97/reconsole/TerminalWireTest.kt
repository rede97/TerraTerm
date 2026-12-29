// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.reconsole

import com.google.gson.JsonParser
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.DataInputStream
import java.io.EOFException
import java.nio.ByteBuffer
import java.nio.ByteOrder.LITTLE_ENDIAN
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

class TerminalWireTest {
    private val service = ReConsole("phone-7", "terraterm", "android")
    private val started = """{"ok":{"name":"run-ab","host":{"pid":4294967295,"shell_pid":8},"status":"detached"}}"""
    private val target = SessionRef("run-ab", 4294967295L)

    private class Channel(json: String, tail: ByteArray = byteArrayOf(), hello: String = serverHello()) : Bridge {
        override val transportConnected = true
        override val input = ByteArrayInputStream(json.encodeToByteArray().let { payload ->
            val reply = hello.encodeToByteArray()
            ByteBuffer.allocate(8 + reply.size + payload.size + tail.size).order(LITTLE_ENDIAN)
                .putInt(reply.size).put(reply).putInt(payload.size).put(payload).put(tail).array()
        })
        override val output = ByteArrayOutputStream()
        var closed = false
        override fun close() { closed = true }

        fun expect(fields: String? = null) {
            val data = ByteBuffer.wrap(output.toByteArray()).order(LITTLE_ENDIAN)
            data.expectHello("phone-7")
            if (fields != null) assertEquals(JsonParser.parseString("{$fields}"), data.readObject())
            assertFalse(data.hasRemaining())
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
            assertEquals(target, service.launch(launch, catalog, profile, "/srv/项目 A; & "))
            assertFalse(launch.closed)
            launch.expect("""${expected[index]},"cwd":"/srv/项目 A; & ","history_default":true,"history":"0"""")
        }
        val changed = catalog.profiles.first().copy(command = listOf("/other"))
        val refused = Channel(started)
        assertThrows(IllegalArgumentException::class.java) {
            service.launch(refused, catalog, changed, catalog.home)
        }
        assertEquals(0, refused.output.size())
    }

    @Test fun sharedEditsPreserveExactSnapshotsAndNeverSubmitSessionFields() {
        val original = """{"name":"Work A","command":["/opt/tool x","two words","","\"","line\nbreak"," end "]}"""
        val changed = """{"name":"工作 B","command":["C:\\Program Files\\tool.exe","","  "]}"""
        val old = legacy("[$original]", "/home/a").profiles.single()
        val updated = ShellProfile("工作 B", listOf("""C:\Program Files\tool.exe""", "", "  "), ProfileKind.Saved)
        fun channel() = Channel("""{"ok":true}""", hello = serverHello(features = "[]"))
        val create = channel()
        service.saveProfile(create, null, old)
        create.expect(""""op":"profile.create","profile":$original""")
        val edit = channel()
        service.saveProfile(edit, old, updated)
        edit.expect(""""op":"profile.update","old":$original,"profile":$changed""")
        val remove = channel()
        service.removeProfile(remove, updated)
        remove.expect(""""op":"profile.remove","old":$changed""")
        assertFalse(create.closed || edit.closed || remove.closed)
    }

    @Test fun templatesEnforceAliasProgramAndSerializedUtf8BoundsBeforeWriting() {
        val base = ShellProfile("Work", listOf("tool", ""), ProfileKind.Saved)
        val overhead = """{"name":"Work","command":["tool",""]}""".length
        val limit = "a".repeat(30 * 1024 - overhead - 5) + "界\""
        fun withArg(arg: String) = base.copy(command = listOf("tool", arg))
        assertTrue(withArg(limit).validTemplate())
        assertTrue(base.copy(name = "\uD840\uDC00".repeat(64)).validTemplate())
        val invalid = listOf(
            base.copy(kind = ProfileKind.Login), base.copy(kind = ProfileKind.Discovered),
            base.copy(name = ""), base.copy(name = " Work"), base.copy(name = "Work "),
            base.copy(name = "x\u202e"), base.copy(name = "a".repeat(65)),
            base.copy(command = emptyList()), base.copy(command = listOf(" ")),
            base.copy(command = listOf("x\nx")), base.copy(command = List(4097) { "x" }),
            base.copy(command = listOf("reconsole:serial-profile:v1", "{}")),
            base.copy(command = listOf("reconsole:serial:v1", "{}")),
            base.copy(command = listOf("""C:\bin\TerraTerm-Serial.exe""", "{}")),
            withArg("\u0000"), withArg("\uD800"), withArg(limit + "x"), withArg("界".repeat(11 * 1024)),
        )
        val channel = Channel("""{"ok":true}""")
        for (bad in invalid) {
            assertFalse(bad.validTemplate())
            assertThrows(IllegalArgumentException::class.java) { service.saveProfile(channel, null, bad) }
            assertThrows(IllegalArgumentException::class.java) { service.saveProfile(channel, bad, base) }
            assertThrows(IllegalArgumentException::class.java) { service.removeProfile(channel, bad) }
        }
        assertEquals(0, channel.output.size())
    }

    @Test fun discoveryUsesTheExactWindowsExecutableRatherThanAnAliasOrSearchPath() {
        val command = """["D:\\Program Files\\PowerShell\\7\\pwsh.exe","-NoLogo"]"""
        val channel = Channel("""{"ok":{"home":"C:\\Users\\A","history":true,"login":null,"saved":[],
            "discovered":[{"name":"PowerShell","command":$command}]}}""")
        val catalog = service.catalog { channel }
        val launch = Channel(started)
        service.launch(launch, catalog, catalog.profiles.single(), catalog.home)
        launch.expect(""""op":"start","command":$command,"history_default":true,"history":"0","cwd":"C:\\Users\\A"""")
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
            valid.replace("null", command.replace("/bin/sh", "/" + "界".repeat(11 * 1024))),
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
            fails(failure) { service.launch(channel, catalog, profile, catalog.home) }
            assertFalse(channel.closed)
            channel.expect(""""op":"profile.start","alias":"pwsh","cwd":"C:\\Users\\A","history_default":true,"history":"0"""")
        }
    }

    @Test fun eachFallbackLaunchAttachAndPageChannelMustNegotiateBeforeActing() {
        val old = serverHello(major = 1)
        val failure = Failure.Incompatible(ProtocolVersion(1, 0))
        val list = Channel("""{"ok":[]}""")
        val home = Channel("""{"ok":{"path":"/home/a"}}""", hello = old)
        val channels = listOf(list, home).iterator()
        fails(failure) { service.catalog { channels.next() } }
        list.expect(""""op":"profile.list","launcher":true""")
        home.expect()
        assertTrue(list.closed && home.closed)

        val profile = ShellProfile("bash", listOf("/bin/bash"), ProfileKind.Login)
        val launch = Channel(started, hello = old)
        fails(failure) { service.launch(launch, ShellCatalog("/home/a", true, listOf(profile)), profile, "/home/a") }
        launch.expect()
        val seat = Channel(caps, hello = old)
        fails(failure) { service.attach(seat, target, 80, 24) }
        seat.expect()
        val history = Channel(page(""), hello = old)
        fails(failure) { service.historyPage(history, target, HistoryQuery(session, 3uL, 9uL)) }
        history.expect()
    }

    @Test fun withoutScrollbackOnlyRawAttachIsAllowedEvenAfterAFramedSeat() {
        val framed = service.attach(Channel(caps), target, 80, 24)
        assertEquals(session, framed.capabilities.sessionId)
        val hello = serverHello(minor = 11, features = """["other"]""")
        val vt = byteArrayOf(0, 0, 0, 0, 27, 91, 65, -1)
        val fields = """"op":"attach_for","name":"run-ab","pid":4294967295,"cols":80,"rows":24"""
        val channel = Channel("""{"ok":true}""", vt, hello)
        val raw = service.attach(channel, target, 80, 24)
        channel.expect(fields)
        val bytes = ByteArray(vt.size)
        assertEquals(ViewCapabilities(), raw.capabilities)
        assertEquals(vt.size, raw.read(bytes))
        assertArrayEquals(vt, bytes)
        val unsolicited = Channel(caps, vt, hello)
        fails(Failure.Protocol) { service.attach(unsolicited, target, 80, 24) }
        unsolicited.expect(fields)
        assertArrayEquals(vt, unsolicited.input.readBytes())
        val history = Channel(page(""), hello = hello)
        fails(Failure.Missing(Feature.Scrollback)) {
            service.historyPage(history, target, HistoryQuery(session, 3uL, 9uL))
        }
        history.expect()
    }

    @Test fun protectedAttachLeavesRawOutputAndChannelOwnershipIntactEvenOnRefusal() {
        val vt = byteArrayOf(0, 0, 0, 0, 27, 91, 65, -1)
        val fields = """"op":"attach_for","name":"run-ab","pid":4294967295,"cols":500,"rows":300,"view":1"""
        val channel = Channel("""{"ok":true}""", vt)
        val stream = service.attach(channel, target, 500, 300)
        val bytes = ByteArray(vt.size)
        assertEquals(ViewCapabilities(), stream.capabilities)
        assertEquals(vt.size, stream.read(bytes))
        assertArrayEquals(vt, bytes)
        assertEquals(-1, stream.read(bytes))
        assertFalse(channel.closed)
        channel.expect(fields)
        for ((reply, failure) in listOf(
            """{"error":"seat occupied"}""" to Failure.Service,
            """{"error":"host changed"}""" to Failure.Service,
            """{"ok":false}""" to Failure.Protocol,
            """{"ok":"true"}""" to Failure.Protocol,
            """{"ok":{}}""" to Failure.Protocol,
            """{"ok":{"activity":2}}""" to Failure.Protocol,
            """{"ok":{"activity":"1"}}""" to Failure.Protocol,
            """{"ok":{"scrollback":{"version":1,"session_id":"bad"}}}""" to Failure.Protocol,
            """{"ok":{"scrollback":{"version":2,"session_id":"0123456789abcdef0123456789abcdef"}}}""" to Failure.Protocol,
        )) {
            val refused = Channel(reply, vt)
            fails(failure) { service.attach(refused, target, 500, 300) }
            assertFalse(refused.closed)
            assertArrayEquals(vt, refused.input.readBytes())
            refused.expect(fields)
        }
    }

    private val session = "0123456789ABCDEF0123456789abcdef"
    private val caps = """{"ok":{"scrollback":{"session_id":"$session","version":1},"activity":1}}"""

    private fun records(write: ByteBuffer.() -> Unit): ByteArray {
        val buffer = ByteBuffer.allocate(256).order(LITTLE_ENDIAN)
        buffer.write()
        return buffer.array().copyOf(buffer.position())
    }

    @Test fun negotiatedRecordsKeepOnlyVtAndPublishTheCorrespondingCommitInOrder() {
        val text = "界\u001b]0;title\u0007".encodeToByteArray()
        val channel = Channel(caps, records {
            putInt(-1).put(byteArrayOf(1, 45, 1, 0))
            putInt(1).put(text, 0, 1)
            putInt(text.size - 1).put(text, 1, text.size - 1)
            repeat(2) { putInt(0).putLong(13).putLong(2).putLong(18).putLong(25) }
            putInt(-1).put(byteArrayOf(5, 0, 0, 0))
            putInt(1).put('!'.code.toByte())
        })
        val stream = service.attach(channel, target, 80, 24)
        assertEquals(ViewCapabilities(session, true), stream.capabilities)
        val byte = ByteArray(1)
        for (expected in text) {
            assertEquals(1, stream.read(byte))
            assertEquals(expected, byte[0])
        }
        repeat(2) {
            assertEquals(0, stream.read(byte))
            assertEquals(HistoryMark(13uL, 2uL, 18uL, 25uL), stream.mark)
        }
        assertEquals(1, stream.read(byte))
        assertEquals('!'.code.toByte(), byte[0])
        assertEquals(-1, stream.read(byte))
    }

    @Test fun activityOnlyIsFramedWithoutHostScrollbackAndPartialRecordsNeverBecomeVt() {
        val channel = Channel("""{"ok":{"activity":1}}""", records {
            putInt(-1).put(byteArrayOf(0, 0, 1, 0))
            putInt(3).put("abc".encodeToByteArray())
        })
        val stream = service.attach(channel, target, 80, 24)
        val bytes = ByteArray(3)
        assertEquals(ViewCapabilities(activity = true), stream.capabilities)
        assertEquals(3, stream.read(bytes))
        assertEquals("abc", bytes.decodeToString())
        assertEquals(-1, stream.read(bytes))
        for (wire in listOf(
            byteArrayOf(0, 0), records { putInt(-1).putShort(3) }, records { putInt(0).putLong(0) },
            records { putInt(10).putInt(1) },
        )) {
            val reader = service.attach(Channel(caps, wire), target, 80, 24)
            assertThrows(EOFException::class.java) {
                while (reader.read(bytes) >= 0) Unit
            }
        }
    }

    @Test fun fragmentedMetadataUsesUnsignedCountersAndRejectsRegressionOrUnnegotiatedExtensions() {
        val data = records {
            putInt(0).putLong(-1).putLong(2).putLong(Long.MAX_VALUE).putLong(Long.MIN_VALUE)
            putInt(0).putLong(-1).putLong(2).putLong(Long.MAX_VALUE).putLong(Long.MAX_VALUE)
        }
        val fragmented = object : ByteArrayInputStream(data) {
            override fun read(b: ByteArray, off: Int, len: Int) = super.read(b, off, minOf(len, 1))
        }
        val stream = TerminalReader(DataInputStream(fragmented), ViewCapabilities(session))
        val bytes = ByteArray(1)
        assertEquals(0, stream.read(bytes))
        assertEquals(ULong.MAX_VALUE, stream.mark.sequence)
        assertEquals(Long.MAX_VALUE.toULong() + 1uL, stream.mark.next)
        fails(Failure.Protocol) { stream.read(bytes) }
        for (bad in listOf(
            records { putInt(0).putLong(1).putLong(0).putLong(5).putLong(4) },
            records { putInt(16 * 1024 * 1024 + 1) },
            records { putInt(-1).put(byteArrayOf(1, 101, 0, 0)) },
            records { putInt(-1).put(byteArrayOf(3, 1, 0, 0)) },
            records { putInt(-1).put(byteArrayOf(0, 0, 2, 0)) },
            records { putInt(-1).put(byteArrayOf(0, 0, 0, 1)) },
        )) fails(Failure.Protocol) { service.attach(Channel(caps, bad), target, 80, 24).read(bytes) }
        fails(Failure.Protocol) {
            service.attach(Channel("""{"ok":{"activity":1}}""", records { putInt(0) }), target, 80, 24).read(bytes)
        }
        fails(Failure.Protocol) {
            service.attach(Channel(caps.replace(""","activity":1""", ""), records { putInt(-1) }), target, 80, 24).read(bytes)
        }
    }

    private fun page(lines: String) = """{"ok":{"session_id":"$session","sequence":7,"generation":3,
        "oldest_line_id":5,"next_line_id":12,"lines":[$lines]}}"""

    @Test fun pagesBindBothIdentitiesAndTranslateUtf8OffsetsWithoutRunningTerminalSequences() {
        val query = HistoryQuery(session, 3uL, 9uL)
        val channel = Channel(page("""{"line_id":7,"text":"界OK ","wrapped":true,
            "runs":[[3,1535,255,-1,33554431],[5,0,-1,-1,-1]]},{"line_id":8,"text":"","wrapped":false}"""))
        val lines = service.historyPage(channel, target, query)
        channel.expect(""""op":"history.page","name":"run-ab","pid":4294967295,"session_id":"$session","generation":3,"before":9,"rows":128""")
        assertEquals(listOf(7uL, 8uL), lines.map { it.id })
        assertEquals("界OK ", lines.first().text)
        assertTrue(lines.first().wrapped)
        assertEquals(listOf(1, 3), lines.first().runs.map { it.start })
        assertEquals(0x01ffffff, lines.first().runs.first().underline)
        assertTrue(lines.last().runs.isEmpty())
        val stale = Channel(page(""))
        assertTrue(service.historyPage(stale, target, HistoryQuery(session, ULong.MAX_VALUE, ULong.MAX_VALUE)).isEmpty())
        stale.expect(""""op":"history.page","name":"run-ab","pid":4294967295,"session_id":"$session","generation":18446744073709551615,"before":18446744073709551615,"rows":128""")
    }

    @Test fun wrongSessionDiscontinuousOrUnsafePagesAreNotDisplayable() {
        val query = HistoryQuery(session, 3uL, 9uL)
        val line = """{"line_id":8,"text":"界x","wrapped":false,"runs":[[3,0,-1,-1,-1]]}"""
        val valid = page(line)
        for (bad in listOf(
            valid.replace(session, "f".repeat(32)), valid.replace("\"generation\":3", "\"generation\":4"),
            valid.replace("\"sequence\":7", "\"sequence\":-1"), valid.replace("id\":12", "id\":8"),
            valid.replace("id\":5", "id\":10"), page(""), page("$line,$line"),
            page(line.replace("id\":8", "id\":7")), page(line.replace("界x", "\\u001b[2J")),
            page(line.replace("界x", "\\u009b[31m")), page(line.replace("界x", "\\ud800abc")),
            page(line.replace("[3,0", "[1,0")), page(line.replace("[3,0", "[4,0")),
            page(line.replace("[3,0", "[3,1536")), page(line.replace("-1", "256")),
            page(line.replace("[3,0", "[3,0,1,1,1],[3,0")), page(line.replace("[3,0", "[3,0,1")),
        )) fails(Failure.Protocol) { service.historyPage(Channel(bad), target, query) }
        val huge = """{"line_id":8,"text":"${"a".repeat(140000)}","wrapped":false}"""
        assertEquals(140000, service.historyPage(Channel(page(huge)), target, query).single().text.length)
        fails(Failure.Protocol) {
            service.historyPage(Channel(page("""{"line_id":7,"text":"","wrapped":false},$huge""")), target, query)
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
