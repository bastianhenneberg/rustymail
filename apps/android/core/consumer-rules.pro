# JNA (ohne eigene Regeln im AAR) liest seine Klassen und Structure-Unterklassen per Reflexion.
-keep class com.sun.jna.** { *; }
-keep class * extends com.sun.jna.Structure { *; }
# Die erzeugten Bindings (package_name aus crates/mail-core/uniffi.toml) werden über JNA gerufen.
-keep class de.rustymail.kern.** { *; }
-dontwarn java.awt.**
# Der Zertifikatsprüfer wird nur aus Rust über JNI gerufen; R8 sähe ihn als toten Code.
-keep, includedescriptorclasses class org.rustls.platformverifier.** { *; }
