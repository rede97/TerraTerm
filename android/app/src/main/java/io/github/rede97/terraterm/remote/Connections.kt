// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.remote

import android.app.Application
import android.content.ContentResolver
import android.net.Uri
import android.os.SystemClock
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import io.github.rede97.terraterm.Authentication
import io.github.rede97.terraterm.Host
import io.github.rede97.terraterm.LocalSettings
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.asExecutor
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.IOException
import java.util.concurrent.atomic.AtomicLong

internal class Connections(application: Application) : AndroidViewModel(application) {
    val settings = LocalSettings(application)
    val terminals = TerminalTabs(viewModelScope)
    private val active = mutableStateMapOf<String, Connection>()

    operator fun get(id: String) = active[id]

    fun open(host: Host) {
        if (active.containsKey(host.id)) return
        val client = Connection(host, settings, terminals, viewModelScope, getApplication<Application>().contentResolver)
        active[host.id] = client
        client.start()
    }

    fun disconnect(id: String) { active.remove(id)?.close() }

    fun background() {
        // The system document picker also stops the activity, before a login has begun.
        active.values.toList().forEach { if (it.stage != Stage.Credentials) disconnect(it.host.id) }
    }

    override fun onCleared() { active.values.forEach { it.close() } }
}

internal enum class Stage { Probing, Verify, Changed, Credentials, Authenticating, Checking, Online, Failed }
internal enum class Installation { Idle, Sending, Added, Existing, Failed }

/** All state transitions run on Main; the transport and subscription outlive recomposition. */
internal class Connection(
    target: Host,
    private val settings: LocalSettings,
    val terminals: TerminalTabs,
    private val scope: CoroutineScope,
    private val resolver: ContentResolver,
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
    var history by mutableStateOf<List<Recent>?>(null)
        private set
    var historyFailure by mutableStateOf<Failure?>(null)
        private set
    var installation by mutableStateOf(Installation.Idle)
        private set
    var installationFailure by mutableStateOf<Failure?>(null)
        private set
    var catalog by mutableStateOf<ShellCatalog?>(null)
        private set
    var catalogFailure by mutableStateOf<Failure?>(null)
        private set
    internal val service = ReConsole(settings.deviceName)
    private var ssh: SshLink? = null
    internal val transport get() = ssh.takeIf { stage == Stage.Online }
    private var catalogJob: Job? = null
    private var action: Job? = null
    private var recent: Job? = null
    private var upload: Job? = null
    private val pulse = AtomicLong()

    private fun persist(updated: Host) {
        settings.save(updated)
        host = updated
    }

    fun start() {
        failure = null
        stage = Stage.Credentials
        if (host.pin == null) {
            connect(Stage.Probing) { transport ->
                withContext(Dispatchers.IO) { transport.connect(null, null, null) }
                throw RemoteError(Failure.Protocol) // A probe must stop at host verification.
            }
        } else if (host.keyInstalled && host.authentication == Authentication.PrivateKey) {
            login("", null, usePhoneKey = true)
        }
    }

    fun trust() {
        if (stage != Stage.Verify || host.pin != null) return
        persist(host.copy(pin = presented))
        stage = Stage.Credentials
    }

    fun login(password: String, uri: Uri?, usePhoneKey: Boolean = false) {
        if (stage != Stage.Credentials) return
        val pin = host.pin ?: return
        connect(Stage.Authenticating) { transport ->
            withContext(Dispatchers.IO) {
                val key = uri?.let { privateKey(it) }
                val secret = if (usePhoneKey) null else password.encodeToByteArray()
                try {
                    ensureActive()
                    transport.connect(pin, secret, key, usePhoneKey)
                } finally {
                    key?.fill(0)
                    secret?.fill(0)
                }
            }
            stage = Stage.Checking
            pulse.set(SystemClock.elapsedRealtime())
            withContext(Dispatchers.IO) {
                transport.openBridge().use { bridge ->
                    service.watch(bridge, onRows = { rows ->
                        scope.launch {
                            if (ssh !== transport) return@launch
                            sessions = rows
                            stage = Stage.Online
                        }
                    }, onPulse = { pulse.set(SystemClock.elapsedRealtime()) })
                }
            }
        }
    }

    private fun privateKey(uri: Uri): ByteArray {
        if (uri.scheme != ContentResolver.SCHEME_CONTENT) throw RemoteError(Failure.BadPrivateKey)
        val buffer = ByteArray(256 * 1024 + 1)
        try {
            val input = resolver.openInputStream(uri) ?: throw RemoteError(Failure.BadPrivateKey)
            input.use {
                var size = 0
                while (size < buffer.size) {
                    val count = it.read(buffer, size, buffer.size - size)
                    if (count < 0) break
                    size += count
                }
                if (size == 0 || size == buffer.size) throw RemoteError(Failure.BadPrivateKey)
                return buffer.copyOf(size)
            }
        } catch (_: IOException) {
            throw RemoteError(Failure.BadPrivateKey)
        } catch (_: SecurityException) {
            throw RemoteError(Failure.BadPrivateKey)
        } finally {
            buffer.fill(0)
        }
    }

    fun loadCatalog() {
        if (stage != Stage.Online || catalogJob?.isActive == true) return
        catalog = null
        catalogFailure = null
        catalogJob = request({ catalogFailure = it }) { link ->
            catalog = withContext(Dispatchers.IO) { service.catalog(link::openBridge) }
        }
    }

    fun newShell(profile: ShellProfile, directory: String) {
        val current = catalog ?: return
        val link = transport ?: return
        history = null
        terminals.open(this, profile.name) {
            service.launch(link::openBridge, current, profile, directory)
        }
    }

    fun attach(row: RemoteSession): Boolean {
        if (stage != Stage.Online) return false
        val target = SessionRef(row.name, row.pid ?: return false)
        val existing = terminals.find(host.id, target)
        if (existing != null) terminals.select(existing)
        else if (sessions.any { it.name == row.name && it.pid == target.pid && it.status == "detached" }) {
            terminals.open(this, row.title ?: row.name, target)
        } else return false
        return true
    }

    fun loadHistory() {
        if (stage != Stage.Online || recent?.isActive == true) return
        history = null
        historyFailure = null
        recent = request({ historyFailure = it }) { transport ->
            history = withContext(Dispatchers.IO) { transport.openBridge().use(service::history) }
        }
    }

    /** Only the confirm action may call this. A failed request never changes the login method. */
    fun installPublicKey() {
        if (stage != Stage.Online || upload?.isActive == true) return
        installation = Installation.Sending
        installationFailure = null
        val target = host
        upload = request({ installationFailure = it; installation = Installation.Failed }) { transport ->
            val key = withContext(Dispatchers.IO) { LoginKeys.publicKey(target) }
            // Keep the same key on an uncertain result; a manual retry is idempotent.
            if (target.keyFingerprint == null) persist(target.copy(keyFingerprint = key.fingerprint))
            val added = withContext(Dispatchers.IO) {
                transport.openBridge().use { service.installKey(it, key) }
            }
            persist(host.copy(authentication = Authentication.PrivateKey, keyInstalled = true))
            installation = if (added) Installation.Added else Installation.Existing
        }
    }

    private fun request(onFailure: (Failure) -> Unit, block: suspend (SshLink) -> Unit): Job {
        val transport = checkNotNull(ssh)
        return scope.launch {
            val deadline = launch { delay(20_000); fail(Failure.Timeout) }
            try {
                block(transport)
            } catch (e: IOException) {
                ensureActive()
                onFailure((e as? RemoteError)?.failure ?: Failure.Bridge)
            } finally {
                deadline.cancel()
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
            Failure.Login, Failure.BadPrivateKey, Failure.LocalKey -> Stage.Credentials
            else -> Stage.Failed
        }
    }

    fun close() {
        terminals.disconnected(host.id)
        catalogJob?.cancel()
        action?.cancel()
        recent?.cancel()
        upload?.cancel()
        val transport = ssh
        ssh = null
        if (transport != null) Dispatchers.IO.asExecutor().execute { transport.close() }
        sessions = emptyList()
        history = null
    }
}
