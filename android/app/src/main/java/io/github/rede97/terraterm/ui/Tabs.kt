// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.ui

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.spring
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.rede97.terraterm.R

internal enum class Tab(val title: Int, val icon: ImageVector) {
    Dashboard(R.string.dashboard, Glyph.Dashboard),
    Terminal(R.string.terminal, Glyph.Terminal),
    Settings(R.string.settings, Glyph.Settings),
}

@Composable
internal fun TabBar(tab: Tab, select: (Tab) -> Unit) {
    val scale = LocalDensity.current.fontScale.coerceAtLeast(1f)
    val colors = MaterialTheme.colorScheme
    BoxWithConstraints(
        Modifier.padding(vertical = 12.dp, horizontal = 8.dp)
            .width(68.dp * scale * Tab.entries.size + 8.dp).height(48.dp)
            .shadow(10.dp, CircleShape).background(colors.surface)
            .border(0.5.dp, colors.outlineVariant, CircleShape).padding(horizontal = 4.dp).selectableGroup(),
    ) {
        val cell = maxWidth / Tab.entries.size
        val x by animateDpAsState(cell * tab.ordinal, spring(dampingRatio = 0.84f, stiffness = 480f), label = "tab")
        Box(Modifier.offset { IntOffset(x.roundToPx(), 0) }.width(cell).fillMaxHeight().padding(vertical = 4.dp)
            .background(colors.surfaceVariant, CircleShape))
        // Expand the capsule first; constrain the label only when the screen cannot get wider.
        val labelSize = with(LocalDensity.current) { ((cell - 6.dp) / 5.5f).toSp().value.coerceAtMost(10f).sp }
        Row(Modifier.fillMaxSize()) {
            Tab.entries.forEach { item ->
                val active = tab == item
                val ink = if (active) colors.onSurface else colors.onSurfaceVariant
                Column(
                    Modifier.weight(1f).fillMaxHeight().clip(CircleShape)
                        .selectable(active, role = Role.Tab) { select(item) },
                    horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center,
                ) {
                    Icon(item.icon, null, Modifier.size(18.dp), ink)
                    Text(stringResource(item.title), color = ink,
                        style = MaterialTheme.typography.labelSmall.copy(fontSize = labelSize, lineHeight = labelSize * 1.2f),
                        fontWeight = if (active) FontWeight.SemiBold else FontWeight.Normal, maxLines = 1)
                }
            }
        }
    }
}

private val SegmentThumb = RoundedCornerShape(8.dp)

/** Jiumi's date selector proportions, with a full-height touch target around the compact track. */
@Composable
internal fun SlidingBar(
    labels: List<String>, selected: Int, select: (Int) -> Unit, modifier: Modifier = Modifier,
    icon: ((Int) -> ImageVector)? = null,
) {
    val colors = MaterialTheme.colorScheme
    val dark = colors.surface.luminance() < 0.5f
    val thumbHeight = with(LocalDensity.current) { maxOf(28.dp, 16.sp.toDp() + 6.dp) }
    val trackHeight = thumbHeight + 6.dp
    BoxWithConstraints(
        modifier.fillMaxWidth().height(maxOf(48.dp, trackHeight)).selectableGroup(),
        contentAlignment = Alignment.Center,
    ) {
        val cell = (maxWidth - 6.dp) / labels.size
        Box(Modifier.fillMaxWidth().height(trackHeight)
            .background(colors.onSurface.copy(alpha = 0.075f), ControlShape).padding(3.dp)) {
            val offset by animateDpAsState(cell * selected,
                spring(dampingRatio = 0.82f, stiffness = 520f), label = "segment")
            Box(Modifier.offset { IntOffset(offset.roundToPx(), 0) }.width(cell).height(thumbHeight)
                .shadow(if (dark) 0.dp else 3.dp, SegmentThumb,
                    ambientColor = Color.Black.copy(alpha = 0.10f), spotColor = Color.Black.copy(alpha = 0.14f))
                .background(colors.surfaceContainerHigh, SegmentThumb))
        }
        Row(Modifier.fillMaxSize().padding(horizontal = 3.dp)) {
            labels.forEachIndexed { index, label ->
                val active = index == selected
                val ink by animateColorAsState(if (active) colors.onSurface else colors.onSurfaceVariant,
                    label = "segmentLabel")
                Row(Modifier.weight(1f).fillMaxHeight().selectable(
                    selected = active, role = Role.Tab, interactionSource = null, indication = null,
                    onClick = { select(index) },
                ).padding(horizontal = 6.dp), verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp, Alignment.CenterHorizontally)) {
                    if (icon != null) Icon(icon(index), null, Modifier.size(16.dp), ink)
                    Text(label, style = MaterialTheme.typography.bodySmall, color = ink,
                        fontWeight = if (active) FontWeight.SemiBold else FontWeight.Medium,
                        maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
        }
    }
}
