use std::process::ExitCode;

#[cfg(unix)]
fn main() -> ExitCode {
    rustymail_kanal::befehle::ausfuehren(std::env::args().skip(1).collect())
}

/// Die Kiste gehört zum Arbeitsbereich und muss deshalb überall bauen.
#[cfg(not(unix))]
fn main() -> ExitCode {
    eprintln!("rustymail-kanal gibt es nur unter Linux.");
    ExitCode::FAILURE
}
