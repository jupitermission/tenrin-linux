//! `tenrin`: the system tool for Tenrin Linux, an Arch-based distribution.
//!
//! Exit codes: 0 success, 1 error, 2 usage error (from clap).
//! Every subcommand that reports data accepts `--json`; progress goes to
//! stderr so stdout stays machine-readable.

mod agent;
mod clipboard;
mod doctor;
mod keybinds;
mod layout;
mod migrate;
mod recovery_key;
mod reminder;
mod restore;
mod start_up;
mod sys;
mod text_size;
mod theme;
mod update;
mod words;

use anyhow::Result;
use clap::{CommandFactory, Parser, Subcommand};
use clap_complete::Shell;
use serde::Serialize;
use std::process::ExitCode;

#[derive(Parser)]
#[command(
    name = "tenrin",
    version,
    about = "System tool for Tenrin Linux, an Arch-based distribution"
)]
struct Cli {
    /// Print machine-readable JSON on stdout.
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Make a restore point, upgrade packages and run pending migrations.
    Update {
        /// Only run migrations; leave packages alone.
        #[arg(long)]
        skip_packages: bool,
        /// Don't make a restore point first (not recommended).
        #[arg(long)]
        no_restore_point: bool,
        /// Show what would happen without changing anything.
        #[arg(long)]
        dry_run: bool,
    },
    /// Remind you of something in some minutes, hours, days or weeks.
    ///
    /// tenrin reminder 30 minutes "Check the oven"
    /// tenrin reminder                lists them, numbered
    /// tenrin reminder cancel 1       (or: cancel all)
    #[command(verbatim_doc_comment)]
    Reminder {
        /// How long and what for; or "cancel" and a number, or "all".
        words: Vec<String>,
    },
    /// What you've copied: the last 500 texts and pictures, newest first.
    Clipboard {
        #[command(subcommand)]
        command: Option<ClipboardCommand>,
    },
    /// Show the text size, or change it everywhere.
    TextSize {
        /// 9, 10, 11, 12, 14, 16 or 20, or "bigger" or "smaller"; without
        /// it, prints the one in use.
        size: Option<String>,
        /// Record it but don't tell other apps.
        #[arg(long)]
        no_reload: bool,
    },
    /// See the themes on this computer, check one, or try one out in a folder.
    Theme {
        #[command(subcommand)]
        command: ThemeCommand,
    },
    /// Show the scrolling layout, or stack/unstack the focused window.
    Layout {
        /// "stack" to stack/unstack the focused window; without it, prints "scrolling".
        layout: Option<layout::Choice>,
        /// The workspace's number; without it, the one you're on.
        #[arg(long)]
        workspace: Option<u32>,
    },
    /// List, make or keep restore points.
    Restore {
        #[command(subcommand)]
        command: RestoreCommand,
    },
    /// Check, add or replace the disk encryption recovery key.
    RecoveryKey {
        #[command(subcommand)]
        command: RecoveryKeyCommand,
    },
    /// Check this computer can start next time, or repair what starts it.
    StartUp {
        #[command(subcommand)]
        command: StartUpCommand,
    },
    /// Play your radio stations: play, pause, next, volume, status, list,
    /// add, remove. Without a command, opens Radio.
    Radio {
        /// What to do, as `tenrin-radio help` lists it.
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Open Flea, the default file manager. Extra arguments are passed straight
    /// to `flea` (for example a folder path, `--select <path>`, or `--tui`).
    Files {
        /// Arguments forwarded to `flea`.
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Manage AI agents, accounts, usage meters and running sessions.
    /// Without a subcommand, opens the default agent in the terminal.
    Agent {
        #[command(subcommand)]
        command: Option<AgentCommand>,
    },
    /// Check the system is set up the way Tenrin expects.
    Doctor,
    /// List every keyboard shortcut that is bound now, yours included.
    Keybinds,
    /// Print the Tab-completion script for a shell (bash, zsh or fish).
    /// Tenrin's package installs these already.
    Completions {
        /// The shell to print it for.
        shell: Shell,
    },
}

#[derive(Subcommand)]
enum ThemeCommand {
    /// List the themes: Tenrin's, and yours in ~/.config/tenrin/themes.
    List,
    /// Check a theme has every colour, with nothing misspelt.
    Check {
        /// The theme's name, such as "Matte Black".
        theme: String,
    },
    /// Write the files a theme makes into a new folder. Your settings and the
    /// desktop stay as they are.
    Preview {
        /// The theme's name, such as "Matte Black".
        theme: String,
        /// A new or empty folder.
        folder: std::path::PathBuf,
    },
}

#[derive(Subcommand)]
enum ClipboardCommand {
    /// Copy one again, by its name in `tenrin clipboard --json`.
    Copy { id: String },
    /// Take one out of the history.
    Delete { id: String },
    /// Empty the history.
    Clear,
    /// Keep what's copied from now on.
    On,
    /// Keep nothing more; what's there stays until you clear it.
    Off,
    /// Keep what `wl-paste --watch` hands over (Tenrin's shell runs this).
    #[command(hide = true)]
    Store {
        #[arg(long)]
        picture: bool,
    },
}

#[derive(Subcommand)]
enum AgentCommand {
    /// Show running sessions, configured accounts, meters and auto-switch state.
    Status,
    /// Refresh usage meters and check 95 % auto-switch.
    Refresh {
        /// Skip network calls and evaluate cached meters only.
        #[arg(long)]
        cached: bool,
    },
    /// Manage agent accounts.
    Account {
        #[command(subcommand)]
        command: AgentAccountCommand,
    },
    /// Turn automatic switching at 95 % on or off.
    AutoSwitch {
        /// "on" or "off".
        state: String,
    },
    /// Open an agent in a terminal window.
    Launch {
        /// Agent id (e.g. claude, codex); without it, opens the default.
        agent: Option<String>,
        /// Switch to this account first.
        #[arg(long)]
        account: Option<String>,
        /// Working directory.
        #[arg(long)]
        dir: Option<std::path::PathBuf>,
        /// Starter prompt to pass to the agent.
        #[arg(long)]
        prompt: Option<String>,
    },
    /// Continue the last agent session on the active account (e.g. after auto-switch or restart).
    Resume {
        /// Agent id (defaults to the last switched or most recent agent).
        agent: Option<String>,
        /// Working directory (defaults to the last session's folder).
        #[arg(long)]
        dir: Option<std::path::PathBuf>,
        /// Optional follow-up prompt to pass on resume.
        #[arg(long)]
        prompt: Option<String>,
    },
    /// Start a guided Make session (plugin, app, game or wallpaper).
    Make {
        /// What to make.
        kind: agent::MakeKind,
    },
    /// Focus the terminal window of a running agent session.
    Focus {
        /// Process ID from `tenrin agent status`.
        pid: u32,
    },
    /// Clear the last-switch Undo notice without switching back.
    DismissUndo,
}

#[derive(Subcommand)]
enum AgentAccountCommand {
    /// List configured accounts.
    List,
    /// Add an account for an agent.
    Add {
        /// Agent id (claude, codex, gemini, antigravity, grok, opencode, aider, or a custom name).
        agent: String,
        /// Your label for this account (e.g. Personal, Work).
        name: String,
        /// Command to run for a custom agent.
        #[arg(long)]
        command: Option<String>,
        /// Open the agent in a terminal straight away to sign in.
        #[arg(long)]
        login: bool,
    },
    /// Switch the active account for an agent.
    Use {
        /// Agent id.
        agent: String,
        /// Account label.
        name: String,
    },
    /// Undo the last account switch.
    Undo,
    /// Remove an account from Tenrin (keeps your project files).
    Remove {
        /// Agent id.
        agent: String,
        /// Account label.
        name: String,
    },
}

#[derive(Subcommand)]
enum StartUpCommand {
    /// Check the start-up files are whole and match the installed kernel.
    Check {
        /// Only the exit code: for Tenrin asking itself again through sudo.
        #[arg(long, hide = true)]
        quiet: bool,
    },
    /// Make the start-up files again, then check them.
    Repair {
        #[arg(long, hide = true)]
        quiet: bool,
    },
    /// Before packages change (pacman's hook).
    #[command(hide = true)]
    Begin,
    /// After packages changed (pacman's hook).
    #[command(hide = true)]
    Finish,
    /// Wait for the desktop, then note that this system works (its service).
    #[command(hide = true)]
    Worked,
}

#[derive(Subcommand)]
enum RecoveryKeyCommand {
    /// Check whether a recovery key is enrolled on the encrypted disk.
    Status {
        /// Check this LUKS2 volume instead of the running root disk.
        #[arg(long)]
        device: Option<std::path::PathBuf>,
    },
    /// Add a recovery key to an encrypted disk that does not have one yet.
    #[command(alias = "create")]
    Add {
        /// Enrol on this LUKS2 volume instead of the running root disk.
        #[arg(long)]
        device: Option<std::path::PathBuf>,
    },
    /// Make a new recovery key and remove the previous one.
    Replace {
        /// Replace the key on this LUKS2 volume instead of the running root disk.
        #[arg(long)]
        device: Option<std::path::PathBuf>,
    },
}

#[derive(Subcommand)]
enum RestoreCommand {
    /// Print the running restore point's number (empty on a normal start).
    Current,
    /// Keep the restore point you started, with the restore tool's confirmation.
    Keep,
    /// List the restore points.
    List,
    /// Make a restore point now.
    Create {
        /// What the restore point is for.
        #[arg(long, default_value = "manual restore point")]
        description: String,
    },
}

fn print_json<T: Serialize>(value: &T) -> Result<()> {
    println!("{}", serde_json::to_string_pretty(value)?);
    Ok(())
}

fn start_up(command: &StartUpCommand, json: bool) -> Result<ExitCode> {
    let (problem, quiet) = match command {
        StartUpCommand::Check { quiet } => (start_up::check()?, *quiet),
        StartUpCommand::Repair { quiet } => (start_up::repair()?, *quiet),
        StartUpCommand::Begin => {
            start_up::begin()?;
            return Ok(ExitCode::SUCCESS);
        }
        StartUpCommand::Finish => {
            // pacman shows this among its own lines. Its answer would change
            // nothing: the packages are in already.
            if let Some(what) = start_up::finish()? {
                println!("Don't restart yet. {what} To put it right: tenrin start-up repair");
            }
            return Ok(ExitCode::SUCCESS);
        }
        StartUpCommand::Worked => {
            start_up::note_worked(std::time::Duration::from_secs(600))?;
            return Ok(ExitCode::SUCCESS);
        }
    };
    if json {
        print_json(&serde_json::json!({ "ok": problem.is_none(), "problem": problem }))?;
    } else if !quiet {
        match &problem {
            None => println!("✓ This computer is ready to start"),
            Some(what) if matches!(command, StartUpCommand::Repair { .. }) => println!(
                "✗ {what}\nThe repair didn't fix it. Run `tenrin update`. If that doesn't help \
                 either, restart and choose a restore point in the boot menu."
            ),
            Some(what) => {
                println!("✗ {what}\nDon't restart yet. To put it right: tenrin start-up repair")
            }
        }
    }
    Ok(if problem.is_none() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

fn recovery_key(command: &RecoveryKeyCommand, json: bool) -> Result<ExitCode> {
    match command {
        RecoveryKeyCommand::Status { device } => {
            let report = recovery_key::status(device.as_deref())?;
            if json {
                print_json(&report)?;
            } else if !report.encrypted {
                match &report.device {
                    Some(dev) => println!("{dev} is not encrypted with LUKS2."),
                    None => println!("This system's root disk is not encrypted with LUKS2."),
                }
            } else if report.has_recovery_key {
                let slots = report
                    .recovery_slots
                    .iter()
                    .map(u32::to_string)
                    .collect::<Vec<_>>()
                    .join(", ");
                println!(
                    "✓ Recovery key is set on {} (slot {slots}).",
                    report.device.as_deref().unwrap_or("root disk")
                );
                println!("  To replace it: tenrin recovery-key replace");
            } else {
                println!(
                    "! No recovery key is set on {}.",
                    report.device.as_deref().unwrap_or("root disk")
                );
                println!("  To add one: tenrin recovery-key add");
            }
        }
        RecoveryKeyCommand::Add { device } => {
            if json {
                anyhow::bail!(
                    "For safety, `tenrin recovery-key add` doesn't print recovery keys as JSON."
                );
            }
            recovery_key::add(device.as_deref())?;
        }
        RecoveryKeyCommand::Replace { device } => {
            if json {
                anyhow::bail!(
                    "For safety, `tenrin recovery-key replace` doesn't print recovery keys as JSON."
                );
            }
            recovery_key::replace(device.as_deref())?;
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn run(cli: Cli) -> Result<ExitCode> {
    // Completions need nothing from the system (the package makes them while
    // it's being built), so they come before anything else is read.
    if let Command::Completions { shell } = cli.command {
        clap_complete::generate(shell, &mut Cli::command(), "tenrin", &mut std::io::stdout());
        return Ok(ExitCode::SUCCESS);
    }
    // pacman's hooks, services and recovery shells may run without HOME.
    if let Command::StartUp { command } = &cli.command {
        return start_up(command, cli.json);
    }
    if let Command::RecoveryKey { command } = &cli.command {
        return recovery_key(command, cli.json);
    }
    let paths = tenrin_core::paths::Paths::from_env()?;
    let json = cli.json;
    match cli.command {
        Command::Update {
            skip_packages,
            no_restore_point,
            dry_run,
        } => {
            let report = update::run(
                &paths,
                update::Options {
                    skip_packages,
                    no_restore_point,
                    dry_run,
                },
            )?;
            if json {
                print_json(&report)?;
            } else {
                let verb = if report.dry_run { "Would run" } else { "Ran" };
                if let Some(n) = report.snapshot {
                    println!("✓ Restore point {n} made");
                }
                if !report.keyrings.is_empty() {
                    let checks = if report.dry_run {
                        "Would check"
                    } else {
                        "Checked"
                    };
                    println!(
                        "✓ {checks} the signing keys: {}",
                        report.keyrings.join(", ")
                    );
                }
                println!("✓ Packages: {}", report.packages);
                if report.migrations.ran.is_empty() {
                    println!("✓ No migrations to run");
                } else {
                    println!(
                        "✓ {verb} {}: {}",
                        words::count(report.migrations.ran.len(), "migration", "migrations"),
                        report.migrations.ran.join(", ")
                    );
                }
                for bad in &report.migrations.invalid {
                    println!("! Ignored badly named migration {bad}");
                }
            }
        }
        Command::Clipboard { command } => {
            match &command {
                None => {}
                Some(ClipboardCommand::Copy { id }) => clipboard::copy(&paths, id)?,
                Some(ClipboardCommand::Delete { id }) => clipboard::delete(&paths, id)?,
                Some(ClipboardCommand::Clear) => {
                    clipboard::clear(&paths)?;
                }
                Some(ClipboardCommand::On) => clipboard::switch(&paths, true)?,
                Some(ClipboardCommand::Off) => clipboard::switch(&paths, false)?,
                Some(ClipboardCommand::Store { picture }) => {
                    clipboard::store_from_watch(&paths, *picture)?;
                    return Ok(ExitCode::SUCCESS);
                }
            }
            let report = clipboard::list(&paths);
            if json {
                print_json(&report)?;
            } else if command.is_none() {
                for c in &report.copies {
                    let said = if c.kind == "picture" {
                        format!("A picture, {} kB", c.bytes.div_ceil(1000))
                    } else {
                        c.preview.chars().take(100).collect()
                    };
                    println!("{said}");
                }
                if report.copies.is_empty() {
                    println!("Nothing copied yet.");
                }
            } else {
                println!(
                    "✓ Clipboard history is {}, with {}",
                    if report.on { "on" } else { "off" },
                    words::count(report.copies.len(), "copy", "copies")
                );
            }
        }
        Command::Reminder { words } => {
            let report = reminder::run(&paths, &words)?;
            if json {
                print_json(&report)?;
            } else if let Some(r) = &report.set {
                println!("✓ Reminder set for {}", &r.when[..16]);
            } else if words.is_empty() {
                if report.reminders.is_empty() {
                    println!(
                        "No reminders set. Set one: tenrin reminder 30 minutes \"Check the oven\""
                    );
                }
                for (i, r) in report.reminders.iter().enumerate() {
                    println!("{}  {}  {}", i + 1, &r.when[..16], r.what);
                }
            } else {
                for r in &report.cancelled {
                    println!("✓ Cancelled: {}  {}", &r.when[..16], r.what);
                }
            }
        }
        Command::TextSize { size, no_reload } => {
            let report = text_size::run(&paths, size.as_deref(), !no_reload)?;
            if json {
                print_json(&report)?;
            } else if size.is_none() {
                println!("{}", report.text_size);
            } else {
                println!("✓ Text size {}", report.text_size);
                for r in &report.reloads {
                    println!("  {}: {}", r.app, r.detail);
                }
                println!("  Terminal windows opened from now on use it too.");
            }
        }
        Command::Theme { command } => return theme::run(&paths, &command, json),
        Command::Layout { layout, workspace } => {
            let report = layout::run(&paths, layout, workspace)?;
            if json {
                print_json(&report)?;
            } else {
                println!("{}", report.layout);
            }
        }
        Command::Restore { command } => match command {
            RestoreCommand::Current => {
                let current = restore::current()?;
                if json {
                    print_json(&serde_json::json!({ "restore_point": current }))?;
                } else if let Some(n) = current {
                    println!("{n}");
                }
            }
            RestoreCommand::Keep => restore::keep()?,
            RestoreCommand::List => {
                if let Some(raw) = restore::list(json)? {
                    print!("{raw}");
                }
            }
            RestoreCommand::Create { description } => {
                let n = restore::create(&description)?;
                if json {
                    print_json(&serde_json::json!({ "snapshot": n, "description": description }))?;
                } else {
                    println!("✓ Restore point {n} made");
                }
            }
        },
        Command::Completions { .. } | Command::StartUp { .. } | Command::RecoveryKey { .. } => {} // done above
        Command::Radio { mut args } => {
            // Radio is its own program; this hands it the words, and --json.
            if json {
                args.push("--json".into());
            }
            use std::os::unix::process::CommandExt;
            let err = std::process::Command::new("tenrin-radio")
                .args(&args)
                .exec();
            anyhow::bail!("Radio didn't start: {err}. Is tenrin-radio installed?");
        }
        Command::Files { args } => {
            let _ = json;
            use std::os::unix::process::CommandExt;
            let err = std::process::Command::new("flea").args(&args).exec();
            anyhow::bail!("Flea didn't start: {err}. Is tenrin-flea installed?");
        }
        Command::Agent { command } => match command {
            None => {
                let launched = agent::launch(&paths, None, None, None, None)?;
                if json {
                    print_json(&serde_json::json!({ "launched": launched }))?;
                } else {
                    println!("✓ Opened {}", agent::label_for(&launched));
                }
            }
            Some(AgentCommand::Status) => {
                let report = agent::status(&paths);
                if json {
                    print_json(&report)?;
                } else {
                    println!(
                        "{}, {}",
                        words::count(report.running_count, "session running", "sessions running"),
                        words::count(report.account_count, "account", "accounts"),
                    );
                    if let Some(sw) = &report.last_switch {
                        println!("! {} (run `tenrin agent account undo` to undo)", sw.reason);
                    }
                    for s in &report.sessions {
                        println!("  ● {} · {} (pid {})", s.agent_label, s.folder, s.pid);
                    }
                    for a in &report.accounts {
                        let mark = if a.active { "●" } else { " " };
                        let sess = a
                            .session_percent
                            .map(|p| format!("{p} %"))
                            .unwrap_or_else(|| "--".into());
                        let week = a
                            .weekly_percent
                            .map(|p| format!("{p} %"))
                            .unwrap_or_else(|| "--".into());
                        println!(
                            "  {mark} {} · {}  session {sess} · weekly {week}",
                            a.agent_label, a.name
                        );
                    }
                    if report.accounts.is_empty() {
                        println!(
                            "No accounts set up yet. Add one: tenrin agent account add claude Personal"
                        );
                    }
                }
            }
            Some(AgentCommand::Refresh { cached }) => {
                let report = agent::refresh(&paths, cached)?;
                if json {
                    print_json(&report)?;
                } else {
                    println!(
                        "✓ Checked {}",
                        words::count(report.refreshed, "account", "accounts")
                    );
                    for sw in &report.switched {
                        println!(
                            "! Auto-switched {} to {}",
                            agent::label_for(&sw.agent),
                            sw.to
                        );
                    }
                }
            }
            Some(AgentCommand::Account { command }) => match command {
                AgentAccountCommand::List => {
                    let report = agent::status(&paths);
                    if json {
                        print_json(&report.accounts)?;
                    } else if report.accounts.is_empty() {
                        println!("No accounts set up yet.");
                    } else {
                        for a in &report.accounts {
                            let mark = if a.active { "●" } else { " " };
                            println!("{mark} {} · {}", a.agent_label, a.name);
                        }
                    }
                }
                AgentAccountCommand::Add {
                    agent: ag,
                    name,
                    command: cmd,
                    login,
                } => {
                    let report = agent::account_add(&paths, &ag, &name, cmd.as_deref(), login)?;
                    if json {
                        print_json(&report)?;
                    } else {
                        println!("✓ Added {} ({})", name, agent::label_for(&ag));
                    }
                }
                AgentAccountCommand::Use { agent: ag, name } => {
                    let sw = agent::account_use(&paths, &ag, &name, false, None)?;
                    if json {
                        print_json(&sw)?;
                    } else {
                        println!("✓ {} now uses {}", agent::label_for(&sw.agent), sw.to);
                    }
                }
                AgentAccountCommand::Undo => {
                    let sw = agent::account_undo(&paths)?;
                    if json {
                        print_json(&sw)?;
                    } else {
                        println!(
                            "✓ Switched {} back to {}",
                            agent::label_for(&sw.agent),
                            sw.to
                        );
                    }
                }
                AgentAccountCommand::Remove { agent: ag, name } => {
                    let report = agent::account_remove(&paths, &ag, &name)?;
                    if json {
                        print_json(&report)?;
                    } else {
                        println!("✓ Removed {} ({})", name, agent::label_for(&ag));
                    }
                }
            },
            Some(AgentCommand::AutoSwitch { state }) => {
                let enabled = match state.to_ascii_lowercase().as_str() {
                    "on" | "yes" | "true" => true,
                    "off" | "no" | "false" => false,
                    _ => anyhow::bail!("say 'on' or 'off'"),
                };
                let report = agent::set_auto_switch(&paths, enabled)?;
                if json {
                    print_json(&report)?;
                } else {
                    println!(
                        "✓ Auto-switch at 95 % is {}",
                        if report.auto_switch { "on" } else { "off" }
                    );
                }
            }
            Some(AgentCommand::Launch {
                agent: ag,
                account,
                dir,
                prompt,
            }) => {
                let launched = agent::launch(
                    &paths,
                    ag.as_deref(),
                    account.as_deref(),
                    dir.as_deref(),
                    prompt.as_deref(),
                )?;
                if json {
                    print_json(&serde_json::json!({ "launched": launched }))?;
                } else {
                    println!("✓ Opened {}", agent::label_for(&launched));
                }
            }
            Some(AgentCommand::Resume {
                agent: ag,
                dir,
                prompt,
            }) => {
                let resumed =
                    agent::resume(&paths, ag.as_deref(), dir.as_deref(), prompt.as_deref())?;
                if json {
                    print_json(&resumed)?;
                } else {
                    println!("✓ Resumed {} in {}", resumed.agent_label, resumed.folder);
                }
            }
            Some(AgentCommand::Make { kind }) => {
                let prompt = agent::make_prompt(kind);
                let launched = agent::launch(&paths, None, None, None, Some(prompt))?;
                if json {
                    print_json(
                        &serde_json::json!({ "launched": launched, "make": format!("{kind:?}").to_lowercase() }),
                    )?;
                } else {
                    println!(
                        "✓ Opened {} to make a {:?}",
                        agent::label_for(&launched),
                        kind
                    );
                }
            }
            Some(AgentCommand::Focus { pid }) => {
                let addr = agent::focus_session(&paths, pid)?;
                if json {
                    print_json(&serde_json::json!({ "pid": pid, "window_address": addr }))?;
                } else {
                    println!("✓ Focused session {pid}");
                }
            }
            Some(AgentCommand::DismissUndo) => {
                agent::dismiss_undo(&paths)?;
                if json {
                    print_json(&serde_json::json!({ "dismissed": true }))?;
                } else {
                    println!("✓ Cleared undo notice");
                }
            }
        },
        Command::Keybinds => {
            let binds = keybinds::list()?;
            if json {
                print_json(&binds)?;
            } else {
                print!("{}", keybinds::render(&binds, sys::terminal_columns()));
            }
        }
        Command::Doctor => {
            let checks = doctor::run(&paths);
            let failed = checks.iter().any(|c| c.status == doctor::Status::Fail);
            if json {
                print_json(&checks)?;
            } else {
                for c in &checks {
                    let mark = match c.status {
                        doctor::Status::Ok => "✓",
                        doctor::Status::Warn => "!",
                        doctor::Status::Fail => "✗",
                    };
                    println!("{mark} {:<18} {}", c.name, c.detail);
                }
            }
            if failed {
                return Ok(ExitCode::FAILURE);
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let json = cli.json;
    match run(cli) {
        Ok(code) => code,
        Err(e) => {
            if json {
                println!("{}", serde_json::json!({ "error": format!("{e:#}") }));
            } else {
                eprintln!("error: {e:#}");
            }
            ExitCode::FAILURE
        }
    }
}
