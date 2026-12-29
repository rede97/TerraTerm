// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.ui

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.SideEffect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.sp
import androidx.core.view.WindowCompat
import io.github.rede97.terraterm.Appearance
import io.github.rede97.terraterm.MainActivity

// Primary is neutral UI ink. Reserve the desktop SSH badge colour for figures and status.
private val Ink = Color(0xFF1D1D1F)
private val Paper = Color(0xFFF5F5F7)
private val Error = Color(0xFFE5484D)

internal val ColorScheme.caution: Color
    get() = if (surface.luminance() > 0.5f) Color(0xFF915800) else Color(0xFFFFC166)

private val light = lightColorScheme(
    primary = Ink, onPrimary = Color.White,
    secondary = Color(0xFF326B72), secondaryContainer = Color(0xFFDFEDEF), tertiary = Color(0xFF21764C),
    background = Color(0xFFF0F0F3), onBackground = Ink,
    surfaceContainerLow = Paper, surfaceTint = Color.Transparent,
    surface = Color(0xFFFBFBFC), onSurface = Ink, onSurfaceVariant = Color(0xFF68686E),
    surfaceVariant = Color(0xFFEBEBEF), surfaceContainerHigh = Color.White,
    outline = Color(0xFFB9B9C0), outlineVariant = Color(0xFFDDDDE3), error = Error,
)
private val dark = darkColorScheme(
    primary = Paper, onPrimary = Color.Black,
    secondary = Color(0xFF78BCC3), secondaryContainer = Color(0xFF20383B), tertiary = Color(0xFF55C58B),
    background = Color.Black, onBackground = Paper,
    surfaceContainerLow = Color(0xFF242426), surfaceTint = Color.Transparent,
    surface = Color(0xFF1C1C1E), onSurface = Paper, onSurfaceVariant = Color(0xFFA4A4AC),
    surfaceVariant = Color(0xFF2C2C2E), surfaceContainerHigh = Color(0xFF363638),
    outline = Color(0xFF56565B), outlineVariant = Color(0xFF38383A), error = Error,
)
private val type = Typography(
    titleLarge = TextStyle(fontSize = 20.sp, lineHeight = 26.sp, fontWeight = FontWeight.SemiBold),
    titleMedium = TextStyle(fontSize = 16.sp, lineHeight = 22.sp, fontWeight = FontWeight.SemiBold),
    bodyMedium = TextStyle(fontSize = 14.sp, lineHeight = 20.sp),
    bodySmall = TextStyle(fontSize = 12.sp, lineHeight = 16.sp),
    labelSmall = TextStyle(fontSize = 11.sp, lineHeight = 14.sp, fontWeight = FontWeight.Medium),
)

@Composable
internal fun TerraTheme(appearance: Appearance, content: @Composable () -> Unit) {
    val night = when (appearance) {
        Appearance.System -> isSystemInDarkTheme()
        Appearance.Light -> false
        Appearance.Dark -> true
    }
    val view = LocalView.current
    val window = (view.context as? MainActivity)?.window
    if (window != null) SideEffect {
        WindowCompat.getInsetsController(window, view).apply {
            isAppearanceLightStatusBars = !night
            isAppearanceLightNavigationBars = !night
        }
    }
    MaterialTheme(colorScheme = if (night) dark else light, typography = type, content = content)
}
