plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
}

android {
    namespace = "com.victorious.flash.android"
    compileSdk = 36

    defaultConfig {
        applicationId = "com.victorious.flash.android"
        minSdk = 26
        targetSdk = 36
        versionCode = 1
        versionName = "0.1.0-p1"
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
    }
    // Fixed, committed, NON-SECRET debug key (fleet standard) so every machine and CI produce
    // debug APKs with the same signature and can upgrade each other in place. See README "Signing".
    signingConfigs {
        getByName("debug") {
            storeFile = file("debug.keystore")
            storePassword = "android"
            keyAlias = "androiddebugkey"
            keyPassword = "android"
        }
    }
    buildTypes {
        debug {
            signingConfig = signingConfigs.getByName("debug")
        }
        release {
            isMinifyEnabled = false
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
        }
    }
    buildFeatures { compose = true }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlinOptions { jvmTarget = "17" }
    // Ship the shared desktop catalog (../../catalog/distros.json) as an app asset.
    sourceSets["main"].assets.srcDir("../../catalog")
    testOptions { unitTests { isReturnDefaultValues = true } }
    packaging { resources { excludes += setOf("META-INF/versions/9/OSGI-INF/MANIFEST.MF") } }
}

dependencies {
    val composeBom = platform("androidx.compose:compose-bom:2024.09.00")
    implementation(composeBom)
    implementation("androidx.core:core-ktx:1.13.1")
    implementation("androidx.lifecycle:lifecycle-runtime-ktx:2.8.6")
    implementation("androidx.lifecycle:lifecycle-viewmodel-compose:2.8.6")
    implementation("androidx.activity:activity-compose:1.9.2")
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.ui:ui-graphics")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.material:material-icons-extended")
    implementation("androidx.documentfile:documentfile:1.0.1")
    // Pi server cards: WireGuard (X25519) and SSH (Ed25519) keys made on the phone, .img.xz images, QR codes for clients.
    implementation("org.bouncycastle:bcprov-jdk18on:1.87")
    implementation("org.tukaani:xz:1.10")
    implementation("com.google.zxing:core:3.5.3")
    testImplementation("junit:junit:4.13.2")
    testImplementation("org.json:json:20240303") // android.jar's org.json is a stub in unit tests
    testImplementation("org.jetbrains.kotlinx:kotlinx-coroutines-test:1.8.1")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.8.1")
}
