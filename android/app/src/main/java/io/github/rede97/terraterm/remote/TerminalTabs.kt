// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.remote

import android.util.Log
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.text.input.TextFieldValue
import com.termux.terminal.TerminalEmulator
import com.termux.terminal.TerminalOutput
import com.termux.terminal.TerminalSession
import com.termux.terminal.TerminalSessionClient
import io.github.rede97.terraterm.Host
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.asExecutor
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.IOException

internal class TerminalTabs(private val scope: CoroutineScope) {
    val tabs = mutableStateListOf<ShellTab>()
    // A remote watch row marked "attached" can belong to another client.
    val held by derivedStateOf { tabs.filter { it.state == ShellState.Attached } }
    var current by mutableStateOf<ShellTab?>(null)
        private set

    fun find(hostId: String, target: SessionRef): ShellTab? = tabs.firstOrNull {
        it.hostId == hostId && it.target == target && it.live
    }

    fun select(tab: ShellTab) {
        if (tab in tabs) current = tab
    }

    fun open(client: Connection, label: SessionLabel, target: SessionRef? = null, launch: (() -> SessionRef)? = null) {
        val transport = client.transport ?: return
        if (target != null) {
            find(client.host.id, target)?.let { select(it); return }
            tabs.removeAll { it.hostId == client.host.id && it.target == target && !it.live }
        }
        val tab = ShellTab(scope, client.host, label, client.service, transport, target, launch)
        tabs.add(tab)
        current = tab
    }

    fun close(tab: ShellTab) {
        val index = tabs.indexOf(tab)
        if (index == -1) return
        tab.detach()
        tabs.removeAt(index)
        if (current === tab) current = tabs.getOrNull(index.coerceAtMost(tabs.lastIndex))
    }

    fun hasLive(hostId: String) = tabs.any { it.hostId == hostId && it.live }

    fun disconnected(hostId: String) {
        for (tab in tabs) if (tab.hostId == hostId && tab.live) tab.disconnect()
    }
}

internal enum class ShellState { WaitingForSize, Opening, Attached, Ended, Disconnected, Rejected, Overflow }

/** A single input seat. No replay on errors, backgrounding or a replacement session with the same name. */
internal class ShellTab(
    private val scope: CoroutineScope,
    private val host: Host,
    private val initial: SessionLabel,
    private val service: ReConsole,
    private val transport: SshLink,
    target: SessionRef?,
    private var launchShell: (() -> SessionRef)?,
) : TerminalOutput() {
    val hostId get() = host.id
    val hostTitle get() = host.title

    fun canReconnect(saved: Host) = state == ShellState.Disconnected && target != null &&
        saved.id == host.id && saved.sameTarget(host) && saved.pin == host.pin

    var target by mutableStateOf(target)
        private set
    private val launchedHere = launchShell != null
    private var terminalTitle by mutableStateOf<String?>(null)
    private var terminalDirectory by mutableStateOf<String?>(null)
    private val hints = TerminalHints { terminalDirectory = it }

    fun label(remote: SessionLabel?): SessionLabel {
        val base = remote ?: initial
        val profile = if (launchedHere) initial.profile else base.profile ?: initial.profile
        // A shell need not repeat OSC 7 after cd. Prefer the host's sampled live path.
        val current = base.directory.takeUnless { base.launchDirectory } ?: terminalDirectory
        val directory = current ?: base.directory ?: initial.directory.takeIf { initial.launchDirectory }
        return SessionLabel(terminalTitle ?: base.title, profile, directory,
            launchDirectory = current == null && directory != null)
    }

    var state by mutableStateOf(ShellState.WaitingForSize)
        private set
    val live get() = state == ShellState.WaitingForSize || state == ShellState.Opening || state == ShellState.Attached
    var cols by mutableStateOf(80)
        private set
    var rows by mutableStateOf(24)
        private set
    var onScreenChanged: (() -> Unit)? = null
    // Never save a draft to disk or transfer it to a replacement session.
    var localInput by mutableStateOf(false)
    var draft by mutableStateOf(TextFieldValue())
    var bell by mutableStateOf(false)
        private set
    var clipboardBlocked by mutableStateOf(false)
        private set
    private var ring: Job? = null
    private var channel: Bridge? = null
    private var stream: Job? = null
    private var resize: Job? = null
    private val writes = Channel<Output>(128)
    private sealed interface Output {
        class Input(val bytes: ByteArray) : Output
        class Grid(val cols: Int, val rows: Int) : Output
    }

    val emulator = TerminalEmulator(this, cols, rows, 8, 16, 2000, TerminalEvents(this))

    fun measure(columns: Int, lines: Int, width: Int, height: Int) {
        if (!live) return
        val changed = cols != columns || rows != lines
        cols = columns
        rows = lines
        emulator.resize(columns, lines, width, height)
        if (state == ShellState.WaitingForSize) open(columns, lines)
        else if (changed && state == ShellState.Attached) {
            resize?.cancel()
            resize = scope.launch {
                delay(80)
                enqueue(Output.Grid(cols, rows))
            }
        }
    }

    private fun open(initialCols: Int, initialRows: Int) {
        state = ShellState.Opening
        val create = launchShell
        launchShell = null
        stream = scope.launch {
            val timeout = launch {
                delay(25_000)
                if (state == ShellState.Opening) disconnect()
            }
            try {
                val id = target ?: withContext(Dispatchers.IO) { checkNotNull(create).invoke() }
                target = id
                withContext(Dispatchers.IO) {
                    transport.openBridge().use { bridge ->
                        withContext(Dispatchers.Main.immediate) { channel = bridge }
                        val input = service.attach(bridge, id, initialCols, initialRows)
                        withContext(Dispatchers.Main.immediate) {
                            timeout.cancel()
                            state = ShellState.Attached
                            if (cols != initialCols || rows != initialRows) enqueue(Output.Grid(cols, rows))
                        }
                        coroutineScope {
                            // Read and write independently. A blocked SSH receive must not block keystrokes.
                            val writer = launch {
                                val out = TerminalWriter(bridge.output)
                                try {
                                    for (item in writes) when (item) {
                                        is Output.Input -> out.input(item.bytes)
                                        is Output.Grid -> out.resize(item.cols, item.rows)
                                    }
                                    out.detach()
                                } catch (e: IOException) {
                                    bridge.close()
                                    throw e
                                }
                            }
                            val bytes = ByteArray(16 * 1024)
                            try {
                                while (true) {
                                    val count = input.read(bytes)
                                    if (count < 0) break
                                    withContext(Dispatchers.Main.immediate) {
                                        hints.appendTo(emulator, bytes, count)
                                        onScreenChanged?.invoke()
                                    }
                                }
                            } finally {
                                writer.cancel()
                            }
                        }
                    }
                }
                if (live) state = ShellState.Ended
            } catch (_: RemoteError) {
                ensureActive()
                state = ShellState.Rejected
            } catch (_: IOException) {
                ensureActive()
                state = ShellState.Disconnected
            } finally {
                timeout.cancel()
                resize?.cancel()
                writes.cancel()
                draft = TextFieldValue()
                channel = null
            }
        }
    }

    private fun enqueue(item: Output) {
        if (state != ShellState.Attached) return
        if (!writes.trySend(item).isSuccess) disconnect(ShellState.Overflow)
    }

    fun send(bytes: ByteArray) {
        if (bytes.isNotEmpty()) enqueue(Output.Input(bytes))
    }

    override fun write(data: ByteArray, offset: Int, count: Int) {
        // The emulator may reuse its response buffer as soon as this method returns.
        if (count > 0) send(data.copyOfRange(offset, offset + count))
    }

    override fun titleChanged(oldTitle: String?, newTitle: String?) {
        terminalTitle = ReConsoleJson.windowTitle(newTitle)
    }

    // OSC clipboard operations are not user actions. Never read or write the Android clipboard here.
    override fun onCopyTextToClipboard(text: String?) { clipboardBlocked = true }
    override fun onPasteTextFromClipboard() { clipboardBlocked = true }
    override fun onColorsChanged() { onScreenChanged?.invoke() }
    override fun onBell() {
        if (bell) return
        bell = true
        ring = scope.launch { delay(250); bell = false }
    }

    fun detach() {
        if (state != ShellState.Attached) { disconnect(); return }
        resize?.cancel()
        state = ShellState.Ended
        writes.close()
        // A graceful zero frame normally ends the reader. Bound an unresponsive peer.
        scope.launch {
            delay(1500)
            if (channel != null) disconnect()
        }
    }

    fun disconnect(reason: ShellState = ShellState.Disconnected) {
        state = reason
        stream?.cancel()
        ring?.cancel()
        resize?.cancel()
        writes.cancel()
        val streamChannel = channel
        if (streamChannel != null) Dispatchers.IO.asExecutor().execute { streamChannel.close() }
    }
}

// A null client makes Termux log raw escape sequences (including clipboard requests).
// Keep callbacks local and emit at most one content-free diagnostic per stream.
private class TerminalEvents(private val tab: ShellTab) : TerminalSessionClient {
    private var reported = false

    private fun report() {
        if (!reported) {
            Log.w("TerraTerm", "Unsupported terminal sequence")
            reported = true
        }
    }

    override fun getTerminalCursorStyle() = TerminalEmulator.TERMINAL_CURSOR_STYLE_BLOCK
    override fun onTerminalCursorStateChange(state: Boolean) { tab.onScreenChanged?.invoke() }
    override fun onTextChanged(session: TerminalSession) { tab.onScreenChanged?.invoke() }
    override fun onTitleChanged(session: TerminalSession) = tab.titleChanged(null, session.title)
    override fun onSessionFinished(session: TerminalSession) = tab.disconnect(ShellState.Ended)
    override fun onCopyTextToClipboard(session: TerminalSession, text: String?) = tab.onCopyTextToClipboard(text)
    override fun onPasteTextFromClipboard(session: TerminalSession) = tab.onPasteTextFromClipboard()
    override fun onBell(session: TerminalSession) = tab.onBell()
    override fun onColorsChanged(session: TerminalSession) = tab.onColorsChanged()
    override fun logError(tag: String?, message: String?) = report()
    override fun logWarn(tag: String?, message: String?) = report()
    override fun logInfo(tag: String?, message: String?) = report()
    override fun logDebug(tag: String?, message: String?) = report()
    override fun logVerbose(tag: String?, message: String?) = report()
    override fun logStackTraceWithMessage(tag: String?, message: String?, error: Exception?) = report()
    override fun logStackTrace(tag: String?, error: Exception?) = report()
}
