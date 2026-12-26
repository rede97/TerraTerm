// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm

import android.content.Context
import android.os.Build
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.content.edit
import org.json.JSONArray
import org.json.JSONObject
import java.util.UUID

internal enum class Appearance { System, Light, Dark }
internal enum class PairMethod(val label: Int) { Digits(R.string.code), Key(R.string.pair_key), Scan(R.string.qr) }

internal class LocalSettings(context: Context) {
    private val prefs = context.getSharedPreferences("client", Context.MODE_PRIVATE)
    val defaultName: String = prefs.getString("defaultName", null)
        ?: defaultDeviceName(Build.MODEL, UUID.randomUUID().toString().take(6)).also { name ->
            prefs.edit { putString("defaultName", name) }
        }
    var deviceName by mutableStateOf(prefs.getString("deviceName", null) ?: defaultName)
        private set
    var pairMethod by mutableStateOf(PairMethod.valueOf(prefs.getString("pairMethod", null) ?: PairMethod.Digits.name))
        private set
    var appearance by mutableStateOf(Appearance.valueOf(prefs.getString("theme", null) ?: Appearance.System.name))
        private set
    var fontSize by mutableIntStateOf(prefs.getInt("fontSize", 14))
        private set
    var extraKeys by mutableStateOf(prefs.getBoolean("extraKeys", true))
        private set
    var hosts by mutableStateOf(loadHosts())
        private set

    fun rename(name: String) {
        require(validDeviceName(name))
        deviceName = name
        prefs.edit { putString("deviceName", name) }
    }

    fun preferPairing(method: PairMethod) {
        pairMethod = method
        prefs.edit { putString("pairMethod", method.name) }
    }

    fun changeAppearance(value: Appearance) {
        appearance = value
        prefs.edit { putString("theme", value.name) }
    }

    fun changeFontSize(value: Int) {
        fontSize = value
        prefs.edit { putInt("fontSize", value) }
    }

    fun showExtraKeys(value: Boolean) {
        extraKeys = value
        prefs.edit { putBoolean("extraKeys", value) }
    }

    private fun loadHosts(): List<Host> {
        val array = JSONArray(prefs.getString("hosts", "[]"))
        return List(array.length()) { index ->
            with(array.getJSONObject(index)) {
                val device = optJSONObject("device")?.let {
                    Device(it.getString("name"), it.getString("fingerprint"), it.getString("sealedSeed"),
                        it.getBoolean("approved"), it.getBoolean("submitted"))
                }
                Host(getString("id"), getString("alias"), getString("address"), getInt("port"),
                    getString("user"), getString("service"),
                    Authentication.valueOf(optString("authentication", Authentication.Password.name)),
                    optString("pin").ifEmpty { null }, device)
            }
        }
    }

    fun save(host: Host) {
        require(host.problem(hosts) == null)
        val index = hosts.indexOfFirst { it.id == host.id }
        store(if (index < 0) hosts + host else hosts.toMutableList().apply { set(index, host) })
    }

    fun remove(host: Host) = store(hosts - host)

    private fun store(updated: List<Host>) {
        val array = JSONArray()
        for (host in updated) {
            val device = host.device?.let {
                JSONObject().put("name", it.name).put("fingerprint", it.fingerprint)
                    .put("sealedSeed", it.sealedSeed).put("approved", it.approved).put("submitted", it.submitted)
            }
            array.put(JSONObject().put("id", host.id).put("alias", host.alias)
                .put("address", host.address).put("port", host.port)
                .put("user", host.user).put("service", host.service)
                .put("authentication", host.authentication.name).put("pin", host.pin).put("device", device))
        }
        prefs.edit { putString("hosts", array.toString()) }
        hosts = updated
    }
}
