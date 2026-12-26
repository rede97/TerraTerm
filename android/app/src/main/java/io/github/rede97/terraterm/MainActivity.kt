// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm

import android.os.Bundle
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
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
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        val settings = LocalSettings(applicationContext)
        setContent { TerraTheme(settings.appearance) { Workspace(settings) } }
    }
}

@Composable
private fun Workspace(settings: LocalSettings) {
    var tab by rememberSaveable { mutableStateOf(Tab.Dashboard) }
    var section by rememberSaveable { mutableStateOf<Section?>(null) }
    var editor by rememberSaveable { mutableStateOf<String?>(null) }
    val tabs = rememberSaveableStateHolder()
    val topLevel = section == null && editor == null
    val editHost: (Host?) -> Unit = { editor = it?.id.orEmpty() }
    val back: () -> Unit = {
        when {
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
                    editor != null -> EditHost(settings, settings.hosts.find { it.id == editor }, back)
                    current != null -> SettingsPage(current, settings, { section = it }, editHost, back)
                    else -> tabs.SaveableStateProvider(tab.name) {
                        when (tab) {
                            Tab.Dashboard -> Dashboard(settings.hosts, editHost)
                            Tab.Terminal -> Terminal { tab = Tab.Dashboard }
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
