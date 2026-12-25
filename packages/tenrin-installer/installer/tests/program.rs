//! The real program, where it must do nothing but say so: when it refuses (as
//! with Secure Boot on), or is started wrongly, as an ordinary user.
#![cfg(not(feature = "rehearsal-hooks"))]
mod common;
use common::{assert_put_back, Terminal};
use std::process::{Command, Output, Stdio};

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_tenrin-installer"))
        .args(args)
        .env_clear()
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

#[test]
fn has_no_preview() {
    for args in [&["--preview"][..], &["--preview", "--fail"], &["--help"]] {
        let out = run(args);
        assert_eq!(out.status.code(), Some(2));
        assert_eq!(out.stderr, b"usage: tenrin-installer\n");
    }
}

#[test]
fn stops_before_the_first_question_when_secure_boot_is_on() {
    // Four attribute bytes, then 1: on.
    let on = [6, 0, 0, 0, 1];
    let file = "/sys/firmware/efi/efivars/SecureBoot-8be4df61-93ca-11d2-aa0d-00e098032b8c";
    let Some(mut t) = Terminal::run_faking(file, &on, &[], 80, 24) else {
        eprintln!("skipped: can't fake the Secure Boot setting here");
        return;
    };
    let before = t.before.clone();
    t.see("Secure Boot is on.");
    t.see("Nothing on this computer has been changed.");
    assert!(!t.text().contains("Which keyboard"));
    t.press("\r");
    assert_eq!(t.end().code(), Some(1));
    assert_eq!(t.settings(), before);
    assert_put_back(&t.raw);
}

#[test]
fn needs_a_terminal() {
    let out = run(&[]);
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("needs a terminal"));
}

#[test]
fn the_root_half_refuses_in_its_own_words() {
    let out = run(&["install"]);
    assert_eq!(out.status.code(), Some(1));
    let said = String::from_utf8(out.stdout).unwrap();
    assert_eq!(said.lines().count(), 1);
    assert!(said.starts_with(r#"{"event":"failed","doing":"check","disk":"unchanged","reason":"#));
    let out = run(&["keyboard", "xx"]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(out.stderr, b"Unknown keyboard layout: xx\n");
    let out = run(&["reset-password", "--help"]);
    assert_eq!(out.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&out.stdout).contains("tenrin-reset-password"));
    let out = run(&["reset-password", "--unknown"]);
    assert_eq!(out.status.code(), Some(2));
}
