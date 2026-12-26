//! Try the library by hand, inside Hyprland or Niri:
//!
//!   cargo run --example desktop                       what is there now
//!   cargo run --example desktop follow                again after each change
//!   cargo run --example desktop shortcuts
//!   cargo run --example desktop focus-workspace ID
//!   cargo run --example desktop focus-window ID
//!   cargo run --example desktop close-window ID

use std::io::Write;
use std::ops::ControlFlow;
use tenrin_compositor::{detect, Action, Update, WindowId, WorkspaceId};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let compositor = detect()?;
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args[..] {
        [] => println!("{}", serde_json::to_string(&compositor.read()?)?),
        ["shortcuts"] => println!("{}", serde_json::to_string(&compositor.shortcuts()?)?),
        ["follow"] => compositor.follow(&mut |update| {
            let line = match update {
                Update::Desktop(d) => serde_json::to_string(&d).expect("plain data"),
                Update::Lost { tries, why } => format!("lost {tries}: {why}"),
            };
            match writeln!(std::io::stdout(), "{line}") {
                Ok(()) => ControlFlow::Continue(()),
                Err(_) => ControlFlow::Break(()),
            }
        }),
        ["focus-workspace", id] => {
            compositor.act(&Action::FocusWorkspace(WorkspaceId(id.into())))?
        }
        ["focus-window", id] => compositor.act(&Action::FocusWindow(WindowId(id.parse()?)))?,
        ["close-window", id] => compositor.act(&Action::CloseWindow(WindowId(id.parse()?)))?,
        _ => return Err("see the top of examples/desktop.rs".into()),
    }
    Ok(())
}
