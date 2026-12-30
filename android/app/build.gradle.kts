import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.android)
    alias(libs.plugins.kotlin.compose)
}

// Use the desktop artwork and license texts without maintaining Android copies.
val sharedResources = tasks.register<Sync>("prepareSharedResources") {
    from(rootProject.file("../assets/terraterm.png")) { into("drawable-nodpi") }
    from(rootProject.file("../assets/fonts/JetBrainsMono.ttf")) { into("font"); rename { "jetbrains_mono.ttf" } }
    from(rootProject.file("../assets/fonts/OFL.txt")) { into("raw"); rename { "jetbrains_ofl.txt" } }
    from(rootProject.file("../LICENSE-TTerm")) { into("raw"); rename { "tterm.txt" } }
    from(rootProject.file("../LICENSE")) { into("raw"); rename { "gpl.txt" } }
    from(rootProject.file("../LICENSE-Apache-2.0")) { into("raw"); rename { "apache.txt" } }
    into(layout.buildDirectory.dir("generated/terraRes"))
}

android {
    namespace = "io.github.rede97.terraterm"
    compileSdk = 35

    defaultConfig {
        applicationId = "io.github.rede97.terraterm"
        minSdk = 29
        targetSdk = 35
        versionCode = 2
        versionName = "0.1.0"
    }
    sourceSets["main"].res.srcDir(layout.buildDirectory.dir("generated/terraRes"))
    // Only the VT parser and renderer run here. The remote host owns the PTY.
    packaging { jniLibs.excludes += "**/libtermux.so" }
    androidResources {
        localeFilters += listOf("en", "zh")
        generateLocaleConfig = true
    }
    buildTypes {
        debug {
            applicationIdSuffix = ".debug"
            versionNameSuffix = "-debug"
        }
        release {
            isMinifyEnabled = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "ssh-rules.pro")
        }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    buildFeatures {
        compose = true
        buildConfig = true
    }
}

tasks.named("preBuild") { dependsOn(sharedResources) }

kotlin { compilerOptions { jvmTarget.set(JvmTarget.JVM_17) } }

dependencies {
    implementation(libs.androidx.core.ktx)
    implementation(libs.androidx.appcompat)
    implementation(libs.androidx.activity.compose)
    implementation(libs.androidx.lifecycle.viewmodel)
    implementation(libs.androidx.lifecycle.compose)
    implementation(libs.coroutines.android)
    implementation(libs.jsch)
    implementation(libs.bouncycastle)
    // The JVM jar embeds desktop natives; only the AAR supplies Android's four ABIs.
    implementation(project(":reconsole-client")) {
        exclude(group = "com.github.luben", module = "zstd-jni")
    }
    implementation("${libs.zstd.get()}@aar")
    testImplementation(libs.zstd)
    implementation(libs.terminal.view)
    implementation(platform(libs.androidx.compose.bom))
    implementation(libs.androidx.compose.ui)
    implementation(libs.androidx.compose.material3)
    implementation(libs.androidx.compose.ui.tooling.preview)
    debugImplementation(libs.androidx.compose.ui.tooling)
    testImplementation(libs.junit)
}
