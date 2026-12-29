// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.remote

import io.github.rede97.reconsole.Bridge
import io.github.rede97.reconsole.Failure
import io.github.rede97.reconsole.HostStatus
import io.github.rede97.reconsole.ReConsole
import io.github.rede97.reconsole.RemoteError
import io.github.rede97.reconsole.watchStatus
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import java.io.IOException
import java.util.concurrent.atomic.AtomicReference

/** Owned by the visible status page, not by the lifetime of the SSH connection. */
internal suspend fun ReConsole.collectStatus(open: () -> Bridge, accept: (HostStatus) -> Unit) = coroutineScope {
    val active = AtomicReference<Bridge>()
    val samples = Channel<HostStatus>(Channel.CONFLATED)
    val reader = launch(Dispatchers.IO) {
        try {
            val bridge = open()
            active.set(bridge)
            ensureActive()
            watchStatus(bridge) { sample ->
                ensureActive()
                samples.trySend(sample)
            }
            samples.close(RemoteError(Failure.Bridge))
        } catch (error: IOException) {
            samples.close(error)
        } finally {
            active.getAndSet(null)?.close()
        }
    }
    try {
        var timeout = 20_000L // Allow time for channel open and hello, then expect a sample each second.
        while (isActive) {
            val sample = withTimeoutOrNull(timeout) { samples.receive() } ?: throw RemoteError(Failure.Timeout)
            timeout = 6_000L
            accept(sample)
        }
    } finally {
        reader.cancel()
        // Job cancellation alone cannot wake a blocking SSH read. Either this path or an
        // open completing after cancellation owns the close, never the underlying session.
        active.getAndSet(null)?.let { bridge ->
            withContext(NonCancellable + Dispatchers.IO) { bridge.close() }
        }
    }
}
