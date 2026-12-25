// Desktop providers for Tenrin Command Bar: apps, Hyprland windows, files,
// bookmarks, processes, clipboard history, system/theme actions, custom
// keyword commands, web addresses, AI agent and built-in help.
#pragma once

#include "result.h"

#include <QHash>
#include <QList>
#include <QString>
#include <QStringList>
#include <optional>

namespace Providers {

struct AppEntry {
    QString id;        // desktop file id (e.g. "foot.desktop")
    QString name;
    QString comment;
    QString genericName;
    QString keywords;
    QString execLine;
    QString categories;
    bool terminal = false;
};

struct BookmarkEntry {
    QString title;
    QString url;
    QString folder;
};

struct CustomCommand {
    QString keyword; // lowercase trigger word
    QString label;
    QString command; // shell command or direct http(s):// URL; optional %s replaced with query argument
};

struct WindowEntry {
    QString address;
    QString title;
    QString appClass;
    QString workspaceName;
    int workspaceId = 0;
};

struct AgentConfig {
    QString defaultAgent;      // explicit `default=` or first `account=` agent; empty if none
    QStringList configuredIds; // distinct configured agent IDs
};

// Strips freedesktop Exec field codes (%u, %U, %f, %F, %i, %c, %k, etc.).
QString cleanExecLine(const QString &execLine);

// Parses one .desktop file; returns nullopt if hidden, NoDisplay, or invalid.
std::optional<AppEntry> parseDesktopFile(const QString &path, const QString &desktopId);

// Scans XDG application directories (user overrides system by desktop id).
QList<AppEntry> loadDesktopApps(const QStringList &overrideDirs = {});

// Searches installed apps, boosted by frecency counts.
QList<Result> searchApps(const QList<AppEntry> &apps, const QString &query,
                         const QHash<QString, int> &frecency);

// Parses `hyprctl clients -j` JSON into cached WindowEntry items or Window results.
QList<WindowEntry> parseHyprlandClientEntries(const QByteArray &json);
QList<WindowEntry> loadWindows();
QList<Result> searchWindows(const QList<WindowEntry> &windows, const QString &query);
QList<Result> parseHyprlandClients(const QByteArray &json, const QString &query);
QList<Result> searchWindows(const QString &query);

// Browses local directories when input starts with "~/" or "/" (or "~").
QList<Result> browsePath(const QString &input);

// Parses a list of file paths (e.g. from `fd`) into File results.
QList<Result> formatFileSearchResults(const QStringList &paths, const QString &homeDir);

// Parses Chromium/Brave/Vivaldi Bookmarks JSON.
QList<BookmarkEntry> parseChromiumBookmarks(const QByteArray &json);
QList<BookmarkEntry> loadBookmarks();
QList<Result> searchBookmarks(const QList<BookmarkEntry> &bookmarks, const QString &query);

// Searches running processes owned by the current user via /proc.
QList<Result> searchProcesses(const QString &query);

// Parses `tenrin clipboard --json` output into Clipboard results.
QList<Result> parseClipboardJson(const QByteArray &json, const QString &query);
QList<Result> searchClipboard(const QString &query);

// Built-in theme switching and system/menu actions.
QList<Result> searchThemes(const QString &query);
QList<Result> searchSystemActions(const QString &query, bool includeThemes = true);

// Detects web URLs, domains and localhost:port addresses.
std::optional<Result> detectWebUrl(const QString &input);

// AI agent config, installed CLI agent detection, and `ai` / `ai <prompt>` evaluation.
AgentConfig parseAgentConfig(const QString &text);
AgentConfig loadAgentConfig(const QString &path = {});
QStringList detectInstalledAgents();
QList<Result> evaluateAi(const QString &prompt,
                         const AgentConfig &config,
                         const QStringList &installedAgents);
QList<Result> evaluateAi(const QString &prompt);

// Built-in overridable web search keywords (ddg, g, yt, gh, wiki, arch) and
// `~/.config/tenrin/commandbar/commands` (`keyword = Label | url-or-command %s`).
QList<CustomCommand> defaultWebCommands();
QList<CustomCommand> mergeCustomCommands(const QList<CustomCommand> &defaults,
                                         const QList<CustomCommand> &overrides);
QList<CustomCommand> parseCustomCommands(const QString &text);
QList<CustomCommand> loadCustomCommands(const QString &path);
QList<Result> matchCustomCommands(const QList<CustomCommand> &commands, const QString &input,
                                  bool *outExactMode = nullptr);

// Interactive help list (`?`).
QList<Result> helpItems(const QString &filter = {});

// Frecency persistence (`~/.local/state/tenrin/commandbar/history.json`).
QHash<QString, int> loadFrecency(const QString &path);
void saveFrecency(const QString &path, const QHash<QString, int> &frecency);

// Friendly icon chosen from a file extension or desktop category.
QString iconForFile(const QString &path, bool isDir);
QString iconForApp(const AppEntry &app);

} // namespace Providers
