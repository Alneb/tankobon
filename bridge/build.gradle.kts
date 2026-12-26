// The extension sidecar: Suwayomi's Android compatibility layer and extension API (vendored, MPL-2.0; see
// VENDORED.md) plus tankobon's own small JSON-lines server (src/main/kotlin/tankobon). Built as one jar.
// Versions follow Suwayomi's gradle/libs.versions.toml at the vendored commit.

plugins {
    kotlin("jvm") version "2.4.21"
    kotlin("plugin.serialization") version "2.4.21"
    application
}

// Bytecode for Java 21 (the image's runtime), whichever JDK builds it.
kotlin { compilerOptions { jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_21) } }

java {
    sourceCompatibility = JavaVersion.VERSION_21
    targetCompatibility = JavaVersion.VERSION_21
}

tasks.withType<JavaCompile> { options.release.set(21) }

application { mainClass.set("tankobon.bridge.MainKt") }

val okhttp = "5.5.1" // locked by the extensions
val coroutines = "1.11.0"
val serialization = "1.13.0"
val dex2jar = "2.4.39"
val twelvemonkeys = "3.15.3"

dependencies {
    implementation(kotlin("reflect"))
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-core:$coroutines")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-jdk8:$coroutines")
    implementation("org.jetbrains.kotlinx:kotlinx-serialization-json:$serialization")
    implementation("org.jetbrains.kotlinx:kotlinx-serialization-json-okio:$serialization")
    implementation("org.jetbrains.kotlinx:kotlinx-serialization-protobuf:$serialization")
    implementation("io.github.pdvrieze.xmlutil:core:1.0.2")
    implementation("io.github.pdvrieze.xmlutil:serialization-jvm:1.0.2")
    implementation("io.insert-koin:koin-core:4.2.2")
    implementation("com.github.null2264:injekt-koin:ee267b2e27")
    implementation("org.slf4j:slf4j-api:2.0.20")
    implementation("ch.qos.logback:logback-classic:1.6.8") // to stderr (logback.xml); stdout is the wire
    implementation("io.github.oshai:kotlin-logging-jvm:8.0.7")
    implementation("io.reactivex:rxjava:1.3.8")
    implementation("org.jsoup:jsoup:1.24.1")
    implementation("com.typesafe:config:1.4.10")
    implementation("io.github.config4k:config4k:0.7.0")
    implementation("com.fasterxml.jackson.core:jackson-annotations:2.23")

    implementation("com.squareup.okhttp3:okhttp:$okhttp")
    implementation("com.squareup.okhttp3:logging-interceptor:$okhttp")
    implementation("com.squareup.okhttp3:okhttp-dnsoverhttps:$okhttp")
    implementation("com.squareup.okhttp3:okhttp-brotli:$okhttp")
    implementation("com.squareup.okhttp3:okhttp-zstd:$okhttp")
    implementation("com.squareup.okio:okio:3.18.2")

    implementation("de.femtopedia.dex2jar:dex-translator:$dex2jar")
    implementation("de.femtopedia.dex2jar:dex-tools:$dex2jar")
    implementation("org.ow2.asm:asm:9.11.1")
    implementation("net.dongliu:apk-parser:2.6.10")
    implementation("com.github.Aliucord:axml:ed26565eb0")
    implementation("com.github.gpanther:java-nat-sort:natural-comparator-1.1")
    implementation("org.apache.commons:commons-compress:1.28.0")

    // Android API stubs; the classes extensions call are reimplemented in src/main/java.
    implementation("com.github.Suwayomi:android-jar:1.0.0")
    compileOnly("xmlpull:xmlpull:1.1.3.4a")
    compileOnly("com.android.tools.build:apksig:9.5.2")
    compileOnly("androidx.annotation:annotation:1.11.0")
    // No JavaScript engine here: app.cash.quickjs.QuickJs asks the server, which runs QuickJS (see Host.kt).
    implementation("com.russhwolf:multiplatform-settings-jvm:1.3.0")
    implementation("com.russhwolf:multiplatform-settings-serialization-jvm:1.3.0")
    implementation("com.ibm.icu:icu4j:79.1")
    implementation("com.twelvemonkeys.imageio:imageio-jpeg:$twelvemonkeys")
    implementation("com.twelvemonkeys.imageio:imageio-webp:$twelvemonkeys")
    implementation("com.github.usefulness:webp-imageio:0.11.0")
    implementation("org.bouncycastle:bcprov-jdk18on:1.87")
    // No KCEF/Chromium: WebView-based extensions fail with a clear error instead (FlareSolverr covers Cloudflare).
    compileOnly("org.jetbrains.intellij.deps.jcef:jcef:144.0.15-g72717cf-chromium-144.0.7559.172-api-1.21-262-b37")

    testImplementation(kotlin("test-junit5"))
}

// The sidecar as a folder: tankobon-bridge.jar (runs with `java -jar`) next to lib/ with every dependency. Not one
// fat jar: GraalJS (Truffle) does not survive being merged, and separate jars keep service files intact.
val runtimeJars = configurations.runtimeClasspath.map { c -> c.filter { it.name.endsWith(".jar") } }

tasks.jar {
    archiveFileName.set("tankobon-bridge.jar")
    manifest {
        attributes(
            "Main-Class" to "tankobon.bridge.MainKt",
            "Class-Path" to runtimeJars.get().joinToString(" ") { "lib/${it.name}" },
        )
    }
}

val dist by tasks.registering(Sync::class) {
    into(layout.buildDirectory.dir("bridge"))
    from(tasks.jar)
    into("lib") { from(runtimeJars) }
}

tasks.test { useJUnitPlatform() }
