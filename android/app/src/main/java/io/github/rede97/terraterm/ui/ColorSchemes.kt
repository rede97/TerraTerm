// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.ui

import android.graphics.Typeface
import android.graphics.fonts.Font
import android.graphics.fonts.FontFamily as AndroidFontFamily
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.rede97.terraterm.LocalSettings
import io.github.rede97.terraterm.R

/** Limit the custom fallback chain to the terminal, not the application UI. */
@Composable
internal fun terminalTypeface(): Typeface {
    val resources = LocalContext.current.resources
    return remember(resources) {
        fun family(resource: Int) = AndroidFontFamily.Builder(Font.Builder(resources, resource).build()).build()
        Typeface.CustomFallbackBuilder(family(R.font.jetbrains_mono))
            .addCustomFallback(family(R.font.nerd_symbols_mono)).setSystemFallback("monospace").build()
    }
}

@Composable
internal fun terminalFont(): FontFamily {
    val typeface = terminalTypeface()
    return remember(typeface) { FontFamily(typeface) }
}

@Composable
private fun Swatches(scheme: TerminalPalette) {
    Canvas(Modifier.fillMaxWidth().height(9.dp)) {
        val gap = 1.dp.toPx()
        val width = (size.width + gap) / 16
        val radius = CornerRadius(1.5.dp.toPx())
        for (i in 0..15) {
            drawRoundRect(scheme.ansi(i), Offset(width * i, 0f), Size(width - gap, size.height), radius)
        }
    }
}

@Composable
internal fun ColorSchemes(settings: LocalSettings) {
    val font = terminalFont()
    val minWidth = 146.dp * LocalDensity.current.fontScale.coerceAtLeast(1f)
    LazyVerticalGrid(
        columns = GridCells.Adaptive(minWidth),
        modifier = Modifier.fillMaxSize().selectableGroup(),
        contentPadding = PagePadding,
        verticalArrangement = Arrangement.spacedBy(12.dp), horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        item(span = { GridItemSpan(maxLineSpan) }) {
            val follows = settings.colorScheme.isEmpty()
            Group {
                Row(Modifier.fillMaxWidth().heightIn(min = 48.dp)
                    .selectable(follows, role = Role.RadioButton) { settings.changeScheme("") }
                    .padding(horizontal = 16.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                        Text(stringResource(R.string.follow_appearance), style = MaterialTheme.typography.bodyMedium)
                        Text(stringResource(R.string.follow_scheme_help), style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    if (follows) Icon(Glyph.Check, null, Modifier.size(18.dp), MaterialTheme.colorScheme.primary)
                }
            }
        }
        items(TerminalPalette.builtins, key = { it.name }) { scheme ->
            val selected = settings.colorScheme == scheme.name
            Column(Modifier.clip(GroupShape).background(MaterialTheme.colorScheme.surface)
                .selectable(selected, role = Role.RadioButton) { settings.changeScheme(scheme.name) }) {
                Column(Modifier.fillMaxWidth().background(scheme.background).padding(12.dp),
                    verticalArrangement = Arrangement.spacedBy(9.dp)) {
                    Text(buildAnnotatedString {
                        append("$ ls ")
                        withStyle(SpanStyle(color = scheme.ansi(4))) { append("src/ ") }
                        withStyle(SpanStyle(color = scheme.ansi(2))) { append("run.sh ") }
                        withStyle(SpanStyle(color = scheme.ansi(1))) { append("err") }
                    }, fontFamily = font, fontSize = 10.sp, lineHeight = 14.sp,
                        color = scheme.foreground, maxLines = 1, softWrap = false)
                    Swatches(scheme)
                }
                Row(Modifier.fillMaxWidth().heightIn(min = 40.dp).padding(horizontal = 12.dp, vertical = 6.dp),
                    verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                    Text(scheme.name, Modifier.weight(1f), style = MaterialTheme.typography.bodySmall,
                        fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Medium,
                        color = if (selected) MaterialTheme.colorScheme.primary else Color.Unspecified,
                        maxLines = 2, overflow = TextOverflow.Ellipsis)
                    if (selected) Icon(Glyph.Check, null, Modifier.size(16.dp), MaterialTheme.colorScheme.primary)
                }
            }
        }
    }
}
