// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.reconsole

enum class HostPlatform(val label: String, val distro: String? = null) {
    Linux("Linux"), Windows("Windows"), MacOS("macOS"),
    Ubuntu("Ubuntu", "ubuntu"), Debian("Debian", "debian"), Fedora("Fedora", "fedora"),
    Arch("Arch Linux", "arch"), RedHat("Red Hat Enterprise Linux", "rhel"), CentOS("CentOS", "centos"),
    Rocky("Rocky Linux", "rocky"), AlmaLinux("AlmaLinux", "almalinux"), Alpine("Alpine Linux", "alpine"),
    OpenSUSE("openSUSE", "opensuse"), Mint("Linux Mint", "linuxmint"), Manjaro("Manjaro", "manjaro"),
    Kali("Kali Linux", "kali"), Gentoo("Gentoo", "gentoo"), NixOS("NixOS", "nixos"),
    RaspberryPi("Raspberry Pi OS", "raspbian"), Artix("Artix Linux", "artix");

    companion object {
        fun parse(value: String) = entries.firstOrNull { it.name.equals(value, ignoreCase = true) }

        fun linux(id: String): HostPlatform = when (id) {
            "opensuse-tumbleweed", "opensuse-leap", "opensuse-slowroll" -> OpenSUSE
            else -> entries.firstOrNull { it.distro == id } ?: Linux
        }
    }
}
