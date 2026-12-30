// SPDX-License-Identifier: GPL-3.0-or-later
plugins {
    alias(libs.plugins.kotlin.jvm)
    `java-library`
    `maven-publish`
}

group = "io.github.rede97"
version = "0.1.0"

// Android packages classes as DEX, where the JAR manifest is not available.
val generateClientVersion by tasks.registering {
    val release = project.version.toString()
    val dir = layout.buildDirectory.dir("generated/clientVersion")
    inputs.property("release", release)
    outputs.dir(dir)
    doLast {
        dir.get().file("ClientVersion.kt").asFile.writeText(
            "package io.github.rede97.reconsole\n\nconst val CLIENT_VERSION = \"$release\"\n"
        )
    }
}

kotlin {
    jvmToolchain(17)
    sourceSets.main { kotlin.srcDir(generateClientVersion) }
}
java { withSourcesJar() }

dependencies {
    implementation(libs.gson)
    implementation(libs.zstd)
    testImplementation(libs.junit)
}

publishing {
    publications {
        create<MavenPublication>("client") { from(components["java"]) }
    }
}
