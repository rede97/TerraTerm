// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.ui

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
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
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
    val size = Modifier.padding(vertical = 12.dp, horizontal = 8.dp)
        .width(68.dp * scale * Tab.entries.size + 8.dp)
        .shadow(10.dp, CircleShape, clip = false)
    SlidingBar(Tab.entries.map { stringResource(it.title) }, tab.ordinal, { select(Tab.entries[it]) }, size,
        icons = Tab.entries.map { it.icon })
}

@Composable
internal fun SlidingBar(
    labels: List<String>, selected: Int, select: (Int) -> Unit,
    modifier: Modifier = Modifier, icons: List<ImageVector>? = null,
) {
    val colors = MaterialTheme.colorScheme
    val capsule = icons != null
    val shape = if (capsule) CircleShape else ControlShape
    val inset = if (capsule) 4.dp else 3.dp
    val background = if (capsule) colors.surface else colors.outlineVariant
    BoxWithConstraints(
        modifier.fillMaxWidth().height(48.dp).clip(shape).background(background)
            .border(0.5.dp, colors.outlineVariant, shape).padding(horizontal = inset).selectableGroup(),
    ) {
        val cell = maxWidth / labels.size
        val x by animateDpAsState(cell * selected, spring(dampingRatio = 0.84f, stiffness = 480f), label = "selection")
        Box(Modifier.offset { IntOffset(x.roundToPx(), 0) }.width(cell).fillMaxHeight().padding(vertical = inset)
            .background(if (capsule) colors.surfaceVariant else colors.surfaceContainerHigh, shape))
        // Expand the capsule first; constrain the label only when the screen cannot get wider.
        val labelSize = with(LocalDensity.current) { ((cell - 6.dp) / 5.5f).toSp().value.coerceAtMost(10f).sp }
        Row(Modifier.fillMaxSize()) {
            labels.forEachIndexed { index, label ->
                val active = selected == index
                val ink = if (active) colors.onSurface else colors.onSurfaceVariant
                Column(
                    Modifier.weight(1f).fillMaxHeight().clip(shape)
                        .selectable(active, role = Role.Tab) { select(index) },
                    horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center,
                ) {
                    if (icons != null) Icon(icons[index], null, Modifier.size(18.dp), ink)
                    Text(label, color = ink,
                        style = if (capsule) MaterialTheme.typography.labelSmall.copy(
                            fontSize = labelSize, lineHeight = labelSize * 1.2f,
                        ) else MaterialTheme.typography.bodySmall,
                        fontWeight = if (active) FontWeight.SemiBold else FontWeight.Normal, maxLines = 1)
                }
            }
        }
    }
}
