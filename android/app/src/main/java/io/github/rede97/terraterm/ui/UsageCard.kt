// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.rede97.reconsole.HostStatus
import io.github.rede97.terraterm.R
import java.text.NumberFormat
import java.util.Locale

private val units = arrayOf("B", "KiB", "MiB", "GiB", "TiB", "PiB", "EiB")

internal fun formatCapacity(bytes: Long, locale: Locale): String {
    var number = bytes.toDouble()
    var unit = 0
    while (number >= 1024 && unit < units.lastIndex) {
        number /= 1024
        unit++
    }
    return String.format(locale, if (unit == 0) "%.0f %s" else "%.1f %s", number, units[unit])
}

@Composable
internal fun CapacityCard(
    history: StatusHistory, title: String, device: String?,
    usedOf: (HostStatus) -> Long?, totalOf: (HostStatus) -> Long?,
) {
    val latest = history.latest ?: return
    val locale = LocalConfiguration.current.locales[0]
    val used = usedOf(latest)
    val capacity = totalOf(latest)?.takeIf { it > 0 }
    val absolute = capacity == null
    val detail = when {
        capacity == null -> null
        used == null -> stringResource(R.string.status_capacity, formatCapacity(capacity, locale))
        else -> "${formatCapacity(used, locale)} / ${formatCapacity(capacity, locale)}"
    }
    UsageCard(history, Glyph.Memory, title, device ?: detail, if (device != null) detail else null, absolute) {
        if (absolute) usedOf(it)?.toDouble() else usedPercent(usedOf(it), totalOf(it))
    }
}

@Composable
internal fun UsageCard(
    history: StatusHistory, icon: ImageVector, title: String, detail: String?, spec: String? = null,
    absolute: Boolean = false, value: (HostStatus) -> Double?,
) {
    val latest = history.latest ?: return
    val colors = MaterialTheme.colorScheme
    val type = MaterialTheme.typography
    val locale = LocalConfiguration.current.locales[0]
    val percent = remember(locale) { NumberFormat.getPercentInstance(locale).apply { maximumFractionDigits = 1 } }
    val current = value(latest)
    val number = when {
        current == null -> "—"
        absolute -> formatCapacity(current.toLong(), locale)
        else -> percent.format(current / 100)
    }
    Surface(Modifier.fillMaxWidth(), shape = GroupShape) {
        Column(Modifier.padding(horizontal = 16.dp, vertical = 12.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Icon(icon, null, Modifier.size(18.dp))
                Text(title, modifier = Modifier.weight(1f), style = type.titleMedium)
                Text(number, style = type.titleLarge.copy(fontFeatureSettings = "tnum"), color = colors.secondary)
            }
            if (!detail.isNullOrBlank()) Text(detail, style = type.bodySmall, color = colors.onSurfaceVariant,
                maxLines = 2, overflow = TextOverflow.Ellipsis)
            if (!spec.isNullOrBlank()) Text(spec, style = type.labelSmall, color = colors.onSurfaceVariant)
            if (current == null && (0 until history.size).none { value(history[it]) != null }) {
                Text(stringResource(if (history.size == 1) R.string.status_warming else R.string.status_no_sample),
                    style = type.bodySmall, color = colors.onSurfaceVariant)
            } else {
                val range = (latest.sampledAtMs - history[0].sampledAtMs).coerceIn(10_000L, 60_000L)
                val maximum = if (absolute) (0 until history.size).maxOf { value(history[it]) ?: 0.0 }.coerceAtLeast(1.0) else 100.0
                UsageCurve(history, range, maximum, value)
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                    Text(stringResource(R.string.status_window, (range + 500) / 1000),
                        style = type.labelSmall, color = colors.onSurfaceVariant)
                    val ceiling = if (absolute) formatCapacity(maximum.toLong(), locale) else percent.format(1)
                    Text("0 – $ceiling", style = type.labelSmall, color = colors.onSurfaceVariant)
                }
            }
        }
    }
}

@Composable
private fun UsageCurve(history: StatusHistory, range: Long, maximum: Double, value: (HostStatus) -> Double?) {
    val color = MaterialTheme.colorScheme.secondary
    val guide = MaterialTheme.colorScheme.outlineVariant
    val fade = remember(color) { Brush.verticalGradient(listOf(color.copy(alpha = 0.32f), color.copy(alpha = 0.015f))) }
    val path = remember { Path() }
    Canvas(Modifier.fillMaxWidth().height(62.dp)) {
        val end = history.latest?.sampledAtMs ?: return@Canvas
        val inset = 3.dp.toPx()
        val height = size.height - inset * 2
        val width = size.width - inset * 2
        for (level in 0..2) {
            val y = inset + height * level / 2
            drawLine(guide, Offset(0f, y), Offset(size.width, y), strokeWidth = 0.5.dp.toPx())
        }
        val stroke = Stroke(1.75.dp.toPx(), cap = StrokeCap.Round, join = StrokeJoin.Round)
        var count = 0
        var start = 0f
        var last = Offset.Zero
        var previous = 0L
        fun finishRun() {
            if (count == 0) return
            if (count > 1) {
                drawPath(path, color, style = stroke)
                path.lineTo(last.x, size.height - inset)
                path.lineTo(start, size.height - inset)
                path.close()
                drawPath(path, fade)
            }
            drawCircle(color, 2.5.dp.toPx(), last)
            count = 0
        }
        for (i in 0 until history.size) {
            val sample = history[i]
            val amount = value(sample)
            // Do not turn a missing sample or a stalled channel into a zero or a fictitious slope.
            if (amount == null || sample.sampledAtMs - previous > 2500) finishRun()
            if (amount == null) continue
            val x = inset + width * (1f - (end - sample.sampledAtMs).toFloat() / range)
            val y = inset + height * (1f - (amount / maximum).toFloat().coerceIn(0f, 1f))
            if (count == 0) {
                start = x
                path.reset()
                path.moveTo(x, y)
            } else path.lineTo(x, y)
            last = Offset(x, y)
            previous = sample.sampledAtMs
            count++
        }
        finishRun()
    }
}
