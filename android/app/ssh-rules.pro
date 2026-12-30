# SPDX-License-Identifier: GPL-3.0-or-later
# JSch 2.28.10 resolves algorithm names via Class.forName and getDeclaredConstructor().
# Its base (Android) classes use the lightweight BC adapters for Ed25519, XDH and ML-KEM.
-keep,allowoptimization class com.jcraft.jsch.* extends com.jcraft.jsch.KeyExchange { <init>(); }
-keep,allowoptimization class com.jcraft.jsch.jce.* { <init>(); }
-keep,allowoptimization class com.jcraft.jsch.bc.* { <init>(); }
-keep,allowoptimization class com.jcraft.jsch.UserAuthNone { <init>(); }
-keep,allowoptimization class com.jcraft.jsch.UserAuthPublicKey { <init>(); }
-keep,allowoptimization class com.jcraft.jsch.UserAuthPassword { <init>(); }

# zstd-jni binds by name and uses a field updater for context lifetime.
-keep class com.github.luben.zstd.** { *; }

# Optional desktop integrations: Pageant, Unix sockets, GSSAPI, logging and BC LDAP.
-dontwarn com.sun.jna.**
-dontwarn org.newsclub.net.unix.**
-dontwarn org.ietf.jgss.**
-dontwarn org.apache.logging.log4j.**
-dontwarn org.slf4j.**
-dontwarn javax.naming.**
