import java.io.File

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
}

val natkiVersionCode = System.getenv("NATKI_VERSION_CODE")?.toIntOrNull() ?: 10
val natkiVersionName = System.getenv("NATKI_VERSION_NAME")?.takeIf { it.isNotBlank() } ?: "beta-0.10"

val releaseKeystorePath = System.getenv("ANDROID_KEYSTORE_PATH")
val releaseKeystorePassword = System.getenv("ANDROID_KEYSTORE_PASSWORD")
val releaseKeyAlias = System.getenv("ANDROID_KEY_ALIAS")
val releaseKeyPassword = System.getenv("ANDROID_KEY_PASSWORD")
val hasReleaseSigning = !releaseKeystorePath.isNullOrBlank() &&
    File(releaseKeystorePath).exists() &&
    !releaseKeystorePassword.isNullOrBlank() &&
    !releaseKeyAlias.isNullOrBlank() &&
    !releaseKeyPassword.isNullOrBlank()

// the processor types the app carries, releases add 32-bit phones with NATKI_ABIS="arm64-v8a armeabi-v7a x86_64"
val coreAbis = System.getenv("NATKI_ABIS")?.split(' ')?.filter { it.isNotBlank() }?.takeIf { it.isNotEmpty() }
    ?: listOf("arm64-v8a", "x86_64")

// the Rust shared with the desktop app and its Kotlin bindings, rebuilt whenever that code changes
val repoDir = rootDir.resolve("../..")
val sharedCoreDir = layout.buildDirectory.dir("generated/natki-core")
val buildSharedCore by tasks.registering(Exec::class) {
    description = "Builds natki-core for Android and writes its Kotlin bindings"
    inputs.property("abis", coreAbis)
    inputs.files(fileTree(repoDir.resolve("core/src")), fileTree(repoDir.resolve("mobile/ffi/src")))
    inputs.files(
        repoDir.resolve("core/Cargo.toml"),
        repoDir.resolve("mobile/ffi/Cargo.toml"),
        repoDir.resolve("mobile/ffi/Cargo.lock"),
        repoDir.resolve("mobile/scripts/build-core.sh"),
    )
    outputs.dir(sharedCoreDir)
    commandLine(listOf("bash", repoDir.resolve("mobile/scripts/build-core.sh").path, sharedCoreDir.get().asFile.path) + coreAbis)
}

apply(from = "desktop-assets.gradle.kts")

android {
    namespace = "app.natki.mobile"
    compileSdk = 35

    defaultConfig {
        applicationId = "app.natki.mobile"
        minSdk = 26
        targetSdk = 35
        versionCode = natkiVersionCode
        versionName = natkiVersionName
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
    }

    signingConfigs {
        if (hasReleaseSigning) {
            create("release") {
                storeFile = File(releaseKeystorePath!!)
                storePassword = releaseKeystorePassword
                keyAlias = releaseKeyAlias
                keyPassword = releaseKeyPassword
            }
        }
    }

    sourceSets["main"].apply {
        jniLibs.srcDir(sharedCoreDir.map { it.dir("jni") })
        kotlin.srcDir(sharedCoreDir.map { it.dir("kotlin") })
        res.srcDir(layout.buildDirectory.dir("generated/desktop-res"))
    }

    buildTypes {
        debug {
            // Installs next to the signed app, whose library must survive testing on a real phone
            applicationIdSuffix = ".debug"
        }
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            signingConfig = if (hasReleaseSigning) {
                signingConfigs.getByName("release")
            } else {
                // Fall back to debug signing so CI beta APKs are directly installable
                signingConfigs.getByName("debug")
            }
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro"
            )
        }
        // The app as listeners get it, over the debug one and with its library. A debuggable app runs several times slower,
        // so how smooth it is can only be judged here.
        create("fast") {
            initWith(getByName("release"))
            applicationIdSuffix = ".debug"
            signingConfig = signingConfigs.getByName("debug")
            matchingFallbacks += "release"
        }
    }

    // Both test builds are called Natki Debug, or the launcher shows two apps named Natki
    sourceSets.getByName("fast").res.srcDir("src/debug/res")

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    kotlinOptions {
        jvmTarget = "17"
    }

    buildFeatures {
        compose = true
        buildConfig = true
    }

    // releases have one apk per processor type, the updater picks the right one by its name
    splits.abi {
        isEnable = System.getenv("NATKI_SPLIT_APKS") == "1"
        reset()
        include(*coreAbis.toTypedArray())
        isUniversalApk = true
    }

    packaging {
        jniLibs {
            // other libraries bring more types than the core is built for, and there the app would install and then crash
            excludes += (listOf("arm64-v8a", "armeabi-v7a", "x86_64", "x86", "armeabi", "mips", "mips64") - coreAbis.toSet())
                .map { "lib/$it/**" }
        }
        resources {
            excludes += "/META-INF/{AL2.0,LGPL2.1}"
        }
    }

    testOptions {
        unitTests.isReturnDefaultValues = true
    }
}

composeCompiler { stabilityConfigurationFile = rootProject.layout.projectDirectory.file("compose-stability.conf") }

tasks.named("preBuild") { dependsOn(buildSharedCore) }

dependencies {
    val composeBom = platform("androidx.compose:compose-bom:2024.12.01")
    implementation(composeBom)
    androidTestImplementation(composeBom)

    implementation("androidx.core:core-ktx:1.15.0")
    // hands the baseline profile to phones that got the app from github, where no store does it
    implementation("androidx.profileinstaller:profileinstaller:1.4.1")
    implementation("androidx.activity:activity-compose:1.9.3")
    implementation("androidx.lifecycle:lifecycle-runtime-ktx:2.8.7")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.8.7")
    implementation("androidx.lifecycle:lifecycle-viewmodel-compose:2.8.7")

    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.ui:ui-graphics")
    implementation("androidx.compose.ui:ui-tooling-preview")
    implementation("androidx.compose.material3:material3")
    debugImplementation("androidx.compose.ui:ui-tooling")

    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.9.0")

    val media3Version = "1.5.1"
    implementation("androidx.media3:media3-exoplayer:$media3Version")
    implementation("androidx.media3:media3-exoplayer-hls:$media3Version")
    implementation("androidx.media3:media3-session:$media3Version")
    implementation("androidx.media3:media3-datasource:$media3Version")
    implementation("androidx.media3:media3-datasource-okhttp:$media3Version")

    implementation("androidx.media3:media3-database:$media3Version")
    implementation("androidx.work:work-runtime-ktx:2.10.0")

    implementation("com.squareup.okhttp3:okhttp:4.12.0")
    // a sign-in page may be listened to on the service's own site only, the system's WebView by itself can't limit that
    implementation("androidx.webkit:webkit:1.12.1")
    // how the generated bindings reach the shared core
    implementation("net.java.dev.jna:jna:5.14.0@aar")
    implementation("io.coil-kt:coil-compose:2.7.0")
    implementation("androidx.palette:palette-ktx:1.0.0")

    // scanning a computer's code without Google's services, which many phones here don't have
    val cameraVersion = "1.4.2"
    implementation("androidx.camera:camera-camera2:$cameraVersion")
    implementation("androidx.camera:camera-lifecycle:$cameraVersion")
    implementation("androidx.camera:camera-view:$cameraVersion")
    implementation("com.google.zxing:core:3.5.3")

    testImplementation("junit:junit:4.13.2")
    testImplementation("org.jetbrains.kotlinx:kotlinx-coroutines-test:1.9.0")
    testImplementation("org.json:json:20240303")
}
