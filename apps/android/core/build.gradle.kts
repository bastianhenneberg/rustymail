// Der Rust-Kern, wie die App ihn sieht: die Kotlin-Bindings, die UniFFI aus
// mail-ffi erzeugt, und die .so dazu — beide macht ../build.sh bei jedem Bau
// neu. Hier ist nichts von Hand geschrieben; deshalb laufen ktlint, detekt und
// allWarningsAsErrors der App hier nicht. Lint schon, über die App.
plugins {
    id("com.android.library")
}

/**
 * Die Kotlin-Hälfte von rustls-platform-verifier muss genau zur Rust-Hälfte
 * passen, die im Kern steckt: Die Fassung steht deshalb nicht hier, sondern
 * wird aus dem Cargo.lock gelesen (Paket rustls-platform-verifier-android).
 */
val verifierFassung: String =
    rootProject
        .file("../../Cargo.lock")
        .readText()
        .let { Regex("""name = "rustls-platform-verifier-android"\nversion = "([^"]+)"""").findAll(it) }
        .map { it.groupValues[1] }
        .maxByOrNull { fassung -> fassung.split('.').fold(0) { summe, teil -> summe * 1000 + teil.toInt() } }
        ?: error("rustls-platform-verifier-android fehlt im Cargo.lock")

android {
    namespace = "de.rustymail.core"
    compileSdk = 37

    defaultConfig {
        minSdk = 29
        // JNA, die Bindings und der Zertifikatsprüfer — in jeder App, die mit R8 schrumpft.
        consumerProguardFiles("consumer-rules.pro")
    }

    sourceSets["main"].kotlin.directories.add("build/generated/uniffi")
    sourceSets["main"].jniLibs.directories.add("build/generated/jniLibs")
}

dependencies {
    // Die Bindings rufen die Rust-Bibliothek über JNA; `@aar` bringt JNAs nativen Teil.
    api("net.java.dev.jna:jna:5.19.1@aar")
    // Der erzeugte Cleaner ist mit @RequiresApi markiert.
    implementation("androidx.annotation:annotation:1.11.0")
    // Die suspend-Funktionen der Bindings.
    api("org.jetbrains.kotlinx:kotlinx-coroutines-core:1.11.0")
    implementation("org.rustls:rustls-platform-verifier:$verifierFassung")
}
