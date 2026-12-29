// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.error
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp
import io.github.rede97.terraterm.R

@Composable
internal fun Field(
    icon: ImageVector, label: Int, value: String, onChange: (String) -> Unit, error: Int? = null,
    keyboard: KeyboardType = KeyboardType.Ascii, last: Boolean = false, enabled: Boolean = true,
) {
    val colors = MaterialTheme.colorScheme
    val type = MaterialTheme.typography
    val title = stringResource(label)
    val message = error?.let { stringResource(it) }
    var focused by remember { mutableStateOf(false) }
    val stroke = when {
        message != null -> colors.error
        focused -> colors.primary
        else -> colors.outlineVariant
    }
    val width = when {
        focused || message != null -> 1.dp
        colors.surface.luminance() < 0.5f -> 0.75.dp
        else -> 0.5.dp
    }
    Column {
        BasicTextField(
            value = value, onValueChange = onChange,
            modifier = Modifier.fillMaxWidth().onFocusChanged { focused = it.isFocused }
                .background(colors.surfaceContainerLow, ControlShape).border(width, stroke, ControlShape)
                .semantics {
                    contentDescription = title
                    if (message != null) this.error(message)
                },
            textStyle = type.bodyMedium.copy(color = colors.onSurface),
            enabled = enabled, singleLine = true, cursorBrush = SolidColor(colors.primary),
            keyboardOptions = KeyboardOptions(keyboardType = keyboard, autoCorrectEnabled = false,
                imeAction = if (last) ImeAction.Done else ImeAction.Next),
            visualTransformation = if (keyboard == KeyboardType.Password) remember { PasswordVisualTransformation() }
                else VisualTransformation.None,
            decorationBox = { editor ->
                val clear = enabled && focused && value.isNotEmpty()
                val caption = focused || value.isNotEmpty()
                Row(Modifier.fillMaxWidth().heightIn(min = 52.dp).padding(start = 12.dp),
                    verticalAlignment = Alignment.CenterVertically) {
                    Icon(icon, null, Modifier.size(18.dp), colors.onSurfaceVariant)
                    Column(Modifier.weight(1f).padding(start = 10.dp, end = if (clear) 0.dp else 12.dp,
                        top = 6.dp, bottom = 6.dp)) {
                        if (caption) Text(title, Modifier.clearAndSetSemantics {},
                            style = type.labelSmall, color = colors.onSurfaceVariant)
                        Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.CenterStart) {
                            if (!caption) Text(title, Modifier.clearAndSetSemantics {},
                                style = type.bodyMedium, color = colors.onSurfaceVariant)
                            editor()
                        }
                    }
                    // The button disappears on blur; Tab and IME Next must go straight to the next field.
                    if (clear) IconButton(onClick = { onChange("") }, modifier = Modifier.focusProperties { canFocus = false }) {
                        Icon(Glyph.Close, stringResource(R.string.clear_field, title), Modifier.size(18.dp), colors.onSurfaceVariant)
                    }
                }
            },
        )
        if (message != null) Text(message, Modifier.padding(start = 12.dp, top = 4.dp, end = 12.dp),
            style = type.bodySmall, color = colors.error)
    }
}
