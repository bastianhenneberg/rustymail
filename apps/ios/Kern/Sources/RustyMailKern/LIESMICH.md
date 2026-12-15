Hier legt `apps/ios/build.sh` die Swift-Bindings ab, die UniFFI aus
`libmail_ffi.a` erzeugt (`mail_core.swift`). Nicht von Hand ändern, nicht
einchecken: Bindings und Bibliothek müssen aus demselben Bau stammen, sonst
scheitert der erste Aufruf an den Prüfsummen.
