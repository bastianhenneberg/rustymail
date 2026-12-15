//! Die FFI-Hülle. Enthält keine Logik — nur das, was die Grenze braucht.
//!
//! Der Kern bleibt dadurch plattformneutral und auf einem gewöhnlichen
//! Rechner baubar und testbar: ohne NDK, ohne Xcode, ohne JVM.
//!
//! Bindings erzeugen (ohne irgendwas global zu installieren):
//!
//! ```sh
//! cargo build -p mail-ffi --release
//! cargo run -p mail-ffi --bin uniffi-bindgen -- generate \
//!     --library target/release/libmail_ffi.a \
//!     --language swift --out-dir bindings/swift/generated
//! cargo run -p mail-ffi --bin uniffi-bindgen -- generate \
//!     --library target/release/libmail_ffi.so \
//!     --language kotlin --out-dir bindings/kotlin/generated
//! ```
//!
//! Und die zwei Dinge, die beim Einbinden regelmäßig Zeit kosten:
//!
//! - **Der Simulator ist ein eigenes Ziel.** `aarch64-apple-ios` ist das
//!   Gerät, `aarch64-apple-ios-sim` der Simulator auf Apple Silicon.
//! - **Ein statischer CocoaPods-Pod linkt nicht**, er sammelt nur
//!   Objektdateien. `OTHER_LDFLAGS` gehört deshalb in
//!   `user_target_xcconfig`, nicht in `pod_target_xcconfig` — sonst kommen
//!   „Undefined symbols" aus einem Build, in dem sonst alles geklappt hat.

pub use mail_core::*;

/// Der Zertifikatsprüfer des Systems bekommt auf Android die JVM und den
/// App-Kontext — einmal beim Start, bevor irgendetwas ins Netz geht
/// (`mail_proto::tls`). Ohne das scheitert jede TLS-Verbindung zu einem
/// echten Server, und zwar erst auf dem Gerät.
///
/// Ein JNI-Einstieg und keine UniFFI-Funktion: UniFFI reicht weder die JVM
/// noch ein Java-Objekt durch. Gerufen von `de.rustymail.app.Tls.einrichten`.
/// Ein Fehler wird dort als `RuntimeException` geworfen; eine Panik fängt
/// `with_env` ab, bevor sie die JNI-Grenze erreicht.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_de_rustymail_app_Tls_einrichten<'aufrufer>(
    mut umgebung: jni::EnvUnowned<'aufrufer>,
    _klasse: jni::objects::JClass<'aufrufer>,
    kontext: jni::objects::JObject<'aufrufer>,
) {
    umgebung
        .with_env(|umgebung| rustls_platform_verifier::android::init_with_env(umgebung, kontext))
        .resolve::<jni::errors::ThrowRuntimeExAndDefault>();
}
