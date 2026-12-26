import java.util.Properties

plugins {
  id("com.android.application")
  id("org.jetbrains.kotlin.android")
  id("org.jetbrains.kotlin.plugin.compose")
  id("org.jetbrains.kotlin.plugin.serialization")
}

/** The release key, written by the workflow for the build and removed after. */
val keys = rootProject.file("keystore.properties").takeIf { it.exists() }?.let { file ->
  Properties().apply { file.inputStream().use(::load) }
}

android {
  namespace = "io.github.alneb.tankobon"
  compileSdk = 36

  defaultConfig {
    applicationId = "io.github.alneb.tankobon"
    // Android 12.
    minSdk = 31
    targetSdk = 36
    versionCode = providers.gradleProperty("tankobon.code").getOrElse("1").toInt()
    versionName = "0.1.$versionCode"
  }

  signingConfigs {
    if (keys != null) {
      create("release") {
        storeFile = file(keys.getProperty("storeFile"))
        storePassword = keys.getProperty("password")
        keyAlias = keys.getProperty("alias")
        keyPassword = keys.getProperty("password")
      }
    }
  }

  // Compressed in the APK: it is downloaded from the releases, not made for each device by a store.
  packaging.jniLibs.useLegacyPackaging = true

  buildTypes {
    debug {
      applicationIdSuffix = ".debug"
      // The emulator's too.
      ndk.abiFilters += setOf("arm64-v8a", "x86_64")
    }
    release {
      ndk.abiFilters += setOf("arm64-v8a", "armeabi-v7a")
      isMinifyEnabled = true
      isShrinkResources = true
      proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "rules.pro")
      signingConfig = signingConfigs.findByName("release")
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

  // The logic is tested apart from Android; what it touches of it answers nothing.
  testOptions.unitTests.isReturnDefaultValues = true

  lint {
    abortOnError = true
    // Newer versions come all at once, with a newer SDK.
    disable += setOf("GradleDependency", "NewerVersionAvailable", "AndroidGradlePluginVersion", "OldTargetApi")
  }
}

kotlin {
  compilerOptions {
    jvmTarget = org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17
    optIn.addAll(
      "androidx.compose.material3.ExperimentalMaterial3Api",
      "androidx.compose.foundation.ExperimentalFoundationApi",
      "androidx.compose.foundation.layout.ExperimentalLayoutApi",
      "kotlinx.serialization.ExperimentalSerializationApi",
    )
  }
}

dependencies {
  // The sign-in in front of the server, security keys included, without its web page.
  implementation(project(":authelia"))
  implementation(platform("androidx.compose:compose-bom:2026.01.01"))
  implementation("androidx.compose.ui:ui")
  implementation("androidx.compose.foundation:foundation")
  implementation("androidx.compose.material3:material3")
  implementation("androidx.activity:activity-compose:1.12.4")
  implementation("androidx.lifecycle:lifecycle-runtime-compose:2.10.0")
  implementation("androidx.work:work-runtime-ktx:2.11.0")
  // Passkeys on the sign-in page.
  implementation("androidx.webkit:webkit:1.14.0")
  implementation("io.coil-kt.coil3:coil-compose:3.3.0")
  implementation("io.coil-kt.coil3:coil-network-okhttp:3.3.0")
  // libavif, by its own makers.
  implementation("org.aomedia.avif.android:avif:1.3.0.841110fd")
  // libjxl. The two it also asks for are for views, which this app has none of.
  implementation("io.github.awxkee:jxl-coder:2.6.1") {
    exclude("com.google.android.material")
    exclude("androidx.appcompat")
  }
  implementation("com.squareup.okhttp3:okhttp:4.12.0")
  implementation("org.jetbrains.kotlinx:kotlinx-serialization-json:1.9.0")
  implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.10.2")
  testImplementation("junit:junit:4.13.2")
}
