// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.remote

import android.app.Application
import android.os.SystemClock
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import io.github.rede97.reconsole.Bridge
import io.github.rede97.reconsole.Failure
import io.github.rede97.reconsole.Feature
import io.github.rede97.reconsole.Negotiated
import io.github.rede97.reconsole.ReConsole
import io.github.rede97.reconsole.RecentLaunch
import io.github.rede97.reconsole.RemoteError
import io.github.rede97.reconsole.RemoteSession
import io.github.rede97.reconsole.SessionDetail
import io.github.rede97.reconsole.SessionLabel
import io.github.rede97.reconsole.SessionRef
import io.github.rede97.reconsole.ShellCatalog
import io.github.rede97.reconsole.ShellProfile
import io.github.rede97.reconsole.catalog
import io.github.rede97.reconsole.info
import io.github.rede97.reconsole.killFor
import io.github.rede97.reconsole.launch
import io.github.rede97.reconsole.recent
import io.github.rede97.reconsole.removeProfile
import io.github.rede97.reconsole.replay
import io.github.rede97.reconsole.saveProfile
import io.github.rede97.terraterm.Authentication
import io.github.rede97.terraterm.Host
import io.github.rede97.terraterm.LocalSettings
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.asExecutor
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import java.io.IOException
import java.util.concurrent.atomic.AtomicLong

internal class Connections(application: Application) : AndroidViewModel(application) {
    val settings = LocalSettings(application)
    val terminals = TerminalTabs(viewModelScope, settings)
    private val active = mutableStateMapOf<String, Connection>()
    var deviceKey by mutableStateOf<SshPublicKey?>(null)
        private set
    var loadingDeviceKey by mutableStateOf(false)
        private set
    val installingKey get() = active.values.any { it.installation == Installation.Sending }

    init { loadDeviceKey() }

    fun loadDeviceKey(replace: Boolean = false) {
        if (loadingDeviceKey || replace && (deviceKey == null || installingKey)) return
        loadingDeviceKey = true
        viewModelScope.launch {
            try {
                deviceKey = withContext(Dispatchers.IO) { LoginKeys.devicePublicKey(replace) }
            } catch (_: RemoteError) {
                deviceKey = null
            } finally {
                loadingDeviceKey = false
            }
        }
    }

    operator fun get(id: String) = active[id]

    fun label(tab: ShellTab): SessionLabel {
        val client = active[tab.hostId]
        val target = tab.target
        val row = if (tab.live && target != null) client?.sessions?.firstOrNull { it.target == target } else null
        return tab.label(if (row == null) null else client?.label(row))
    }

    fun open(host: Host) {
        active[host.id]?.let {
            if (it.stage != Stage.Failed) return
            disconnect(host.id)
        }
        val client = Connection(host, settings, terminals, viewModelScope) {
            deviceKey.takeUnless { loadingDeviceKey }
        }
        active[host.id] = client
        client.start()
    }

    fun disconnect(id: String) { active.remove(id)?.close() }

    fun edited(id: String) {
        val client = active[id] ?: return
        val saved = settings.hosts.find { it.id == id }
        if (saved == null || !client.host.sameTarget(saved) || client.host.pin != saved.pin) disconnect(id)
        else client.updateHost(saved)
    }

    fun resumeTerminal(client: Connection): Boolean {
        val tab = terminals.current ?: return false
        if (!tab.canReconnect(client.host)) return false
        val row = client.sessions.find { it.target == tab.target } ?: return false
        return client.attach(row)
    }

    fun background() {
        active.values.forEach { it.close() }
        active.clear()
    }

    override fun onCleared() = background()
}

internal enum class Stage { Probing, Verify, Changed, Credentials, Authenticating, Checking, Online, Failed }
internal enum class Installation { Idle, Sending, Added, Existing, Failed }

/** All state transitions run on Main; the transport and subscription outlive recomposition. */
internal class Connection(
    target: Host,
    private val settings: LocalSettings,
    val terminals: TerminalTabs,
    private val scope: CoroutineScope,
    private val deviceKey: () -> SshPublicKey?,
) {
    var host by mutableStateOf(target)
        private set
    var stage by mutableStateOf(Stage.Credentials)
        private set
    var presented by mutableStateOf("")
        private set
    var failure by mutableStateOf<Failure?>(null)
        private set
    var sessions by mutableStateOf<List<RemoteSession>>(emptyList())
        private set
    var server by mutableStateOf<Negotiated?>(null)
        private set
    var labelFailure by mutableStateOf<Failure.Negotiation?>(null)
        private set
    private var installedKey: SshPublicKey? = null
    private var installState by mutableStateOf(Installation.Idle)
    var installation: Installation
        get() = if ((installState == Installation.Added || installState == Installation.Existing) &&
            installedKey !== deviceKey()) Installation.Idle else installState
        private set(value) { installState = value }
    var installationFailure by mutableStateOf<Failure?>(null)
        private set
    var catalog by mutableStateOf<ShellCatalog?>(null)
        private set
    var catalogFailure by mutableStateOf<Failure?>(null)
        private set
    var profileFailure by mutableStateOf<Failure?>(null)
        private set
    var savingProfile by mutableStateOf(false)
        private set
    var recent by mutableStateOf<List<RecentLaunch>?>(null)
        private set
    var recentFailure by mutableStateOf<Failure?>(null)
        private set
    val deviceName = settings.deviceName
    internal val service = ReConsole(deviceName, app = "terraterm", platform = "android")
    private var ssh: SshLink? = null
    internal val transport get() = ssh.takeIf { stage == Stage.Online }
    private var labels by mutableStateOf<Map<SessionRef, SessionLabel>>(emptyMap())
    private var labelJob: Job? = null
    private var catalogJob: Job? = null
    private var profileJob: Job? = null
    private var recentJob: Job? = null
    private var action: Job? = null
    private var upload: Job? = null
    private var terminateJob: Job? = null
    var termination by mutableStateOf<SessionTermination?>(null)
        private set
    private val pulse = AtomicLong()

    fun updateHost(updated: Host) {
        host = updated
    }

    private fun persist(updated: Host) {
        settings.save(updated)
        updateHost(updated)
    }

    fun start() {
        failure = null
        stage = Stage.Credentials
        if (host.pin == null) {
            connect(Stage.Probing) { transport ->
                withContext(Dispatchers.IO) { transport.connect(expected = null) }
                throw RemoteError(Failure.Protocol) // A probe must stop at host verification.
            }
        } else if (host.authentication.storedKey) {
            login(host.authentication)
        }
    }

    fun trust() {
        if (stage != Stage.Verify || host.pin != null) return
        persist(host.copy(pin = presented))
        stage = Stage.Credentials
        if (host.authentication.storedKey) login(host.authentication)
    }

    fun login(method: Authentication, password: String? = null) {
        if (stage != Stage.Credentials) return
        val pin = host.pin ?: return
        val secret = password?.encodeToByteArray()
        connect(Stage.Authenticating) { transport ->
            try {
                withContext(Dispatchers.IO) { transport.connect(pin, method, secret) }
            } finally {
                secret?.fill(0)
            }
            stage = Stage.Checking
            pulse.set(SystemClock.elapsedRealtime())
            labelJob = scope.launch { followLabels(transport) }
            val compression = host.compression
            withContext(Dispatchers.IO) {
                transport.openBridge().use { bridge ->
                    service.watch(bridge, onRows = { rows, platform, negotiated ->
                        scope.launch {
                            if (ssh !== transport) return@launch
                            if (platform != host.platform) persist(host.copy(platform = platform))
                            server = negotiated
                            sessions = rows
                            termination?.let { pending ->
                                if (pending.phase == SessionTermination.Phase.Confirm && !matches(pending)) {
                                    pending.phase = SessionTermination.Phase.Changed
                                }
                            }
                            stage = Stage.Online
                        }
                    }, onPulse = { pulse.set(SystemClock.elapsedRealtime()) }, platformHint = transport.platformHint,
                        compression = compression, sshCompressed = transport.downloadCompressed)
                }
            }
        }
    }

    // One independent list RPC for new identities, not one per row or telemetry update.
    // Its failure must not tear down the watch or a user's interactive channels.
    private suspend fun followLabels(link: SshLink) {
        snapshotFlow { sessions.mapNotNullTo(HashSet()) { it.target } }.collect { targets ->
            labels = labels.filterKeys { it in targets }
            labelFailure = null
            if (labels.size == targets.size) return@collect
            val compression = host.compression
            val fetched = try {
                withContext(Dispatchers.IO) {
                    link.openBridge().use { bridge ->
                        val timeout = launch { delay(20_000); bridge.close() }
                        try {
                            service.labels(bridge, compression, sshCompressed = link.downloadCompressed)
                        } finally {
                            timeout.cancel()
                        }
                    }
                }
            } catch (e: IOException) {
                if (ssh === link) labelFailure = (e as? RemoteError)?.failure as? Failure.Negotiation
                return@collect
            }
            if (ssh === link) labels = fetched.filterKeys { it in targets }
        }
    }

    fun label(row: RemoteSession) = row.label(labels)

    fun loadCatalog() {
        if (stage != Stage.Online || catalogJob?.isActive == true) return
        catalog = null
        catalogFailure = null
        catalogJob = request({ catalogFailure = it }, service::catalog) { catalog = it }
    }

    fun clearProfileFailure() { profileFailure = null }

    fun changeProfile(original: ShellProfile?, replacement: ShellProfile?, onSuccess: () -> Unit) {
        if (transport == null || savingProfile) return
        savingProfile = true
        profileFailure = null
        profileJob = request({ profileFailure = it; savingProfile = false }, { open ->
            open().use { bridge ->
                if (replacement != null) service.saveProfile(bridge, original, replacement)
                else service.removeProfile(bridge, requireNotNull(original))
            }
        }) {
            savingProfile = false
            loadCatalog()
            onSuccess()
        }
    }

    fun newShell(profile: ShellProfile, directory: String): Boolean {
        val current = catalog ?: return false
        if (transport == null || profile !in current.profiles || !current.validDirectory(directory)) return false
        val label = SessionLabel(profile = profile.name, directory = directory, launchDirectory = true)
        terminals.open(this, label) { bridge, compression ->
            service.launch(bridge, current, profile, directory, compression)
        }
        return true
    }

    fun loadRecent() {
        if (transport == null || recentJob?.isActive == true) return
        recent = null
        recentFailure = null
        if (server?.features?.contains(Feature.Recent) != true) {
            recentFailure = Failure.Missing(Feature.Recent)
            return
        }
        recentJob = request({ recentFailure = it }, { open -> open().use(service::recent) }) { recent = it }
    }

    fun replay(entry: RecentLaunch): Boolean {
        if (transport == null || recent?.contains(entry) != true) return false
        val label = SessionLabel(profile = entry.program, directory = entry.directory, launchDirectory = true)
        terminals.open(this, label) { bridge, compression -> service.replay(bridge, entry.id, compression) }
        return true
    }

    fun attach(row: RemoteSession): Boolean {
        if (stage != Stage.Online) return false
        val target = row.target ?: return false
        val current = SessionSelection(row).find(sessions) ?: return false
        val existing = terminals.find(host.id, target)
        if (existing != null) terminals.select(existing)
        else if (current.status == "detached") {
            terminals.open(this, label(current), target)
        } else return false
        return true
    }

    fun inspect(
        selection: SessionSelection, failed: (Failure) -> Unit, loaded: (SessionDetail) -> Unit,
    ): Job? {
        if (transport == null || selection.find(sessions) == null) return null
        return request(failed, { open -> open().use { service.info(it, selection.target) } }) { detail ->
            if (selection.find(sessions) == null || (selection.startedAtMs != null &&
                detail.startedAtMs != null && selection.startedAtMs != detail.startedAtMs)) failed(Failure.Service)
            else loaded(detail)
        }
    }

    fun detachHere(row: RemoteSession) {
        val ref = row.target ?: return
        val tab = terminals.find(host.id, ref) ?: return
        if (tab.state == ShellState.Attached && SessionSelection(row).find(sessions) != null) {
            terminals.close(tab) // Release only this phone's existing channel, never detach by name.
        }
    }

    fun askToTerminate(row: RemoteSession) {
        val ref = row.target ?: return
        if (transport == null || termination != null) return
        val tab = terminals.find(host.id, ref)
        val seat = sessionSeat(row, tab)
        if (seat == SessionSeat.Opening) return
        val remote = label(row)
        val request = SessionTermination(row, seat, (tab?.label(remote) ?: remote).heading)
        if (!matches(request)) request.phase = SessionTermination.Phase.Changed
        termination = request
    }

    private fun matches(pending: SessionTermination): Boolean {
        val current = pending.selection.find(sessions) ?: return false
        return pending.matches(current, sessionSeat(current, terminals.find(host.id, pending.selection.target)))
    }

    fun dismissTermination() {
        if (termination?.phase != SessionTermination.Phase.Sending) termination = null
    }

    fun confirmTermination(pending: SessionTermination) {
        if (pending !== termination || pending.phase != SessionTermination.Phase.Confirm) return
        if (transport == null || !matches(pending)) {
            pending.phase = SessionTermination.Phase.Changed
            return
        }
        pending.phase = SessionTermination.Phase.Sending
        val ref = pending.selection.target
        val tab = terminals.find(host.id, ref)
        terminateJob = request({ pending.phase = SessionTermination.Phase.Failed }, { open ->
            open().use { service.killFor(it, ref, pending.attached, confirmed = true) }
        }) {
            // An acknowledgement is not proof of exit. Never resend a destructive operation.
            val exited = withTimeoutOrNull(5000) { snapshotFlow { pending.selection.find(sessions) == null }.first { it } }
            if (exited == true) {
                if (tab != null) terminals.close(tab)
                pending.phase = SessionTermination.Phase.Ended
            } else pending.phase = SessionTermination.Phase.Failed
        }
    }

    /** Only the confirm action may call this. A failed request never changes the login method. */
    fun installPublicKey() {
        if (stage != Stage.Online || upload?.isActive == true) return
        if (server?.features?.contains(Feature.InstallKey) != true) return
        val key = deviceKey()
        if (key == null) {
            installationFailure = Failure.LocalKey
            installation = Installation.Failed
            return
        }
        installation = Installation.Sending
        installationFailure = null
        upload = request({ installationFailure = it; installation = Installation.Failed }, { open ->
            open().use { service.installKey(it, key) }
        }) { added ->
            installedKey = key
            persist(host.copy(authentication = Authentication.DeviceKey))
            installation = if (added) Installation.Added else Installation.Existing
        }
    }

    // A catalog or history timeout must not disconnect the watch and all live terminals.
    private fun <T> request(onFailure: (Failure) -> Unit, read: (() -> Bridge) -> T, accept: suspend (T) -> Unit): Job {
        val link = checkNotNull(transport)
        return scope.launch {
            var timedOut = false
            try {
                val result = withContext(Dispatchers.IO) {
                    val operation = coroutineContext
                    var deadline: Job? = null
                    try {
                        read {
                            val bridge = link.openBridge()
                            deadline?.cancel()
                            deadline = launch(start = CoroutineStart.UNDISPATCHED) {
                                try {
                                    delay(20_000)
                                    timedOut = true
                                } finally {
                                    // A dismissed detail page can leave a synchronous info read blocked.
                                    if (timedOut || !operation.isActive) bridge.close()
                                }
                            }
                            bridge
                        }
                    } finally {
                        deadline?.cancel()
                    }
                }
                accept(result)
            } catch (e: IOException) {
                ensureActive()
                onFailure(if (timedOut) Failure.Timeout else (e as? RemoteError)?.failure ?: Failure.Bridge)
            }
        }
    }

    private fun connect(next: Stage, block: suspend (SshLink) -> Unit) {
        val transport = SshLink(host)
        ssh = transport
        stage = next
        failure = null
        installation = Installation.Idle
        pulse.set(SystemClock.elapsedRealtime())
        action = scope.launch {
            // Cancel the transport, not just the coroutine: an idle exec read is blocking.
            val deadline = launch {
                while (true) {
                    val limit = if (stage == Stage.Online) 45_000L else 20_000L
                    val left = pulse.get() + limit - SystemClock.elapsedRealtime()
                    if (left <= 0) { fail(Failure.Timeout); break }
                    delay(left)
                }
            }
            try {
                block(transport)
            } catch (ex: Untrusted) {
                ensureActive()
                close()
                presented = ex.fingerprint
                stage = if (host.pin == null) Stage.Verify else Stage.Changed
            } catch (ex: RemoteError) {
                ensureActive()
                fail(ex.failure)
            } catch (_: IOException) {
                ensureActive()
                fail(if (stage == Stage.Checking) Failure.Bridge else Failure.Network)
            } finally {
                deadline.cancel()
            }
        }
    }

    private fun fail(reason: Failure) {
        close()
        failure = reason
        stage = when (reason) {
            Failure.Login, Failure.LocalKey -> Stage.Credentials
            else -> Stage.Failed
        }
    }

    fun close() {
        terminals.disconnected(host.id)
        labelJob?.cancel()
        labels = emptyMap()
        labelFailure = null
        server = null
        catalogJob?.cancel()
        profileJob?.cancel()
        recentJob?.cancel()
        catalog = null
        recent = null
        savingProfile = false
        action?.cancel()
        upload?.cancel()
        terminateJob?.cancel()
        termination = null
        val transport = ssh
        ssh = null
        if (transport != null) Dispatchers.IO.asExecutor().execute { transport.close() }
        sessions = emptyList()
    }
}
