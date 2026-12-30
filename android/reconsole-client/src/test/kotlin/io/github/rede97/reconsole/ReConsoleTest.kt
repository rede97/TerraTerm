// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.reconsole

import com.github.luben.zstd.ZstdCompressCtx
import com.google.gson.JsonObject
import com.google.gson.JsonParser
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.EOFException
import java.nio.ByteBuffer
import java.nio.ByteOrder
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

internal fun serverHello(
    major: Int = 2, minor: Int = 0, version: String = "0.2.0-beta.1+test", platform: String = "linux",
    features: String = """["scrollback","recent","install_key"]""",
) = """{"ok":{"protocol":{"major":$major,"minor":$minor},"version":"$version","platform":"$platform","capabilities":$features}}"""

internal fun ByteBuffer.readObject(): JsonObject {
    val json = ByteArray(int).also { get(it) }.decodeToString(throwOnInvalidSequence = true)
    return JsonParser.parseString(json).asJsonObject
}

internal fun ByteBuffer.expectHello(name: String, app: String = "terraterm", platform: String = "android") {
    val expected = """{"op":"hello","client":{"name":"$name","app":"$app","platform":"$platform"},
        "protocol":{"major":2,"minor":0},"capabilities":["scrollback","observe","recent","install_key","status","zstd","zstd_frames"]}"""
    assertEquals(JsonParser.parseString(expected), readObject())
}

class ReConsoleTest {
    private val service = ReConsole("Pixel_7-test", "terraterm", "android")
    private val key = object : OpenSshPublicKey {
        override val line = "ecdsa-sha2-nistp256 AAAAE2VjZHNhLXNoYTItbmlzdHAyNTYAAAAIbmlzdHAyNTYAAABBBPMXyepsq2qD5bp2oMA+67TEePINLHZkOCDUyJejd1gEybgMwbf/9b5gl79UUevKBTbPXMhvK4ZMbC6rAWDmeMA="
        override val fingerprint = "SHA256:tEzrtIWKMgxtcDOelt/wlCptIVi/Hr9ry2ET7SVkMB8"
    }
    private val ack = """{"ok":true}"""
    private val baseline = """{"event":"initial","sessions":[],"removed":[]}"""
    private fun length(n: Int) = ByteBuffer.allocate(4).order(ByteOrder.LITTLE_ENDIAN).putInt(n).array()

    private inner class Channel(
        vararg frames: Any, tail: ByteArray = byteArrayOf(), hello: Any? = serverHello(),
        override val transportConnected: Boolean = true,
    ) : Bridge {
        override val input = ByteArrayInputStream(ByteArrayOutputStream().apply {
            fun frame(value: Any) {
                val payload = if (value is String) value.encodeToByteArray() else value as ByteArray
                write(length(payload.size))
                write(payload)
            }
            if (hello != null) frame(hello)
            for (value in frames) frame(value)
            write(tail)
        }.toByteArray())
        override val output = ByteArrayOutputStream()
        override fun close() = error("Only the caller owns the channel")

        private fun sent() = ByteBuffer.wrap(output.toByteArray()).order(ByteOrder.LITTLE_ENDIAN).apply {
            expectHello("Pixel_7-test")
        }

        fun helloOnly() = assertFalse(sent().hasRemaining())

        fun request(operation: String): JsonObject {
            val data = sent()
            val obj = data.readObject()
            assertFalse(data.hasRemaining())
            assertEquals(operation, obj["op"].asString)
            assertFalse(obj.has("client"))
            return obj
        }
    }

    private fun fails(failure: Failure, action: () -> Unit) {
        val error = assertThrows(RemoteError::class.java) { action() }
        assertEquals(failure, error.failure)
        assertNull(error.message)
        assertNull(error.cause)
    }

    @Test fun independentClientsSendTheirOwnIdentityOnlyInHello() {
        val channel = Channel("""{"ok":[]}""")
        val client = ReConsole("lab", "monitor", "linux")
        assertTrue(client.labels(channel).isEmpty())
        val data = ByteBuffer.wrap(channel.output.toByteArray()).order(ByteOrder.LITTLE_ENDIAN)
        data.expectHello("lab", "monitor", "linux")
        assertEquals(JsonParser.parseString("""{"op":"list"}"""), data.readObject())
        assertFalse(data.hasRemaining())
    }

    @Test fun installingSendsOnlyThePublicKeyAndRequiresAMatchingReceipt() {
        for (added in listOf(true, false)) {
            val channel = Channel("""{"ok":{"added":$added,"fingerprint":"${key.fingerprint}"}}""")
            assertEquals(added, service.installKey(channel, key))
            val request = channel.request("ssh.install_key")
            assertEquals(setOf("op", "public_key"), request.keySet())
            assertEquals(key.line, request["public_key"].asString)
        }
        for (wrong in listOf("""{"added":true,"fingerprint":"another"}""", """{"added":true}""",
            """{"fingerprint":"${key.fingerprint}"}""", """{"added":"true","fingerprint":"${key.fingerprint}"}""")) {
            fails(Failure.Protocol) { service.installKey(Channel("""{"ok":$wrong}"""), key) }
        }
    }

    @Test fun unsupportedBridgeOrRefusedRequestDoesNotRetryOrStartASecondHandshake() {
        for (hello in listOf(null, """{"error":"missing field"}""", """{"error":"unknown operation"}""")) {
            val old = Channel(hello = hello)
            fails(Failure.Legacy) { watchWithoutUpdates(old) }
            old.helloOnly()
        }
        val down = Channel(hello = """{"code":"manager_unavailable","error":"private detail"}""")
        fails(Failure.ManagerUnavailable) { watchWithoutUpdates(down) }
        down.helloOnly()
        val disconnected = Channel(hello = null, transportConnected = false)
        fails(Failure.Network) { watchWithoutUpdates(disconnected) }
        disconnected.helloOnly()
        val refused = Channel()
        assertThrows(EOFException::class.java) { watchWithoutUpdates(refused) }
        assertEquals(setOf("op"), refused.request("watch").keySet())
        for (error in listOf("""{"error":"service refused"}""", """{"code":"refused","error":"private server text"}""")) {
            val channel = Channel(error)
            fails(Failure.Service) { watchWithoutUpdates(channel) }
            assertEquals(setOf("op"), channel.request("watch").keySet())
        }
        for (invalid in listOf("", "a b", "a/host", "设备", "x".repeat(65))) {
            assertThrows(IllegalArgumentException::class.java) { ReConsole(invalid, "terraterm", "android") }
            assertThrows(IllegalArgumentException::class.java) { ReConsole("lab", invalid, "linux") }
            assertThrows(IllegalArgumentException::class.java) { ReConsole("lab", "monitor", invalid) }
        }
    }

    @Test fun incompatibleMajorsStopBeforeWatchListAndKeyInstallationInEitherEnvelope() {
        for (major in listOf(1, 3, 65535)) {
            val failure = Failure.Incompatible(ProtocolVersion(major, 8))
            for (hello in listOf(
                serverHello(major, 8),
                """{"error":"private text","protocol":{"major":$major,"minor":8},"code":"protocol_mismatch"}""",
            )) {
                val watch = Channel(ack, baseline, hello = hello)
                fails(failure) { watchWithoutUpdates(watch) }
                watch.helloOnly()
                val list = Channel("""{"ok":[]}""", hello = hello)
                fails(failure) { service.labels(list) }
                list.helloOnly()
                val install = Channel(hello = hello)
                fails(failure) { service.installKey(install, key) }
                install.helloOnly()
            }
        }
    }

    @Test fun helloHasStrictTypesNamesAndBoundsAndCannotSmuggleAnOperationReply() {
        val good = serverHello()
        val tooMany = (0..64).joinToString(",", "[", "]") { "\"f$it\"" }
        for (hello in listOf(
            "", ack, good + ack, good.replace("\"major\":2", "\"major\":2,\"major\":2"),
            good.replace("\"major\":2", "\"major\":\"2\""), good.replace("\"minor\":0", "\"minor\":0.0"),
            good.replace("\"minor\":0", "\"minor\":1e0"), good.replace("\"protocol\"", "\"other\""),
            good.replace("\"capabilities\"", "\"unknown\""), good.replace("\"version\"", "\"other\""),
            good.replace("\"platform\"", "\"other\""), good.dropLast(1) + ""","error":"try me"}""",
            serverHello(major = 0), serverHello(major = 65536), serverHello(minor = -1), serverHello(minor = 65536),
            serverHello(version = ""), serverHello(version = "x".repeat(65)), serverHello(version = "fake\\u202e"),
            serverHello(platform = "../linux"), serverHello(platform = ""), serverHello(features = """["x","x"]"""),
            serverHello(features = """["scrollback","scrollback"]"""), serverHello(features = """["bad name"]"""),
            serverHello(features = "[1]"), serverHello(features = "null"), serverHello(features = tooMany),
            """{"error":"private","code":"protocol_mismatch","protocol":{"major":2,"minor":0}}""",
            """{"error":"private","code":"protocol_mismatch"}""", good.padEnd(4097),
            good.encodeToByteArray() + 0xff.toByte(),
        )) {
            val channel = Channel(ack, baseline, hello = hello)
            fails(Failure.InvalidHello) { watchWithoutUpdates(channel) }
            channel.helloOnly()
        }
        for (size in listOf(-1, 4097)) {
            val channel = Channel(hello = null, tail = length(size))
            fails(Failure.InvalidHello) { watchWithoutUpdates(channel) }
            channel.helloOnly()
        }
    }

    @Test fun watchNegotiatesPerChannelAndPublishesOnlyTheMutualFeaturesWithTheBaseline() {
        val names = """["observe","Scrollback","install_key","future-1"]"""
        for (platform in listOf("linux", "windows", "future_OS")) {
            val hello = serverHello(minor = 65535, version = "dev-5.0+123", platform = platform, features = names)
            val channel = Channel(ack, baseline, hello = hello.padEnd(4096))
            var result: Negotiated? = null
            assertThrows(EOFException::class.java) {
                service.watch(channel, { _, _, server -> result = server }, {})
            }
            val server = requireNotNull(result)
            assertEquals(ProtocolVersion(2, 0), server.protocol)
            assertEquals(ProtocolVersion(2, 65535), server.remote)
            assertEquals("dev-5.0+123", server.version)
            val expected = if (platform == "windows") setOf(Feature.Observe, Feature.InstallKey) else setOf(Feature.InstallKey)
            assertEquals(expected, server.features)
            channel.request("watch")
        }
        val hello = serverHello(features = "[]")
        val list = Channel("""{"ok":[]}""", hello = hello)
        assertTrue(service.labels(list).isEmpty())
        list.request("list")
        val install = Channel(hello = hello)
        fails(Failure.Missing(Feature.InstallKey)) { service.installKey(install, key) }
        install.helloOnly()
        val observe = Channel(hello = serverHello(features = names))
        fails(Failure.Missing(Feature.Observe)) { service.request(observe, "observe") }
        observe.helloOnly()
    }

    @Test fun limitationsReflectMissingPlatformFeaturesNotTheServerReleaseOrNewerMinor() {
        fun peer(platform: String, features: String) = ReConsoleJson.hello(
            serverHello(minor = 7, version = "4.8.2", platform = platform, features = features).encodeToByteArray()
        )
        val common = """["scrollback","recent","install_key","status"]"""
        val linux = peer("linux", common)
        assertFalse(linux.limited)
        assertTrue(linux.missing(Feature.Zstd))
        assertFalse(linux.missing(Feature.ZstdFrames))
        assertFalse(linux.missing(Feature.Observe))
        assertTrue(peer("linux", """["recent","install_key","status"]""").limited)
        assertTrue(peer("linux", """["scrollback","recent","status"]""").limited)
        assertTrue(peer("linux", """["scrollback","recent","install_key"]""").missing(Feature.Status))
        assertTrue(peer("linux", """["scrollback","install_key"]""").missing(Feature.Recent))
        val windows = peer("windows", common)
        assertTrue(windows.limited)
        assertTrue(windows.missing(Feature.Observe))
        assertFalse(peer("windows", """["scrollback","observe","recent","install_key","status"]""").limited)
    }

    private val statusHello = serverHello(features = """["status"]""")
    private val sample = """{"event":"status","sampled_at_ms":1800000000123,"hostname":"test-host",
        "os":"Linux","arch":"x86_64","uptime_seconds":3600,
        "cpu":{"model":"CPU","physical_cores":2,"logical_cores":4,"usage_percent":null},
        "memory":{"used_bytes":4294967296,"total_bytes":8589934592},
        "gpus":[{"name":"GPU","usage_percent":0.0},{"name":"GPU","used_bytes":12,"total_bytes":64}],
        "manager":{"namespace":"lab","version":"0.2.0","pid":7,"uptime_seconds":14,
                   "sessions":3,"attached":1,"detached":2}}"""

    @Test fun statusIsAnIndependentStreamWithNullableMetricsAndNoImplicitRefreshRequests() {
        val old = Channel()
        fails(Failure.Missing(Feature.Status)) { service.watchStatus(old) { error("Unavailable") } }
        old.helloOnly()
        val next = sample.replace("null", "23.5").replace("\"gpus\":[", "\"gpus\":[],\"other\":[")
        val channel = Channel(ack, sample, next, hello = statusHello)
        val frames = mutableListOf<HostStatus>()
        assertThrows(EOFException::class.java) { service.watchStatus(channel) { frames.add(it) } }
        assertEquals(setOf("op"), channel.request("status.watch").keySet())
        assertEquals(listOf(null, 23.5), frames.map { it.cpu.usagePercent })
        val first = frames.first()
        assertEquals(1800000000123L, first.sampledAtMs)
        assertEquals(4294967296L, first.memory.usedBytes)
        assertEquals(listOf(0.0, null), first.gpus.map { it.usagePercent })
        assertEquals(listOf(null, 64L), first.gpus.map { it.totalBytes })
        assertEquals(ManagerStatus("lab", "0.2.0", 7, 14, 3, 1, 2), first.manager)
        assertTrue(frames.last().gpus.isEmpty())
    }

    @Test fun statusRejectsInvalidFramesWithoutPublishingOrRetrying() {
        for (bad in listOf("", ack, sample.replace("status", "change"), sample.replace("\"lab\"", "\"bad name\""),
            sample.replace("test-host", "a\\u202eb"), sample.replace("null", "101"),
            sample.replace("0.0", "-0.01"), sample.replace("\"pid\":7", "\"pid\":7,\"pid\":8"),
            sample.replace("4294967296", "9223372036854775808"), sample.replace(":12,", ":65,"),
            sample.replace("\"sessions\":3", "\"sessions\":4"), sample.replace("null", "\"2.0\""),
            sample.replace("\"attached\":1,", ""), sample.replace("\"logical_cores\":4", "\"logical_cores\":0"),
            sample.replace("\"gpus\":[", "\"gpus\":[" + """{"name":"G"},""".repeat(63)))) {
            val channel = Channel(ack, bad, hello = statusHello)
            fails(Failure.Protocol) { service.watchStatus(channel) { error("Published invalid sample") } }
            channel.request("status.watch")
        }
        val oversized = Channel(ack, tail = length(65537), hello = statusHello)
        fails(Failure.Protocol) { service.watchStatus(oversized) { error("Oversized") } }
        val denied = Channel("""{"error":"sensitive internal detail"}""", hello = statusHello)
        fails(Failure.Service) { service.watchStatus(denied) { error("Rejected") } }
    }

    @Test fun staleProfilesNeverRetryWithADifferentSnapshotOrExposeServerText() {
        val original = ShellProfile("Work", listOf("tool", "private", ""), ProfileKind.Saved)
        val stale = """{"error":"changed command: private"}"""
        val edit = Channel(stale, ack)
        fails(Failure.Service) { service.saveProfile(edit, original, original.copy(name = "WORK")) }
        val expected = JsonParser.parseString("""{"name":"Work","command":["tool","private",""]}""")
        assertEquals(expected, edit.request("profile.update")["old"])
        val remove = Channel(stale, ack)
        fails(Failure.Service) { service.removeProfile(remove, original) }
        assertEquals(expected, remove.request("profile.remove")["old"])
        for (bad in listOf("""{"ok":"true"}""", """{"ok":false}""", """{"ok":true,"ok":true}""")) {
            fails(Failure.Protocol) { service.saveProfile(Channel(bad), null, original) }
        }
    }

    @Test fun recentLaunchesKeepOnlyDisplayMetadataAndReplayTheExactIdOnAFreshChannel() {
        val channel = Channel("""{"ok":[
            {"id":"A_b-2","command":["/opt/My\u001bTool","two words","","private"],"cwd":"/a\u202eb ",
             "host":{"cwd":"/live"},"history":1048576,"last_used_ms":1767225600000},
            {"id":"a_b-2","cwd":"C:\\Home","command":["reconsole:serial:v1","{\"port\":\"com42\",\"baud\":115200}"]},
            {"id":"7","command":["C:\\Apps\\TerraTerm-Serial.exe","{\"port\":\"COM1\"}"],"cwd":"D:\\","last_used_ms":null}
        ]}""")
        val launches = service.recent(channel)
        assertEquals(JsonParser.parseString("""{"op":"recent.list"}"""), channel.request("recent.list"))
        assertEquals(listOf(
            RecentLaunch("A_b-2", "/opt/My Tool", "/a b ", 1767225600000L),
            RecentLaunch("a_b-2", "COM42", """C:\Home""", null),
            RecentLaunch("7", "COM1", "D:\\", null),
        ), launches)
        assertFalse(launches.toString().contains("private"))
        val replay = Channel("""{"ok":{"name":"run-new","status":"detached","host":{"pid":12,"shell_pid":8}}}""")
        assertEquals(SessionRef("run-new", 12), service.replay(replay, launches.first().id))
        assertEquals(JsonParser.parseString("""{"op":"recent.start","id":"A_b-2"}"""), replay.request("recent.start"))
        val stale = Channel("""{"error":"missing private recipe"}""", ack)
        fails(Failure.Service) { service.replay(stale, "A_b-2") }
        stale.request("recent.start")
    }

    @Test fun recentRequiresCapabilityPerChannelAndInvalidIdsNeverReachTheHost() {
        assertTrue(service.recent(Channel("""{"ok":[]}""")).isEmpty())
        val hello = serverHello(features = """["scrollback","install_key","Recent"]""")
        val list = Channel(hello = hello)
        fails(Failure.Missing(Feature.Recent)) { service.recent(list) }
        list.helloOnly()
        val start = Channel(hello = hello)
        fails(Failure.Missing(Feature.Recent)) { service.replay(start, "A_b-2") }
        start.helloOnly()
        for (id in listOf("", "two words", "../job", "项", "id\n", "a".repeat(65))) {
            val channel = Channel()
            assertThrows(IllegalArgumentException::class.java) { service.replay(channel, id) }
            assertEquals(0, channel.output.size())
        }
    }

    @Test fun malformedOrOversizedRecentEntriesFailTheWholeListWithoutLeakingArguments() {
        val good = """{"id":"a","cwd":"/start","command":["app","private"]}"""
        val tooMany = (0..100).joinToString(",") { good.replace("\"a\"", "\"$it\"") }
        for (bad in listOf(
            "$good,$good", tooMany, good.replace("\"a\"", "1"), good.replace("\"a\"", "\"../a\""),
            good.replace("\"a\"", """"a","id":"b""""), good.replace("\"/start\"", "null"),
            good.replace("\"/start\"", "\"relative\""), good.replace("\"cwd\"", "\"other\""),
            good.replace("\"command\"", "\"other\""), good.replace("\"app\",\"private\"", ""),
            good.replace("app", ""), good.replace("\"private\"", "2"),
            good.replace("private", "\\u0000"), good.replace("private", "z".repeat(256 * 1024 + 1)),
            good.replace("\"private\"", "\"\",".repeat(4095) + "\"\""),
            good.replace("app", "reconsole:serial:v1"), good.replace("app", "reconsole:serial-profile:v1"),
            good.dropLast(1) + ""","history":"1"}""", good.dropLast(1) + ""","last_used_ms":"1"}""",
            good.dropLast(1) + ""","last_used_ms":-1}""", good.dropLast(1) + ""","last_used_ms":1.0}""",
            good.dropLast(1) + ""","last_used_ms":9223372036854775808}""",
        )) {
            fails(Failure.Protocol) { service.recent(Channel("""{"ok":[$bad]}""")) }
        }
        fails(Failure.Protocol) { service.recent(Channel(tail = length(8 * 1024 * 1024 + 8))) }
    }

    private val framesHello = serverHello(features = """["scrollback","status","zstd_frames"]""")
    private fun zstd(bytes: ByteArray, checksum: Boolean = true) = ZstdCompressCtx().use {
        it.setLevel(1).setChecksum(checksum).compress(bytes)
    }

    private fun flagged(size: Int, encoded: ByteArray) =
        length(Int.MIN_VALUE or (encoded.size + 4)) + length(size) + encoded

    private fun compressed(json: String): ByteArray {
        val bytes = json.encodeToByteArray()
        return flagged(bytes.size, zstd(bytes))
    }

    @Test fun frameOptInUsesThisChannelsHelloAndPolicyAndAllowsPlainReplies() {
        val plain = """{"ok":[]}"""
        val wire = compressed(plain.padEnd(1024))
        val terminalOnly = serverHello(features = """["zstd"]""")
        for (hello in listOf(terminalOnly, framesHello)) {
            for (mode in Compression.entries) for (ssh in listOf(false, true)) {
                val enabled = hello == framesHello && (mode == Compression.On || mode == Compression.Auto && !ssh)
                val channel = Channel(plain, hello = hello)
                assertTrue(service.labels(channel, mode, ssh).isEmpty())
                val request = channel.request("list")
                if (enabled) assertEquals(true, request["accept_zstd"].asBoolean)
                else assertFalse(request.has("accept_zstd"))

                val flagged = Channel(tail = wire, hello = hello)
                if (enabled) assertTrue(service.labels(flagged, mode, ssh).isEmpty())
                else fails(Failure.Protocol) { service.labels(flagged, mode, ssh) }
                assertEquals(request, flagged.request("list"))
            }
        }
    }

    @Test fun watchMixesIndependentCompressedEventsPlainChangesAndHeartbeats() {
        val initial = """{"event":"initial","sessions":[{"name":"one","status":"exited"}],"removed":[]}"""
        val remove = """{"event":"change","sessions":[],"removed":["one"]}""".encodeToByteArray()
        val channel = Channel(ack, hello = framesHello, tail =
            compressed(initial.padEnd(16384)) + length(0) + length(remove.size) + remove + compressed(initial.padEnd(1024)))
        val names = mutableListOf<List<String>>()
        var pulses = 0
        assertThrows(EOFException::class.java) {
            service.watch(channel, { rows, _, _ -> names.add(rows.map { it.name }) }, { pulses++ },
                compression = Compression.On, sshCompressed = true)
        }
        assertTrue(channel.request("watch")["accept_zstd"].asBoolean)
        assertEquals(listOf(listOf("one"), emptyList(), listOf("one")), names)
        assertEquals(4, pulses)
    }

    @Test fun historyDecompressesBeforeValidatingTheRowsAndUsesThePageLimit() {
        val session = "a".repeat(32)
        val query = HistoryQuery(session, 3uL, 9uL)
        val target = SessionRef("job", 7)
        val text = "界x".repeat(5000)
        val page = """{"ok":{"session_id":"$session","sequence":7,"generation":3,
            "oldest_line_id":5,"next_line_id":12,"lines":[{"line_id":8,"text":"$text","wrapped":false}]}}"""
        val channel = Channel(tail = compressed(page), hello = framesHello)
        assertEquals(text, service.historyPage(channel, target, query, Compression.On).single().text)
        assertTrue(channel.request("history.page")["accept_zstd"].asBoolean)
        val legacy = Channel(page)
        assertEquals(text, service.historyPage(legacy, target, query, Compression.On).single().text)
        assertFalse(legacy.request("history.page").has("accept_zstd"))
        val invalid = compressed(page.replace(session, "f".repeat(32)))
        val oversized = length(Int.MIN_VALUE or 5) + length(4 * 1024 * 1024 + 8)
        for (wire in listOf(invalid, oversized)) {
            fails(Failure.Protocol) { service.historyPage(Channel(tail = wire, hello = framesHello), target, query) }
        }
    }

    @Test fun helloStreamAcknowledgmentsAndHostStatusNeverAcceptFlaggedFrames() {
        val hello = Channel(tail = compressed(framesHello.padEnd(1024)), hello = null)
        fails(Failure.InvalidHello) { service.labels(hello) }
        hello.helloOnly()
        val watch = Channel(tail = compressed(ack.padEnd(1024)), hello = framesHello)
        fails(Failure.Protocol) { watchWithoutUpdates(watch) }
        val status = Channel(ack, tail = compressed(sample.padEnd(1024)), hello = framesHello)
        fails(Failure.Protocol) { service.watchStatus(status) { error("Unexpected status") } }
        assertFalse(status.request("status.watch").has("accept_zstd"))
    }

    @Test fun badFrameSizesHeadersChecksumsAndTrailersDoNotPublishOrRetry() {
        val bytes = baseline.padEnd(2048).encodeToByteArray()
        val good = zstd(bytes)
        val badCheck = good.copyOf().apply { this[lastIndex] = (last().toInt() xor 1).toByte() }
        val oversizedWindow = byteArrayOf(0x28, 0xb5.toByte(), 0x2f, 0xfd.toByte(), 4, 81)
        val truncated = flagged(bytes.size, good).dropLast(1).toByteArray()
        for (wire in listOf(
            length(Int.MIN_VALUE), length(Int.MIN_VALUE or 4), length(Int.MIN_VALUE or (16 * 1024 * 1024)),
            length(Int.MIN_VALUE or 5), length(Int.MIN_VALUE or 1024) + length(1024),
            length(Int.MIN_VALUE or 5) + length(16 * 1024 * 1024 + 1),
            compressed(baseline.padEnd(1023)), flagged(bytes.size - 1, good), flagged(bytes.size + 1, good),
            flagged(bytes.size, good.copyOf(3)), flagged(bytes.size, oversizedWindow), flagged(bytes.size, badCheck),
            flagged(bytes.size, zstd(bytes, checksum = false)), flagged(bytes.size, good + good),
            flagged(bytes.size, good + 0.toByte()), truncated,
            length(Int.MIN_VALUE or (good.size + 5)) + length(bytes.size) + good,
        )) {
            val channel = Channel(ack, tail = wire, hello = framesHello)
            fails(Failure.Protocol) { watchWithoutUpdates(channel) }
            channel.request("watch")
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
        fails(Failure.Service) { service.watch(channel, { rows, _, _ -> snapshots.add(rows) }, { pulses++ }) }
        assertEquals(6, pulses)
        assertEquals(listOf(
            listOf(RemoteSession("job", "attached", "ab cd", 4294967295L), RemoteSession("old", "unavailable", null, null)),
            listOf(RemoteSession("job", "detached", null, 7L)),
            listOf(RemoteSession("job", "exited", null, null)),
            emptyList(),
        ), snapshots)
        assertEquals(setOf("op"), channel.request("watch").keySet())
    }

    @Test fun onlyValidBaselinesIdentifyTheRemoteSystemEvenWithNoSessions() {
        fun initial(os: String) = """{"platform":"$os","event":"initial","sessions":[],"removed":[]}"""
        val channel = Channel(ack, initial("linux"),
            """{"event":"change","platform":"windows","sessions":[{"name":"job","status":"exited"}],"removed":[]}""",
            initial("windows"), baseline, initial("macos"), initial("other"),
            """{"event":"initial","platform":null,"client":{"platform":"android"},"sessions":[],"removed":[]}""",
            """{"event":"initial","platform":"windows","sessions":[]}""")
        val systems = mutableListOf<HostPlatform?>()
        fails(Failure.Protocol) { service.watch(channel, { _, platform, _ -> systems.add(platform) }, {}) }
        assertEquals(listOf(HostPlatform.Linux, HostPlatform.Linux, HostPlatform.Windows, HostPlatform.Linux,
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
        assertEquals(setOf("op"), channel.request("list").keySet())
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
        assertNull(windowTitle("""C:\Tools\OpenConsole.exe"""))
        assertEquals("OpenConsole.exe", windowTitle("OpenConsole.exe"))
    }

    private val detailTarget = SessionRef("work", 4294967295L)
    private val detailReply = """{"ok":{"name":"work","status":"attached","auto_remove":false,
        "cwd":"/launch","command":["tool","two words","","sensitive-token","a\nb","中文"],
        "host":{"name":"work","pid":4294967295,"cols":132,"rows":43,"attached":true,
            "started_at_ms":1770703445000,"cwd":"/current","title":"Editor","profile":"Workspace",
            "history":{"budget_rows":10000,"stored_rows":9,"budget_bytes":16777216,"stored_bytes":4096}},
        "occupant":{"name":"phone","app":"terraterm","platform":"android"},"observers":2}}"""

    @Test fun detailIsBoundToTheSelectedHostAndKeepsArgumentsOutOfDiagnostics() {
        val channel = Channel(detailReply, hello = serverHello(platform = "windows", features = """["observe"]"""))
        val info = service.info(channel, detailTarget)
        assertEquals(JsonParser.parseString("""{"op":"info","name":"work","pid":4294967295}"""), channel.request("info"))
        assertEquals(detailTarget, info.target)
        assertEquals(true, info.named)
        assertTrue(info.attached)
        assertEquals(1770703445000L, info.startedAtMs)
        assertEquals(132 to 43, info.cols to info.rows)
        assertEquals("Editor", info.title)
        assertEquals("Workspace", info.profile)
        assertEquals("/launch" to "/current", info.launchDirectory to info.directory)
        assertEquals(listOf("tool", "two words", "", "sensitive-token", "a\nb", "中文"), info.command)
        assertFalse(info.toString().contains("sensitive-token"))
        assertFalse(info.command.toString().contains("sensitive-token"))
        assertEquals(SessionHistory(10000, 9, 16777216, 4096), info.history)
        assertTrue(info.canObserve)
        assertEquals(2, info.observers)
        assertEquals(SessionOccupant("phone", "terraterm", "android"), info.occupant)
    }

    @Test fun oldServiceLacksSeatLabelsAndMayReportOnlyPartialHistory() {
        val old = """{"ok":{"name":"work","status":"detached","command":["sh"],"auto_remove":true,
            "host":{"pid":4294967295,"cols":80,"rows":24}}}"""
        val info = service.info(Channel(old), detailTarget)
        assertEquals(false, info.named)
        assertFalse(info.attached)
        assertNull(info.history)
        assertNull(info.observers)
        assertNull(info.occupant)
        assertNull(info.startedAtMs)
        assertNull(info.profile)
        assertNull(info.directory)
        assertFalse(info.canObserve)
        val partial = old.replace("\"rows\":24", """"rows":24,"history":{"budget_bytes":0}""")
        assertEquals(SessionHistory(null, null, 0, null), service.info(Channel(partial), detailTarget).history)
    }

    @Test fun detailNeverFollowsAReplacedSessionOrReturnsContradictoryHostData() {
        for (stale in listOf(detailReply.replace("work", "other"), detailReply.replace("4294967295", "4"),
            """{"ok":{"name":"work","status":"exited"}}""", """{"error":"secret argv"}""")) {
            val channel = Channel(stale)
            fails(Failure.Service) { service.info(channel, detailTarget) }
            channel.request("info")
        }
        for (bad in listOf(
            detailReply.replace("\"cols\":132", "\"cols\":0"),
            detailReply.replace("\"rows\":43", "\"rows\":\"43\""),
            detailReply.replace("\"attached\":true", "\"attached\":false"),
            detailReply.replace("\"name\":\"phone\"", "\"name\":\"unsafe\\nlabel\""),
            detailReply.replace("\"stored_rows\":9", "\"stored_rows\":-1"),
            detailReply.replace("\"observers\":2", "\"observers\":-1"),
            detailReply.replace("\"pid\":4294967295", "\"pid\":0"),
            detailReply.replace("\"host\":{", "\"host\":{\"pid\":1,"),
            detailReply.replace("\"tool\"", "42"),
            detailReply.replace("sensitive-token", "x\\u0000y"),
        )) fails(Failure.Protocol) { service.info(Channel(bad), detailTarget) }
    }

    @Test fun guardedStopRequiresConfirmationAndNeverRetriesOnASeatConflictOrOldHost() {
        val unconfirmed = Channel()
        assertThrows(IllegalArgumentException::class.java) {
            service.killFor(unconfirmed, detailTarget, expectedAttached = false, confirmed = false)
        }
        assertEquals(0, unconfirmed.output.size())
        for (target in listOf(SessionRef("work", 0), SessionRef("work", 4294967296), SessionRef("oops bad", 1))) {
            val channel = Channel()
            assertThrows(IllegalArgumentException::class.java) { service.info(channel, target) }
            assertThrows(IllegalArgumentException::class.java) { service.killFor(channel, target, false, true) }
            assertEquals(0, channel.output.size())
        }
        for (occupied in listOf(true, false)) {
            val expected = JsonParser.parseString("""{"op":"kill_for","name":"work","pid":4294967295,"attached":$occupied}""")
            val ok = Channel(ack)
            service.killFor(ok, detailTarget, expectedAttached = occupied, confirmed = true)
            assertEquals(expected, ok.request("kill_for"))
            for (message in listOf("seat changed", "unsupported method")) {
                val refused = Channel("""{"error":"$message"}""", ack)
                fails(Failure.Service) { service.killFor(refused, detailTarget, occupied, true) }
                assertEquals(expected, refused.request("kill_for"))
            }
            val invalid = Channel("""{"ok":false}""", ack)
            fails(Failure.Protocol) { service.killFor(invalid, detailTarget, occupied, true) }
            assertEquals(expected, invalid.request("kill_for"))
        }
    }

    @Test fun timelineUsesProcessCreationTimeAndExplicitNamingNotTheNamePrefix() {
        val labels = service.labels(Channel("""{"ok":[
            {"name":"run-work","auto_remove":false,"host":{"pid":4}},
            {"name":"generated","auto_remove":true,"host":{"pid":5}}]}"""))
        val state = ReConsoleJson.Watch()
        val rows = state.apply("""{"event":"initial","removed":[],"sessions":[
            {"name":"run-work","status":"attached","host":{"pid":4,"started_at_ms":1770703445000}},
            {"name":"generated","status":"detached","host":{"pid":5,"started_at_ms":null}}]}""".encodeToByteArray())
        val named = rows.single { it.name == "run-work" }
        val generated = rows.single { it.name == "generated" }
        assertEquals(1770703445000L, named.startedAtMs)
        assertEquals(true, named.label(labels).named)
        assertNull(generated.startedAtMs)
        assertEquals(false, generated.label(labels).named)
        val next = state.apply("""{"event":"change","removed":["generated"],"sessions":[
            {"name":"run-work","status":"detached","host":{"pid":6}}]}""".encodeToByteArray()).single()
        assertNull(next.startedAtMs)
        assertNull(next.label(labels).named)
    }

    @Test fun invalidSessionTimingOrNamingIsNotCoercedToDisplayMetadata() {
        for (time in listOf("-1", "1.5", "9223372036854775808", "\"42\"")) {
            val initial = """{"event":"initial","removed":[],"sessions":[
                {"name":"work","status":"attached","host":{"pid":1,"started_at_ms":$time}}]}"""
            fails(Failure.Protocol) { watchWithoutUpdates(Channel(ack, initial)) }
        }
        fails(Failure.Protocol) {
            service.labels(Channel("""{"ok":[{"name":"session","auto_remove":"false","host":{"pid":1}}]}"""))
        }
    }

    private fun watchWithoutUpdates(channel: Channel) = service.watch(channel,
        { _, _, _ -> error("Published invalid rows") }, { error("Counted invalid frame as a pulse") })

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
            service.watch(Channel(ack, initial, delta), { rows, _, _ -> snapshots.add(rows) }, { pulses++ })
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
