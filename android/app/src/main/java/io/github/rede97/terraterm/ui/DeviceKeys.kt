// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.ui

import android.content.ClipData
import android.content.ClipboardManager
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import io.github.rede97.terraterm.R
import io.github.rede97.terraterm.remote.LoginKeys
import io.github.rede97.terraterm.remote.RemoteError
import io.github.rede97.terraterm.remote.SshPublicKey
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext

private sealed interface DeviceKeyState {
    object Reading : DeviceKeyState
    object Missing : DeviceKeyState
    object Generating : DeviceKeyState
    object Failed : DeviceKeyState
    class Ready(val key: SshPublicKey) : DeviceKeyState
}

@Composable
internal fun DeviceKeyPanel() {
    var state by remember { mutableStateOf<DeviceKeyState>(DeviceKeyState.Reading) }
    Group {
        when (val current = state) {
            DeviceKeyState.Reading, DeviceKeyState.Generating -> {
                LinearProgressIndicator(Modifier.fillMaxWidth().padding(16.dp), color = Blue)
                LaunchedEffect(current) {
                    state = try {
                        val key = withContext(Dispatchers.IO) {
                            LoginKeys.devicePublicKey(create = current == DeviceKeyState.Generating)
                        }
                        if (key == null) DeviceKeyState.Missing else DeviceKeyState.Ready(key)
                    } catch (_: RemoteError) {
                        DeviceKeyState.Failed
                    }
                }
            }
            DeviceKeyState.Missing -> {
                Item(Glyph.Phone, stringResource(R.string.device_keys_missing))
                KeyAction(R.string.device_keys_generate) { state = DeviceKeyState.Generating }
            }
            DeviceKeyState.Failed -> {
                Text(stringResource(R.string.device_keys_error), Modifier.padding(16.dp),
                    style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.error)
                KeyAction(R.string.device_keys_retry) { state = DeviceKeyState.Reading }
            }
            is DeviceKeyState.Ready -> {
                Fingerprint(stringResource(R.string.device_keys_fingerprint), current.key.fingerprint)
                CopyPublicKey(current.key.line)
            }
        }
    }
    Hint(stringResource(R.string.device_keys_help))
}

@Composable
private fun KeyAction(label: Int, onClick: () -> Unit) {
    TextButton(onClick = onClick, modifier = Modifier.fillMaxWidth()) {
        Text(stringResource(label), color = Blue)
    }
}

@Composable
private fun CopyPublicKey(line: String) {
    val context = LocalContext.current
    val label = stringResource(R.string.device_keys_title)
    var feedback by remember { mutableStateOf<Int?>(null) }
    KeyAction(feedback ?: R.string.device_keys_copy) {
        val clipboard = context.getSystemService(ClipboardManager::class.java)
        feedback = try {
            if (clipboard == null) R.string.device_keys_copy_error else {
                clipboard.setPrimaryClip(ClipData.newPlainText(label, line))
                R.string.device_keys_copied
            }
        } catch (_: SecurityException) {
            R.string.device_keys_copy_error
        }
    }
    if (feedback != null) LaunchedEffect(feedback) {
        delay(2_000)
        feedback = null
    }
}
