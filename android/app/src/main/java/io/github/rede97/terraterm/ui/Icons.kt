// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.ui

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathFillType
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
    val Unlink = outline("Unlink", "M11 5L13 3A5.65 5.65 0 0 1 21 11L19 13M13 19L11 21A5.65 5.65 0 0 1 3 13L5 11M3 3L21 21")
    val Detach = outline("Detach", "M10 4H5Q3 4 3 6V18Q3 20 5 20H10M9 12H22M17 7L22 12L17 17")
    val Copy = outline("Copy", "M9 8H19Q21 8 21 10V20Q21 22 19 22H9Q7 22 7 20V10Q7 8 9 8ZM4 16H3Q2 16 2 14V4Q2 2 4 2H14Q16 2 16 4V5")
    val Stop = outline("Stop", "M6 4H18Q20 4 20 6V18Q20 20 18 20H6Q4 20 4 18V6Q4 4 6 4Z")
    val Trash = outline("Trash", "M3 6H21M9 6V3H15V6M5 6L6.2 20Q6.3 21 7.5 21H16.5Q17.7 21 17.8 20L19 6M10 10V17M14 10V17")
    val Refresh = outline("Refresh", "M20 11A8 8 0 1 0 19 16M20 4V11H13")
    val History = outline("History", "M3 11A9 9 0 1 1 4.2 16M3 5V11H9M12 7V12L15.5 14")
    val Activity = outline("Activity", "M2 12H6L10 3L14 21L18 12H22")
    val Cpu = outline("Cpu", "M6 4.5H18Q19.5 4.5 19.5 6V18Q19.5 19.5 18 19.5H6Q4.5 19.5 4.5 18V6Q4.5 4.5 6 4.5ZM9 9H15V15H9ZM8 2V4M12 2V4M16 2V4M8 20V22M12 20V22M16 20V22M2 8H4M2 12H4M2 16H4M20 8H22M20 12H22M20 16H22")
    val Memory = outline("Memory", "M3 5H21Q22 5 22 6V16H2V6Q2 5 3 5ZM6 9V12M10 9V12M14 9V12M18 9V12M4 16V19M8 16V19M12 16V19M16 16V19M20 16V19")
    val Gpu = outline("Gpu", "M2 4H4V20M4 6H21Q22 6 22 7V16H4M9 16V19H16V16M7 11A3 3 0 1 0 13 11A3 3 0 1 0 7 11M16 10H19M16 13H19")
    val Layers = outline("Layers", "M2 7L12 2L22 7L12 12ZM2 12L12 17L22 12M2 17L12 22L22 17")
    val Tag = outline("Tag", "M3 4Q3 3 4 3H12L21 12Q22 13 21 14L14 21Q13 22 12 21L3 12ZM6.5 7.75A1.25 1.25 0 1 0 9 7.75A1.25 1.25 0 1 0 6.5 7.75")
    val Back = outline("Back", "M15 4L7 12L15 20")
    val Next = outline("Next", "M9 5L16 12L9 19")
    val Computer = outline("Computer", "M4.5 3.5H19.5Q22 3.5 22 6V14Q22 16.5 19.5 16.5H4.5Q2 16.5 2 14V6Q2 3.5 4.5 3.5ZM12 16.5V20.5M7.5 20.5H16.5")

    private fun silhouette(name: String, commands: String) = ImageVector.Builder(
        name = name, defaultWidth = 24.dp, defaultHeight = 24.dp, viewportWidth = 24f, viewportHeight = 24f,
    ).addPath(
        pathData = PathParser().parsePathString(commands).toNodes(),
        fill = SolidColor(Color.Black), pathFillType = PathFillType.EvenOdd,
    ).build()

    val Linux = silhouette("Linux",
        "M12 0.7C8.3 0.7 7 3.5 7 6.6C7 9.9 3.1 12.3 3.1 16.4L1.3 17.6L1.9 19.3L1.5 21.2" +
        "Q4.8 21.5 7.3 23.1Q9 23.8 10 21.9Q12 22.5 14 21.9Q15 23.8 16.7 23.1" +
        "Q19.2 21.5 22.5 21.2L22.1 19.3L22.7 17.6L20.9 16.4C20.9 12.3 17 9.9 17 6.6C17 3.5 15.7 0.7 12 0.7Z" +
        "M8.5 6.1C8.5 3.1 11.5 3.1 11.5 6.1L10.7 6.4Q10.4 4.4 9.8 6.7L9 7Q8.5 6.9 8.5 6.1Z" +
        "M15.5 6.1C15.5 3.1 12.5 3.1 12.5 6.1L13.3 6.4Q13.6 4.4 14.2 6.7L15 7Q15.5 6.9 15.5 6.1Z" +
        "M9.2 8Q12 6 14.8 8Q12 11.1 9.2 8Z" +
        "M9 9.4Q12 12.5 15 9.4Q18.7 14.1 17.4 16.9Q15 16.5 14.1 20.1Q12 21.2 9.9 20.1Q9 16.5 6.6 16.9Q5.3 14.1 9 9.4Z" +
        "M3.2 18.6L5.8 17.6L8.3 21.4L3.5 20ZM20.8 18.6L18.2 17.6L15.7 21.4L20.5 20Z")
    val Alpine = silhouette("Alpine", "M6.2 2H17.8L23.5 12L17.8 22H6.2L0.5 12ZM3 15L9.8 6.5L12 9L14.2 6.5L21 15H18.2L14.2 10L13.4 11L16.6 15H13.8L9.8 10L5.8 15Z")
    val Folder = outline("Folder", "M2 7V5Q2 3.5 3.5 3.5H9L11.5 6H20Q22 6 22 8V18Q22 20 20 20H4Q2 20 2 18ZM2 9H22")
    val Windows = silhouette("Windows", "M2 2H11.2V11.2H2ZM12.8 2H22V11.2H12.8ZM2 12.8H11.2V22H2ZM12.8 12.8H22V22H12.8Z")
    val MacOS = silhouette("macOS",
        "M16.9 0.7C17 3.3 14.5 6.1 11.9 6C11.8 3.6 14.1 1.1 16.9 0.7Z" +
        "M12 7.4C10.6 7.4 9.6 6.3 7.8 6.3C4.6 6.3 2.6 9.4 2.6 12.7C2.6 16.4 5.9 23 8.5 23" +
        "C9.9 23 10.5 22.1 12.2 22.1C14 22.1 14.6 23 16.1 23Q19 23 21.3 17.2" +
        "C17.1 15.4 16.8 10.2 20.5 8.3Q18.9 6.2 16.1 6.2C14.5 6.2 13 7.4 12 7.4Z")

    val Phone = outline("Phone", "M8 2H16Q18.5 2 18.5 4.5V19.5Q18.5 22 16 22H8Q5.5 22 5.5 19.5V4.5Q5.5 2 8 2ZM10.5 18.5H13.5")
    val Account = outline("Account", "M16 7A4 4 0 1 1 8 7A4 4 0 1 1 16 7ZM4 21V19C4 13 20 13 20 19V21")
    val Asterisk = outline("Asterisk", "M12 3.5V20.5M4.6 7.75L19.4 16.25M4.6 16.25L19.4 7.75")
    val Key = outline("Key", "M8.5 11.5A6.8 6.8 0 1 1 12.5 15.5L11 17H8V20H5L4 21H2V18ZM16 7.5a1 1 0 1 0 2 0a1 1 0 1 0 -2 0")
    val Link = outline("Link", "M9 9L13 5A4.25 4.25 0 0 1 19 11L16 14M15 15L11 19A4.25 4.25 0 0 1 5 13L8 10M9 15L15 9")
    val Theme = outline("Theme", "M12 2.5A9.5 9.5 0 1 1 12 21.5A9.5 9.5 0 1 1 12 2.5ZM12 3V21M15 6V18M18 9V15")
    val Info = outline("Info", "M12 2.5A9.5 9.5 0 1 1 12 21.5A9.5 9.5 0 1 1 12 2.5ZM11 11H12V16H13M12 7.5V8")
    val Close = outline("Close", "M6 6L18 18M6 18L18 6")
    val Paste = outline("Paste", "M9 5H6Q4 5 4 7V20Q4 22 6 22H18Q20 22 20 20V7Q20 5 18 5H15M9 3H15V7H9ZM8 12H16M8 16H14")
    val Keyboard = outline("Keyboard", "M4 5H20Q22 5 22 7V17Q22 19 20 19H4Q2 19 2 17V7Q2 5 4 5ZM6 9H6.2M10 9H10.2M14 9H14.2M18 9H18.2M6 12H6.2M10 12H10.2M14 12H14.2M18 12H18.2M8 15H16")
    val Edit = outline("Edit", "M4 16L16 4Q17.5 2.5 19 4L20 5Q21.5 6.5 20 8L8 20L3 21ZM14 6L18 10M13 20H21")
    val Send = outline("Send", "M12 20V4M5 11L12 4L19 11")
    val Enter = outline("Enter", "M20 5V14H4M10 8L4 14L10 20")
    val Shield = outline("Shield", "M12 2L21 5.5V11C21 16 17 20 12 22C7 20 3 16 3 11V5.5ZM8 11.5L11 14.5L16 9.5")
    val Mouse = outline("Mouse", "M5 9A7 7 0 0 1 19 9V15A7 7 0 0 1 5 15ZM12 6V10")
    val Check = outline("Check", "M4 12L10 18L20 6")
}
