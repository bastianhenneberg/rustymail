pluginManagement {
    repositories {
        google()
        mavenCentral()
        gradlePluginPortal()
    }
}
dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        google()
        mavenCentral()
        // Nur die Kotlin-Hälfte von rustls-platform-verifier: Die Rust-Hälfte
        // prüft Zertifikate über Androids eigenen Prüfer und ruft dafür diese
        // Klassen. Die Kiste veröffentlicht sie nur hier, nicht bei Maven Central.
        maven {
            url = uri("https://github.com/rustls/rustls-platform-verifier/raw/maven-archive/android-release-support/maven/")
            content { includeGroup("org.rustls") }
        }
    }
}
rootProject.name = "rustymail"
include(":app", ":core")
