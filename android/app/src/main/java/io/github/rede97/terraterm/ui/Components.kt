// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDirection
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.rede97.reconsole.HostPlatform
import io.github.rede97.reconsole.SessionLabel
import io.github.rede97.terraterm.Host
import io.github.rede97.terraterm.R

internal val GroupShape = RoundedCornerShape(16.dp)
internal val ControlShape = RoundedCornerShape(10.dp)
internal val PageTitleHeight = 52.dp
internal val PageTopGap = 8.dp
internal val PagePadding = PaddingValues(start = 16.dp, top = PageTopGap, end = 16.dp, bottom = 16.dp)

@Composable
internal fun Header(
    title: String, back: (() -> Unit)? = null, icon: ImageVector? = null, action: @Composable () -> Unit = {},
) {
    Row(
        Modifier.fillMaxWidth().heightIn(min = PageTitleHeight).padding(start = if (back == null) 20.dp else 4.dp, end = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (back != null) IconButton(onClick = back) {
            Icon(Glyph.Back, stringResource(R.string.back), Modifier.size(21.dp))
        }
        if (icon != null) Icon(icon, null, Modifier.padding(end = 8.dp).size(21.dp))
        Text(title, Modifier.weight(1f), style = MaterialTheme.typography.titleLarge,
            maxLines = 2, overflow = TextOverflow.Ellipsis)
        action()
    }
}

@Composable
internal fun Groups(modifier: Modifier = Modifier, content: @Composable ColumnScope.() -> Unit) {
    Column(
        modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(PagePadding),
        verticalArrangement = Arrangement.spacedBy(16.dp), content = content,
    )
}

@Composable
internal fun Group(content: @Composable ColumnScope.() -> Unit) {
    Surface(Modifier.fillMaxWidth(), shape = GroupShape) {
        Column(Modifier.padding(vertical = 4.dp), content = content)
    }
}

@Composable
internal fun LabeledGroup(
    label: String, labelStyle: TextStyle = MaterialTheme.typography.bodySmall, content: @Composable ColumnScope.() -> Unit,
) {
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Hint(label, labelStyle)
        Group(content)
    }
}

@Composable
internal fun ValueItem(icon: ImageVector, title: String, value: String, onClick: (() -> Unit)? = null) {
    Item(icon, title, onClick = onClick) {
        Row(Modifier.widthIn(max = 144.dp), verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            val muted = MaterialTheme.colorScheme.onSurfaceVariant
            Text(value, Modifier.weight(1f, fill = false), style = MaterialTheme.typography.bodySmall,
                color = muted, maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (onClick != null) Icon(Glyph.Next, null, Modifier.size(16.dp), muted)
        }
    }
}

@Composable
internal fun Divider(start: Dp = 60.dp) {
    HorizontalDivider(Modifier.padding(start = start, end = 16.dp), thickness = 0.5.dp)
}

internal val RemoteTextStyle = TextStyle(
    fontFamily = FontFamily(Font(R.font.jetbrains_mono)), fontSize = 12.sp, lineHeight = 16.sp,
    textDirection = TextDirection.Ltr, fontFeatureSettings = "'liga' 0, 'calt' 0",
)

// Only style the address inside a localized confirmation, not the surrounding prose.
internal fun addressMessage(message: String, address: String) = buildAnnotatedString {
    append(message)
    val start = message.lastIndexOf(address)
    if (start >= 0) addStyle(SpanStyle(fontFamily = RemoteTextStyle.fontFamily), start, start + address.length)
}

private val symbolFont = FontFamily(Font(R.font.nerd_symbols_mono))
private val symbolStyle = SpanStyle(fontFamily = symbolFont, fontWeight = FontWeight.Normal)
private val privateUse = Regex("\\p{Co}+")

// Match private-use code points (including supplementary Material icons), leaving
// the host, title text, emoji and CJK in their normal Material typefaces.
@Composable
internal fun sessionLabelText(text: String): AnnotatedString = remember(text) {
    AnnotatedString(text, spanStyles = privateUse.findAll(text).map {
        AnnotatedString.Range(symbolStyle, it.range.first, it.range.last + 1)
    }.toList())
}

@Composable
internal fun PlatformIcon(platform: HostPlatform?, size: Dp = 19.dp) {
    // Distribution marks already shipped in the terminal's Nerd Font subset.
    val mark = when (platform) {
        HostPlatform.Ubuntu -> "\uef72"
        HostPlatform.Debian -> "\ue77d"
        HostPlatform.Fedora -> "\ue7d9"
        HostPlatform.Arch -> "\ue732"
        HostPlatform.CentOS -> "\ue78a"
        HostPlatform.RedHat -> "\ue7bb"
        HostPlatform.AlmaLinux -> "\ue8f3"
        HostPlatform.Rocky -> "\ue891"
        HostPlatform.OpenSUSE -> "\ue857"
        HostPlatform.Mint -> "\ue924"
        HostPlatform.Manjaro -> "\udb85\ude0a"
        HostPlatform.Kali -> "\ue91e"
        HostPlatform.Gentoo -> "\ue7e6"
        HostPlatform.NixOS -> "\ue843"
        HostPlatform.RaspberryPi -> "\ue722"
        HostPlatform.Artix -> "\ue8f7"
        else -> null
    }
    if (mark != null) {
        val glyphSize = with(LocalDensity.current) { size.toSp() }
        Text(mark, Modifier.clearAndSetSemantics { contentDescription = requireNotNull(platform).label },
            fontFamily = symbolFont, fontSize = glyphSize, lineHeight = glyphSize, maxLines = 1)
    } else {
        val icon = when (platform) {
            HostPlatform.Linux -> Glyph.Linux
            HostPlatform.Windows -> Glyph.Windows
            HostPlatform.MacOS -> Glyph.MacOS
            HostPlatform.Alpine -> Glyph.Alpine
            else -> Glyph.Computer
        }
        Icon(icon, platform?.label, Modifier.size(size))
    }
}

@Composable
internal fun HostItem(host: Host, showService: Boolean = false, onClick: (() -> Unit)? = null) {
    ItemRow({ PlatformIcon(host.platform) }, onClick, trailing = null) {
        ItemText(host.title, null)
        val muted = MaterialTheme.colorScheme.onSurfaceVariant
        Text(host.destination, style = RemoteTextStyle, color = muted, maxLines = 2, overflow = TextOverflow.Ellipsis)
        if (showService) Text(stringResource(R.string.service_value, host.service),
            style = RemoteTextStyle, color = muted, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

@Composable
internal fun Item(
    icon: ImageVector,
    title: String,
    subtitle: String? = null,
    onClick: (() -> Unit)? = null,
    trailing: (@Composable () -> Unit)? = null,
) {
    ItemRow({ Icon(icon, null, Modifier.size(19.dp)) }, onClick, trailing) { ItemText(title, subtitle) }
}

@Composable
private fun ItemText(title: String, subtitle: String?) {
    Text(title, style = MaterialTheme.typography.bodyMedium, fontWeight = FontWeight.Medium,
        maxLines = 2, overflow = TextOverflow.Ellipsis)
    if (!subtitle.isNullOrEmpty()) Text(subtitle, style = MaterialTheme.typography.bodySmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 3, overflow = TextOverflow.Ellipsis)
}

@Composable
internal fun SessionText(label: SessionLabel, host: String? = null) {
    val heading = label.heading ?: stringResource(R.string.terminal)
    val muted = MaterialTheme.colorScheme.onSurfaceVariant
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(sessionLabelText(if (host == null) heading else "$host / $heading"), Modifier.weight(1f, fill = false),
            style = MaterialTheme.typography.bodyMedium, fontWeight = FontWeight.Medium,
            maxLines = 1, overflow = TextOverflow.Ellipsis)
        label.subtitleProfile?.let { profile ->
            Text(sessionLabelText(profile), Modifier.widthIn(max = 92.dp), color = muted,
                style = MaterialTheme.typography.labelSmall,
                maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
    SessionDirectory(label)
}

@Composable
internal fun SessionDirectory(label: SessionLabel) {
    val muted = MaterialTheme.colorScheme.onSurfaceVariant
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(5.dp)) {
        Icon(Glyph.Folder, null, Modifier.size(13.dp), muted)
        val path = label.directory
        val directory = when {
            path == null -> stringResource(R.string.directory_unknown)
            label.launchDirectory -> stringResource(R.string.launch_directory, path)
            else -> path
        }
        Text(sessionLabelText(directory), color = muted, style = MaterialTheme.typography.bodySmall,
            maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

@Composable
internal fun ItemRow(
    icon: @Composable () -> Unit, onClick: (() -> Unit)?, trailing: (@Composable () -> Unit)?,
    content: @Composable ColumnScope.() -> Unit,
) {
    Row(
        Modifier.fillMaxWidth().then(if (onClick == null) Modifier else Modifier.clickable(onClick = onClick))
            .heightIn(min = 48.dp).padding(horizontal = 16.dp, vertical = 10.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.size(32.dp).background(MaterialTheme.colorScheme.surfaceVariant, ControlShape),
            contentAlignment = Alignment.Center) { icon() }
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp), content = content)
        if (trailing != null) trailing()
        else if (onClick != null) Icon(Glyph.Next, null, Modifier.size(16.dp), MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

@Composable
internal fun Hint(text: String, style: TextStyle = MaterialTheme.typography.bodySmall) {
    Text(text, Modifier.padding(horizontal = 12.dp), color = MaterialTheme.colorScheme.onSurfaceVariant, style = style)
}

@Composable
internal fun StatusProgress(modifier: Modifier = Modifier) {
    val colors = MaterialTheme.colorScheme
    LinearProgressIndicator(modifier.fillMaxWidth(), color = colors.secondary, trackColor = colors.secondaryContainer)
}

@Composable
internal fun PrimaryAction(text: String, onClick: () -> Unit) {
    Button(onClick = onClick, modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp), shape = GroupShape) {
        Text(text, fontWeight = FontWeight.SemiBold)
    }
}
