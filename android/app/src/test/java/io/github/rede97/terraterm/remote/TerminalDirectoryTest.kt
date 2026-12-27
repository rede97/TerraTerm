// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.remote

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Test

class TerminalDirectoryTest {
    private val seen = mutableListOf<String?>()
    private val directory = TerminalDirectory { seen.add(it) }
    private val osc = "\u001b]"
    private val st = "\u001b\\"
    private val bel = "\u0007"

    private fun send(text: String) {
        val bytes = text.encodeToByteArray()
        directory.accept(bytes, bytes.size)
    }

    @Test fun fragmentedPromptWaitsForTheWholeTerminatorAndLeavesVTIntact() {
        val bytes = "\u001b[32m丐丝${osc}7;file://dev.local/home/a+b%20%E4%b8%AD/东; x\u001b".encodeToByteArray()
        val read = byteArrayOf(0, 7)
        for (byte in bytes) {
            read[0] = byte
            directory.accept(read, 1)
        }
        assertEquals(emptyList<String?>(), seen)
        val next = "\\${osc}133;A$bel${osc}7;file:///a%2520b%23$bel> ".encodeToByteArray()
        val original = next.copyOf()
        directory.accept(next, next.size)
        assertArrayEquals(original, next)
        assertEquals(listOf("/home/a+b 中/东; x", "/a%20b#"), seen)
    }

    @Test fun windowsPathsKeepTheirDriveAndOnlyFileUrisDecodePercentEscapes() {
        send("${osc}7;file:///C:/Users/A%20B$st${osc}7;file://work/d%3A%5C项目$bel")
        send("${osc}9;9;\"C:\\A & B;100%20\\东\"$bel${osc}9;9;\\\\server\\share$st")
        assertEquals(listOf("C:/Users/A B", "d:\\项目", "C:\\A & B;100%20\\东", "\\\\server\\share"), seen)
    }

    @Test fun rawC1ControlsDoNotConflictWithUtf8ContinuationBytes() {
        val bytes = byteArrayOf(0x9d.toByte()) + "7;file:///东丝".encodeToByteArray() + 0x9c.toByte()
        directory.accept(bytes, bytes.size)
        assertEquals(listOf("/东丝"), seen)
    }

    @Test fun unrelatedStringsCannotSmuggleDirectoriesOrClearTheDisplay() {
        send("${osc}7;file:///$bel")
        send("${osc}52;c;${osc}7;file:///clipboard$bel${osc}2;${osc}9;9;C:\\title$st")
        for (type in "PX^_") send("\u001b$type$bel${osc}7;file:///nested$st")
        send("${osc}9;4;1;50$bel${osc}7;https://bad/path$st${osc}7;file://host$bel")
        send("${osc}9;9;C:relative$bel${osc}9;9;relative$st")
        assertEquals(listOf("/"), seen)
    }

    @Test fun cancellationAndMalformedTextDoNotPublishPartialOrUnsafePaths() {
        send("${osc}7;file:///safe$bel${osc}7;file:///cancel\u0018${osc}9;9;D:\\cancel\u001a")
        for (part in listOf("\u0000", "\r", "\n", "\u007f", "\u009d", "\u202e", "%00", "%0A", "%E2%81%A6", "%ff")) {
            send("${osc}7;file:///a${part}b$bel")
        }
        send("${osc}7;$st${osc}9;9;C:\\ok$bel${osc}9;9;$bel")
        assertEquals(listOf("/safe", null, "C:\\ok", null), seen)
    }

    @Test fun oversizedCommandsAreDiscardedThroughTheirTerminatorWithoutLosingTheNextHint() {
        val path = "/" + "x".repeat(8192 - "7;file:///".length)
        send("${osc}7;file://$path$st${osc}7;file://${path}x$bel")
        send("${osc}7;file://$path")
        send("a".repeat(64 * 1024) + "${osc}7;file:///hidden$st${osc}7;file:///next$bel")
        assertEquals(listOf(path, "/next"), seen)
    }
}
