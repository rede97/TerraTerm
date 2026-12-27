// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.ui

import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance

// Same TTerm palettes and order as src/schemes.rs. The first five colors are the
// screen, text, cursor, cursor text and selection; the next 16 are the ANSI table.
@Immutable
internal class TerminalPalette private constructor(val name: String, rgb: IntArray) {
    private val colors = IntArray(rgb.size) { rgb[it] or 0xff000000.toInt() }
    val background get() = Color(colors[0])
    val foreground get() = Color(colors[1])
    val cursor get() = Color(colors[2])
    val cursorText get() = Color(colors[3])
    val selection get() = Color(colors[4])
    fun ansi(index: Int) = Color(colors[5 + index])

    companion object {
        val builtins = listOf(
            TerminalPalette("TTerm Dark", intArrayOf(
                0x1e1e1e, 0xd4d4d4, 0xffffff, 0x000000, 0x264f78,
                0x000000, 0xcd3131, 0x0dbc79, 0xe5e510, 0x2472c8, 0xbc3fbc, 0x11a8cd, 0xe5e5e5,
                0x666666, 0xf14c4c, 0x23d18b, 0xf5f543, 0x3b8eea, 0xd670d6, 0x29b8db, 0xffffff,
            )),
            TerminalPalette("Cursor Dark", intArrayOf(
                0x141414, 0xf0f0f0, 0xf0f0f0, 0x141414, 0x2e2e2e,
                0x242424, 0xfc6b83, 0x3fa266, 0xd2943e, 0x81a1c1, 0xb48ead, 0x88c0d0, 0xf0f0f0,
                0x989898, 0xfc6b83, 0x70b489, 0xf1b467, 0x87a6c4, 0xb48ead, 0x88c0d0, 0xffffff,
            )),
            TerminalPalette("Campbell", intArrayOf(
                0x0c0c0c, 0xcccccc, 0xffffff, 0x000000, 0x3a3a3a,
                0x0c0c0c, 0xc50f1f, 0x13a10e, 0xc19c00, 0x0037da, 0x881798, 0x3a96dd, 0xcccccc,
                0x767676, 0xe74856, 0x16c60c, 0xf9f1a5, 0x3b78ff, 0xb4009e, 0x61d6d6, 0xf2f2f2,
            )),
            TerminalPalette("Solarized Dark", intArrayOf(
                0x002b36, 0x839496, 0x93a1a1, 0x000000, 0x073642,
                0x073642, 0xdc322f, 0x859900, 0xb58900, 0x268bd2, 0xd33682, 0x2aa198, 0xeee8d5,
                0x002b36, 0xcb4b16, 0x586e75, 0x657b83, 0x839496, 0x6c71c4, 0x93a1a1, 0xfdf6e3,
            )),
            TerminalPalette("Solarized Light", intArrayOf(
                0xfdf6e3, 0x657b83, 0x586e75, 0x000000, 0xeee8d5,
                0x073642, 0xdc322f, 0x859900, 0xb58900, 0x268bd2, 0xd33682, 0x2aa198, 0xeee8d5,
                0x002b36, 0xcb4b16, 0x586e75, 0x657b83, 0x839496, 0x6c71c4, 0x93a1a1, 0xfdf6e3,
            )),
            TerminalPalette("One Half Dark", intArrayOf(
                0x282c34, 0xdcdfe4, 0xa3b3cc, 0x000000, 0x3e4451,
                0x282c34, 0xe06c75, 0x98c379, 0xe5c07b, 0x61afef, 0xc678dd, 0x56b6c2, 0xdcdfe4,
                0x5a6374, 0xe06c75, 0x98c379, 0xe5c07b, 0x61afef, 0xc678dd, 0x56b6c2, 0xdcdfe4,
            )),
            TerminalPalette("One Half Light", intArrayOf(
                0xfafafa, 0x383a42, 0x4f525e, 0x000000, 0xe5e5e6,
                0x383a42, 0xe45649, 0x50a14f, 0xc18401, 0x0184bc, 0xa626a4, 0x0997b3, 0xfafafa,
                0x4f525e, 0xe45649, 0x50a14f, 0xc18401, 0x0184bc, 0xa626a4, 0x0997b3, 0xffffff,
            )),
            TerminalPalette("Dracula", intArrayOf(
                0x282a36, 0xf8f8f2, 0xf8f8f2, 0x000000, 0x44475a,
                0x21222c, 0xff5555, 0x50fa7b, 0xf1fa8c, 0xbd93f9, 0xff79c6, 0x8be9fd, 0xf8f8f2,
                0x6272a4, 0xff6e6e, 0x69ff94, 0xffffa5, 0xd6acff, 0xff92df, 0xa4ffff, 0xffffff,
            )),
            TerminalPalette("Nord", intArrayOf(
                0x2e3440, 0xd8dee9, 0xd8dee9, 0x000000, 0x434c5e,
                0x3b4252, 0xbf616a, 0xa3be8c, 0xebcb8b, 0x81a1c1, 0xb48ead, 0x88c0d0, 0xe5e9f0,
                0x4c566a, 0xbf616a, 0xa3be8c, 0xebcb8b, 0x81a1c1, 0xb48ead, 0x8fbcbb, 0xeceff4,
            )),
            TerminalPalette("Gruvbox Dark", intArrayOf(
                0x282828, 0xebdbb2, 0xebdbb2, 0x000000, 0x504945,
                0x282828, 0xcc241d, 0x98971a, 0xd79921, 0x458588, 0xb16286, 0x689d6a, 0xa89984,
                0x928374, 0xfb4934, 0xb8bb26, 0xfabd2f, 0x83a598, 0xd3869b, 0x8ec07c, 0xebdbb2,
            )),
            TerminalPalette("Monokai", intArrayOf(
                0x272822, 0xf8f8f2, 0xf8f8f2, 0x000000, 0x49483e,
                0x272822, 0xf92672, 0xa6e22e, 0xf4bf75, 0x66d9ef, 0xae81ff, 0xa1efe4, 0xf8f8f2,
                0x75715e, 0xf92672, 0xa6e22e, 0xf4bf75, 0x66d9ef, 0xae81ff, 0xa1efe4, 0xf9f8f5,
            )),
            TerminalPalette("Tango Dark", intArrayOf(
                0x2e3436, 0xd3d7cf, 0xd3d7cf, 0x000000, 0x555753,
                0x2e3436, 0xcc0000, 0x4e9a06, 0xc4a000, 0x3465a4, 0x75507b, 0x06989a, 0xd3d7cf,
                0x555753, 0xef2929, 0x8ae234, 0xfce94f, 0x729fcf, 0xad7fa8, 0x34e2e2, 0xeeeeec,
            )),
            TerminalPalette("Tokyo Night", intArrayOf(
                0x1a1b26, 0xc0caf5, 0xc0caf5, 0x000000, 0x33467c,
                0x15161e, 0xf7768e, 0x9ece6a, 0xe0af68, 0x7aa2f7, 0xbb9af7, 0x7dcfff, 0xa9b1d6,
                0x414868, 0xf7768e, 0x9ece6a, 0xe0af68, 0x7aa2f7, 0xbb9af7, 0x7dcfff, 0xc0caf5,
            )),
        )
        fun resolve(name: String, dark: Boolean): TerminalPalette {
            val fallback = if (dark) "Cursor Dark" else "One Half Light"
            return builtins.find { it.name == name } ?: builtins.first { it.name == fallback }
        }
    }
}

@Composable
internal fun terminalPalette(name: String) = TerminalPalette.resolve(name, MaterialTheme.colorScheme.surface.luminance() < 0.5f)
