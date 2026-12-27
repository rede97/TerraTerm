// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm

import android.os.Bundle
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import androidx.appcompat.app.AppCompatActivity
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import io.github.rede97.terraterm.remote.Connections
import io.github.rede97.terraterm.remote.Stage
import io.github.rede97.terraterm.ui.ConnectionPage
import io.github.rede97.terraterm.ui.Dashboard
import io.github.rede97.terraterm.ui.EditHost
import io.github.rede97.terraterm.ui.Section
import io.github.rede97.terraterm.ui.Settings
import io.github.rede97.terraterm.ui.SettingsPage
import io.github.rede97.terraterm.ui.Tab
import io.github.rede97.terraterm.ui.TabBar
import io.github.rede97.terraterm.ui.Terminal
import io.github.rede97.terraterm.ui.TerraTheme

class MainActivity : AppCompatActivity() {
    private val connections by viewModels<Connections>()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        setContent { TerraTheme(connections.settings.appearance) { Workspace(connections) } }
    }

    override fun onStop() {
        if (!isChangingConfigurations) connections.background()
        super.onStop()
    }
}

@Composable
private fun Workspace(connections: Connections) {
    val settings = connections.settings
    var connecting by rememberSaveable { mutableStateOf<String?>(null) }
    val client = connecting?.let { connections[it] }
    var tab by rememberSaveable { mutableStateOf(Tab.Dashboard) }
    var section by rememberSaveable { mutableStateOf<Section?>(null) }
    var editor by rememberSaveable { mutableStateOf<String?>(null) }
    val tabs = rememberSaveableStateHolder()
    val topLevel = section == null && editor == null && client == null
    val editHost: (Host?) -> Unit = {
        if (it != null) connections.disconnect(it.id)
        editor = it?.id.orEmpty()
    }
    val back: () -> Unit = {
        when {
            client != null -> {
                if (client.stage != Stage.Online) connections.disconnect(client.host.id)
                connecting = null
            }
            editor != null -> editor = null
            section != null -> section = section?.parent
            else -> tab = Tab.Dashboard
        }
    }
    BackHandler(!topLevel || tab != Tab.Dashboard, back)
    Surface(color = MaterialTheme.colorScheme.background) {
        Column(Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.safeDrawing),
            horizontalAlignment = Alignment.CenterHorizontally) {
            Box(Modifier.weight(1f).fillMaxSize()) {
                val current = section
                when {
                    client != null -> ConnectionPage(client, back)
                    editor != null -> EditHost(settings, settings.hosts.find { it.id == editor }, back)
                    current != null -> SettingsPage(current, settings, { section = it }, editHost, back)
                    else -> tabs.SaveableStateProvider(tab.name) {
                        when (tab) {
                            Tab.Dashboard -> Dashboard(settings.hosts, editHost, connections, { tab = Tab.Terminal }) {
                                connections.open(it)
                                connecting = it.id
                            }
                            Tab.Terminal -> Terminal(connections) { tab = Tab.Dashboard }
                            Tab.Settings -> Settings(settings) { section = it }
                        }
                    }
                }
            }
            if (topLevel && WindowInsets.ime.getBottom(LocalDensity.current) == 0) {
                TabBar(tab) { tab = it }
            }
        }
    }
}
