// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.ui

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CornerSize
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.LongState
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.rede97.reconsole.RemoteSession
import io.github.rede97.terraterm.R
import io.github.rede97.terraterm.remote.Connection
import io.github.rede97.terraterm.remote.SessionSeat
import io.github.rede97.terraterm.remote.SessionSelection
import io.github.rede97.terraterm.remote.sessionSeat
import kotlinx.coroutines.delay
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.util.Locale

private val FirstRow = GroupShape.copy(bottomStart = CornerSize(0.dp), bottomEnd = CornerSize(0.dp))
private val LastRow = GroupShape.copy(topStart = CornerSize(0.dp), topEnd = CornerSize(0.dp))
private val TimeStyle = RemoteTextStyle.copy(fontSize = 11.sp, lineHeight = 20.sp)
private val DurationStyle = RemoteTextStyle.copy(fontSize = 11.sp)
private val ClockFormat = DateTimeFormatter.ofPattern("HH:mm:ss", Locale.ROOT)
private val DateFormat = DateTimeFormatter.ofPattern("MM/dd HH:mm", Locale.ROOT)
private const val DAY_SECONDS = 86_400L

internal fun liveTimeline(sessions: List<RemoteSession>): List<RemoteSession> =
    sessions.filterTo(ArrayList()) { it.target != null }.apply { sortByDescending { it.startedAtMs } }

// One local clock for the visible list. Only the time cells read it, never the SSH subscription.
@Composable
internal fun rememberSessionClock(running: Boolean): LongState {
    val clock = remember { mutableLongStateOf(System.currentTimeMillis()) }
    if (running) LaunchedEffect(clock) {
        while (true) {
            val now = System.currentTimeMillis()
            clock.longValue = now
            delay(1000 - now % 1000)
        }
    }
    return clock
}

// Keep one rail for the whole list. Reserve the wider MM/dd HH:mm only when a row needs it.
@Composable
internal fun timelineTimeWidth(rows: List<RemoteSession>, clock: LongState): Dp {
    val oldest = remember(rows) { rows.lastOrNull { it.startedAtMs != null }?.startedAtMs }
    val withDate by remember(oldest, clock) {
        derivedStateOf { oldest != null && clock.longValue - oldest >= DAY_SECONDS * 1000 }
    }
    return with(LocalDensity.current) {
        // Scale with the actual 11sp text, including Android's non-linear font scaling.
        maxOf(56.dp, TimeStyle.fontSize.toDp() * if (withDate) 6.8f else 5.6f)
    }
}

// Match the precision displayed, so a long-running session does not recompose every second.
internal fun displayedAgeSeconds(start: Long, now: Long): Long {
    val age = (now - start).coerceAtLeast(0) / 1000
    return when {
        age >= DAY_SECONDS -> age - age % 3600
        age >= 3600 -> age - age % 60
        else -> age
    }
}

@Composable
private fun SessionTimes(start: Long?, clock: LongState) {
    val muted = MaterialTheme.colorScheme.onSurfaceVariant
    val age by remember(start, clock) { derivedStateOf { start?.let { displayedAgeSeconds(it, clock.longValue) } } }
    val seconds = age
    val withDate = seconds != null && seconds >= DAY_SECONDS
    val stamp = remember(start, withDate) {
        if (start == null) "—" else {
            val format = if (withDate) DateFormat else ClockFormat
            format.format(Instant.ofEpochMilli(start).atZone(ZoneId.systemDefault()))
        }
    }
    Text(stamp, style = TimeStyle, maxLines = 1)
    Text(uptimeText(seconds), style = DurationStyle, color = muted, maxLines = 1, overflow = TextOverflow.Ellipsis)
}

@Composable
internal fun uptimeText(seconds: Long?): String = when {
    seconds == null -> "—"
    seconds >= DAY_SECONDS -> stringResource(R.string.session_days_hours, seconds / DAY_SECONDS, seconds / 3600 % 24)
    seconds >= 3600 -> stringResource(R.string.session_hours_minutes, seconds / 3600, seconds / 60 % 60)
    seconds >= 60 -> stringResource(R.string.session_minutes_seconds, seconds / 60, seconds % 60)
    else -> stringResource(R.string.session_seconds, seconds)
}

internal val SessionSeat.label: Int get() = when (this) {
    SessionSeat.Local -> R.string.control_here
    SessionSeat.Opening -> R.string.connecting
    SessionSeat.Occupied -> R.string.occupied
    SessionSeat.Available -> R.string.available
}

@Composable
internal fun SessionSeat.color(): Color = when (this) {
    SessionSeat.Local -> MaterialTheme.colorScheme.secondary
    SessionSeat.Opening -> MaterialTheme.colorScheme.onSurfaceVariant
    SessionSeat.Occupied -> MaterialTheme.colorScheme.caution
    SessionSeat.Available -> MaterialTheme.colorScheme.tertiary
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
internal fun SessionTimelineRow(
    client: Connection, row: RemoteSession, clock: LongState, timeWidth: Dp,
    first: Boolean, last: Boolean, inspect: (SessionSelection) -> Unit, showTerminal: () -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    val local = row.target?.let { client.terminals.find(client.host.id, it) }
    val seat = sessionSeat(row, local)
    val dot = seat.color()
    var menu by remember(row.target, row.startedAtMs, seat) { mutableStateOf(false) }
    fun details() = inspect(SessionSelection(row))
    fun open() {
        if (seat == SessionSeat.Occupied) details()
        else if (client.attach(row)) showTerminal()
    }
    val remote = client.label(row)
    val label = local?.label(remote) ?: remote
    val name = when (label.named) {
        true -> row.name
        false -> stringResource(R.string.session_unnamed)
        null -> "—"
    }
    val shape = when {
        first && last -> GroupShape
        first -> FirstRow
        last -> LastRow
        else -> RectangleShape
    }
    val top = if (first) 14.dp else 10.dp
    val bottom = if (last) 14.dp else 10.dp
    val gutter = 20.dp
    val line = colors.outlineVariant
    Row(Modifier.fillMaxWidth().clip(shape).background(colors.surface)
        .combinedClickable(role = Role.Button,
            onClickLabel = stringResource(if (seat == SessionSeat.Occupied) R.string.session_details else R.string.session_open),
            onLongClickLabel = stringResource(R.string.session_actions), onLongClick = { menu = true }, onClick = ::open)
        .padding(start = 10.dp)
        .drawBehind {
            val offset = (timeWidth + gutter / 2).toPx()
            val x = if (layoutDirection == LayoutDirection.Ltr) offset else size.width - offset
            val y = top.toPx() + TimeStyle.lineHeight.toPx() / 2
            if (!first || !last) drawLine(line, Offset(x, if (first) y else 0f),
                Offset(x, if (last) y else size.height), strokeWidth = 1.dp.toPx())
            drawCircle(dot, radius = 4.dp.toPx(), center = Offset(x, y))
        }.padding(top = top, bottom = bottom), verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.width(timeWidth), horizontalAlignment = Alignment.End,
            verticalArrangement = Arrangement.spacedBy(3.dp)) {
            SessionTimes(row.startedAtMs, clock)
            Text(stringResource(seat.label), style = MaterialTheme.typography.labelSmall, lineHeight = 16.sp,
                color = dot, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        Spacer(Modifier.width(gutter))
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(3.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                Icon(Glyph.Terminal, null, Modifier.size(16.dp))
                Text(sessionLabelText(label.heading ?: stringResource(R.string.terminal)),
                    style = MaterialTheme.typography.bodyMedium, fontWeight = FontWeight.SemiBold,
                    maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            SessionDirectory(label)
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                Icon(Glyph.Tag, null, Modifier.size(13.dp), colors.onSurfaceVariant)
                val profile = label.subtitleProfile?.takeUnless { it == name }
                Text(sessionLabelText(if (profile == null) name else "$name · $profile"), color = colors.onSurfaceVariant,
                    style = MaterialTheme.typography.bodySmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
        Box {
            IconButton(onClick = ::details, modifier = Modifier.size(40.dp)) {
                Icon(Glyph.Info, stringResource(R.string.session_details_for, label.heading ?: name),
                    Modifier.size(19.dp), colors.onSurfaceVariant)
            }
            DropdownMenu(expanded = menu, onDismissRequest = { menu = false },
                shape = GroupShape, containerColor = colors.surfaceContainerLow) {
                DropdownMenuItem(text = { Text(stringResource(R.string.session_open)) },
                    leadingIcon = { Icon(Glyph.Terminal, null, Modifier.size(18.dp)) },
                    enabled = seat != SessionSeat.Occupied, onClick = { menu = false; open() })
                DropdownMenuItem(text = { Text(stringResource(R.string.session_details)) },
                    leadingIcon = { Icon(Glyph.Info, null, Modifier.size(18.dp)) },
                    onClick = { menu = false; details() })
                DropdownMenuItem(text = { Text(stringResource(R.string.session_detach)) },
                    leadingIcon = { Icon(Glyph.Detach, null, Modifier.size(18.dp)) },
                    enabled = seat == SessionSeat.Local, onClick = { menu = false; client.detachHere(row) })
                DropdownMenuItem(text = { Text(stringResource(R.string.session_terminate), color = colors.error) },
                    leadingIcon = { Icon(Glyph.Stop, null, Modifier.size(18.dp), colors.error) },
                    enabled = seat != SessionSeat.Opening, onClick = { menu = false; client.askToTerminate(row) })
            }
        }
    }
}
