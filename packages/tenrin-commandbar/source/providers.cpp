#include "providers.h"
#include "fuzzy.h"

#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QProcess>
#include <QRegularExpression>
#include <QSet>
#include <QStandardPaths>
#include <QUrl>
#include <algorithm>
#include <unistd.h>

namespace Providers {

namespace {

QString expandHome(const QString &path)
{
    if (path == QLatin1String("~"))
        return QDir::homePath();
    if (path.startsWith(QLatin1String("~/")))
        return QDir::homePath() + path.mid(1);
    return path;
}

QString contractHome(const QString &path)
{
    const QString home = QDir::homePath();
    if (path == home)
        return QStringLiteral("~");
    if (path.startsWith(home + '/'))
        return QStringLiteral("~") + path.mid(home.size());
    return path;
}

QString formatBytes(qint64 bytes)
{
    if (bytes < 1024)
        return QStringLiteral("%1 B").arg(bytes);
    if (bytes < 1024 * 1024)
        return QStringLiteral("%1 KB").arg(bytes / 1024.0, 0, 'f', 1);
    if (bytes < 1024LL * 1024 * 1024)
        return QStringLiteral("%1 MB").arg(bytes / (1024.0 * 1024.0), 0, 'f', 1);
    return QStringLiteral("%1 GB").arg(bytes / (1024.0 * 1024.0 * 1024.0), 0, 'f', 1);
}

void collectBookmarkNode(const QJsonObject &node, const QString &folder, QList<BookmarkEntry> &out)
{
    const QString type = node.value(QLatin1String("type")).toString();
    if (type == QLatin1String("url")) {
        const QString url = node.value(QLatin1String("url")).toString().trimmed();
        const QString title = node.value(QLatin1String("name")).toString().trimmed();
        if (!url.isEmpty() && !url.startsWith(QLatin1String("javascript:")))
            out.append({title.isEmpty() ? url : title, url, folder});
        return;
    }
    if (type == QLatin1String("folder")) {
        const QString name = node.value(QLatin1String("name")).toString().trimmed();
        const QString nextFolder = folder.isEmpty() ? name : (name.isEmpty() ? folder : folder + QStringLiteral(" / ") + name);
        const QJsonArray children = node.value(QLatin1String("children")).toArray();
        for (const QJsonValue &child : children)
            collectBookmarkNode(child.toObject(), nextFolder, out);
    }
}

struct BuiltinAction {
    const char *id;
    const char *title;
    const char *subtitle;
    const char *keywords;
    const char *category;
    const char *icon;
    const char *actionKind;
    const char *payload;
};

constexpr BuiltinAction kThemes[] = {
    {"theme:matte-black", "Matte Black", "Switch to Matte Black, Tenrin's own theme (the default)", "theme dark black amber orange tenrin default", "Theme", "palette", "theme", "Matte-Black"},
    {"theme:tokyo-night", "Tokyo Night", "Switch Noctalia theme to Tokyo Night", "theme dark blue tokyo", "Theme", "palette", "theme", "Tokyo-Night"},
    {"theme:nord", "Nord", "Switch Noctalia theme to Nord", "theme dark arctic blue frost", "Theme", "palette", "theme", "Nord"},
    {"theme:catppuccin", "Catppuccin", "Switch Noctalia theme to Catppuccin", "theme dark pastel mocha", "Theme", "palette", "theme", "Catppuccin"},
    {"theme:dracula", "Dracula", "Switch Noctalia theme to Dracula", "theme dark purple vampire", "Theme", "palette", "theme", "Dracula"},
    {"theme:gruvbox", "Gruvbox", "Switch Noctalia theme to Gruvbox", "theme dark warm retro", "Theme", "palette", "theme", "Gruvbox"},
    {"theme:kanagawa", "Kanagawa", "Switch Noctalia theme to Kanagawa", "theme dark wave japanese", "Theme", "palette", "theme", "Kanagawa"},
    {"theme:rose-pine", "Rosé Pine", "Switch Noctalia theme to Rosé Pine", "theme dark rose pine", "Theme", "palette", "theme", "Rosé Pine"},
    {"theme:ayu", "Ayu", "Switch Noctalia theme to Ayu", "theme dark orange clean", "Theme", "palette", "theme", "Ayu"},
    {"theme:eldritch", "Eldritch", "Switch Noctalia theme to Eldritch", "theme dark green neon", "Theme", "palette", "theme", "Eldritch"},
    {"theme:noctalia", "Noctalia", "Switch Noctalia theme to Noctalia default", "theme dark shell", "Theme", "palette", "theme", "Noctalia"},
};

constexpr BuiltinAction kSystemActions[] = {
    // Quick desktop controls (replaces traditional system menu)
    {"sys:settings", "Shell Settings", "Open Noctalia desktop and theme settings", "settings preferences config noctalia appearance", "System", "settings", "command", "noctalia msg settings-toggle"},
    {"sys:wallpaper", "Wallpaper", "Choose from your own pictures (Super + Ctrl + W)", "wallpaper background picture image desktop", "System", "image", "command", "noctalia msg panel-toggle wallpaper"},
    {"sys:wallhaven", "Browse Wallhaven", "Find new wallpapers online (Super + Shift + P)", "wallhaven wallpaper background download online", "System", "download", "command", "noctalia msg panel-toggle noctalia/wallhaven:browser"},
    {"sys:network", "Network & Wi-Fi", "Open Noctalia network panel", "wifi internet network ethernet vpn", "System", "wifi", "command", "noctalia msg panel-toggle control-center network"},
    {"sys:bluetooth", "Bluetooth", "Open Noctalia Bluetooth panel", "bluetooth headphones pair devices", "System", "bluetooth", "command", "noctalia msg panel-toggle control-center bluetooth"},
    {"sys:audio", "Sound & Volume", "Open Noctalia audio mixer", "sound audio volume speaker mic output", "System", "volume-2", "command", "noctalia msg panel-toggle control-center audio"},
    {"sys:display", "Display & Monitors", "Open Noctalia monitor settings", "display monitor screen resolution scale brightness", "System", "monitor", "command", "noctalia msg panel-toggle control-center monitor"},
    {"sys:calendar", "Calendar", "Open Noctalia calendar popover", "calendar date clock schedule", "System", "calendar", "command", "noctalia msg panel-toggle control-center calendar"},
    {"sys:power-panel", "Battery & Power Profile", "Open Noctalia power settings", "battery power performance balanced saver", "System", "battery", "command", "noctalia msg panel-toggle control-center power"},
    {"sys:dnd", "Toggle Do Not Disturb", "Silence or resume desktop notifications", "dnd notifications quiet mute", "System", "bell-off", "command", "noctalia msg notification-dnd-toggle"},
    {"sys:sudoless", "Toggle Sudoless Password", "Turn passwordless sudo on or off manually", "sudo passwordless auth polkit unlock", "System", "lock", "command", "tenrin-sudoless toggle"},
    {"sys:clipboard-panel", "Clipboard History Panel", "Open Noctalia clipboard panel (or type cb)", "clipboard paste history", "System", "clipboard-list", "command", "noctalia msg panel-toggle clipboard"},

    // Capture: screenshots, screen recording & colour picker
    {"capture:area", "Screenshot Area", "Select a region and annotate in Satty (Print)", "screenshot capture snip satty grim slurp area region", "Capture", "image", "command", "tenrin-screenshot area"},
    {"capture:window", "Screenshot Window", "Capture the focused window in Satty (Shift + Print)", "screenshot capture window satty grim", "Capture", "app-window", "command", "tenrin-screenshot window"},
    {"capture:screen", "Screenshot Screen", "Capture the focused screen in Satty (Ctrl + Print)", "screenshot capture screen display fullscreen satty grim", "Capture", "monitor", "command", "tenrin-screenshot screen"},
    {"capture:quick", "Quick Screenshot", "Select a region, save and copy to clipboard (Super + Print)", "screenshot quick copy clipboard grim slurp", "Capture", "copy-check", "command", "tenrin-screenshot quick"},
    {"capture:record", "Screen Recording", "Start or stop screen recording with desktop sound (Alt + Print)", "record video screencast capture gpu-screen-recorder", "Capture", "file-video-camera", "command", "tenrin-record toggle desktop"},
    {"capture:record-mic", "Screen Recording (with Mic)", "Start or stop screen recording with microphone (Ctrl + Alt + Print)", "record video screencast microphone mic audio", "Capture", "mic", "command", "tenrin-record toggle mic"},
    {"capture:color", "Colour Picker", "Pick a colour on screen and copy its hex code (Super + Shift + C)", "color colour picker hex hyprpicker eyedropper", "Capture", "droplet", "command", "tenrin-screenshot color"},

    // Tenrin built-in tools
    {"sys:keybinds", "Keyboard Shortcuts", "View all active Tenrin keybindings (Super + K)", "keybinds shortcuts hotkeys keys help", "Tenrin", "keyboard", "command", "foot --app-id=tenrin.keybinds sh -c 'tenrin keybinds | less -R'"},
    {"sys:about", "About Tenrin", "System info and Tenrin identity card", "about info version hardware specs", "Tenrin", "info", "command", "tenrin-about"},
    {"sys:update", "Update Tenrin", "Create a restore point and run tenrin update", "update upgrade packages snapper", "Tenrin", "download", "command", "foot sh -c 'tenrin update; echo; read -n 1 -r -p \"Press any key to close...\"'"},
    {"sys:doctor", "System Check (Doctor)", "Run tenrin doctor diagnostics in a terminal", "doctor health check diagnostics", "Tenrin", "stethoscope", "command", "foot sh -c 'tenrin doctor; echo; read -n 1 -r -p \"Press any key to close...\"'"},
    {"sys:btop", "System Monitor (btop)", "Watch CPU, memory, disks and processes", "btop monitor cpu ram memory activity", "Tenrin", "cpu", "command", "foot --app-id=tenrin.btop btop"},

    // Session & power
    {"sys:lock", "Lock Screen", "Lock the desktop immediately (Super + Ctrl + L)", "lock screen session security", "Session", "lock", "command", "tenrin-lock"},
    {"sys:session-menu", "Session Menu", "Open Noctalia lock, sleep, restart and shut down menu", "session power menu logout", "Session", "power", "command", "noctalia msg panel-toggle session"},
    {"sys:suspend", "Sleep / Suspend", "Put the laptop to sleep", "sleep suspend standby", "Session", "moon", "command", "systemctl suspend"},
    {"sys:logout", "Log Out", "End the Hyprland session", "logout sign out exit session", "Session", "log-out", "command", "tenrin-leave signout"},
    {"sys:reboot", "Restart", "Reboot the computer", "restart reboot", "Session", "rotate-ccw", "command", "tenrin-leave reboot"},
    {"sys:poweroff", "Shut Down", "Power off the computer", "shutdown poweroff turn off halt", "Session", "power", "command", "tenrin-leave poweroff"},
};

Result makeActionResult(const BuiltinAction &a, int score)
{
    Result r;
    r.id = QString::fromUtf8(a.id);
    r.title = QString::fromUtf8(a.title);
    r.subtitle = QString::fromUtf8(a.subtitle);
    r.category = QString::fromUtf8(a.category);
    r.icon = QString::fromUtf8(a.icon);
    r.actionKind = QString::fromUtf8(a.actionKind);
    r.actionPayload = QString::fromUtf8(a.payload);
    r.enterLabel = (r.actionKind == QLatin1String("theme")) ? QStringLiteral("Apply") : QStringLiteral("Run");
    r.score = score;
    return r;
}

} // namespace

QString cleanExecLine(const QString &execLine)
{
    QString out = execLine.trimmed();
    // Replace %% with a temporary placeholder, remove %f/%F/%u/%U/%d/%D/%n/%N/%i/%c/%k/%v/%m.
    out.replace(QLatin1String("%%"), QLatin1String("\x1f"));
    static const QRegularExpression fieldRe(QStringLiteral("\\s*%[fFuUdDnNickvm]"));
    out.remove(fieldRe);
    out.replace(QLatin1String("\x1f"), QLatin1String("%"));
    return out.simplified();
}

std::optional<AppEntry> parseDesktopFile(const QString &path, const QString &desktopId)
{
    QFile file(path);
    if (!file.open(QIODevice::ReadOnly | QIODevice::Text))
        return std::nullopt;

    bool inDesktopEntry = false;
    bool isApp = false;
    bool hidden = false;
    AppEntry entry;
    entry.id = desktopId;

    while (!file.atEnd()) {
        const QString line = QString::fromUtf8(file.readLine()).trimmed();
        if (line.isEmpty() || line.startsWith('#'))
            continue;
        if (line.startsWith('[') && line.endsWith(']')) {
            if (inDesktopEntry)
                break; // finished [Desktop Entry]
            inDesktopEntry = (line == QLatin1String("[Desktop Entry]"));
            continue;
        }
        if (!inDesktopEntry)
            continue;

        const qsizetype eq = line.indexOf('=');
        if (eq <= 0)
            continue;
        const QString key = line.left(eq).trimmed();
        const QString val = line.mid(eq + 1).trimmed();

        if (key == QLatin1String("Type"))
            isApp = (val == QLatin1String("Application"));
        else if (key == QLatin1String("NoDisplay") || key == QLatin1String("Hidden")) {
            if (val.compare(QLatin1String("true"), Qt::CaseInsensitive) == 0)
                hidden = true;
        } else if (key == QLatin1String("Name"))
            entry.name = val;
        else if (key == QLatin1String("Comment"))
            entry.comment = val;
        else if (key == QLatin1String("GenericName"))
            entry.genericName = val;
        else if (key == QLatin1String("Keywords"))
            entry.keywords = QString(val).replace(';', ' ');
        else if (key == QLatin1String("Exec"))
            entry.execLine = cleanExecLine(val);
        else if (key == QLatin1String("Categories"))
            entry.categories = val;
        else if (key == QLatin1String("Terminal"))
            entry.terminal = (val.compare(QLatin1String("true"), Qt::CaseInsensitive) == 0);
    }

    if (!isApp || hidden || entry.name.isEmpty() || entry.execLine.isEmpty())
        return std::nullopt;
    return entry;
}

QList<AppEntry> loadDesktopApps(const QStringList &overrideDirs)
{
    QStringList dirs = overrideDirs;
    if (dirs.isEmpty()) {
        const QString xdgDataHome = qEnvironmentVariable("XDG_DATA_HOME",
                                                         QDir::homePath() + QStringLiteral("/.local/share"));
        dirs.append(xdgDataHome + QStringLiteral("/applications"));
        const QString xdgDataDirs = qEnvironmentVariable("XDG_DATA_DIRS",
                                                         QStringLiteral("/usr/local/share:/usr/share"));
        for (const QString &d : xdgDataDirs.split(':', Qt::SkipEmptyParts))
            dirs.append(d + QStringLiteral("/applications"));
    }

    QSet<QString> seenIds;
    QList<AppEntry> apps;
    for (const QString &dirPath : dirs) {
        QDir dir(dirPath);
        if (!dir.exists())
            continue;
        const QStringList files = dir.entryList({QStringLiteral("*.desktop")}, QDir::Files);
        for (const QString &fileName : files) {
            if (seenIds.contains(fileName))
                continue;
            seenIds.insert(fileName);
            if (auto parsed = parseDesktopFile(dir.filePath(fileName), fileName))
                apps.append(*parsed);
        }
    }

    std::sort(apps.begin(), apps.end(), [](const AppEntry &a, const AppEntry &b) {
        return a.name.compare(b.name, Qt::CaseInsensitive) < 0;
    });
    return apps;
}

QString iconForApp(const AppEntry &app)
{
    const QString lower = (app.name + ' ' + app.id + ' ' + app.categories).toLower();
    if (lower.contains("terminal") || lower.contains("foot") || app.terminal)
        return QStringLiteral("terminal");
    if (lower.contains("flea") || lower.contains("filemanager") || lower.contains("files"))
        return QStringLiteral("folder");
    if (lower.contains("radio") || lower.contains("audio") || lower.contains("music"))
        return QStringLiteral("headphones");
    if (lower.contains("write") || lower.contains("nvim") || lower.contains("editor") || lower.contains("office"))
        return QStringLiteral("file-text");
    if (lower.contains("chromium") || lower.contains("firefox") || lower.contains("browser") || lower.contains("webbrowser"))
        return QStringLiteral("book-open");
    if (lower.contains("image") || lower.contains("imv") || lower.contains("pinta") || lower.contains("graphics"))
        return QStringLiteral("image");
    if (lower.contains("video") || lower.contains("mpv") || lower.contains("film"))
        return QStringLiteral("film");
    if (lower.contains("game") || lower.contains("steam") || lower.contains("moonlight"))
        return QStringLiteral("gamepad-2");
    if (lower.contains("settings") || lower.contains("qt6ct") || lower.contains("system"))
        return QStringLiteral("settings");
    if (lower.contains("bitwarden") || lower.contains("password"))
        return QStringLiteral("lock");
    return QStringLiteral("app-window");
}

QString iconForFile(const QString &path, bool isDir)
{
    if (isDir)
        return QStringLiteral("folder");
    const QString ext = QFileInfo(path).suffix().toLower();
    if (QStringList{"png", "jpg", "jpeg", "webp", "svg", "gif", "bmp", "avif"}.contains(ext))
        return QStringLiteral("file-image");
    if (QStringList{"mp3", "flac", "ogg", "opus", "wav", "m4a"}.contains(ext))
        return QStringLiteral("file-music");
    if (QStringList{"mp4", "mkv", "webm", "mov", "avi"}.contains(ext))
        return QStringLiteral("file-video-camera");
    if (QStringList{"zip", "tar", "gz", "xz", "zst", "bz2", "7z", "rar"}.contains(ext))
        return QStringLiteral("file-archive");
    if (QStringList{"c", "cc", "cpp", "h", "hpp", "rs", "py", "js", "ts", "lua", "qml", "sh", "json", "toml", "yaml", "yml", "xml", "html", "css"}.contains(ext))
        return QStringLiteral("file-code");
    if (QStringList{"md", "txt", "pdf", "doc", "docx", "odt", "rtf"}.contains(ext))
        return QStringLiteral("file-text");
    if (QStringList{"csv", "ods", "xls", "xlsx"}.contains(ext))
        return QStringLiteral("file-spreadsheet");
    return QStringLiteral("file");
}

QList<Result> searchApps(const QList<AppEntry> &apps, const QString &query,
                         const QHash<QString, int> &frecency)
{
    const QString q = query.trimmed();
    QList<Result> out;
    for (const AppEntry &app : apps) {
        const QString extra = app.genericName + ' ' + app.comment + ' ' + app.keywords + ' ' + app.id;
        int score = 0;
        if (q.isEmpty()) {
            score = 500;
            // Surface Tenrin's everyday core apps cleanly near the top of the empty menu.
            const QString idLower = app.id.toLower();
            if (idLower.contains("foot") || idLower.contains("flea") || idLower.contains("chromium")
                || idLower.contains("tenrin-write") || idLower.contains("tenrin-radio"))
                score += 120;
        } else {
            score = Fuzzy::scoreItem(q, app.name, extra);
        }
        if (score <= 0)
            continue;
        const int uses = frecency.value(QStringLiteral("app:") + app.id, 0);
        score += qMin(250, uses * 25);

        Result r;
        r.id = QStringLiteral("app:") + app.id;
        r.title = app.name;
        r.subtitle = !app.comment.isEmpty() ? app.comment
                     : (!app.genericName.isEmpty() ? app.genericName : app.execLine);
        r.category = QStringLiteral("App");
        r.icon = iconForApp(app);
        r.actionKind = app.terminal ? QStringLiteral("terminal") : QStringLiteral("desktop");
        r.actionPayload = app.execLine;
        r.enterLabel = QStringLiteral("Open");
        r.score = score;
        out.append(r);
    }
    std::stable_sort(out.begin(), out.end(), [](const Result &a, const Result &b) {
        if (a.score != b.score)
            return a.score > b.score;
        return a.title.compare(b.title, Qt::CaseInsensitive) < 0;
    });
    return out;
}

QList<WindowEntry> parseHyprlandClientEntries(const QByteArray &json)
{
    const QJsonArray arr = QJsonDocument::fromJson(json).array();
    QList<WindowEntry> out;
    for (const QJsonValue &val : arr) {
        const QJsonObject obj = val.toObject();
        if (!obj.value(QLatin1String("mapped")).toBool(true))
            continue;
        const QString cls = obj.value(QLatin1String("class")).toString();
        if (cls == QLatin1String("tenrin-commandbar"))
            continue;
        const QString address = obj.value(QLatin1String("address")).toString();
        if (address.isEmpty())
            continue;
        const QJsonObject ws = obj.value(QLatin1String("workspace")).toObject();
        WindowEntry entry;
        entry.address = address;
        entry.title = obj.value(QLatin1String("title")).toString();
        entry.appClass = cls;
        entry.workspaceName = ws.value(QLatin1String("name")).toString();
        entry.workspaceId = ws.value(QLatin1String("id")).toInt();
        out.append(entry);
    }
    return out;
}

QList<WindowEntry> loadWindows()
{
    if (qEnvironmentVariableIsEmpty("HYPRLAND_INSTANCE_SIGNATURE"))
        return {};
    QProcess proc;
    proc.start(QStringLiteral("hyprctl"), {QStringLiteral("clients"), QStringLiteral("-j")});
    if (!proc.waitForFinished(1200) || proc.exitCode() != 0)
        return {};
    return parseHyprlandClientEntries(proc.readAllStandardOutput());
}

QList<Result> searchWindows(const QList<WindowEntry> &windows, const QString &query)
{
    const QString q = query.trimmed();
    QList<Result> out;
    for (const WindowEntry &w : windows) {
        const QString displayTitle = w.title.isEmpty() ? w.appClass : w.title;
        const int score = q.isEmpty() ? 500 : Fuzzy::scoreItem(q, displayTitle, w.appClass + ' ' + w.workspaceName);
        if (score <= 0)
            continue;

        Result r;
        r.id = QStringLiteral("win:") + w.address;
        r.title = displayTitle;
        r.subtitle = QStringLiteral("%1  ·  Workspace %2")
                         .arg(w.appClass.isEmpty() ? QStringLiteral("Window") : w.appClass,
                              w.workspaceName.isEmpty() ? QString::number(w.workspaceId) : w.workspaceName);
        r.category = QStringLiteral("Window");
        r.icon = QStringLiteral("app-window");
        r.actionKind = QStringLiteral("window");
        r.actionPayload = w.address;
        r.enterLabel = QStringLiteral("Switch");
        r.score = score;
        out.append(r);
    }
    std::stable_sort(out.begin(), out.end(), [](const Result &a, const Result &b) {
        return a.score > b.score;
    });
    return out;
}

QList<Result> parseHyprlandClients(const QByteArray &json, const QString &query)
{
    return searchWindows(parseHyprlandClientEntries(json), query);
}

QList<Result> searchWindows(const QString &query)
{
    return searchWindows(loadWindows(), query);
}

QList<Result> browsePath(const QString &input)
{
    const QString expanded = expandHome(input.trimmed());
    QString dirPath;
    QString filter;
    if (expanded.endsWith('/')) {
        dirPath = expanded;
    } else if (QFileInfo(expanded).isDir() && input.trimmed() == QLatin1String("~")) {
        dirPath = expanded;
    } else {
        const QFileInfo fi(expanded);
        dirPath = fi.absolutePath();
        filter = fi.fileName();
    }

    QDir dir(dirPath);
    if (!dir.exists())
        return {};

    QDir::Filters flags = QDir::AllEntries | QDir::NoDotAndDotDot;
    if (filter.startsWith('.'))
        flags |= QDir::Hidden;

    const QFileInfoList entries = dir.entryInfoList(flags, QDir::DirsFirst | QDir::IgnoreCase | QDir::Name);
    QList<Result> out;

    // Allow opening the current folder directly when browsing into a directory.
    if (filter.isEmpty()) {
        Result openHere;
        openHere.id = QStringLiteral("dir:open:") + dir.absolutePath();
        openHere.title = QStringLiteral("Open %1 in Flea").arg(contractHome(dir.absolutePath()));
        openHere.subtitle = dir.absolutePath();
        openHere.category = QStringLiteral("Folder");
        openHere.icon = QStringLiteral("folder-open");
        openHere.actionKind = QStringLiteral("folder");
        openHere.actionPayload = dir.absolutePath();
        openHere.enterLabel = QStringLiteral("Open in Flea");
        openHere.score = 1500;
        out.append(openHere);
    }

    for (const QFileInfo &fi : entries) {
        const QString name = fi.fileName();
        int score = filter.isEmpty() ? (fi.isDir() ? 900 : 800) : Fuzzy::matchScore(filter, name);
        if (score <= 0)
            continue;
        if (fi.isDir())
            score += 60;

        const QString fullPath = fi.absoluteFilePath();
        const QString shortPath = contractHome(fullPath);

        Result r;
        r.id = QStringLiteral("path:") + fullPath;
        r.title = fi.isDir() ? name + '/' : name;
        r.subtitle = fi.isDir() ? shortPath : QStringLiteral("%1  ·  %2").arg(shortPath, formatBytes(fi.size()));
        r.category = fi.isDir() ? QStringLiteral("Folder") : QStringLiteral("File");
        r.icon = iconForFile(fullPath, fi.isDir());
        r.actionKind = fi.isDir() ? QStringLiteral("folder") : QStringLiteral("file");
        r.actionPayload = fullPath;
        r.secondaryPayload = fi.isDir() ? fullPath : fi.absolutePath();
        r.completeText = fi.isDir() ? (shortPath + '/') : shortPath;
        r.enterLabel = fi.isDir() ? QStringLiteral("Open in Flea") : QStringLiteral("Open");
        r.shiftEnterLabel = fi.isDir() ? QString() : QStringLiteral("Show in Flea");
        r.score = score;
        out.append(r);
    }

    std::stable_sort(out.begin(), out.end(), [](const Result &a, const Result &b) {
        return a.score > b.score;
    });
    if (out.size() > 60)
        out.resize(60);
    return out;
}

QList<Result> formatFileSearchResults(const QStringList &paths, const QString &homeDir)
{
    QList<Result> out;
    int idx = 0;
    for (const QString &raw : paths) {
        const QString fullPath = raw.trimmed();
        if (fullPath.isEmpty())
            continue;
        const QFileInfo fi(fullPath);
        const bool isDir = fi.isDir();
        QString rel = fullPath;
        if (!homeDir.isEmpty() && rel.startsWith(homeDir + '/'))
            rel = QStringLiteral("~") + rel.mid(homeDir.size());

        Result r;
        r.id = QStringLiteral("file:") + fullPath;
        r.title = fi.fileName().isEmpty() ? rel : fi.fileName();
        r.subtitle = rel;
        r.category = isDir ? QStringLiteral("Folder") : QStringLiteral("File");
        r.icon = iconForFile(fullPath, isDir);
        r.actionKind = isDir ? QStringLiteral("folder") : QStringLiteral("file");
        r.actionPayload = fullPath;
        r.secondaryPayload = isDir ? fullPath : fi.absolutePath();
        r.completeText = isDir ? (rel + '/') : rel;
        r.enterLabel = isDir ? QStringLiteral("Open in Flea") : QStringLiteral("Open");
        r.shiftEnterLabel = QStringLiteral("Show in Flea");
        r.score = 1000 - idx;
        out.append(r);
        ++idx;
    }
    return out;
}

QList<BookmarkEntry> parseChromiumBookmarks(const QByteArray &json)
{
    const QJsonObject root = QJsonDocument::fromJson(json).object().value(QLatin1String("roots")).toObject();
    QList<BookmarkEntry> out;
    for (const QString &key : {QStringLiteral("bookmark_bar"), QStringLiteral("other"), QStringLiteral("synced")}) {
        if (root.contains(key))
            collectBookmarkNode(root.value(key).toObject(), QString(), out);
    }
    return out;
}

QList<BookmarkEntry> loadBookmarks()
{
    const QString cfg = qEnvironmentVariable("XDG_CONFIG_HOME", QDir::homePath() + QStringLiteral("/.config"));
    const QStringList candidates = {
        cfg + QStringLiteral("/chromium/Default/Bookmarks"),
        cfg + QStringLiteral("/google-chrome/Default/Bookmarks"),
        cfg + QStringLiteral("/BraveSoftware/Brave-Browser/Default/Bookmarks"),
        cfg + QStringLiteral("/vivaldi/Default/Bookmarks"),
    };
    QList<BookmarkEntry> all;
    QSet<QString> seenUrls;
    for (const QString &path : candidates) {
        QFile f(path);
        if (!f.open(QIODevice::ReadOnly))
            continue;
        for (const BookmarkEntry &b : parseChromiumBookmarks(f.readAll())) {
            if (!seenUrls.contains(b.url)) {
                seenUrls.insert(b.url);
                all.append(b);
            }
        }
    }
    return all;
}

QList<Result> searchBookmarks(const QList<BookmarkEntry> &bookmarks, const QString &query)
{
    const QString q = query.trimmed();
    QList<Result> out;
    int idx = 0;
    for (const BookmarkEntry &b : bookmarks) {
        const int score = q.isEmpty() ? (900 - idx) : Fuzzy::scoreItem(q, b.title, b.url + ' ' + b.folder);
        if (score <= 0)
            continue;
        Result r;
        r.id = QStringLiteral("bm:") + b.url;
        r.title = b.title;
        r.subtitle = b.folder.isEmpty() ? b.url : QStringLiteral("%1  ·  %2").arg(b.folder, b.url);
        r.category = QStringLiteral("Bookmark");
        r.icon = QStringLiteral("book-open");
        r.actionKind = QStringLiteral("url");
        r.actionPayload = b.url;
        r.secondaryPayload = b.url;
        r.enterLabel = QStringLiteral("Open");
        r.shiftEnterLabel = QStringLiteral("Copy URL");
        r.score = score;
        out.append(r);
        ++idx;
    }
    std::stable_sort(out.begin(), out.end(), [](const Result &a, const Result &b) {
        return a.score > b.score;
    });
    if (out.size() > 40)
        out.resize(40);
    return out;
}

QList<Result> searchProcesses(const QString &query)
{
    const QString q = query.trimmed();
    const uid_t myUid = getuid();
    const pid_t myPid = getpid();
    QDir procDir(QStringLiteral("/proc"));
    const QStringList entries = procDir.entryList(QDir::Dirs | QDir::NoDotAndDotDot);

    QList<Result> out;
    for (const QString &name : entries) {
        bool ok = false;
        const pid_t pid = name.toInt(&ok);
        if (!ok || pid <= 1 || pid == myPid)
            continue;

        QFile statusFile(QStringLiteral("/proc/%1/status").arg(pid));
        if (!statusFile.open(QIODevice::ReadOnly | QIODevice::Text))
            continue;

        bool ownedByMe = false;
        QString comm;
        qint64 rssKb = 0;
        while (!statusFile.atEnd()) {
            const QByteArray line = statusFile.readLine();
            if (line.startsWith("Name:\t"))
                comm = QString::fromUtf8(line.mid(6)).trimmed();
            else if (line.startsWith("Uid:\t")) {
                const QList<QByteArray> parts = line.mid(5).trimmed().split('\t');
                if (!parts.isEmpty() && parts.first().toUInt() == myUid)
                    ownedByMe = true;
            } else if (line.startsWith("VmRSS:\t")) {
                rssKb = QString::fromLatin1(line.mid(7)).trimmed().section(' ', 0, 0).toLongLong();
            }
        }
        if (!ownedByMe || comm.isEmpty())
            continue;

        QString cmdline;
        QFile cmdFile(QStringLiteral("/proc/%1/cmdline").arg(pid));
        if (cmdFile.open(QIODevice::ReadOnly)) {
            QByteArray raw = cmdFile.readAll();
            raw.replace('\0', ' ');
            cmdline = QString::fromUtf8(raw).trimmed();
        }

        const int score = q.isEmpty() ? static_cast<int>(qMin<qint64>(900, 200 + rssKb / 1024))
                                      : Fuzzy::scoreItem(q, comm, cmdline + ' ' + QString::number(pid));
        if (score <= 0)
            continue;

        const QString rssText = rssKb > 0 ? formatBytes(rssKb * 1024) : QStringLiteral("0 B");
        Result r;
        r.id = QStringLiteral("proc:%1").arg(pid);
        r.title = comm;
        r.subtitle = QStringLiteral("PID %1  ·  %2%3")
                         .arg(pid)
                         .arg(rssText, cmdline.isEmpty() ? QString() : QStringLiteral("  ·  ") + cmdline);
        r.category = QStringLiteral("Process");
        r.icon = QStringLiteral("cpu");
        r.actionKind = QStringLiteral("kill");
        r.actionPayload = QString::number(pid);
        r.secondaryPayload = QString::number(pid);
        r.enterLabel = QStringLiteral("Quit (TERM)");
        r.shiftEnterLabel = QStringLiteral("Force kill (KILL)");
        r.score = score;
        out.append(r);
    }

    std::stable_sort(out.begin(), out.end(), [](const Result &a, const Result &b) {
        return a.score > b.score;
    });
    if (out.size() > 30)
        out.resize(30);
    return out;
}

QList<Result> parseClipboardJson(const QByteArray &json, const QString &query)
{
    const QJsonObject root = QJsonDocument::fromJson(json).object();
    const QJsonArray copies = root.value(QLatin1String("copies")).toArray();
    const QString q = query.trimmed();

    QList<Result> out;
    int idx = 0;
    for (const QJsonValue &val : copies) {
        const QJsonObject obj = val.toObject();
        const QString id = obj.value(QLatin1String("id")).toString();
        const QString kind = obj.value(QLatin1String("kind")).toString();
        const QString preview = obj.value(QLatin1String("preview")).toString().simplified();
        const qint64 bytes = obj.value(QLatin1String("bytes")).toInteger();
        const int lines = obj.value(QLatin1String("lines")).toInt();
        if (id.isEmpty())
            continue;

        const bool isPicture = (kind == QLatin1String("picture"));
        const QString title = isPicture ? QStringLiteral("Image (%1)").arg(formatBytes(bytes)) : preview;
        const int score = q.isEmpty() ? (1000 - idx) : Fuzzy::scoreItem(q, title, kind);
        if (score <= 0)
            continue;

        Result r;
        r.id = QStringLiteral("clip:") + id;
        r.title = title;
        r.subtitle = isPicture ? QStringLiteral("PNG image in clipboard history")
                               : QStringLiteral("%1 %2  ·  %3")
                                     .arg(lines)
                                     .arg(lines == 1 ? QStringLiteral("line") : QStringLiteral("lines"),
                                          formatBytes(bytes));
        r.category = QStringLiteral("Clipboard");
        r.icon = isPicture ? QStringLiteral("image") : QStringLiteral("clipboard-list");
        r.actionKind = QStringLiteral("clipboard");
        r.actionPayload = id;
        r.enterLabel = QStringLiteral("Copy");
        r.score = score;
        out.append(r);
        ++idx;
    }

    std::stable_sort(out.begin(), out.end(), [](const Result &a, const Result &b) {
        return a.score > b.score;
    });
    if (out.size() > 40)
        out.resize(40);
    return out;
}

QList<Result> searchClipboard(const QString &query)
{
    QProcess proc;
    proc.start(QStringLiteral("tenrin"), {QStringLiteral("--json"), QStringLiteral("clipboard")});
    if (!proc.waitForFinished(1200) || proc.exitCode() != 0)
        return {};
    return parseClipboardJson(proc.readAllStandardOutput(), query);
}

QList<Result> searchThemes(const QString &query)
{
    const QString q = query.trimmed();
    QList<Result> out;
    int idx = 0;
    for (const BuiltinAction &a : kThemes) {
        const int score = q.isEmpty()
            ? (900 - idx)
            : Fuzzy::scoreItem(q, QString::fromUtf8(a.title),
                               QString::fromUtf8(a.subtitle) + ' ' + QString::fromUtf8(a.keywords));
        if (score > 0)
            out.append(makeActionResult(a, score));
        ++idx;
    }
    std::stable_sort(out.begin(), out.end(), [](const Result &a, const Result &b) {
        return a.score > b.score;
    });
    return out;
}

QList<Result> searchSystemActions(const QString &query, bool includeThemes)
{
    const QString q = query.trimmed();
    QList<Result> out;
    int idx = 0;
    for (const BuiltinAction &a : kSystemActions) {
        const int score = q.isEmpty()
            ? (400 - idx)
            : Fuzzy::scoreItem(q, QString::fromUtf8(a.title),
                               QString::fromUtf8(a.subtitle) + ' ' + QString::fromUtf8(a.keywords));
        if (score > 0)
            out.append(makeActionResult(a, score));
        ++idx;
    }
    if (includeThemes) {
        for (const BuiltinAction &a : kThemes) {
            const int score = q.isEmpty()
                ? 0 // keep themes out of empty default list unless searching or using `theme `
                : Fuzzy::scoreItem(q, QString::fromUtf8(a.title),
                                   QString::fromUtf8(a.subtitle) + ' ' + QString::fromUtf8(a.keywords));
            if (score > 0)
                out.append(makeActionResult(a, score));
        }
    }
    std::stable_sort(out.begin(), out.end(), [](const Result &a, const Result &b) {
        return a.score > b.score;
    });
    return out;
}

std::optional<Result> detectWebUrl(const QString &input)
{
    const QString trimmed = input.trimmed();
    if (trimmed.isEmpty() || trimmed.contains(' '))
        return std::nullopt;

    // Explicit scheme
    if (trimmed.startsWith(QLatin1String("http://"), Qt::CaseInsensitive)
        || trimmed.startsWith(QLatin1String("https://"), Qt::CaseInsensitive)) {
        Result r;
        r.id = QStringLiteral("url:") + trimmed;
        r.title = trimmed;
        r.subtitle = QStringLiteral("Open web address in browser");
        r.category = QStringLiteral("Web");
        r.icon = QStringLiteral("book-open");
        r.actionKind = QStringLiteral("url");
        r.actionPayload = trimmed;
        r.secondaryPayload = trimmed;
        r.enterLabel = QStringLiteral("Open");
        r.shiftEnterLabel = QStringLiteral("Copy URL");
        r.score = 1900;
        return r;
    }

    // localhost[:port][/path] or 127.0.0.1[:port]
    static const QRegularExpression localRe(
        QStringLiteral("^(localhost|127\\.0\\.0\\.1)(:\\d{1,5})?(/\\S*)?$"),
        QRegularExpression::CaseInsensitiveOption);
    if (localRe.match(trimmed).hasMatch()) {
        const QString full = QStringLiteral("http://") + trimmed;
        Result r;
        r.id = QStringLiteral("url:") + full;
        r.title = full;
        r.subtitle = QStringLiteral("Open local server in browser");
        r.category = QStringLiteral("Web");
        r.icon = QStringLiteral("book-open");
        r.actionKind = QStringLiteral("url");
        r.actionPayload = full;
        r.secondaryPayload = full;
        r.enterLabel = QStringLiteral("Open");
        r.shiftEnterLabel = QStringLiteral("Copy URL");
        r.score = 1900;
        return r;
    }

    // Bare domain like example.com, docs.archlinux.org/title/...
    static const QRegularExpression domainRe(
        QStringLiteral("^([a-zA-Z0-9-]+\\.)+(com|org|net|io|dev|co|uk|me|app|ai|edu|gov|gg|sh|xyz|info|de|fr|jp|nl|se|ca|au|nz|ch|eu)(:\\d{1,5})?(/\\S*)?$"),
        QRegularExpression::CaseInsensitiveOption);
    if (domainRe.match(trimmed).hasMatch()) {
        const QString full = QStringLiteral("https://") + trimmed;
        Result r;
        r.id = QStringLiteral("url:") + full;
        r.title = full;
        r.subtitle = QStringLiteral("Open in browser");
        r.category = QStringLiteral("Web");
        r.icon = QStringLiteral("book-open");
        r.actionKind = QStringLiteral("url");
        r.actionPayload = full;
        r.secondaryPayload = full;
        r.enterLabel = QStringLiteral("Open");
        r.shiftEnterLabel = QStringLiteral("Copy URL");
        r.score = 1850;
        return r;
    }
    return std::nullopt;
}

namespace {

struct KnownAgentSpec {
    const char *id;
    const char *label;
    const char *binary;
};

constexpr KnownAgentSpec kKnownAgents[] = {
    {"claude", "Claude Code", "claude"},
    {"codex", "Codex", "codex"},
    {"gemini", "Gemini CLI", "gemini"},
    {"antigravity", "Antigravity", "agy"},
    {"opencode", "OpenCode", "opencode"},
    {"aider", "Aider", "aider"},
    {"grok", "Grok", "grok"},
};

QString labelForAgentId(const QString &id)
{
    for (const KnownAgentSpec &s : kKnownAgents) {
        if (id == QLatin1String(s.id))
            return QString::fromUtf8(s.label);
    }
    if (id.isEmpty())
        return QStringLiteral("AI Agent");
    return id.left(1).toUpper() + id.mid(1);
}

bool isDirectUrl(const QString &cmd)
{
    return cmd.startsWith(QLatin1String("http://"), Qt::CaseInsensitive)
        || cmd.startsWith(QLatin1String("https://"), Qt::CaseInsensitive);
}

QList<Result> makeWebChatResults(const QString &trimmedPrompt, int baseScore)
{
    const QString encoded = QString::fromLatin1(QUrl::toPercentEncoding(trimmedPrompt));
    QList<Result> out;

    struct WebAi {
        const char *id;
        const char *name;
        const char *baseUrl;
        const char *queryTemplate; // empty when site does not accept ?q=
    };
    static constexpr WebAi kWebAis[] = {
        {"claude", "Claude (Web)", "https://claude.ai/new", "https://claude.ai/new?q=%1"},
        {"chatgpt", "ChatGPT", "https://chatgpt.com/", "https://chatgpt.com/?q=%1"},
        {"perplexity", "Perplexity", "https://www.perplexity.ai/", "https://www.perplexity.ai/search?q=%1"},
        {"gemini", "Gemini (Web)", "https://gemini.google.com/app", ""},
    };

    int idx = 0;
    for (const WebAi &w : kWebAis) {
        const QString name = QString::fromUtf8(w.name);
        const QString base = QString::fromUtf8(w.baseUrl);
        const QString tmpl = QString::fromUtf8(w.queryTemplate);

        Result r;
        r.id = QStringLiteral("ai:web:") + QString::fromUtf8(w.id);
        r.title = trimmedPrompt.isEmpty() ? QStringLiteral("Open %1").arg(name)
                                          : QStringLiteral("Ask %1: %2").arg(name, trimmedPrompt);
        r.category = QStringLiteral("Web AI");
        r.icon = QStringLiteral("bot");
        r.score = baseScore - idx * 10;

        if (!trimmedPrompt.isEmpty() && !tmpl.isEmpty()) {
            const QString url = tmpl.arg(encoded);
            r.subtitle = url;
            r.actionKind = QStringLiteral("url");
            r.actionPayload = url;
            r.secondaryPayload = url;
            r.enterLabel = QStringLiteral("Open");
            r.shiftEnterLabel = QStringLiteral("Copy URL");
        } else if (!trimmedPrompt.isEmpty() && tmpl.isEmpty()) {
            r.subtitle = QStringLiteral("%1  ·  copies prompt to clipboard").arg(base);
            r.actionKind = QStringLiteral("url-copy");
            r.actionPayload = base;
            r.secondaryPayload = trimmedPrompt;
            r.enterLabel = QStringLiteral("Open & Copy");
            r.shiftEnterLabel = QStringLiteral("Copy prompt");
        } else {
            r.subtitle = base;
            r.actionKind = QStringLiteral("url");
            r.actionPayload = base;
            r.secondaryPayload = base;
            r.enterLabel = QStringLiteral("Open");
            r.shiftEnterLabel = QStringLiteral("Copy URL");
        }
        out.append(r);
        ++idx;
    }
    return out;
}

Result makeCliAgentResult(const QString &agentId, const QString &trimmedPrompt, int score,
                          bool isDefault, bool hasDefault)
{
    const QString label = labelForAgentId(agentId);
    Result r;
    r.id = QStringLiteral("ai:agent:") + agentId;
    if (trimmedPrompt.isEmpty()) {
        r.title = isDefault ? QStringLiteral("Open %1 (default)").arg(label)
                            : QStringLiteral("Open %1").arg(label);
        r.subtitle = hasDefault ? QStringLiteral("tenrin agent launch %1").arg(agentId)
                                : QStringLiteral("Installed CLI agent  ·  tenrin agent launch %1").arg(agentId);
        r.enterLabel = QStringLiteral("Open");
    } else {
        r.title = QStringLiteral("Ask %1: %2").arg(label, trimmedPrompt);
        r.subtitle = hasDefault ? QStringLiteral("tenrin agent launch %1 --prompt …").arg(agentId)
                                : QStringLiteral("No default set  ·  launch %1 in terminal").arg(label);
        r.enterLabel = QStringLiteral("Ask");
    }
    r.category = QStringLiteral("AI");
    r.icon = QStringLiteral("bot");
    r.actionKind = QStringLiteral("ai");
    r.actionPayload = agentId + QChar(0x1f) + trimmedPrompt;
    r.score = score;
    return r;
}

} // namespace

AgentConfig parseAgentConfig(const QString &text)
{
    AgentConfig cfg;
    QString firstAccountAgent;
    auto addConfigured = [&cfg](const QString &id) {
        if (!id.isEmpty() && !cfg.configuredIds.contains(id))
            cfg.configuredIds.append(id);
    };

    for (const QString &rawLine : text.split('\n')) {
        const QString line = rawLine.trimmed();
        if (line.isEmpty() || line.startsWith('#'))
            continue;
        const qsizetype eq = line.indexOf('=');
        if (eq <= 0)
            continue;
        const QString key = line.left(eq).trimmed();
        const QString val = line.mid(eq + 1).trimmed();
        if (key == QLatin1String("default") && !val.isEmpty()) {
            cfg.defaultAgent = val.toLower();
            addConfigured(cfg.defaultAgent);
        } else if (key == QLatin1String("account")) {
            const qsizetype pipe = val.indexOf('|');
            if (pipe > 0) {
                const QString id = val.left(pipe).trimmed().toLower();
                if (!id.isEmpty()) {
                    if (firstAccountAgent.isEmpty())
                        firstAccountAgent = id;
                    addConfigured(id);
                }
            }
        } else if (key.startsWith(QLatin1String("command."))) {
            const QString id = key.mid(8).trimmed().toLower();
            if (!id.isEmpty() && !val.isEmpty())
                addConfigured(id);
        }
    }
    if (cfg.defaultAgent.isEmpty() && !firstAccountAgent.isEmpty())
        cfg.defaultAgent = firstAccountAgent;
    return cfg;
}

AgentConfig loadAgentConfig(const QString &path)
{
    QString resolved = path;
    if (resolved.isEmpty()) {
        const QString cfgDir = qEnvironmentVariable("XDG_CONFIG_HOME",
                                                    QDir::homePath() + QStringLiteral("/.config"));
        resolved = cfgDir + QStringLiteral("/tenrin/agents");
    }
    QFile f(resolved);
    if (!f.open(QIODevice::ReadOnly | QIODevice::Text))
        return {};
    return parseAgentConfig(QString::fromUtf8(f.readAll()));
}

QStringList detectInstalledAgents()
{
    QStringList found;
    const QString localBin = QDir::homePath() + QStringLiteral("/.local/bin");
    for (const KnownAgentSpec &s : kKnownAgents) {
        const QString bin = QString::fromUtf8(s.binary);
        const bool inPath = !QStandardPaths::findExecutable(bin).isEmpty();
        const bool inLocal = !inPath && QFileInfo(localBin + '/' + bin).isExecutable();
        if (inPath || inLocal)
            found.append(QString::fromUtf8(s.id));
    }
    return found;
}

QList<Result> evaluateAi(const QString &prompt,
                         const AgentConfig &config,
                         const QStringList &installedAgents)
{
    const QString trimmed = prompt.trimmed();
    QList<Result> out;
    QSet<QString> seenAgents;

    if (!config.defaultAgent.isEmpty()) {
        // Default agent configured: put it first, then other configured/installed
        // local agents, then web chat options, then resume & status.
        out.append(makeCliAgentResult(config.defaultAgent, trimmed, 1950, true, true));
        seenAgents.insert(config.defaultAgent);

        int otherScore = 1880;
        for (const QString &id : config.configuredIds) {
            if (seenAgents.contains(id))
                continue;
            seenAgents.insert(id);
            out.append(makeCliAgentResult(id, trimmed, otherScore, false, true));
            otherScore -= 5;
        }
        for (const QString &id : installedAgents) {
            if (seenAgents.contains(id))
                continue;
            seenAgents.insert(id);
            out.append(makeCliAgentResult(id, trimmed, otherScore, false, true));
            otherScore -= 5;
        }

        out.append(makeWebChatResults(trimmed, 1750));

        Result resume;
        resume.id = QStringLiteral("ai:resume");
        resume.title = QStringLiteral("Resume last AI session");
        resume.subtitle = QStringLiteral("tenrin agent resume");
        resume.category = QStringLiteral("AI");
        resume.icon = QStringLiteral("bot");
        resume.actionKind = QStringLiteral("command");
        resume.actionPayload = QStringLiteral("tenrin agent resume");
        resume.enterLabel = QStringLiteral("Resume");
        resume.score = 1500;
        out.append(resume);
    } else {
        // No default agent configured: show an inline picker of any installed/configured
        // CLI agents first, followed immediately by web chat options (Claude, ChatGPT, …).
        int pickerScore = 1920;
        for (const QString &id : installedAgents) {
            if (seenAgents.contains(id))
                continue;
            seenAgents.insert(id);
            out.append(makeCliAgentResult(id, trimmed, pickerScore, false, false));
            pickerScore -= 5;
        }
        for (const QString &id : config.configuredIds) {
            if (seenAgents.contains(id))
                continue;
            seenAgents.insert(id);
            out.append(makeCliAgentResult(id, trimmed, pickerScore, false, false));
            pickerScore -= 5;
        }

        out.append(makeWebChatResults(trimmed, 1850));
    }

    Result status;
    status.id = QStringLiteral("ai:status");
    status.title = QStringLiteral("AI Agent Status & Accounts");
    status.subtitle = config.defaultAgent.isEmpty()
        ? QStringLiteral("No default set — configure with tenrin agent account add …")
        : QStringLiteral("Run tenrin agent status in a terminal");
    status.category = QStringLiteral("AI");
    status.icon = QStringLiteral("bot");
    status.actionKind = QStringLiteral("command");
    status.actionPayload = QStringLiteral("foot sh -c 'tenrin agent status; echo; read -n 1 -r -p \"Press any key to close...\"'");
    status.enterLabel = QStringLiteral("Open");
    status.score = 1400;
    out.append(status);

    return out;
}

QList<Result> evaluateAi(const QString &prompt)
{
    return evaluateAi(prompt, loadAgentConfig(), detectInstalledAgents());
}

QList<CustomCommand> defaultWebCommands()
{
    return {
        {QStringLiteral("ddg"), QStringLiteral("DuckDuckGo"), QStringLiteral("https://duckduckgo.com/?q=%s")},
        {QStringLiteral("g"), QStringLiteral("Google"), QStringLiteral("https://www.google.com/search?q=%s")},
        {QStringLiteral("yt"), QStringLiteral("YouTube"), QStringLiteral("https://www.youtube.com/results?search_query=%s")},
        {QStringLiteral("gh"), QStringLiteral("GitHub"), QStringLiteral("https://github.com/search?q=%s")},
        {QStringLiteral("wiki"), QStringLiteral("Wikipedia"), QStringLiteral("https://en.wikipedia.org/wiki/Special:Search?search=%s")},
        {QStringLiteral("arch"), QStringLiteral("Arch Wiki"), QStringLiteral("https://wiki.archlinux.org/index.php?search=%s")},
    };
}

QList<CustomCommand> mergeCustomCommands(const QList<CustomCommand> &defaults,
                                         const QList<CustomCommand> &overrides)
{
    QList<CustomCommand> merged = defaults;
    for (const CustomCommand &ov : overrides) {
        bool replaced = false;
        for (CustomCommand &existing : merged) {
            if (existing.keyword == ov.keyword) {
                existing = ov;
                replaced = true;
                break;
            }
        }
        if (!replaced)
            merged.append(ov);
    }
    return merged;
}

QList<CustomCommand> parseCustomCommands(const QString &text)
{
    QList<CustomCommand> out;
    for (const QString &rawLine : text.split('\n')) {
        const QString line = rawLine.trimmed();
        if (line.isEmpty() || line.startsWith('#'))
            continue;
        const qsizetype eq = line.indexOf('=');
        if (eq <= 0)
            continue;
        const QString kw = line.left(eq).trimmed().toLower();
        const QString rhs = line.mid(eq + 1).trimmed();
        if (kw.isEmpty() || rhs.isEmpty())
            continue;

        QString label;
        QString cmd;
        const qsizetype pipe = rhs.indexOf('|');
        if (pipe > 0) {
            label = rhs.left(pipe).trimmed();
            cmd = rhs.mid(pipe + 1).trimmed();
        } else {
            label = kw;
            cmd = rhs;
        }
        if (!cmd.isEmpty())
            out.append({kw, label, cmd});
    }
    return out;
}

QList<CustomCommand> loadCustomCommands(const QString &path)
{
    QList<CustomCommand> userCommands;
    QFile f(path);
    if (f.open(QIODevice::ReadOnly | QIODevice::Text))
        userCommands = parseCustomCommands(QString::fromUtf8(f.readAll()));
    return mergeCustomCommands(defaultWebCommands(), userCommands);
}

QList<Result> matchCustomCommands(const QList<CustomCommand> &commands, const QString &input,
                                  bool *outExactMode)
{
    if (outExactMode)
        *outExactMode = false;
    const QString trimmed = input.trimmed();
    if (trimmed.isEmpty() || commands.isEmpty())
        return {};

    const QString firstWord = trimmed.section(' ', 0, 0).toLower();
    const QString arg = trimmed.contains(' ') ? trimmed.section(' ', 1).trimmed() : QString();
    const bool hasTrailingSpace = !trimmed.contains(' ') && input.endsWith(' ');

    QList<Result> out;
    for (const CustomCommand &c : commands) {
        const bool isUrl = isDirectUrl(c.command);
        const bool takesArg = c.command.contains(QLatin1String("%s"));

        if (c.keyword == firstWord) {
            if (takesArg && arg.isEmpty()) {
                Result r;
                r.id = QStringLiteral("custom:") + c.keyword;
                r.title = c.label;
                r.category = isUrl ? QStringLiteral("Web") : QStringLiteral("Command");
                r.icon = isUrl ? QStringLiteral("search") : QStringLiteral("terminal");
                r.actionKind = QStringLiteral("query");
                r.actionPayload = c.keyword + ' ';
                r.completeText = c.keyword + ' ';
                if (hasTrailingSpace) {
                    if (outExactMode)
                        *outExactMode = true;
                    r.subtitle = isUrl
                        ? QStringLiteral("Type your query to search %1…").arg(c.label)
                        : QStringLiteral("Type an argument for %1…").arg(c.label);
                    r.enterLabel = isUrl ? QStringLiteral("Search") : QStringLiteral("Run");
                    r.score = 1920;
                } else {
                    // Bare keyword before space: keep score below app matches so
                    // typing "g" still surfaces apps starting with g first.
                    r.subtitle = QStringLiteral("Type %1 <query> to %2")
                                     .arg(c.keyword, isUrl ? QStringLiteral("search") : QStringLiteral("run"));
                    r.enterLabel = QStringLiteral("Use");
                    r.score = 320;
                }
                out.append(r);
                continue;
            }

            if (outExactMode)
                *outExactMode = true;
            QString finalCmd = c.command;
            if (takesArg) {
                QString safeArg = arg;
                if (isUrl || finalCmd.contains(QLatin1String("http://"))
                    || finalCmd.contains(QLatin1String("https://"))) {
                    safeArg = QString::fromLatin1(QUrl::toPercentEncoding(arg));
                } else {
                    safeArg.replace('\'', QStringLiteral("'\\''"));
                    safeArg = '\'' + safeArg + '\'';
                }
                finalCmd.replace(QLatin1String("%s"), safeArg);
            }
            Result r;
            r.id = QStringLiteral("custom:") + c.keyword;
            r.title = arg.isEmpty() ? c.label : QStringLiteral("%1: %2").arg(c.label, arg);
            r.subtitle = finalCmd;
            if (isUrl) {
                r.category = QStringLiteral("Web");
                r.icon = takesArg ? QStringLiteral("search") : QStringLiteral("book-open");
                r.actionKind = QStringLiteral("url");
                r.actionPayload = finalCmd;
                r.secondaryPayload = finalCmd;
                r.enterLabel = takesArg ? QStringLiteral("Search") : QStringLiteral("Open");
                r.shiftEnterLabel = QStringLiteral("Copy URL");
            } else {
                r.category = QStringLiteral("Command");
                r.icon = QStringLiteral("terminal");
                r.actionKind = QStringLiteral("command");
                r.actionPayload = finalCmd;
                r.enterLabel = QStringLiteral("Run");
            }
            r.score = 1920;
            out.append(r);
        } else if (arg.isEmpty() && !takesArg) {
            const int score = Fuzzy::scoreItem(trimmed, c.keyword, c.label);
            if (score > 0) {
                Result r;
                r.id = QStringLiteral("custom:") + c.keyword;
                r.title = c.label;
                r.subtitle = QStringLiteral("%1  ·  %2").arg(c.keyword, c.command);
                if (isUrl) {
                    r.category = QStringLiteral("Web");
                    r.icon = QStringLiteral("book-open");
                    r.actionKind = QStringLiteral("url");
                    r.actionPayload = c.command;
                    r.secondaryPayload = c.command;
                    r.enterLabel = QStringLiteral("Open");
                    r.shiftEnterLabel = QStringLiteral("Copy URL");
                } else {
                    r.category = QStringLiteral("Command");
                    r.icon = QStringLiteral("terminal");
                    r.actionKind = QStringLiteral("command");
                    r.actionPayload = c.command;
                    r.enterLabel = QStringLiteral("Run");
                }
                r.score = score;
                out.append(r);
            }
        }
    }
    return out;
}

QList<Result> helpItems(const QString &filter)
{
    struct Tip {
        const char *title;
        const char *subtitle;
        const char *example;
        const char *icon;
    };
    static constexpr Tip kTips[] = {
        {"Calculator", "Maths, percentages, functions, hex/bin", "12*8 + 15%", "stretch-horizontal"},
        {"Units", "Length, weight, temp, data, speed, time", "5 km to mi", "stretch-horizontal"},
        {"Currency", "Daily-cached rates plus bare $50 / £50 / €50 / ¥5000", "$50", "refresh-cw"},
        {"Time Zones & Dates", "World clocks, countdowns, Unix timestamps", "time in tokyo", "alarm-clock"},
        {"Web Search (ddg, g, yt, gh, wiki, arch)", "Built-in overridable web search keywords", "ddg ", "search"},
        {"Windows (w)", "Open windows also appear in plain search; w lists all", "w ", "app-window"},
        {"Browse Folders (~ /)", "Navigate directories; Tab completes folders", "~/", "folder-open"},
        {"Search Files (.ext / f)", "Fast home search via fd (.pdf or f notes)", "f ", "search"},
        {"Clipboard History (cb)", "Search copied text & images via tenrin clipboard", "cb ", "clipboard-list"},
        {"Themes (theme)", "Switch between themes", "theme ", "palette"},
        {"Emoji & Symbols (:)", "Enter types via wtype (clipboard fallback); Shift+Enter copies", ":fire", "circle-dot"},
        {"Browser Bookmarks (b)", "Search saved Chromium/Brave bookmarks", "b ", "book-open"},
        {"Dev Generators", "uuid, sha256, md5, base64/b64, b64d, url, hex, #7aa2f7", "uuid", "file-code"},
        {"Kill Process (kill)", "Enter sends SIGTERM; Shift+Enter sends SIGKILL", "kill ", "cpu"},
        {"AI Agent & Web Chat (ai)", "Default CLI agent, inline picker, plus Claude / ChatGPT / Perplexity / Gemini", "ai ", "bot"},
        {"Web & Localhost", "Open any domain or localhost:3000 directly", "localhost:3000", "book-open"},
        {"Custom Keywords", "Add `kw = Label | https://…%s` or command in ~/.config/tenrin/commandbar/commands", ">", "terminal"},
    };

    const QString q = filter.trimmed();
    QList<Result> out;
    int idx = 0;
    for (const Tip &t : kTips) {
        const QString title = QString::fromUtf8(t.title);
        const QString sub = QString::fromUtf8(t.subtitle);
        const QString ex = QString::fromUtf8(t.example);
        const int score = q.isEmpty() ? (1000 - idx) : Fuzzy::scoreItem(q, title, sub + ' ' + ex);
        if (score <= 0)
            continue;
        Result r;
        r.id = QStringLiteral("help:%1").arg(idx);
        r.title = title;
        r.subtitle = QStringLiteral("%1  ·  try: %2").arg(sub, ex);
        r.category = QStringLiteral("Help");
        r.icon = QString::fromUtf8(t.icon);
        r.actionKind = QStringLiteral("query");
        r.actionPayload = ex;
        r.enterLabel = QStringLiteral("Try");
        r.score = score;
        out.append(r);
        ++idx;
    }
    return out;
}

QHash<QString, int> loadFrecency(const QString &path)
{
    QHash<QString, int> out;
    QFile f(path);
    if (!f.open(QIODevice::ReadOnly))
        return out;
    const QJsonObject obj = QJsonDocument::fromJson(f.readAll()).object();
    for (auto it = obj.constBegin(); it != obj.constEnd(); ++it)
        out.insert(it.key(), it.value().toInt());
    return out;
}

void saveFrecency(const QString &path, const QHash<QString, int> &frecency)
{
    QDir().mkpath(QFileInfo(path).absolutePath());
    QJsonObject obj;
    for (auto it = frecency.constBegin(); it != frecency.constEnd(); ++it)
        obj.insert(it.key(), it.value());
    QFile f(path);
    if (f.open(QIODevice::WriteOnly | QIODevice::Truncate))
        f.write(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

} // namespace Providers
