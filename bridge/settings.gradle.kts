rootProject.name = "tankobon-bridge"

pluginManagement {
    repositories {
        gradlePluginPortal()
        mavenCentral()
    }
}

dependencyResolutionManagement {
    repositories {
        mavenCentral()
        google()
        // A commit, not the branch: android-jar 1.0.0 is replaced in place when upstream's own code changes (VENDORED.md).
        maven("https://github.com/Suwayomi/Suwayomi-Server/raw/8d4db0594605e6567a39e4537564d9b5e7e90b7e/")
        maven("https://jitpack.io")
        maven("https://jogamp.org/deployment/maven")
        maven("https://packages.jetbrains.team/maven/p/ij/intellij-dependencies")
    }
}
