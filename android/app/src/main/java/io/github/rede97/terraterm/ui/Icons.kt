// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.ui

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.unit.dp

internal object Glyph {
    private fun outline(name: String, commands: String) = ImageVector.Builder(
        name = name, defaultWidth = 24.dp, defaultHeight = 24.dp, viewportWidth = 24f, viewportHeight = 24f,
    ).addPath(
        pathData = PathParser().parsePathString(commands).toNodes(),
        stroke = SolidColor(Color.Black), strokeLineWidth = 1.65f,
        strokeLineCap = StrokeCap.Round, strokeLineJoin = StrokeJoin.Round,
    ).build()

    val Dashboard = outline("Dashboard", "M3 5Q3 3 5 3H9V13H3ZM14 3H19Q21 3 21 5V8H14ZM3 17H9V21H5Q3 21 3 19ZM14 12H21V19Q21 21 19 21H14Z")
    val Terminal = outline("Terminal", "M5 4H19Q22 4 22 7V17Q22 20 19 20H5Q2 20 2 17V7Q2 4 5 4ZM6.5 8.5L10 12L6.5 15.5M13 15.5H17.5")
    val Settings = outline("Settings", "M3 6H7M12 6H21M3 12H13M18 12H21M3 18H7M12 18H21M7 6a2.5 2.5 0 1 0 5 0a2.5 2.5 0 1 0 -5 0M13 12a2.5 2.5 0 1 0 5 0a2.5 2.5 0 1 0 -5 0M7 18a2.5 2.5 0 1 0 5 0a2.5 2.5 0 1 0 -5 0")
    val Add = outline("Add", "M4 12H20M12 4V20")
    val Back = outline("Back", "M15 4L7 12L15 20")
    val Next = outline("Next", "M9 5L16 12L9 19")
    val Computer = outline("Computer", "M4.5 3.5H19.5Q22 3.5 22 6V14Q22 16.5 19.5 16.5H4.5Q2 16.5 2 14V6Q2 3.5 4.5 3.5ZM12 16.5V20.5M7.5 20.5H16.5")
    val Phone = outline("Phone", "M8 2H16Q18.5 2 18.5 4.5V19.5Q18.5 22 16 22H8Q5.5 22 5.5 19.5V4.5Q5.5 2 8 2ZM10.5 18.5H13.5")
    val Link = outline("Link", "M9 9L13 5A4.25 4.25 0 0 1 19 11L16 14M15 15L11 19A4.25 4.25 0 0 1 5 13L8 10M9 15L15 9")
    val Theme = outline("Theme", "M12 2.5A9.5 9.5 0 1 1 12 21.5A9.5 9.5 0 1 1 12 2.5ZM12 3V21M15 6V18M18 9V15")
    val Info = outline("Info", "M12 2.5A9.5 9.5 0 1 1 12 21.5A9.5 9.5 0 1 1 12 2.5ZM11 11H12V16H13M12 7.5V8")
    val Close = outline("Close", "M6 6L18 18M6 18L18 6")
    val Paste = outline("Paste", "M9 5H6Q4 5 4 7V20Q4 22 6 22H18Q20 22 20 20V7Q20 5 18 5H15M9 3H15V7H9ZM8 12H16M8 16H14")
    val Keyboard = outline("Keyboard", "M4 5H20Q22 5 22 7V17Q22 19 20 19H4Q2 19 2 17V7Q2 5 4 5ZM6 9H6.2M10 9H10.2M14 9H14.2M18 9H18.2M6 12H6.2M10 12H10.2M14 12H14.2M18 12H18.2M8 15H16")
    val Check = outline("Check", "M4 12L10 18L20 6")
}
