// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.ui

import android.Manifest
import android.app.Activity
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import androidx.compose.runtime.Composable
import androidx.compose.ui.platform.LocalContext
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.LifecycleResumeEffect
import io.github.rede97.terraterm.Authentication
import io.github.rede97.terraterm.Host
import io.github.rede97.terraterm.remote.Connections
import java.util.UUID

private val options = setOf("host", "user", "port", "alias", "service", "program", "auth")

// Only the debug dashboard registers this receiver. No manifest entry or launch intent handles it.
@Composable
internal fun AdbHostCommands(links: Connections, showHosts: () -> Unit) {
    val context = LocalContext.current
    LifecycleResumeEffect(links, context) {
        val add = "${context.packageName}.ADD_HOST"
        val clear = "${context.packageName}.CLEAR_TEMP_HOSTS"
        val settings = links.settings
        val receiver = object : BroadcastReceiver() {
            override fun onReceive(context: Context, intent: Intent) {
                fun reject(reason: String) = setResult(Activity.RESULT_CANCELED, reason, null)
                if (intent.`package` != context.packageName) return reject("Specify the debug package with -p")
                when (intent.action) {
                    add -> {
                        val host = intent.temporaryHost() ?: return reject("Invalid temporary host options")
                        host.problem(settings.hosts)?.let { return reject("Invalid host: $it") }
                        settings.save(host)
                        showHosts()
                        setResult(Activity.RESULT_OK, "Temporary host added", null)
                    }
                    clear -> {
                        val temporary = settings.hosts.filter { it.temporary }
                        if (temporary.any { links[it.id] != null }) return reject("Disconnect temporary hosts first")
                        temporary.forEach(settings::remove)
                        setResult(Activity.RESULT_OK, "Removed ${temporary.size} temporary hosts", null)
                    }
                }
            }
        }
        val filter = IntentFilter(add).apply { addAction(clear) }
        ContextCompat.registerReceiver(context, receiver, filter, Manifest.permission.DUMP, null, ContextCompat.RECEIVER_EXPORTED)
        onPauseOrDispose { context.unregisterReceiver(receiver) }
    }
}

private fun Intent.temporaryHost(): Host? {
    val data = extras ?: return null
    if (data.keySet().any { it !in options }) return null
    val address = data.getString("host") ?: return null
    val user = data.getString("user") ?: return null
    val alias = data.getString("alias").orEmpty().trim()
    if (alias.any { it.isISOControl() }) return null
    val auth = when (data.getString("auth", "key")) {
        "key" -> Authentication.DeviceKey
        "password" -> Authentication.Password
        else -> return null
    }
    return Host(UUID.randomUUID().toString(), alias, address.removeSurrounding("[", "]"),
        if (data.containsKey("port")) data.getInt("port") else 22, user,
        data.getString("service", "default").lowercase(), auth,
        program = data.getString("program", "reconsole"), temporary = true)
}
