// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.rede97.terraterm.R
import io.github.rede97.terraterm.limitedFor
import io.github.rede97.terraterm.remote.Connection
import io.github.rede97.terraterm.remote.Stage

@Composable
internal fun ServiceLine(service: String, client: Connection?) {
    val colors = MaterialTheme.colorScheme
    val (label, color) = when {
        client?.stage?.connecting == true -> R.string.remote_pending to colors.secondary
        client?.stage != Stage.Online -> R.string.remote_offline to colors.error
        client.server?.limitedFor(client.host) == true || client.labelFailure != null -> R.string.remote_limit to colors.caution
        else -> R.string.remote_online to colors.tertiary
    }
    // Reserve seven monospace letters or four CJK characters regardless of status.
    val width = with(LocalDensity.current) { RemoteTextStyle.fontSize.toDp() * 4.5f }
    Row(Modifier.padding(vertical = 2.dp), verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        Box(Modifier.size(6.dp).background(color, CircleShape))
        Text(stringResource(label), Modifier.width(width).alignByBaseline(),
            color = color, style = RemoteTextStyle, maxLines = 1, overflow = TextOverflow.Ellipsis)
        Icon(Glyph.Layers, null, Modifier.size(14.dp), colors.onSurfaceVariant)
        Text(service, Modifier.alignByBaseline(),
            color = colors.onSurfaceVariant, style = RemoteTextStyle, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}
