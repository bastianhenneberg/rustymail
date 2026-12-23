//! The FFI shell. Contains no logic — only what the boundary needs.
//!
//! This keeps the core platform-neutral and buildable and testable on an
//! ordinary machine: without NDK, without Xcode, without JVM.
//!
//! Generating bindings (without installing anything globally):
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
//! And the two things that regularly cost time when integrating:
//!
//! - **The simulator is a target of its own.** `aarch64-apple-ios` is the
//!   device, `aarch64-apple-ios-sim` the simulator on Apple Silicon.
//! - **A static CocoaPods pod does not link**, it only collects object
//!   files. `OTHER_LDFLAGS` therefore belongs in `user_target_xcconfig`,
//!   not in `pod_target_xcconfig` — otherwise "Undefined symbols" come out
//!   of a build in which everything else worked.

pub use mail_core::*;

/// On Android the system's certificate verifier gets the JVM and the app
/// context — once at startup, before anything goes to the network
/// (`mail_proto::tls`). Without it every TLS connection to a real server
/// fails, and only on the device.
///
/// A JNI entry point and not a UniFFI function: UniFFI passes neither the
/// JVM nor a Java object through. Called by `de.rustymail.app.Tls.einrichten`.
/// An error is thrown there as a `RuntimeException`; a panic is caught by
/// `with_env` before it reaches the JNI boundary.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_de_rustymail_app_Tls_einrichten<'caller>(
    mut env: jni::EnvUnowned<'caller>,
    _class: jni::objects::JClass<'caller>,
    context: jni::objects::JObject<'caller>,
) {
    env.with_env(|env| rustls_platform_verifier::android::init_with_env(env, context))
        .resolve::<jni::errors::ThrowRuntimeExAndDefault>();
}
