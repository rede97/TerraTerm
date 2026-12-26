// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.ui

import android.Manifest
import android.content.pm.PackageManager
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.LifecycleResumeEffect
import com.google.zxing.BarcodeFormat
import com.journeyapps.barcodescanner.CameraPreview
import com.journeyapps.barcodescanner.DecoratedBarcodeView
import com.journeyapps.barcodescanner.DefaultDecoderFactory
import io.github.rede97.terraterm.R

@Composable
internal fun ScanInvitation(onScanned: (String) -> Unit) {
    val context = LocalContext.current
    var scanning by remember { mutableStateOf(false) }
    var unavailable by remember { mutableStateOf(false) }
    val permission = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        scanning = granted
        unavailable = !granted
    }
    val callback by rememberUpdatedState(onScanned)
    if (scanning) {
        val scanner = remember(context) {
            DecoratedBarcodeView(context).apply {
                setStatusText("")
                decoderFactory = DefaultDecoderFactory(listOf(BarcodeFormat.QR_CODE))
                barcodeView.addStateListener(object : CameraPreview.StateListener {
                    override fun cameraError(error: Exception) { scanning = false; unavailable = true }
                    override fun previewSized() = Unit
                    override fun previewStarted() = Unit
                    override fun previewStopped() = Unit
                    override fun cameraClosed() = Unit
                })
            }
        }
        AndroidView(factory = { scanner }, modifier = Modifier.fillMaxWidth().height(240.dp).clip(GroupShape))
        LifecycleResumeEffect(scanner) {
            scanner.decodeSingle { result ->
                scanning = false
                callback(result.text)
            }
            scanner.resume()
            onPauseOrDispose { scanner.pause() }
        }
    } else {
        PrimaryAction(stringResource(R.string.scan)) {
            if (ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) {
                scanning = true
            } else permission.launch(Manifest.permission.CAMERA)
        }
        if (unavailable) Hint(stringResource(R.string.camera_denied))
    }
}
