//! The whole conversation in a made-up terminal, on made-up disks.
mod common;
use common::{assert_put_back, Terminal};

const DONE: &str = "Done. Take out the USB stick and press Enter to restart.";

/// Up to the last question, on the second disk.
fn answer(t: &mut Terminal) {
    t.see("Which keyboard do you have?");
    t.see("1 of 5");
    t.press("\r");
    t.see("Which disk should Tenrin go on?");
    t.see("\u{258c} Nimbus 900 Pro, 1 TB \u{258c} NVMe, has Windows on it");
    t.see("Harbour T7, 512 GB USB, has Linux on it");
    t.press("\x1b[B\r");
    t.see("What's your name?");
    t.press("Éamon Test\r");
    t.see("eamon");
    t.press("\r");
    t.see("Choose a password");
    t.press("open sesame\r");
    t.press("open sesame\r");
    t.see("Erase Harbour T7, 512 GB and install Tenrin?");
    t.see("Model: Harbour T7");
    t.see("Serial: 2");
    t.see("Size: 512 GB (512,110,190,592 bytes)");
}

#[test]
fn answers_goes_back_and_installs() {
    let mut t = Terminal::run(&["--preview"], 100, 45);
    let before = t.before.clone();
    t.see("Preview: the disks are made up and nothing is written");
    t.see("\u{258c} English (UK)");
    // The mouse: a row, then the key's name at the bottom.
    t.click("Belgian (French)");
    t.see("\u{258c} Belgian (French)");
    t.press("azerty");
    t.see("azerty");
    t.click("Enter");
    t.see("2 of 5");
    t.press("\x1b");
    // Going back keeps the answer.
    t.see("\u{258c} Belgian (French)");
    assert_ne!(t.settings(), before);
    t.click("English (UK)");
    t.see("\u{258c} English (UK)");
    answer(&mut t);

    // Back to the first question and on again: the name is kept, the password
    // is asked for again.
    t.press("\x1b");
    t.see("Choose a password");
    t.press("\x1b");
    t.see("\u{c9}amon Test");
    t.press("\x1b");
    t.see("\u{258c} Harbour T7");
    t.see("Can't be used Pocket Stick, 64 GB This disk does not give a serial number");
    t.press("\x1b");
    t.see("1 of 5");
    t.press("\r");
    t.see("2 of 5");
    t.press("\r");
    t.see("3 of 5");
    t.press("\r\r");
    t.see("4 of 5");
    t.press("one thing\r");
    t.press("another\r");
    t.see("! The two passwords aren't the same.");
    t.press("one thing\r");
    t.see("5 of 5");

    // Smaller, then larger.
    for (columns, rows, words) in [
        (34, 18, "Size: 512 GB (512,110,190,592 bytes)"),
        (20, 10, "Type erase and press Enter"),
        (120, 40, "Erase Harbour T7, 512 GB and install Tenrin?"),
    ] {
        t.resize(columns, rows);
        t.see(words);
    }
    t.press("no\r");
    t.see("! Type the word erase first");
    t.press("\x7f\x7ferase\r");
    t.see("Installing Tenrin on Harbour T7, 512 GB");
    // Neither stops it.
    t.press("\x1b");
    t.press("\x03");
    t.see("! It can't be stopped now.");
    t.see("of 120");
    t.see(DONE);
    t.see("Recovery key");
    t.see("previewa-notareal-recovery-keyshown-");
    t.see("onlyhere-foratest-aaaaaaaa-aaaaaaaa");
    t.see("Write this down on paper");
    t.press("\r");
    assert_eq!(t.end().code(), Some(0));
    assert_eq!(t.settings(), before);
    assert_put_back(&t.raw);
    let said = String::from_utf8_lossy(&t.raw);
    assert!(said.ends_with("That was the preview. Nothing was written.\r\n"));
    for secret in ["sesame", "one thing", "another\r"] {
        assert!(!said.contains(secret));
    }
}

#[test]
fn a_failure_says_what_and_offers_another_try() {
    let mut t = Terminal::run(&["--preview", "--fail"], 80, 24);
    let before = t.before.clone();
    answer(&mut t);
    t.press("erase\r");
    t.see("Tenrin wasn't installed");
    t.see("What failed Installing the packages");
    t.see("pacman failed: error: failed to commit transaction");
    for _ in 0..20 {
        t.press("\x1b[B");
    }
    t.see("Harbour T7, 512 GB has been erased, and Tenrin isn't fully on it.");
    t.see("This installer window touched no other disk.");
    t.press("\r");
    t.see("\u{258c} Harbour T7");
    t.press("\x03");
    assert_eq!(t.end().code(), Some(0));
    assert_eq!(t.settings(), before);
    assert_put_back(&t.raw);
}

#[test]
fn the_terminal_is_put_back_however_it_ends() {
    for signal in [libc::SIGTERM, libc::SIGHUP, libc::SIGINT, libc::SIGQUIT] {
        let mut t = Terminal::run(&["--preview"], 80, 24);
        let before = t.before.clone();
        t.see("Type here to try it");
        assert_ne!(t.settings(), before);
        t.signal(signal);
        assert_eq!(t.end().code(), Some(128 + signal));
        assert_eq!(t.settings(), before);
        assert_put_back(&t.raw);
    }
    // Esc on the first question.
    let mut t = Terminal::run(&["--preview"], 80, 24);
    let before = t.before.clone();
    t.see("1 of 5");
    t.press("\x1b");
    assert_eq!(t.end().code(), Some(0));
    assert_eq!(t.settings(), before);
    assert_put_back(&t.raw);
    // A crash, whose words come after everything is put back.
    let mut t = Terminal::run(&["--preview", "--crash"], 80, 24);
    let before = t.before.clone();
    t.see("1 of 5");
    t.press("\r");
    assert_eq!(t.end().code(), Some(101));
    assert_eq!(t.settings(), before);
    assert_put_back(&t.raw);
    let said = String::from_utf8_lossy(&t.raw);
    assert!(said.rfind("?1049l") < said.find("The preview was asked to crash"));
}

/// This build can't install, even when asked as the screens would ask.
#[test]
fn the_preview_has_no_install_in_it() {
    for args in [
        &[][..],
        &["install"],
        &["keyboard", "gb"],
        &["--preview", "install"],
    ] {
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_tenrin-installer"))
            .args(args)
            .env_clear()
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(out.stdout.is_empty());
    }
}

/// Plain Linux text console (`TERM=linux`, 80x24, no compositor) completes the
/// full keyboard flow, hides passwords and puts the console back cleanly.
#[test]
fn plain_text_console_fallback_works_and_restores_terminal() {
    let mut t = Terminal::run_with_term("linux", &["--preview"], 80, 24);
    let before = t.before.clone();
    t.see("Which keyboard do you have?");
    t.see("1 of 5");
    t.press("\r");
    t.see("Which disk should Tenrin go on?");
    t.press("\x1b[B\r");
    t.see("What's your name?");
    t.press("Ada Lovelace\r");
    t.see("ada");
    t.press("\r");
    t.see("Choose a password");
    t.press("plain-console-secret!\r");
    t.press("plain-console-secret!\r");
    t.see("Erase Harbour T7, 512 GB and install Tenrin?");
    t.press("erase\r");
    t.see(DONE);
    t.see("Recovery key");
    t.press("\r");
    assert_eq!(t.end().code(), Some(0));
    assert_eq!(t.settings(), before);
    assert_put_back(&t.raw);
    let said = String::from_utf8_lossy(&t.raw);
    assert!(
        !said.contains("plain-console-secret!"),
        "Password appeared in plain-text console output"
    );
}

/// Short, mismatched and cancelled passwords (`Esc` and `Ctrl-C`) never echo
/// secrets, leave nothing written and restore the terminal cleanly.
#[test]
fn wrong_and_cancelled_passwords_leave_no_secrets_and_restore_terminal() {
    for term in ["foot", "linux"] {
        let mut t = Terminal::run_with_term(term, &["--preview"], 80, 24);
        let before = t.before.clone();
        t.see("1 of 5");
        t.press("\r");
        t.see("2 of 5");
        t.press("\x1b[B\r");
        t.see("3 of 5");
        t.press("Ada Lovelace\r\r");
        t.see("Choose a password");

        // Too short (< 8 characters).
        t.press("tiny123\r");
        t.see("at least 8 characters");

        // Mismatched confirmation.
        t.press("\x15tenrin-secret-first!\r");
        t.press("tenrin-secret-other!\r");
        t.see("The two passwords aren't the same.");

        // Esc mid-password cancels back to the previous step without keeping it.
        t.press("\x1b");
        t.see("What's your name?");
        t.press("\r\r");
        t.see("Choose a password");

        // Ctrl-C mid-password exits cleanly and puts the terminal back.
        t.press("tenrin-cancelled-secret!");
        t.press("\x03");
        assert_eq!(t.end().code(), Some(0), "term={term}");
        assert_eq!(t.settings(), before, "term={term}");
        assert_put_back(&t.raw);
        let said = String::from_utf8_lossy(&t.raw);
        for secret in [
            "tiny123",
            "tenrin-secret-first!",
            "tenrin-secret-other!",
            "tenrin-cancelled-secret!",
        ] {
            assert!(
                !said.contains(secret),
                "Secret {secret:?} leaked into PTY output (term={term})"
            );
        }
    }
}
