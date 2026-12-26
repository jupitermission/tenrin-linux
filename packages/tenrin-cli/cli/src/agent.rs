//! `tenrin agent`: manage terminal AI coding agents, accounts, usage meters,
//! running sessions and Make shortcuts.
//!
//! Config lives in `~/.config/tenrin/agents` (plain text, readable and editable
//! by hand; no agent is preset on a fresh install). Per-account cached meters,
//! last-switch Undo state and auth snapshots live under
//! `~/.local/state/tenrin/agents/` (0700). Tenrin never asks for, logs or
//! prints passwords or OAuth tokens — each agent runs its own sign-in directly
//! in the terminal.

use crate::sys;
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::env;
use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use tenrin_core::files;
use tenrin_core::paths::Paths;

const CONFIG_HEADING: &str =
    "# Your AI agents and accounts. `tenrin agent` manages this file, or edit by hand.\n";

/// Usage thresholds.
pub const WARN_PERCENT: u8 = 80;
pub const ERROR_PERCENT: u8 = 95;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgentSpec {
    pub id: &'static str,
    pub label: &'static str,
    pub binary: &'static str,
    pub supports_usage: bool,
    pub resume_args: &'static [&'static str],
}

pub const KNOWN_AGENTS: &[AgentSpec] = &[
    AgentSpec {
        id: "claude",
        label: "Claude Code",
        binary: "claude",
        supports_usage: true,
        resume_args: &["--continue"],
    },
    AgentSpec {
        id: "codex",
        label: "Codex",
        binary: "codex",
        supports_usage: true,
        resume_args: &["resume", "--last"],
    },
    AgentSpec {
        id: "gemini",
        label: "Gemini CLI",
        binary: "gemini",
        supports_usage: false,
        resume_args: &["--resume"],
    },
    AgentSpec {
        id: "antigravity",
        label: "Antigravity",
        binary: "agy",
        supports_usage: false,
        resume_args: &["--continue"],
    },
    AgentSpec {
        id: "grok",
        label: "Grok",
        binary: "grok",
        supports_usage: false,
        resume_args: &["--continue"],
    },
    AgentSpec {
        id: "opencode",
        label: "OpenCode",
        binary: "opencode",
        supports_usage: false,
        resume_args: &["--continue"],
    },
    AgentSpec {
        id: "aider",
        label: "Aider",
        binary: "aider",
        supports_usage: false,
        resume_args: &["--restore-chat-history"],
    },
];

pub fn spec_for(id: &str) -> Option<&'static AgentSpec> {
    KNOWN_AGENTS.iter().find(|s| s.id == id)
}

pub fn spec_for_binary(binary: &str) -> Option<&'static AgentSpec> {
    KNOWN_AGENTS.iter().find(|s| s.binary == binary)
}

/// Resolve a user-supplied agent name to its canonical id, allowing a built-in
/// binary name (such as `agy` -> `antigravity`) unless the user explicitly
/// configured a custom agent under that exact name.
pub fn resolve_agent_id(cfg: &Config, raw: &str) -> String {
    let id = raw.trim().to_ascii_lowercase();
    if cfg.commands.contains_key(&id)
        || cfg.resume_commands.contains_key(&id)
        || cfg.accounts.iter().any(|a| a.agent == id)
        || spec_for(&id).is_some()
    {
        return id;
    }
    if let Some(spec) = spec_for_binary(&id) {
        return spec.id.to_string();
    }
    id
}

pub fn label_for(id: &str) -> String {
    if let Some(s) = spec_for(id) {
        s.label.to_string()
    } else {
        let mut chars = id.chars();
        match chars.next() {
            Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
            None => "Agent".to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountEntry {
    pub agent: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub default_agent: Option<String>,
    pub auto_switch: bool,
    pub active: BTreeMap<String, String>,
    pub accounts: Vec<AccountEntry>,
    pub commands: BTreeMap<String, String>,
    pub resume_commands: BTreeMap<String, String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            default_agent: None,
            auto_switch: true,
            active: BTreeMap::new(),
            accounts: Vec::new(),
            commands: BTreeMap::new(),
            resume_commands: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct CachedUsage {
    pub session_percent: Option<u8>,
    pub session_resets_at: Option<String>,
    pub weekly_percent: Option<u8>,
    pub weekly_resets_at: Option<String>,
    pub checked_at: Option<String>,
    /// "ok", "unavailable" or "error"
    pub status: String,
    #[serde(default)]
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LastSwitch {
    pub agent: String,
    pub agent_label: String,
    pub from: String,
    pub to: String,
    pub reason: String,
    pub auto: bool,
    pub at: String,
    #[serde(default)]
    pub resume_dir: Option<String>,
    #[serde(default)]
    pub resume_folder: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LastSession {
    pub agent: String,
    pub agent_label: String,
    pub cwd: String,
    pub folder: String,
    pub at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ResumeReport {
    pub agent: String,
    pub agent_label: String,
    pub dir: String,
    pub folder: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct AccountStatus {
    pub agent: String,
    pub agent_label: String,
    pub name: String,
    pub active: bool,
    pub signed_in: bool,
    pub session_percent: Option<u8>,
    pub session_resets_at: Option<String>,
    pub weekly_percent: Option<u8>,
    pub weekly_resets_at: Option<String>,
    pub checked_at: Option<String>,
    pub meter_status: String,
    pub note: String,
    /// "normal", "warning" (>= 80 %), "error" (>= 95 %) or "unavailable"
    pub level: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct RunningSession {
    pub pid: u32,
    pub agent: String,
    pub agent_label: String,
    pub cwd: String,
    pub folder: String,
    pub window_address: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AvailableAgent {
    pub id: String,
    pub label: String,
    pub binary: String,
    pub installed: bool,
    pub supports_usage: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct StatusReport {
    pub default_agent: Option<String>,
    pub auto_switch: bool,
    pub running_count: usize,
    pub account_count: usize,
    pub highest_percent: Option<u8>,
    /// "normal", "warning" (>= 80 %) or "error" (>= 95 %)
    pub reading: String,
    pub sessions: Vec<RunningSession>,
    pub accounts: Vec<AccountStatus>,
    pub last_switch: Option<LastSwitch>,
    pub last_session: Option<LastSession>,
    pub available: Vec<AvailableAgent>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SwitchReport {
    pub agent: String,
    pub from: Option<String>,
    pub to: String,
    pub auto: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct RefreshReport {
    pub refreshed: usize,
    pub switched: Vec<SwitchReport>,
    pub status: StatusReport,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum MakeKind {
    Plugin,
    App,
    Game,
    Wallpaper,
}

pub fn valid_agent_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 32
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
        && id.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())
}

pub fn valid_account_name(name: &str) -> bool {
    let t = name.trim();
    !t.is_empty()
        && t.len() <= 48
        && !t.contains('|')
        && !t.contains('=')
        && !t.contains('\n')
        && !t.contains('\r')
        && !t.contains('/')
        && t != "."
        && t != ".."
}

/// Safe folder/file name derived from an account label.
pub fn account_slug(name: &str) -> String {
    let mut slug = String::new();
    for c in name.trim().chars() {
        if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
            slug.push(c.to_ascii_lowercase());
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let trimmed = slug.trim_matches('-');
    if trimmed.is_empty() {
        "account".to_string()
    } else {
        trimmed.to_string()
    }
}

pub fn parse_config(text: &str) -> Config {
    let mut cfg = Config::default();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, val)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let val = val.trim();
        if key == "default" && valid_agent_id(val) {
            cfg.default_agent = Some(val.to_string());
        } else if key == "auto_switch" {
            cfg.auto_switch = !matches!(val.to_ascii_lowercase().as_str(), "off" | "no" | "false");
        } else if let Some(agent) = key.strip_prefix("active.") {
            if valid_agent_id(agent) && valid_account_name(val) {
                cfg.active.insert(agent.to_string(), val.to_string());
            }
        } else if let Some(agent) = key.strip_prefix("command.") {
            if valid_agent_id(agent) && !val.is_empty() {
                cfg.commands.insert(agent.to_string(), val.to_string());
            }
        } else if let Some(agent) = key.strip_prefix("resume.") {
            if valid_agent_id(agent) && !val.is_empty() {
                cfg.resume_commands
                    .insert(agent.to_string(), val.to_string());
            }
        } else if key == "account" {
            if let Some((agent, name)) = val.split_once('|') {
                let agent = agent.trim();
                let name = name.trim();
                if valid_agent_id(agent)
                    && valid_account_name(name)
                    && !cfg
                        .accounts
                        .iter()
                        .any(|a| a.agent == agent && a.name.eq_ignore_ascii_case(name))
                {
                    cfg.accounts.push(AccountEntry {
                        agent: agent.to_string(),
                        name: name.to_string(),
                    });
                }
            }
        }
    }
    // Keep active entries aligned with existing accounts.
    cfg.active.retain(|agent, name| {
        cfg.accounts
            .iter()
            .any(|a| a.agent == *agent && a.name == *name)
    });
    for acc in &cfg.accounts {
        cfg.active
            .entry(acc.agent.clone())
            .or_insert_with(|| acc.name.clone());
    }
    if cfg.default_agent.is_none() {
        cfg.default_agent = cfg.accounts.first().map(|a| a.agent.clone());
    }
    cfg
}

pub fn render_config(cfg: &Config) -> String {
    let mut out = String::from(CONFIG_HEADING);
    if let Some(def) = &cfg.default_agent {
        out.push_str(&format!("default={def}\n"));
    }
    out.push_str(&format!(
        "auto_switch={}\n",
        if cfg.auto_switch { "on" } else { "off" }
    ));
    for (agent, active) in &cfg.active {
        out.push_str(&format!("active.{agent}={active}\n"));
    }
    for (agent, cmd) in &cfg.commands {
        out.push_str(&format!("command.{agent}={cmd}\n"));
    }
    for (agent, cmd) in &cfg.resume_commands {
        out.push_str(&format!("resume.{agent}={cmd}\n"));
    }
    for acc in &cfg.accounts {
        out.push_str(&format!("account={}|{}\n", acc.agent, acc.name));
    }
    out
}

pub fn load_config(paths: &Paths) -> Config {
    match fs::read_to_string(paths.agents_file()) {
        Ok(text) => parse_config(&text),
        Err(_) => Config::default(),
    }
}

pub fn save_config(paths: &Paths, cfg: &Config) -> Result<()> {
    files::write_if_changed(&paths.agents_file(), &render_config(cfg))?;
    Ok(())
}

fn ensure_private_dir(dir: &Path) -> Result<()> {
    fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
        .with_context(|| format!("setting permissions on {}", dir.display()))?;
    Ok(())
}

fn write_private_file(path: &Path, bytes: &[u8]) -> Result<()> {
    let dir = path.parent().context("path has no parent directory")?;
    ensure_private_dir(dir)?;
    let tmp = path.with_extension("tenrin-tmp");
    {
        let mut f = fs::File::create(&tmp)?;
        fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600))?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    fs::rename(&tmp, path)?;
    Ok(())
}

fn profile_dir(paths: &Paths, agent: &str, account: &str) -> PathBuf {
    paths
        .agents_state_dir()
        .join("profiles")
        .join(agent)
        .join(account_slug(account))
}

fn usage_file(paths: &Paths, agent: &str, account: &str) -> PathBuf {
    paths
        .agents_state_dir()
        .join("usage")
        .join(agent)
        .join(format!("{}.json", account_slug(account)))
}

fn last_switch_file(paths: &Paths) -> PathBuf {
    paths.agents_state_dir().join("last-switch.json")
}

fn last_session_file(paths: &Paths) -> PathBuf {
    paths.agents_state_dir().join("last-session.json")
}

fn per_agent_last_session_file(paths: &Paths, agent: &str) -> PathBuf {
    paths
        .agents_state_dir()
        .join("last-sessions")
        .join(format!("{}.json", account_slug(agent)))
}

fn read_last_session(paths: &Paths) -> Option<LastSession> {
    fs::read_to_string(last_session_file(paths))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
}

fn read_last_session_for(paths: &Paths, agent: &str) -> Option<LastSession> {
    fs::read_to_string(per_agent_last_session_file(paths, agent))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .or_else(|| read_last_session(paths).filter(|s| s.agent == agent))
}

fn write_per_agent_last_session(paths: &Paths, record: &LastSession) -> Result<()> {
    let text = serde_json::to_string_pretty(record)?;
    write_private_file(
        &per_agent_last_session_file(paths, &record.agent),
        text.as_bytes(),
    )
}

fn write_last_session(paths: &Paths, record: &LastSession) -> Result<()> {
    let text = serde_json::to_string_pretty(record)?;
    write_private_file(&last_session_file(paths), text.as_bytes())?;
    write_private_file(
        &per_agent_last_session_file(paths, &record.agent),
        text.as_bytes(),
    )
}

fn is_executable_file(path: &Path) -> bool {
    path.is_file()
        && fs::metadata(path)
            .map(|m| m.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
}

/// Find an agent executable on PATH or in `~/.local/bin` (where agents like
/// Claude Code, Antigravity and Grok install themselves even when a desktop
/// launcher's PATH omits `~/.local/bin`).
fn find_agent_binary(paths: &Paths, binary: &str) -> Option<PathBuf> {
    let as_path = Path::new(binary);
    if binary.contains('/') {
        return is_executable_file(as_path).then(|| as_path.to_path_buf());
    }
    if let Some(found) = sys::which(binary) {
        return Some(found);
    }
    if let Ok(home) = paths.home_dir() {
        let local_bin = home.join(".local/bin").join(binary);
        if is_executable_file(&local_bin) {
            return Some(local_bin);
        }
    }
    None
}

fn folder_label(paths: &Paths, dir: &Path) -> String {
    if let Ok(home) = paths.home_dir() {
        if dir == home {
            return "~".to_string();
        }
    }
    dir.file_name()
        .and_then(|s| s.to_str())
        .map(String::from)
        .unwrap_or_else(|| dir.display().to_string())
}

fn now_iso() -> String {
    sys::output(Command::new("date").args(["-u", "+%Y-%m-%dT%H:%M:%SZ"]))
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

/// Snapshot the live credential files for an agent into Tenrin's private
/// per-account profile folder so switching back restores them intact.
fn snapshot_live_auth(paths: &Paths, agent: &str, account: &str) -> Result<()> {
    let home = paths.home_dir()?;
    let dest = profile_dir(paths, agent, account);
    match agent {
        "claude" => {
            let live_creds = home.join(".claude").join(".credentials.json");
            if live_creds.is_file() {
                let bytes = fs::read(&live_creds)?;
                write_private_file(&dest.join(".credentials.json"), &bytes)?;
            }
            let live_meta = home.join(".claude.json");
            if let Ok(text) = fs::read_to_string(&live_meta) {
                if let Ok(val) = serde_json::from_str::<serde_json::Value>(&text) {
                    if let Some(oauth) = val.get("oauthAccount") {
                        let bytes = serde_json::to_vec(oauth)?;
                        write_private_file(&dest.join("oauth-account.json"), &bytes)?;
                    }
                }
            }
        }
        "codex" => {
            let live_auth = home.join(".codex").join("auth.json");
            if live_auth.is_file() {
                let bytes = fs::read(&live_auth)?;
                write_private_file(&dest.join("auth.json"), &bytes)?;
            }
        }
        "gemini" => {
            let live_creds = home.join(".gemini").join("oauth_creds.json");
            if live_creds.is_file() {
                let bytes = fs::read(&live_creds)?;
                write_private_file(&dest.join("oauth_creds.json"), &bytes)?;
            }
            let live_acc = home.join(".gemini").join("google_accounts.json");
            if live_acc.is_file() {
                let bytes = fs::read(&live_acc)?;
                write_private_file(&dest.join("google_accounts.json"), &bytes)?;
            }
        }
        _ => {}
    }
    Ok(())
}

/// Put a saved account's auth snapshot into the live location used by the
/// agent CLI. If the target account hasn't signed in yet, removes the previous
/// account's live credential file (already snapshotted) so the agent prompts
/// cleanly to sign in to the new account.
fn restore_live_auth(paths: &Paths, agent: &str, account: &str) -> Result<()> {
    let home = paths.home_dir()?;
    let src = profile_dir(paths, agent, account);
    match agent {
        "claude" => {
            let live_creds = home.join(".claude").join(".credentials.json");
            let saved_creds = src.join(".credentials.json");
            if saved_creds.is_file() {
                let bytes = fs::read(&saved_creds)?;
                write_private_file(&live_creds, &bytes)?;
            } else if live_creds.is_file() {
                let _ = fs::remove_file(&live_creds);
            }
            let live_meta = home.join(".claude.json");
            let saved_oauth = src.join("oauth-account.json");
            if saved_oauth.is_file() {
                if let Ok(oauth) =
                    serde_json::from_slice::<serde_json::Value>(&fs::read(&saved_oauth)?)
                {
                    let mut root = fs::read_to_string(&live_meta)
                        .ok()
                        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
                        .filter(|v| v.is_object())
                        .unwrap_or_else(|| serde_json::json!({}));
                    if let Some(map) = root.as_object_mut() {
                        map.insert("oauthAccount".to_string(), oauth);
                        let bytes = serde_json::to_vec_pretty(&root)?;
                        write_private_file(&live_meta, &bytes)?;
                    }
                }
            }
        }
        "codex" => {
            let live_auth = home.join(".codex").join("auth.json");
            let saved_auth = src.join("auth.json");
            if saved_auth.is_file() {
                let bytes = fs::read(&saved_auth)?;
                write_private_file(&live_auth, &bytes)?;
            } else if live_auth.is_file() {
                let _ = fs::remove_file(&live_auth);
            }
        }
        "gemini" => {
            let live_creds = home.join(".gemini").join("oauth_creds.json");
            let saved_creds = src.join("oauth_creds.json");
            if saved_creds.is_file() {
                let bytes = fs::read(&saved_creds)?;
                write_private_file(&live_creds, &bytes)?;
            } else if live_creds.is_file() {
                let _ = fs::remove_file(&live_creds);
            }
            let live_acc = home.join(".gemini").join("google_accounts.json");
            let saved_acc = src.join("google_accounts.json");
            if saved_acc.is_file() {
                let bytes = fs::read(&saved_acc)?;
                write_private_file(&live_acc, &bytes)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn account_signed_in(paths: &Paths, agent: &str, account: &str, active: bool) -> bool {
    let dir = profile_dir(paths, agent, account);
    let home = paths.home_dir().ok();
    match agent {
        "claude" => {
            dir.join(".credentials.json").is_file()
                || (active
                    && home
                        .as_ref()
                        .is_some_and(|h| h.join(".claude/.credentials.json").is_file()))
        }
        "codex" => {
            dir.join("auth.json").is_file()
                || (active
                    && home
                        .as_ref()
                        .is_some_and(|h| h.join(".codex/auth.json").is_file()))
        }
        "gemini" => {
            dir.join("oauth_creds.json").is_file()
                || (active
                    && home
                        .as_ref()
                        .is_some_and(|h| h.join(".gemini/oauth_creds.json").is_file()))
        }
        _ => true,
    }
}

fn read_cached_usage(paths: &Paths, agent: &str, account: &str) -> CachedUsage {
    let path = usage_file(paths, agent, account);
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| CachedUsage {
            status: "unavailable".to_string(),
            ..Default::default()
        })
}

fn write_cached_usage(
    paths: &Paths,
    agent: &str,
    account: &str,
    usage: &CachedUsage,
) -> Result<()> {
    let path = usage_file(paths, agent, account);
    let text = serde_json::to_string_pretty(usage)?;
    write_private_file(&path, text.as_bytes())
}

fn read_last_switch(paths: &Paths) -> Option<LastSwitch> {
    fs::read_to_string(last_switch_file(paths))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
}

fn write_last_switch(paths: &Paths, record: &LastSwitch) -> Result<()> {
    let text = serde_json::to_string_pretty(record)?;
    write_private_file(&last_switch_file(paths), text.as_bytes())
}

pub fn dismiss_undo(paths: &Paths) -> Result<()> {
    let p = last_switch_file(paths);
    if p.exists() {
        fs::remove_file(p)?;
    }
    Ok(())
}

/// Level for a pair of Session/Weekly percentages (warn 80%, error 95%).
pub fn usage_level(session: Option<u8>, weekly: Option<u8>) -> &'static str {
    let high = match (session, weekly) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (Some(a), None) | (None, Some(a)) => Some(a),
        (None, None) => None,
    };
    match high {
        Some(p) if p >= ERROR_PERCENT => "error",
        Some(p) if p >= WARN_PERCENT => "warning",
        Some(_) => "normal",
        None => "unavailable",
    }
}

fn clamp_percent(v: &serde_json::Value) -> Option<u8> {
    if let Some(n) = v.as_f64() {
        Some(n.round().clamp(0.0, 100.0) as u8)
    } else {
        v.as_u64().map(|n| n.min(100) as u8)
    }
}

/// Parse Claude's `/api/oauth/usage` response JSON into `CachedUsage`.
pub fn parse_claude_usage_json(body: &str, checked_at: String) -> Result<CachedUsage> {
    let val: serde_json::Value = serde_json::from_str(body).context("reading Claude usage")?;
    let session_percent = val
        .pointer("/five_hour/utilization")
        .and_then(clamp_percent);
    let session_resets_at = val
        .pointer("/five_hour/resets_at")
        .and_then(|v| v.as_str())
        .map(String::from);
    let weekly_percent = val
        .pointer("/seven_day/utilization")
        .and_then(clamp_percent);
    let weekly_resets_at = val
        .pointer("/seven_day/resets_at")
        .and_then(|v| v.as_str())
        .map(String::from);
    let has_any = session_percent.is_some() || weekly_percent.is_some();
    Ok(CachedUsage {
        session_percent,
        session_resets_at,
        weekly_percent,
        weekly_resets_at,
        checked_at: Some(checked_at),
        status: if has_any { "ok" } else { "unavailable" }.to_string(),
        note: if has_any {
            String::new()
        } else {
            "Usage not reported".to_string()
        },
    })
}

/// Parse Codex's ChatGPT usage response JSON into `CachedUsage`.
pub fn parse_codex_usage_json(body: &str, checked_at: String) -> Result<CachedUsage> {
    let val: serde_json::Value = serde_json::from_str(body).context("reading Codex usage")?;
    let session_percent = val
        .pointer("/rate_limit/primary_window/used_percent")
        .and_then(clamp_percent);
    let session_resets_at = val
        .pointer("/rate_limit/primary_window/reset_at")
        .and_then(|v| v.as_i64())
        .and_then(unix_to_iso);
    let weekly_percent = val
        .pointer("/rate_limit/secondary_window/used_percent")
        .and_then(clamp_percent);
    let weekly_resets_at = val
        .pointer("/rate_limit/secondary_window/reset_at")
        .and_then(|v| v.as_i64())
        .and_then(unix_to_iso);
    let has_any = session_percent.is_some() || weekly_percent.is_some();
    Ok(CachedUsage {
        session_percent,
        session_resets_at,
        weekly_percent,
        weekly_resets_at,
        checked_at: Some(checked_at),
        status: if has_any { "ok" } else { "unavailable" }.to_string(),
        note: if has_any {
            String::new()
        } else {
            "Usage not reported".to_string()
        },
    })
}

fn unix_to_iso(ts: i64) -> Option<String> {
    sys::output(Command::new("date").args(["-u", "-d", &format!("@{ts}"), "+%Y-%m-%dT%H:%M:%SZ"]))
        .ok()
        .map(|s| s.trim().to_string())
}

/// Call curl with headers passed over stdin (`-K -`) so OAuth tokens never
/// appear in `/proc/<pid>/cmdline` or logs.
fn curl_get_with_headers(url: &str, headers: &[(&str, &str)]) -> Result<(u16, String)> {
    let mut cfg = String::new();
    for (name, val) in headers {
        let safe_val = val.replace(['\\', '"', '\n', '\r'], "");
        cfg.push_str(&format!("header = \"{name}: {safe_val}\"\n"));
    }
    let mut child = Command::new("curl")
        .args([
            "-sS",
            "--max-time",
            "10",
            "-w",
            "\n%{http_code}",
            "-K",
            "-",
            url,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("starting curl")?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(cfg.as_bytes())?;
    }
    let out = child.wait_with_output()?;
    if !out.status.success() {
        bail!("offline or unreachable");
    }
    let raw = String::from_utf8_lossy(&out.stdout);
    let (body, code_str) = raw.rsplit_once('\n').unwrap_or(("", raw.trim()));
    let code: u16 = code_str.trim().parse().unwrap_or(0);
    Ok((code, body.to_string()))
}

fn read_claude_token(paths: &Paths, account: &str, active: bool) -> Option<String> {
    let mut candidates = vec![profile_dir(paths, "claude", account).join(".credentials.json")];
    if active {
        if let Ok(home) = paths.home_dir() {
            candidates.insert(0, home.join(".claude/.credentials.json"));
        }
    }
    for path in candidates {
        if let Ok(text) = fs::read_to_string(&path) {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&text) {
                if let Some(tok) = val
                    .pointer("/claudeAiOauth/accessToken")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                {
                    return Some(tok.to_string());
                }
            }
        }
    }
    None
}

fn read_codex_token(paths: &Paths, account: &str, active: bool) -> Option<String> {
    let mut candidates = vec![profile_dir(paths, "codex", account).join("auth.json")];
    if active {
        if let Ok(home) = paths.home_dir() {
            candidates.insert(0, home.join(".codex/auth.json"));
        }
    }
    for path in candidates {
        if let Ok(text) = fs::read_to_string(&path) {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&text) {
                if let Some(tok) = val
                    .pointer("/tokens/access_token")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                {
                    return Some(tok.to_string());
                }
            }
        }
    }
    None
}

fn fetch_usage_for_account(paths: &Paths, agent: &str, account: &str, active: bool) -> CachedUsage {
    let checked = now_iso();
    match agent {
        "claude" => {
            let Some(token) = read_claude_token(paths, account, active) else {
                return CachedUsage {
                    checked_at: Some(checked),
                    status: "unavailable".to_string(),
                    note: "Sign in to see usage".to_string(),
                    ..Default::default()
                };
            };
            let auth = format!("Bearer {token}");
            match curl_get_with_headers(
                "https://api.anthropic.com/api/oauth/usage",
                &[
                    ("Authorization", &auth),
                    ("anthropic-beta", "oauth-2025-04-20"),
                    ("Accept", "application/json"),
                ],
            ) {
                Ok((200, body)) => {
                    parse_claude_usage_json(&body, checked.clone()).unwrap_or_else(|_| {
                        CachedUsage {
                            checked_at: Some(checked),
                            status: "error".to_string(),
                            note: "Couldn't read usage reply".to_string(),
                            ..Default::default()
                        }
                    })
                }
                Ok((401 | 403, _)) => CachedUsage {
                    checked_at: Some(checked),
                    status: "error".to_string(),
                    note: "Session expired — sign in again".to_string(),
                    ..Default::default()
                },
                Ok((429, _)) => CachedUsage {
                    checked_at: Some(checked),
                    status: "unavailable".to_string(),
                    note: "Checked too often — try again shortly".to_string(),
                    ..Default::default()
                },
                Ok((code, _)) => CachedUsage {
                    checked_at: Some(checked),
                    status: "error".to_string(),
                    note: format!("Usage check returned HTTP {code}"),
                    ..Default::default()
                },
                Err(_) => CachedUsage {
                    checked_at: Some(checked),
                    status: "unavailable".to_string(),
                    note: "Offline or unreachable".to_string(),
                    ..Default::default()
                },
            }
        }
        "codex" => {
            let Some(token) = read_codex_token(paths, account, active) else {
                return CachedUsage {
                    checked_at: Some(checked),
                    status: "unavailable".to_string(),
                    note: "Usage meters need a ChatGPT sign-in".to_string(),
                    ..Default::default()
                };
            };
            let auth = format!("Bearer {token}");
            match curl_get_with_headers(
                "https://chatgpt.com/backend-api/wham/usage",
                &[("Authorization", &auth), ("Accept", "application/json")],
            ) {
                Ok((200, body)) => {
                    parse_codex_usage_json(&body, checked.clone()).unwrap_or_else(|_| CachedUsage {
                        checked_at: Some(checked),
                        status: "error".to_string(),
                        note: "Couldn't read usage reply".to_string(),
                        ..Default::default()
                    })
                }
                Ok((401 | 403, _)) => CachedUsage {
                    checked_at: Some(checked),
                    status: "error".to_string(),
                    note: "Session expired — sign in again".to_string(),
                    ..Default::default()
                },
                Ok(_) => CachedUsage {
                    checked_at: Some(checked),
                    status: "unavailable".to_string(),
                    note: "Usage unavailable".to_string(),
                    ..Default::default()
                },
                Err(_) => CachedUsage {
                    checked_at: Some(checked),
                    status: "unavailable".to_string(),
                    note: "Offline or unreachable".to_string(),
                    ..Default::default()
                },
            }
        }
        _ => CachedUsage {
            checked_at: Some(checked),
            status: "unavailable".to_string(),
            note: "No usage meter for this agent".to_string(),
            ..Default::default()
        },
    }
}

/// Read Hyprland client PIDs -> window addresses, if Hyprland is running.
fn hyprland_windows_by_pid() -> HashMap<u32, String> {
    let mut map = HashMap::new();
    if env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_none() {
        return map;
    }
    let Ok(out) = sys::output(Command::new("hyprctl").args(["clients", "-j"])) else {
        return map;
    };
    let Ok(clients) = serde_json::from_str::<Vec<serde_json::Value>>(&out) else {
        return map;
    };
    for c in clients {
        if let (Some(pid), Some(addr)) = (
            c.get("pid").and_then(|v| v.as_u64()),
            c.get("address").and_then(|v| v.as_str()),
        ) {
            map.insert(pid as u32, addr.to_string());
        }
    }
    map
}

fn parse_stat_ppid_and_tty(stat: &str) -> Option<(u32, i32)> {
    let after_comm = stat.rsplit_once(')')?.1;
    // Fields after ") ": state (0), ppid (1), pgrp (2), session (3), tty_nr (4).
    let mut fields = after_comm.split_whitespace();
    let ppid = fields.nth(1)?.parse().ok()?;
    let tty_nr = fields.nth(2)?.parse().ok()?;
    Some((ppid, tty_nr))
}

fn read_ppid_and_tty(proc: &Path, pid: u32) -> Option<(u32, i32)> {
    let stat = fs::read_to_string(proc.join(pid.to_string()).join("stat")).ok()?;
    parse_stat_ppid_and_tty(&stat)
}

fn read_ppid(proc: &Path, pid: u32) -> Option<u32> {
    read_ppid_and_tty(proc, pid).map(|(ppid, _)| ppid)
}

fn window_for_pid(proc: &Path, pid: u32, windows: &HashMap<u32, String>) -> Option<String> {
    let mut cur = pid;
    for _ in 0..16 {
        if let Some(addr) = windows.get(&cur) {
            return Some(addr.clone());
        }
        match read_ppid(proc, cur) {
            Some(parent) if parent > 1 && parent != cur => cur = parent,
            _ => break,
        }
    }
    None
}

/// Background daemons and protocol servers (such as Codex's
/// `codex app-server ... --managed-daemon`, Antigravity's `agy server` / `agy acp`,
/// or Grok's `grok agent-host` / `grok leader` / `grok worker`)
/// are not interactive terminal sessions and must not appear as live sessions
/// or overwrite `last-session.json`.
fn is_background_helper_args(agent_args: &[String]) -> bool {
    if agent_args
        .iter()
        .any(|arg| matches!(arg.as_str(), "--managed-daemon" | "--daemon"))
    {
        return true;
    }
    if agent_args.iter().any(|arg| {
        matches!(
            arg.as_str(),
            "app-server"
                | "exec-server"
                | "mcp-server"
                | "acp"
                | "mic-serve"
                | "remote-control"
                | "agent-host"
        )
    }) {
        return true;
    }
    if let Some(first) = agent_args.first() {
        if matches!(
            first.as_str(),
            "mcp" | "server" | "serve" | "lsp" | "daemon" | "ah" | "leader" | "worker"
        ) {
            return true;
        }
    }
    false
}

fn match_agent_from_cmdline(
    comm: &str,
    args: &[String],
    custom_binaries: &HashMap<String, String>,
) -> Option<String> {
    if args.is_empty() {
        return None;
    }
    let first_base = Path::new(&args[0])
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(comm);
    // Ignore tenrin itself or shells/editors just mentioning an agent name.
    if matches!(
        first_base,
        "tenrin" | "sh" | "bash" | "zsh" | "fish" | "rg" | "grep" | "foot" | "nvim" | "vim"
    ) {
        return None;
    }

    let lookup = |bin: &str| -> Option<String> {
        if let Some(id) = custom_binaries.get(bin) {
            return Some(id.clone());
        }
        spec_for_binary(bin).map(|spec| spec.id.to_string())
    };

    // Node / Python / Bun wrapper scripts (e.g. `node .../bin/claude` or `python .../aider`).
    let (agent_id, agent_args) = if matches!(
        first_base,
        "node" | "nodejs" | "bun" | "deno" | "python" | "python3"
    ) {
        let script = args.get(1)?;
        let script_base = Path::new(script)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("");
        (lookup(script_base)?, &args[2..])
    } else {
        let id = lookup(first_base).or_else(|| lookup(comm))?;
        (id, &args[1..])
    };

    if is_background_helper_args(agent_args) {
        return None;
    }
    Some(agent_id)
}

/// Detect running terminal AI coding agent sessions from `/proc`.
pub fn running_sessions(paths: &Paths, cfg: &Config) -> Vec<RunningSession> {
    let mut custom_binaries = HashMap::new();
    for (id, cmd) in &cfg.commands {
        if let Some(bin) = cmd.split_whitespace().next() {
            if let Some(base) = Path::new(bin).file_name().and_then(|s| s.to_str()) {
                custom_binaries.insert(base.to_string(), id.clone());
            }
        }
    }
    let home = paths.home_dir().ok();
    let windows = hyprland_windows_by_pid();
    let my_pid = std::process::id();
    let mut sessions = Vec::new();

    let Ok(entries) = fs::read_dir(&paths.proc) else {
        return sessions;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(pid) = name.to_str().and_then(|s| s.parse::<u32>().ok()) else {
            continue;
        };
        if pid == my_pid {
            continue;
        }
        let proc_dir = entry.path();
        let Ok(raw_cmd) = fs::read(proc_dir.join("cmdline")) else {
            continue;
        };
        if raw_cmd.is_empty() {
            continue;
        }
        let args: Vec<String> = raw_cmd
            .split(|&b| b == 0)
            .filter(|s| !s.is_empty())
            .map(|s| String::from_utf8_lossy(s).into_owned())
            .collect();
        let comm = fs::read_to_string(proc_dir.join("comm"))
            .unwrap_or_default()
            .trim()
            .to_string();
        let Some(agent_id) = match_agent_from_cmdline(&comm, &args, &custom_binaries) else {
            continue;
        };
        let window_address = window_for_pid(&paths.proc, pid, &windows);
        let has_tty = read_ppid_and_tty(&paths.proc, pid).is_some_and(|(_, tty_nr)| tty_nr != 0);
        // Detached background processes without a controlling terminal or
        // Hyprland window are helper daemons, not interactive sessions.
        if !has_tty && window_address.is_none() {
            continue;
        }
        let cwd_path = fs::read_link(proc_dir.join("cwd")).unwrap_or_default();
        let cwd_full = cwd_path.display().to_string();
        let folder = if let Some(ref h) = home {
            if cwd_path == *h {
                "~".to_string()
            } else {
                cwd_path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .map(String::from)
                    .unwrap_or_else(|| cwd_full.clone())
            }
        } else {
            cwd_path
                .file_name()
                .and_then(|s| s.to_str())
                .map(String::from)
                .unwrap_or_else(|| cwd_full.clone())
        };
        sessions.push(RunningSession {
            pid,
            agent_label: label_for(&agent_id),
            agent: agent_id,
            cwd: cwd_full,
            folder,
            window_address,
        });
    }
    sessions.sort_by_key(|s| (s.agent.clone(), s.pid));
    sessions
}

pub fn status(paths: &Paths) -> StatusReport {
    let cfg = load_config(paths);
    let sessions = running_sessions(paths, &cfg);
    if !sessions.is_empty() {
        let now = now_iso();
        // Record each running agent's folder independently so resuming any
        // agent returns to its own last project even after using another one.
        let mut seen_agents = std::collections::HashSet::new();
        for s in sessions
            .iter()
            .filter(|s| s.window_address.is_some())
            .chain(sessions.iter().filter(|s| s.window_address.is_none()))
        {
            if seen_agents.insert(s.agent.clone()) {
                let rec = LastSession {
                    agent: s.agent.clone(),
                    agent_label: s.agent_label.clone(),
                    cwd: s.cwd.clone(),
                    folder: s.folder.clone(),
                    at: now.clone(),
                };
                let _ = write_per_agent_last_session(paths, &rec);
            }
        }
        if let Some(best) = sessions
            .iter()
            .find(|s| s.window_address.is_some())
            .or_else(|| sessions.first())
        {
            let rec = LastSession {
                agent: best.agent.clone(),
                agent_label: best.agent_label.clone(),
                cwd: best.cwd.clone(),
                folder: best.folder.clone(),
                at: now,
            };
            let _ = write_last_session(paths, &rec);
        }
    }
    let mut accounts = Vec::new();
    let mut highest: Option<u8> = None;

    for entry in &cfg.accounts {
        let active = cfg.active.get(&entry.agent).map(String::as_str) == Some(entry.name.as_str());
        let usage = read_cached_usage(paths, &entry.agent, &entry.name);
        let level = usage_level(usage.session_percent, usage.weekly_percent).to_string();
        if active {
            for p in [usage.session_percent, usage.weekly_percent]
                .into_iter()
                .flatten()
            {
                highest = Some(highest.map_or(p, |cur| cur.max(p)));
            }
        }
        accounts.push(AccountStatus {
            agent_label: label_for(&entry.agent),
            signed_in: account_signed_in(paths, &entry.agent, &entry.name, active),
            agent: entry.agent.clone(),
            name: entry.name.clone(),
            active,
            session_percent: usage.session_percent,
            session_resets_at: usage.session_resets_at,
            weekly_percent: usage.weekly_percent,
            weekly_resets_at: usage.weekly_resets_at,
            checked_at: usage.checked_at,
            meter_status: usage.status,
            note: usage.note,
            level,
        });
    }

    let reading = match highest {
        Some(p) if p >= ERROR_PERCENT => "error",
        Some(p) if p >= WARN_PERCENT => "warning",
        _ => "normal",
    }
    .to_string();

    let available = KNOWN_AGENTS
        .iter()
        .map(|s| AvailableAgent {
            id: s.id.to_string(),
            label: s.label.to_string(),
            binary: s.binary.to_string(),
            installed: find_agent_binary(paths, s.binary).is_some(),
            supports_usage: s.supports_usage,
        })
        .collect();

    StatusReport {
        default_agent: cfg.default_agent,
        auto_switch: cfg.auto_switch,
        running_count: sessions.len(),
        account_count: accounts.len(),
        highest_percent: highest,
        reading,
        sessions,
        accounts,
        last_switch: read_last_switch(paths),
        last_session: read_last_session(paths),
        available,
    }
}

/// Add a configured account for an agent. If it is the first account for that
/// agent and a live sign-in already exists on disk, snapshots it right away.
pub fn account_add(
    paths: &Paths,
    agent: &str,
    name: &str,
    custom_command: Option<&str>,
    open_login: bool,
) -> Result<StatusReport> {
    let existing_cfg = load_config(paths);
    let agent = if custom_command.map(str::trim).unwrap_or("").is_empty() {
        resolve_agent_id(&existing_cfg, agent)
    } else {
        agent.trim().to_ascii_lowercase()
    };
    let name = name.trim();
    if !valid_agent_id(&agent) {
        bail!("agent name must be lowercase letters, numbers, '-' or '_'");
    }
    if !valid_account_name(name) {
        bail!("account name can't be empty or contain '|', '=' or '/'");
    }
    if spec_for(&agent).is_none() && custom_command.map(str::trim).unwrap_or("").is_empty() {
        let cfg = load_config(paths);
        if !cfg.commands.contains_key(&agent) {
            bail!("unknown agent {agent:?}: give a command with --command");
        }
    }

    let mut cfg = load_config(paths);
    if cfg
        .accounts
        .iter()
        .any(|a| a.agent == agent && a.name.eq_ignore_ascii_case(name))
    {
        bail!(
            "{} already has an account called {name:?}",
            label_for(&agent)
        );
    }

    let had_accounts = cfg.accounts.iter().any(|a| a.agent == agent);
    if let Some(cmd) = custom_command.map(str::trim).filter(|s| !s.is_empty()) {
        cfg.commands.insert(agent.clone(), cmd.to_string());
    }

    // If we already have an active account for this agent, snapshot it before
    // potentially switching to the new one.
    if let Some(current) = cfg.active.get(&agent).cloned() {
        let _ = snapshot_live_auth(paths, &agent, &current);
    }

    cfg.accounts.push(AccountEntry {
        agent: agent.clone(),
        name: name.to_string(),
    });
    if !had_accounts {
        cfg.active.insert(agent.clone(), name.to_string());
        // Preserve an existing sign-in on disk for the first account.
        let _ = snapshot_live_auth(paths, &agent, name);
    }
    if cfg.default_agent.is_none() {
        cfg.default_agent = Some(agent.clone());
    }
    save_config(paths, &cfg)?;
    ensure_private_dir(&profile_dir(paths, &agent, name))?;

    if open_login {
        if had_accounts {
            let _ = account_use(paths, &agent, name, false, None);
        }
        let _ = launch_in_terminal(paths, &agent, None, None);
    }

    Ok(status(paths))
}

pub fn account_use(
    paths: &Paths,
    agent: &str,
    name: &str,
    auto: bool,
    reason: Option<&str>,
) -> Result<SwitchReport> {
    let mut cfg = load_config(paths);
    let agent = resolve_agent_id(&cfg, agent);
    let name = name.trim();
    let target = cfg
        .accounts
        .iter()
        .find(|a| a.agent == agent && a.name.eq_ignore_ascii_case(name))
        .map(|a| a.name.clone())
        .with_context(|| format!("no account called {name:?} for {}", label_for(&agent)))?;

    let previous = cfg.active.get(&agent).cloned();
    if previous.as_deref() == Some(target.as_str()) {
        return Ok(SwitchReport {
            agent,
            from: previous,
            to: target,
            auto,
        });
    }

    if let Some(ref prev) = previous {
        let _ = snapshot_live_auth(paths, &agent, prev);
    }
    restore_live_auth(paths, &agent, &target)?;

    cfg.active.insert(agent.clone(), target.clone());
    cfg.default_agent = Some(agent.clone());
    save_config(paths, &cfg)?;

    if let Some(ref prev) = previous {
        let sessions = running_sessions(paths, &cfg);
        let running_match = sessions.iter().find(|s| s.agent == agent);
        let last_match = read_last_session_for(paths, &agent);
        let (resume_dir, resume_folder) = if let Some(s) = running_match {
            (Some(s.cwd.clone()), Some(s.folder.clone()))
        } else if let Some(s) = last_match {
            (Some(s.cwd), Some(s.folder))
        } else {
            (None, None)
        };
        let record = LastSwitch {
            agent: agent.clone(),
            agent_label: label_for(&agent),
            from: prev.clone(),
            to: target.clone(),
            reason: reason
                .unwrap_or(if auto {
                    "Switched automatically at 95 %"
                } else {
                    "Switched account"
                })
                .to_string(),
            auto,
            at: now_iso(),
            resume_dir,
            resume_folder,
        };
        let _ = write_last_switch(paths, &record);
    }

    Ok(SwitchReport {
        agent,
        from: previous,
        to: target,
        auto,
    })
}

pub fn account_undo(paths: &Paths) -> Result<SwitchReport> {
    let record = read_last_switch(paths).context("nothing to undo")?;
    let report = account_use(
        paths,
        &record.agent,
        &record.from,
        false,
        Some("Undid account switch"),
    )?;
    // Clear the banner after undoing so it doesn't loop.
    dismiss_undo(paths)?;
    Ok(report)
}

pub fn account_remove(paths: &Paths, agent: &str, name: &str) -> Result<StatusReport> {
    let mut cfg = load_config(paths);
    let agent = resolve_agent_id(&cfg, agent);
    let name = name.trim();
    let before = cfg.accounts.len();
    cfg.accounts
        .retain(|a| !(a.agent == agent && a.name.eq_ignore_ascii_case(name)));
    if cfg.accounts.len() == before {
        bail!("no account called {name:?} for {}", label_for(&agent));
    }

    let was_active = cfg
        .active
        .get(&agent)
        .is_some_and(|cur| cur.eq_ignore_ascii_case(name));
    if was_active {
        cfg.active.remove(&agent);
        if let Some(next) = cfg.accounts.iter().find(|a| a.agent == agent) {
            let next_name = next.name.clone();
            cfg.active.insert(agent.clone(), next_name.clone());
            let _ = restore_live_auth(paths, &agent, &next_name);
        }
    }
    if !cfg.accounts.iter().any(|a| a.agent == agent) {
        cfg.commands.remove(&agent);
        if cfg.default_agent.as_deref() == Some(agent.as_str()) {
            cfg.default_agent = cfg.accounts.first().map(|a| a.agent.clone());
        }
    }
    save_config(paths, &cfg)?;

    let pdir = profile_dir(paths, &agent, name);
    if pdir.exists() {
        let _ = fs::remove_dir_all(pdir);
    }
    let ufile = usage_file(paths, &agent, name);
    if ufile.exists() {
        let _ = fs::remove_file(ufile);
    }

    Ok(status(paths))
}

pub fn set_auto_switch(paths: &Paths, enabled: bool) -> Result<StatusReport> {
    let mut cfg = load_config(paths);
    cfg.auto_switch = enabled;
    save_config(paths, &cfg)?;
    Ok(status(paths))
}

/// Evaluate cached usage meters and auto-switch any agent whose active account
/// reached 95 % when another account for the same agent has headroom (< 95 %).
pub fn check_auto_switch(paths: &Paths, notify_user: bool) -> Result<Vec<SwitchReport>> {
    let cfg = load_config(paths);
    if !cfg.auto_switch {
        return Ok(Vec::new());
    }
    let mut switched = Vec::new();
    let mut agents: Vec<String> = cfg.active.keys().cloned().collect();
    agents.sort();

    for agent in agents {
        let Some(active_name) = cfg.active.get(&agent) else {
            continue;
        };
        let active_usage = read_cached_usage(paths, &agent, active_name);
        let active_high = [active_usage.session_percent, active_usage.weekly_percent]
            .into_iter()
            .flatten()
            .max();
        if active_high.is_none_or(|p| p < ERROR_PERCENT) {
            continue;
        }
        // Pick the alternate account for this agent with the lowest usage below 95 %.
        let mut best: Option<(u8, String)> = None;
        for acc in cfg
            .accounts
            .iter()
            .filter(|a| a.agent == agent && a.name != *active_name)
        {
            let u = read_cached_usage(paths, &agent, &acc.name);
            let high = [u.session_percent, u.weekly_percent]
                .into_iter()
                .flatten()
                .max()
                .unwrap_or(0);
            if high < ERROR_PERCENT && best.as_ref().is_none_or(|(b, _)| high < *b) {
                best = Some((high, acc.name.clone()));
            }
        }
        if let Some((_, target)) = best {
            let reason = format!(
                "Switched {} from {} to {} at 95 %",
                label_for(&agent),
                active_name,
                target
            );
            let rep = account_use(paths, &agent, &target, true, Some(&reason))?;
            if notify_user {
                let _ = sys::run_quiet(Command::new("notify-send").args([
                    "--app-name=AI agents",
                    "--expire-time=15000",
                    "--",
                    "Account switched at 95 %",
                    &format!("{reason}. Open AI agents in the top bar to undo."),
                ]));
            }
            switched.push(rep);
        }
    }
    Ok(switched)
}

/// Refresh usage meters for all configured accounts (or skip network with
/// `cached_only`, used in tests and offline checks) and run auto-switch.
pub fn refresh(paths: &Paths, cached_only: bool) -> Result<RefreshReport> {
    let cfg = load_config(paths);
    let mut refreshed = 0;

    if !cached_only {
        for acc in &cfg.accounts {
            let active = cfg.active.get(&acc.agent).map(String::as_str) == Some(acc.name.as_str());
            if active {
                let _ = snapshot_live_auth(paths, &acc.agent, &acc.name);
            }
            let usage = fetch_usage_for_account(paths, &acc.agent, &acc.name, active);
            write_cached_usage(paths, &acc.agent, &acc.name, &usage)?;
            refreshed += 1;
        }
    }

    let switched = check_auto_switch(paths, !cached_only)?;
    let status = status(paths);
    Ok(RefreshReport {
        refreshed,
        switched,
        status,
    })
}

fn command_for_agent(cfg: &Config, agent: &str) -> Result<Vec<String>> {
    if let Some(custom) = cfg.commands.get(agent) {
        let parts: Vec<String> = custom.split_whitespace().map(String::from).collect();
        if !parts.is_empty() {
            return Ok(parts);
        }
    }
    if let Some(spec) = spec_for(agent) {
        return Ok(vec![spec.binary.to_string()]);
    }
    bail!("unknown agent {agent:?}")
}

pub fn resume_command_for(cfg: &Config, agent: &str) -> Result<Vec<String>> {
    if let Some(custom_resume) = cfg.resume_commands.get(agent) {
        let parts: Vec<String> = custom_resume.split_whitespace().map(String::from).collect();
        if !parts.is_empty() {
            return Ok(parts);
        }
    }
    let mut parts = command_for_agent(cfg, agent)?;
    let spec = spec_for(agent).or_else(|| {
        let bin = Path::new(parts.first()?)
            .file_name()
            .and_then(|s| s.to_str())?;
        spec_for_binary(bin)
    });
    if let Some(spec) = spec {
        let already_has_resume = !spec.resume_args.is_empty()
            && spec
                .resume_args
                .iter()
                .all(|arg| parts.iter().any(|p| p == arg));
        if !already_has_resume {
            parts.extend(spec.resume_args.iter().map(|s| (*s).to_string()));
        }
    }
    Ok(parts)
}

fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

pub fn make_prompt(kind: MakeKind) -> &'static str {
    match kind {
        MakeKind::Plugin => {
            "Let's make a new widget for Tenrin's top bar, as a Noctalia plugin: a plugin.toml and a Luau script \
             in ~/.local/share/noctalia/plugins/<name>/. \
             Read https://docs.noctalia.dev/noctalia/plugins/development/ first, and look at Tenrin's own in \
             /usr/share/tenrin/noctalia-plugins/bar-toggles/ as an example. \
             Take colours from the active theme by name (such as primary), never fixed ones, and give it a tooltip. \
             Check it with `noctalia plugins lint <folder>`, turn it on with `noctalia msg plugins enable <author>/<name>`, \
             then tell me how to add it to the bar in Noctalia's settings. Ask me what I want it to show."
        }
        MakeKind::App => {
            "Let's build a new desktop app for Tenrin using C++ and Qt Quick on tenrin-ui, Tenrin's design kit. \
             The kit is in packages/tenrin-ui of https://github.com/tenrinlinux/tenrin-linux, and packages/tenrin-radio \
             there is an app built on it: read both READMEs first. \
             Take colours from the active theme through the kit's `Look`, never fixed ones. Square corners, keyboard first, \
             and everything works with the mouse too. Ask me what the app should do."
        }
        MakeKind::Game => {
            "Let's make a small browser game as a single HTML file (or terminal game) that feels crisp and fair, \
             with clean controls and no clutter. Ask me what kind of game I'd like to make."
        }
        MakeKind::Wallpaper => {
            "Let's create a new wallpaper that suits Tenrin's Tokyo Night default and Noctalia themes, \
             and apply it through Noctalia's wallpaper settings. Ask me what mood or geometric pattern I'd like."
        }
    }
}

fn spawn_agent_terminal(
    paths: &Paths,
    agent_id: &str,
    mut cmd_parts: Vec<String>,
    dir: Option<&Path>,
    prompt: Option<&str>,
) -> Result<()> {
    let binary = cmd_parts[0].clone();
    if let Some(p) = prompt.filter(|s| !s.trim().is_empty()) {
        cmd_parts.push(p.to_string());
    }
    let quoted: Vec<String> = cmd_parts.iter().map(|s| shell_quote(s)).collect();
    let run_line = quoted.join(" ");
    let label = label_for(agent_id);
    // Include ~/.local/bin on PATH so agents installed there (such as claude,
    // agy and grok) still launch cleanly from desktop bars and non-login shells.
    let script = format!(
        "case \":$PATH:\" in *\":$HOME/.local/bin:\"*) ;; *) PATH=\"$HOME/.local/bin:$PATH\"; export PATH ;; esac; \
         if command -v {bin} >/dev/null 2>&1; then exec {run}; \
         else printf '%s is not installed yet.\\nInstall %s first, then run it again.\\n' {lbl} {bin}; \
         printf '\\nPress Enter to close.'; read -r _; fi",
        bin = shell_quote(&binary),
        run = run_line,
        lbl = shell_quote(&label),
    );

    let effective_dir = dir
        .map(Path::to_path_buf)
        .or_else(|| env::current_dir().ok())
        .or_else(|| paths.home_dir().ok());

    let mut foot = Command::new("foot");
    foot.args(["--title", &label]);
    if let Some(ref d) = effective_dir {
        foot.args(["--working-directory", &d.display().to_string()]);
    }
    foot.args(["sh", "-c", &script]);
    foot.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    foot.spawn().context("opening foot terminal")?;

    if let Some(ref d) = effective_dir {
        let _ = write_last_session(
            paths,
            &LastSession {
                agent: agent_id.to_string(),
                agent_label: label,
                cwd: d.display().to_string(),
                folder: folder_label(paths, d),
                at: now_iso(),
            },
        );
    }
    Ok(())
}

/// Launch an agent inside a new `foot` terminal window (non-blocking), or show
/// a clear message inside the terminal if the agent binary isn't installed yet.
pub fn launch_in_terminal(
    paths: &Paths,
    agent_id: &str,
    dir: Option<&Path>,
    prompt: Option<&str>,
) -> Result<()> {
    let cfg = load_config(paths);
    let cmd_parts = command_for_agent(&cfg, agent_id)?;
    spawn_agent_terminal(paths, agent_id, cmd_parts, dir, prompt)
}

/// Resolve which agent and working directory `tenrin agent resume` should open.
pub fn resolve_resume_target(
    paths: &Paths,
    agent: Option<&str>,
    dir: Option<&Path>,
) -> Result<(String, PathBuf)> {
    let cfg = load_config(paths);
    let last_sw = read_last_switch(paths);
    let last_sess = read_last_session(paths);

    let agent_id = match agent {
        Some(a) => resolve_agent_id(&cfg, a),
        None => last_sw
            .as_ref()
            .map(|s| s.agent.clone())
            .or_else(|| last_sess.as_ref().map(|s| s.agent.clone()))
            .or_else(|| cfg.default_agent.clone())
            .context("no AI agent is set up yet — pass an agent name (e.g. `tenrin agent resume claude`) or add one from the top bar")?,
    };

    let per_agent_sess = read_last_session_for(paths, &agent_id);
    let target_dir = if let Some(d) = dir {
        d.to_path_buf()
    } else if let Some(d) = last_sw
        .as_ref()
        .filter(|s| s.agent == agent_id)
        .and_then(|s| s.resume_dir.as_deref())
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
    {
        d
    } else if let Some(d) = per_agent_sess
        .as_ref()
        .map(|s| PathBuf::from(&s.cwd))
        .filter(|p| p.is_dir())
    {
        d
    } else {
        paths
            .home_dir()
            .or_else(|_| env::current_dir().map_err(anyhow::Error::from))?
    };

    Ok((agent_id, target_dir))
}

/// Reopen the most recent session for an agent in `foot` on the currently
/// active account (e.g. `claude --continue`, `codex resume --last`).
pub fn resume(
    paths: &Paths,
    agent: Option<&str>,
    dir: Option<&Path>,
    prompt: Option<&str>,
) -> Result<ResumeReport> {
    let cfg = load_config(paths);
    let (agent_id, target_dir) = resolve_resume_target(paths, agent, dir)?;
    let cmd_parts = resume_command_for(&cfg, &agent_id)?;
    spawn_agent_terminal(paths, &agent_id, cmd_parts, Some(&target_dir), prompt)?;
    Ok(ResumeReport {
        agent_label: label_for(&agent_id),
        folder: folder_label(paths, &target_dir),
        dir: target_dir.display().to_string(),
        agent: agent_id,
    })
}

pub fn launch(
    paths: &Paths,
    agent: Option<&str>,
    account: Option<&str>,
    dir: Option<&Path>,
    prompt: Option<&str>,
) -> Result<String> {
    let cfg = load_config(paths);
    let agent_id = match agent {
        Some(a) => resolve_agent_id(&cfg, a),
        None => cfg.default_agent.clone().context(
            "no AI agent is set up yet — add one with `tenrin agent account add claude Personal` or from the top bar",
        )?,
    };
    if let Some(acc) = account {
        account_use(paths, &agent_id, acc, false, None)?;
    }
    launch_in_terminal(paths, &agent_id, dir, prompt)?;
    Ok(agent_id)
}

pub fn focus_session(paths: &Paths, pid: u32) -> Result<String> {
    let cfg = load_config(paths);
    let sessions = running_sessions(paths, &cfg);
    let session = sessions
        .into_iter()
        .find(|s| s.pid == pid)
        .with_context(|| format!("no running agent session with PID {pid}"))?;
    let addr = session
        .window_address
        .context("that session has no Hyprland window to focus")?;
    sys::output(Command::new("hyprctl").args([
        "dispatch",
        "focuswindow",
        &format!("address:{addr}"),
    ]))?;
    Ok(addr)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn switching_accounts_resumes_in_the_running_sessions_folder() {
        let dir = TempDir::new().unwrap();
        let paths = test_paths(&dir);
        let project = dir.path().join("project");
        fs::create_dir_all(&project).unwrap();
        account_add(&paths, "claude", "Main", None, false).unwrap();
        account_add(&paths, "claude", "Spare", None, false).unwrap();
        account_use(&paths, "claude", "Main", false, None).unwrap();

        // Higher than any real process number, so no real window matches it.
        let session = paths.proc.join("4200000");
        fs::create_dir_all(&session).unwrap();
        fs::write(session.join("cmdline"), "claude\0--continue\0").unwrap();
        fs::write(session.join("comm"), "claude\n").unwrap();
        fs::write(session.join("stat"), "4200000 (claude) S 1 1 1 34816 1").unwrap();
        std::os::unix::fs::symlink(&project, session.join("cwd")).unwrap();

        account_use(&paths, "claude", "Spare", false, None).unwrap();
        let st = status(&paths);
        assert_eq!(st.running_count, 1);
        let sw = st.last_switch.unwrap();
        assert_eq!(sw.resume_dir.as_deref(), Some(project.to_str().unwrap()));
    }

    #[test]
    fn make_prompts_fit_the_system_people_have() {
        for kind in [
            MakeKind::Plugin,
            MakeKind::App,
            MakeKind::Game,
            MakeKind::Wallpaper,
        ] {
            let prompt = make_prompt(kind);
            // Pages and names from before Noctalia, which no longer exist.
            for gone in [
                "docs/",
                "Obsidian",
                "Ivory",
                "Main.qml",
                ".config/tenrin/plugins",
            ] {
                assert!(!prompt.contains(gone), "{kind:?} mentions {gone}");
            }
            assert!(!prompt.contains("  "), "{kind:?} has a gap in it");
        }
    }

    fn test_paths(dir: &TempDir) -> Paths {
        Paths {
            home: dir.path().to_path_buf(),
            share: dir.path().join("share"),
            data: dir.path().join("data/tenrin"),
            state: dir.path().join("state/tenrin"),
            pci_devices: dir.path().join("pci"),
            // Not the real one: a session running on this computer isn't part of a test.
            proc: dir.path().join("proc"),
            config: dir.path().join("config/tenrin"),
        }
    }

    #[test]
    fn switching_accounts_snapshots_and_swaps_credentials_without_leaking() {
        let dir = TempDir::new().unwrap();
        let paths = test_paths(&dir);

        // Simulate an already signed-in Claude account before adding the first account.
        let claude_dir = dir.path().join(".claude");
        fs::create_dir_all(&claude_dir).unwrap();
        fs::write(
            claude_dir.join(".credentials.json"),
            r#"{"claudeAiOauth":{"accessToken":"secret-token-a"}}"#,
        )
        .unwrap();

        account_add(&paths, "claude", "First", None, false).unwrap();
        account_add(&paths, "claude", "Second", None, false).unwrap();

        // Switch to Second (no saved creds yet -> live creds cleared cleanly after snapshotting First).
        account_use(&paths, "claude", "Second", false, None).unwrap();
        assert!(!claude_dir.join(".credentials.json").exists());
        assert!(profile_dir(&paths, "claude", "First")
            .join(".credentials.json")
            .is_file());

        // Simulate signing into Second.
        fs::write(
            claude_dir.join(".credentials.json"),
            r#"{"claudeAiOauth":{"accessToken":"secret-token-b"}}"#,
        )
        .unwrap();

        // Switch back to First -> First's creds return, Second's are preserved.
        account_use(&paths, "claude", "First", false, None).unwrap();
        let live = fs::read_to_string(claude_dir.join(".credentials.json")).unwrap();
        assert!(live.contains("secret-token-a"));
        let saved_b =
            fs::read_to_string(profile_dir(&paths, "claude", "Second").join(".credentials.json"))
                .unwrap();
        assert!(saved_b.contains("secret-token-b"));

        // Status JSON must never contain any token string.
        let json = serde_json::to_string(&status(&paths)).unwrap();
        assert!(!json.contains("secret-token"));
    }

    #[test]
    fn config_round_trips_plain_text() {
        let raw = "\
# comment
default=claude
auto_switch=off
active.claude=Work
command.local=ollama run qwen2.5-coder
account=claude|Personal
account=claude|Work
account=local|Home
";
        let cfg = parse_config(raw);
        assert_eq!(cfg.default_agent.as_deref(), Some("claude"));
        assert!(!cfg.auto_switch);
        assert_eq!(cfg.active.get("claude").map(String::as_str), Some("Work"));
        assert_eq!(cfg.active.get("local").map(String::as_str), Some("Home"));
        assert_eq!(cfg.accounts.len(), 3);
        let again = parse_config(&render_config(&cfg));
        assert_eq!(cfg, again);
    }

    #[test]
    fn usage_levels_follow_80_and_95_thresholds() {
        assert_eq!(usage_level(None, None), "unavailable");
        assert_eq!(usage_level(Some(0), Some(79)), "normal");
        assert_eq!(usage_level(Some(80), Some(10)), "warning");
        assert_eq!(usage_level(Some(50), Some(94)), "warning");
        assert_eq!(usage_level(Some(95), Some(10)), "error");
        assert_eq!(usage_level(Some(10), Some(100)), "error");
    }

    #[test]
    fn parses_claude_and_codex_usage_json() {
        let claude = r#"{
            "five_hour": {"utilization": 81.6, "resets_at": "2026-12-21T13:00:00Z"},
            "seven_day": {"utilization": 42.1, "resets_at": "2026-12-27T00:00:00Z"}
        }"#;
        let parsed = parse_claude_usage_json(claude, "2026-12-21T08:00:00Z".into()).unwrap();
        assert_eq!(parsed.session_percent, Some(82));
        assert_eq!(parsed.weekly_percent, Some(42));
        assert_eq!(parsed.status, "ok");

        let codex = r#"{
            "rate_limit": {
                "primary_window": {"used_percent": 95, "reset_at": 1766322000},
                "secondary_window": {"used_percent": 30, "reset_at": 1766793600}
            }
        }"#;
        let parsed = parse_codex_usage_json(codex, "2026-12-21T08:00:00Z".into()).unwrap();
        assert_eq!(parsed.session_percent, Some(95));
        assert_eq!(parsed.weekly_percent, Some(30));
        assert_eq!(parsed.status, "ok");
    }

    #[test]
    fn auto_switch_at_95_switches_and_undoes_cleanly() {
        let dir = TempDir::new().unwrap();
        let paths = test_paths(&dir);

        account_add(&paths, "claude", "Primary", None, false).unwrap();
        account_add(&paths, "claude", "Spare", None, false).unwrap();

        write_cached_usage(
            &paths,
            "claude",
            "Primary",
            &CachedUsage {
                session_percent: Some(96),
                weekly_percent: Some(40),
                status: "ok".into(),
                ..Default::default()
            },
        )
        .unwrap();
        write_cached_usage(
            &paths,
            "claude",
            "Spare",
            &CachedUsage {
                session_percent: Some(12),
                weekly_percent: Some(25),
                status: "ok".into(),
                ..Default::default()
            },
        )
        .unwrap();

        let switched = check_auto_switch(&paths, false).unwrap();
        assert_eq!(switched.len(), 1);
        assert_eq!(switched[0].from.as_deref(), Some("Primary"));
        assert_eq!(switched[0].to, "Spare");
        assert!(switched[0].auto);

        let st = status(&paths);
        assert_eq!(st.reading, "normal");
        assert_eq!(st.highest_percent, Some(25));
        assert!(st.last_switch.is_some());
        assert!(st.accounts.iter().any(|a| a.name == "Spare" && a.active));

        // Undo brings Primary back and clears the Undo banner.
        let undone = account_undo(&paths).unwrap();
        assert_eq!(undone.to, "Primary");
        let after = status(&paths);
        assert!(after.last_switch.is_none());
        assert_eq!(after.reading, "error");
        assert!(after
            .accounts
            .iter()
            .any(|a| a.name == "Primary" && a.active));
    }

    #[test]
    fn match_agent_skips_shells_daemons_and_finds_wrapped_and_builtin_agents() {
        let custom = HashMap::new();
        assert_eq!(
            match_agent_from_cmdline("claude", &["claude".into()], &custom).as_deref(),
            Some("claude")
        );
        assert_eq!(
            match_agent_from_cmdline(
                "claude",
                &["claude".into(), "--agent".into(), "tars".into()],
                &custom
            )
            .as_deref(),
            Some("claude")
        );
        assert_eq!(
            match_agent_from_cmdline("node", &["node".into(), "/usr/bin/codex".into()], &custom)
                .as_deref(),
            Some("codex")
        );
        assert_eq!(
            match_agent_from_cmdline(
                "codex",
                &["codex".into(), "resume".into(), "--last".into()],
                &custom
            )
            .as_deref(),
            Some("codex")
        );
        assert_eq!(
            match_agent_from_cmdline(
                "exe",
                &["/home/user/.local/bin/agy".into(), "--continue".into()],
                &custom
            )
            .as_deref(),
            Some("antigravity")
        );
        assert_eq!(
            match_agent_from_cmdline("tenrin", &["tenrin".into(), "agent".into()], &custom),
            None
        );
        assert_eq!(
            match_agent_from_cmdline(
                "bash",
                &["bash".into(), "-c".into(), "claude".into()],
                &custom
            ),
            None
        );

        // Background helper daemons must never appear as live interactive sessions.
        assert_eq!(
            match_agent_from_cmdline(
                "codex",
                &[
                    "codex".into(),
                    "app-server".into(),
                    "--listen".into(),
                    "stdio://".into(),
                    "--managed-daemon".into(),
                ],
                &custom
            ),
            None
        );
        assert_eq!(
            match_agent_from_cmdline(
                "node",
                &[
                    "node".into(),
                    "/usr/bin/codex".into(),
                    "app-server".into(),
                    "--managed-daemon".into(),
                ],
                &custom
            ),
            None
        );
        assert_eq!(
            match_agent_from_cmdline("codex", &["codex".into(), "exec-server".into()], &custom),
            None
        );
        assert_eq!(
            match_agent_from_cmdline(
                "claude",
                &["claude".into(), "mcp".into(), "serve".into()],
                &custom
            ),
            None
        );
        assert_eq!(
            match_agent_from_cmdline(
                "exe",
                &[
                    "/home/user/.local/bin/agy".into(),
                    "server".into(),
                    "run".into()
                ],
                &custom
            ),
            None
        );
        assert_eq!(
            match_agent_from_cmdline("agy", &["agy".into(), "acp".into()], &custom),
            None
        );
        assert_eq!(
            match_agent_from_cmdline(
                "grok",
                &["/home/user/.local/bin/grok".into(), "--continue".into()],
                &custom
            )
            .as_deref(),
            Some("grok")
        );
        assert_eq!(
            match_agent_from_cmdline("grok", &["grok".into(), "agent-host".into()], &custom),
            None
        );
        assert_eq!(
            match_agent_from_cmdline("grok", &["grok".into(), "leader".into()], &custom),
            None
        );
        assert_eq!(
            match_agent_from_cmdline("grok", &["grok".into(), "worker".into()], &custom),
            None
        );

        // A user's custom command mapping takes precedence over the built-in id.
        let mut custom_agy = HashMap::new();
        custom_agy.insert("agy".to_string(), "agy".to_string());
        assert_eq!(
            match_agent_from_cmdline("exe", &["/home/user/.local/bin/agy".into()], &custom_agy)
                .as_deref(),
            Some("agy")
        );
    }

    #[test]
    fn parses_proc_stat_ppid_and_tty_including_spaces_in_comm() {
        let with_tty = "4321 (codex) S 1234 4321 1234 34818 4321 4194304";
        assert_eq!(parse_stat_ppid_and_tty(with_tty), Some((1234, 34818)));

        let detached = "9876 (codex (daemon)) S 1 9876 9876 0 -1 4194304";
        assert_eq!(parse_stat_ppid_and_tty(detached), Some((1, 0)));
    }

    #[test]
    fn resume_commands_and_target_dir_follow_last_switch_and_session() {
        let dir = TempDir::new().unwrap();
        let paths = test_paths(&dir);
        let project = dir.path().join("project");
        fs::create_dir_all(&project).unwrap();

        account_add(&paths, "claude", "Primary", None, false).unwrap();
        account_add(&paths, "claude", "Spare", None, false).unwrap();

        let cfg = load_config(&paths);
        assert_eq!(
            resume_command_for(&cfg, "claude").unwrap(),
            vec!["claude", "--continue"]
        );
        assert_eq!(
            resume_command_for(&cfg, "codex").unwrap(),
            vec!["codex", "resume", "--last"]
        );
        assert_eq!(
            resume_command_for(&cfg, "antigravity").unwrap(),
            vec!["agy", "--continue"]
        );
        assert_eq!(
            resume_command_for(&cfg, "grok").unwrap(),
            vec!["grok", "--continue"]
        );

        // Binary aliases like `agy` resolve to their built-in agent id unless customized.
        assert_eq!(resolve_agent_id(&cfg, "agy"), "antigravity");
        assert_eq!(resolve_agent_id(&cfg, "grok"), "grok");

        // Custom commands on built-in agents or wrapping known binaries keep resume flags,
        // and explicit `resume.<agent>` overrides work for any custom agent.
        let mut custom_cfg = cfg.clone();
        custom_cfg
            .commands
            .insert("claude".into(), "claude --agent tars".into());
        custom_cfg
            .commands
            .insert("tars".into(), "claude --agent tars".into());
        custom_cfg
            .commands
            .insert("agy".into(), "/home/user/.local/bin/agy".into());
        custom_cfg
            .commands
            .insert("codex".into(), "codex -m o3".into());
        custom_cfg
            .commands
            .insert("local".into(), "ollama run qwen2.5-coder".into());
        custom_cfg.commands.insert("goose".into(), "goose".into());
        custom_cfg
            .resume_commands
            .insert("goose".into(), "goose session --resume".into());
        assert_eq!(resolve_agent_id(&custom_cfg, "agy"), "agy");
        assert_eq!(
            resume_command_for(&custom_cfg, "claude").unwrap(),
            vec!["claude", "--agent", "tars", "--continue"]
        );
        assert_eq!(
            resume_command_for(&custom_cfg, "tars").unwrap(),
            vec!["claude", "--agent", "tars", "--continue"]
        );
        assert_eq!(
            resume_command_for(&custom_cfg, "agy").unwrap(),
            vec!["/home/user/.local/bin/agy", "--continue"]
        );
        assert_eq!(
            resume_command_for(&custom_cfg, "codex").unwrap(),
            vec!["codex", "-m", "o3", "resume", "--last"]
        );
        assert_eq!(
            resume_command_for(&custom_cfg, "local").unwrap(),
            vec!["ollama", "run", "qwen2.5-coder"]
        );
        assert_eq!(
            resume_command_for(&custom_cfg, "goose").unwrap(),
            vec!["goose", "session", "--resume"]
        );

        // Each agent keeps its own last working directory independently.
        let other_project = dir.path().join("other-project");
        fs::create_dir_all(&other_project).unwrap();
        write_last_session(
            &paths,
            &LastSession {
                agent: "claude".into(),
                agent_label: "Claude Code".into(),
                cwd: project.display().to_string(),
                folder: "project".into(),
                at: "2026-12-21T08:00:00Z".into(),
            },
        )
        .unwrap();
        write_last_session(
            &paths,
            &LastSession {
                agent: "antigravity".into(),
                agent_label: "Antigravity".into(),
                cwd: other_project.display().to_string(),
                folder: "other-project".into(),
                at: "2026-12-21T09:00:00Z".into(),
            },
        )
        .unwrap();
        assert_eq!(
            resolve_resume_target(&paths, Some("claude"), None).unwrap(),
            ("claude".into(), project.clone())
        );
        assert_eq!(
            resolve_resume_target(&paths, Some("agy"), None).unwrap(),
            ("antigravity".into(), other_project.clone())
        );
        assert_eq!(
            resolve_resume_target(&paths, None, None).unwrap(),
            ("antigravity".into(), other_project)
        );

        // Binaries installed in ~/.local/bin are found even when omitted from PATH.
        let local_bin = dir.path().join(".local/bin");
        fs::create_dir_all(&local_bin).unwrap();
        let fake_agy = local_bin.join("agy");
        fs::write(&fake_agy, "#!/bin/sh\n").unwrap();
        fs::set_permissions(&fake_agy, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(find_agent_binary(&paths, "agy").is_some());

        // Never duplicate resume flags if the custom command already includes them.
        custom_cfg
            .commands
            .insert("claude".into(), "claude --agent tars --continue".into());
        assert_eq!(
            resume_command_for(&custom_cfg, "claude").unwrap(),
            vec!["claude", "--agent", "tars", "--continue"]
        );

        write_last_session(
            &paths,
            &LastSession {
                agent: "claude".into(),
                agent_label: "Claude Code".into(),
                cwd: project.display().to_string(),
                folder: "project".into(),
                at: "2026-12-21T08:00:00Z".into(),
            },
        )
        .unwrap();

        // Switching accounts preserves the project folder on last_switch so
        // Resume continues right where the previous account left off.
        account_use(&paths, "claude", "Spare", true, Some("Switched at 95 %")).unwrap();
        let st = status(&paths);
        let sw = st.last_switch.unwrap();
        assert_eq!(sw.resume_dir.as_deref(), Some(project.to_str().unwrap()));
        assert_eq!(sw.resume_folder.as_deref(), Some("project"));

        let (resolved_agent, resolved_dir) = resolve_resume_target(&paths, None, None).unwrap();
        assert_eq!(resolved_agent, "claude");
        assert_eq!(resolved_dir, project);
    }
}
