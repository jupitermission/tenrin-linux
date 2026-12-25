//! What `tenrin-installer` does with its arguments.
use std::process::ExitCode;

const USAGE: &str = if cfg!(feature = "rehearsal-hooks") {
    "usage: tenrin-installer --preview [--fail]"
} else {
    "usage: tenrin-installer"
};

/// 0 when all went well, 1 for an error and 2 for arguments it doesn't know.
pub fn main() -> ExitCode {
    let mut all_args = std::env::args_os();
    let invoked_as = all_args
        .next()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let args = all_args
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    let args = args.iter().map(String::as_str).collect::<Vec<_>>();
    let reset_name = invoked_as
        .rsplit('/')
        .next()
        .is_some_and(|name| name == "tenrin-reset-password");
    let done = match command(&args, reset_name) {
        Some(done) => done,
        None => {
            if !reset_name && args.first() != Some(&"reset-password") {
                eprintln!("{USAGE}");
            }
            return ExitCode::from(2);
        }
    };
    match done {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("{error:#}");
            ExitCode::FAILURE
        }
    }
}

/// This build has only the preview in it: nothing here can install.
#[cfg(feature = "rehearsal-hooks")]
fn command(args: &[&str], _reset_name: bool) -> Option<anyhow::Result<bool>> {
    let play = match args {
        ["--preview"] => crate::preview::Play::Success,
        ["--preview", "--fail"] => crate::preview::Play::Failure,
        // For the test that a crash still puts the terminal back.
        ["--preview", "--crash"] => crate::preview::Play::Crash,
        _ => return None,
    };
    Some(crate::preview::run(play))
}

#[cfg(not(feature = "rehearsal-hooks"))]
fn command(args: &[&str], reset_name: bool) -> Option<anyhow::Result<bool>> {
    if reset_name {
        return crate::reset_password::run_cli(args);
    }
    match args {
        [] => Some(crate::live::run()),
        // The root half, started by the screens through sudo.
        ["install"] => Some(Ok(crate::worker::install())),
        ["keyboard", layout] => Some(crate::worker::keyboard(layout).map(|()| true)),
        ["reset-password", rest @ ..] => crate::reset_password::run_cli(rest),
        _ => None,
    }
}
