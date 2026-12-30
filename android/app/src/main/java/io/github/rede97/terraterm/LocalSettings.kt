// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm

import android.content.Context
import android.os.Build
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.content.edit
import io.github.rede97.reconsole.HostPlatform
import io.github.rede97.reconsole.validIdentifier
import org.json.JSONArray
import org.json.JSONObject
import java.util.UUID

internal enum class Appearance { System, Light, Dark }

internal class LocalSettings(context: Context) {
    private val prefs = context.getSharedPreferences("client", Context.MODE_PRIVATE)
    val defaultName: String = prefs.getString("defaultName", null)
        ?: defaultDeviceName(Build.MODEL, UUID.randomUUID().toString().take(6)).also { name ->
            prefs.edit { putString("defaultName", name) }
        }
    var deviceName by mutableStateOf(prefs.getString("deviceName", null) ?: defaultName)
        private set
    var appearance by mutableStateOf(Appearance.valueOf(prefs.getString("theme", null) ?: Appearance.System.name))
        private set
    var fontSize by mutableIntStateOf(prefs.getInt("fontSize", 14))
        private set
    var colorScheme by mutableStateOf(prefs.getString("colorScheme", null) ?: "Cursor Dark")
        private set
    var extraKeys by mutableStateOf(prefs.getBoolean("extraKeys", true))
        private set
    var keyPanelHeight by mutableIntStateOf(prefs.getInt("keyPanelHeight", 88))
        private set
    var mouseReporting by mutableStateOf(prefs.getBoolean("mouseReporting", true))
        private set
    var fallbackRows by mutableIntStateOf(prefs.getInt("fallbackRows", 10_000))
        private set
    var hosts by mutableStateOf(loadHosts())
        private set

    fun rename(name: String) {
        require(validIdentifier(name))
        deviceName = name
        prefs.edit { putString("deviceName", name) }
    }

    fun changeAppearance(value: Appearance) {
        appearance = value
        prefs.edit { putString("theme", value.name) }
    }

    fun changeScheme(name: String) {
        if (colorScheme == name) return
        colorScheme = name
        prefs.edit { putString("colorScheme", name) }
    }

    fun changeFontSize(value: Int) {
        fontSize = value
        prefs.edit { putInt("fontSize", value) }
    }

    fun showExtraKeys(value: Boolean) {
        extraKeys = value
        prefs.edit { putBoolean("extraKeys", value) }
    }

    fun changeKeyPanelHeight(value: Int) {
        if (keyPanelHeight == value) return
        keyPanelHeight = value
        prefs.edit { putInt("keyPanelHeight", value) }
    }

    fun changeMouseReporting(value: Boolean) {
        mouseReporting = value
        prefs.edit { putBoolean("mouseReporting", value) }
    }

    fun changeFallbackRows(value: Int) {
        fallbackRows = value
        prefs.edit { putInt("fallbackRows", value) }
    }

    private fun loadHosts(): List<Host> {
        val array = JSONArray(prefs.getString("hosts", "[]"))
        return List(array.length()) { index ->
            with(array.getJSONObject(index)) {
                Host(getString("id"), getString("alias"), getString("address"), getInt("port"),
                    getString("user"), getString("service"),
                    Authentication.restore(optString("authMethod").ifEmpty { null },
                        optString("authentication", Authentication.Password.name), optBoolean("keyInstalled")),
                    optString("pin").ifEmpty { null }, optString("program", "reconsole"),
                    optString("keyFingerprint").ifEmpty { null }, optBoolean("keyInstalled"),
                    HostPlatform.parse(optString("platform")), compression = restoreCompression(optString("compression")))
            }
        }
    }

    fun save(host: Host) {
        require(host.problem(hosts) == null)
        val index = hosts.indexOfFirst { it.id == host.id }
        val updated = when {
            index >= 0 -> hosts.toMutableList().apply { set(index, host) }
            host.temporary -> listOf(host) + hosts
            else -> hosts + host
        }
        store(updated, host)
    }

    fun remove(host: Host) = store(hosts - host, host)

    private fun store(updated: List<Host>, changed: Host) {
        hosts = updated
        if (changed.temporary) return
        val array = JSONArray()
        for (host in updated) {
            if (host.temporary) continue
            array.put(JSONObject().put("id", host.id).put("alias", host.alias)
                .put("address", host.address).put("port", host.port)
                .put("user", host.user).put("service", host.service).put("program", host.program)
                .put("authMethod", host.authentication.name).put("pin", host.pin)
                .put("keyFingerprint", host.keyFingerprint).put("keyInstalled", host.keyInstalled)
                .put("platform", host.platform?.name).put("compression", host.compression.name))
        }
        prefs.edit { putString("hosts", array.toString()) }
    }
}
