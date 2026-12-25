#include "engine.h"
#include "calc.h"
#include "devtools.h"
#include "emoji.h"

#include <QClipboard>
#include <QCoreApplication>
#include <QDir>
#include <QFile>
#include <QGuiApplication>
#include <QJSEngine>
#include <QLocalSocket>
#include <QNetworkReply>
#include <QNetworkRequest>
#include <QQmlEngine>
#include <QRegularExpression>
#include <QStandardPaths>
#include <QUrl>
#include <algorithm>
#include <csignal>

namespace {
CommandBar *s_instance = nullptr;
} // namespace

QString commandBarSocketPath()
{
    QString runtime = qEnvironmentVariable("XDG_RUNTIME_DIR");
    if (runtime.isEmpty())
        runtime = QDir::tempPath();
    return runtime + QStringLiteral("/tenrin-commandbar.sock");
}

CommandBar::CommandBar(QObject *parent) : QObject(parent)
{
    s_instance = this;
    m_stayOpen = !qEnvironmentVariableIsEmpty("TENRIN_COMMANDBAR_STAY_OPEN")
        || !qEnvironmentVariableIsEmpty("TENRIN_COMMANDBAR_PICTURE");

    const QString state = qEnvironmentVariable("XDG_STATE_HOME",
                                               QDir::homePath() + QStringLiteral("/.local/state"));
    const QString cache = qEnvironmentVariable("XDG_CACHE_HOME",
                                               QDir::homePath() + QStringLiteral("/.cache"));
    const QString config = qEnvironmentVariable("XDG_CONFIG_HOME",
                                                QDir::homePath() + QStringLiteral("/.config"));

    m_frecencyPath = state + QStringLiteral("/tenrin/commandbar/history.json");
    m_ratesCachePath = cache + QStringLiteral("/tenrin/commandbar/rates.json");
    m_customCommandsPath = config + QStringLiteral("/tenrin/commandbar/commands");
    m_agentsConfigPath = config + QStringLiteral("/tenrin/agents");

    m_fdDebounce.setSingleShot(true);
    m_fdDebounce.setInterval(90);
    connect(&m_fdDebounce, &QTimer::timeout, this, [this] {
        startFileSearch(m_pendingFdPattern, m_pendingFdExt);
    });

    m_statusClearTimer.setSingleShot(true);
    m_statusClearTimer.setInterval(2200);
    connect(&m_statusClearTimer, &QTimer::timeout, this, [this] {
        if (!m_statusMessage.isEmpty()) {
            m_statusMessage.clear();
            emit statusChanged();
        }
    });

    reloadCaches();
    evaluate(QString(), false);
}

CommandBar::~CommandBar()
{
    cancelFileSearch();
    if (s_instance == this)
        s_instance = nullptr;
}

CommandBar *CommandBar::create(QQmlEngine *, QJSEngine *js)
{
    Q_ASSERT(s_instance != nullptr);
    QJSEngine::setObjectOwnership(s_instance, QJSEngine::CppOwnership);
    Q_UNUSED(js);
    return s_instance;
}

bool CommandBar::listen()
{
    const QString path = commandBarSocketPath();
    QLocalServer::removeServer(path);
    if (!m_server.listen(path))
        return false;
    QFile::setPermissions(path, QFileDevice::ReadOwner | QFileDevice::WriteOwner);
    connect(&m_server, &QLocalServer::newConnection, this, [this] {
        while (QLocalSocket *sock = m_server.nextPendingConnection()) {
            connect(sock, &QLocalSocket::readyRead, this, [this, sock] {
                if (!sock->canReadLine())
                    return;
                const QString line = QString::fromUtf8(sock->readLine()).trimmed();
                const QStringList words = line.split('\t');
                handleSocketCommand(words);
                sock->write("ok\n");
                sock->flush();
                sock->disconnectFromServer();
            });
            connect(sock, &QLocalSocket::disconnected, sock, &QObject::deleteLater);
        }
    });
    return true;
}

void CommandBar::handleSocketCommand(const QStringList &words)
{
    const QString verb = words.value(0);
    if (verb == QLatin1String("toggle")) {
        emit toggleRequested();
    } else if (verb == QLatin1String("show")) {
        emit showRequested(words.mid(1).join(' '));
    } else if (verb == QLatin1String("hide")) {
        emit hideRequested();
    }
}

void CommandBar::reloadCaches()
{
    m_apps = Providers::loadDesktopApps();
    m_windows = Providers::loadWindows();
    m_bookmarks = Providers::loadBookmarks();
    m_customCommands = Providers::loadCustomCommands(m_customCommandsPath);
    m_agentConfig = Providers::loadAgentConfig(m_agentsConfigPath);
    m_installedAgents = Providers::detectInstalledAgents();
    m_frecency = Providers::loadFrecency(m_frecencyPath);
    m_rates = Convert::loadRates(m_ratesCachePath);
}

void CommandBar::prepareForShow(const QString &initialQuery)
{
    reloadCaches();
    m_statusMessage.clear();
    emit statusChanged();
    if (m_query != initialQuery) {
        m_query = initialQuery;
        emit queryChanged();
    }
    evaluate(m_query, true);
}

void CommandBar::requestHide()
{
    cancelFileSearch();
    emit hideRequested();
}

void CommandBar::setQuery(const QString &q)
{
    if (m_query == q)
        return;
    m_query = q;
    emit queryChanged();
    evaluate(m_query, true);
}

void CommandBar::setResults(const QList<Result> &list, const QString &badge, const QString &icon)
{
    m_results = list;
    m_resultsVariant.clear();
    m_resultsVariant.reserve(list.size());
    for (const Result &r : list)
        m_resultsVariant.append(r.toVariantMap());
    emit resultsChanged();

    if (m_modeBadge != badge || m_modeIcon != icon) {
        m_modeBadge = badge;
        m_modeIcon = icon;
        emit modeChanged();
    }
}

void CommandBar::cancelFileSearch()
{
    m_fdDebounce.stop();
    if (m_fdProcess) {
        m_fdProcess->disconnect(this);
        if (m_fdProcess->state() != QProcess::NotRunning) {
            m_fdProcess->kill();
            m_fdProcess->waitForFinished(200);
        }
        m_fdProcess->deleteLater();
        m_fdProcess = nullptr;
    }
    if (m_busy) {
        m_busy = false;
        emit busyChanged();
    }
}

void CommandBar::startFileSearch(const QString &pattern, const QString &extFilter)
{
    cancelFileSearch();
    const QString home = QDir::homePath();
    QStringList args = {
        QStringLiteral("--max-results"), QStringLiteral("40"),
        QStringLiteral("--color"), QStringLiteral("never"),
        QStringLiteral("--ignore-case"),
        QStringLiteral("--exclude"), QStringLiteral(".git"),
        QStringLiteral("--exclude"), QStringLiteral("node_modules"),
        QStringLiteral("--exclude"), QStringLiteral(".cache"),
    };
    if (!extFilter.isEmpty()) {
        args << QStringLiteral("--extension") << extFilter;
    }
    args << (pattern.isEmpty() ? QStringLiteral(".") : pattern);
    args << home;

    auto *proc = new QProcess(this);
    m_fdProcess = proc;
    m_busy = true;
    emit busyChanged();

    connect(proc, QOverload<int, QProcess::ExitStatus>::of(&QProcess::finished), this,
            [this, proc, home](int, QProcess::ExitStatus) {
                if (m_fdProcess != proc)
                    return;
                const QString out = QString::fromUtf8(proc->readAllStandardOutput());
                const QStringList lines = out.split('\n', Qt::SkipEmptyParts);
                m_fdProcess = nullptr;
                proc->deleteLater();
                m_busy = false;
                emit busyChanged();
                setResults(Providers::formatFileSearchResults(lines, home),
                           QStringLiteral("FILES"), QStringLiteral("folder-open"));
            });
    connect(proc, &QProcess::errorOccurred, this, [this, proc](QProcess::ProcessError) {
        if (m_fdProcess != proc)
            return;
        m_fdProcess = nullptr;
        proc->deleteLater();
        m_busy = false;
        emit busyChanged();
    });
    proc->start(QStringLiteral("fd"), args);
}

void CommandBar::maybeRefreshRates()
{
    if (m_ratesFetchInFlight || !Convert::ratesNeedRefresh(m_rates))
        return;
    m_ratesFetchInFlight = true;
    QNetworkRequest req(QUrl(QStringLiteral("https://api.frankfurter.dev/v1/latest?base=USD")));
    req.setTransferTimeout(4000);
    QNetworkReply *reply = m_net.get(req);
    connect(reply, &QNetworkReply::finished, this, [this, reply] {
        m_ratesFetchInFlight = false;
        const QByteArray body = reply->readAll();
        const auto err = reply->error();
        reply->deleteLater();
        if (err != QNetworkReply::NoError || body.isEmpty())
            return;
        if (auto updated = Convert::parseAndSaveRates(body, m_ratesCachePath)) {
            m_rates = *updated;
            // Re-run current query so the user sees the freshly cached rate.
            evaluate(m_query, false);
        }
    });
}

QList<Result> CommandBar::evaluateSync(const QString &rawQuery)
{
    evaluate(rawQuery, false);
    return m_results;
}

void CommandBar::evaluate(const QString &rawQuery, bool allowAsync)
{
    cancelFileSearch();
    const QString trimmed = rawQuery.trimmed();
    const QString lower = trimmed.toLower();

    // 1. Empty state: calm, approachable replacement for a traditional desktop menu.
    // Keep helper/daemon entries out of the default view (still searchable when typed)
    // and show 6 top apps + Switch Theme + Shell Settings = 8 crisp rows with no clipping.
    if (trimmed.isEmpty()) {
        static const QStringList hiddenFromDefaultMenu = {
            QStringLiteral("app:footclient.desktop"),
            QStringLiteral("app:foot-server.desktop"),
            QStringLiteral("app:bssh.desktop"),
            QStringLiteral("app:bvnc.desktop"),
            QStringLiteral("app:avahi-discover.desktop"),
            QStringLiteral("app:qv4l2.desktop"),
            QStringLiteral("app:qvidcap.desktop"),
            QStringLiteral("app:lstopo.desktop"),
        };
        QList<Result> allApps = Providers::searchApps(m_apps, QString(), m_frecency);
        QList<Result> out;
        for (const Result &r : allApps) {
            if (hiddenFromDefaultMenu.contains(r.id))
                continue;
            out.append(r);
            if (out.size() >= 6)
                break;
        }

        // Entry point into the live theme switcher right in the first 8 rows.
        Result themesEntry;
        themesEntry.id = QStringLiteral("menu:themes");
        themesEntry.title = QStringLiteral("Switch Theme…");
        themesEntry.subtitle = QStringLiteral("Tokyo Night, Nord, Catppuccin, Dracula, Gruvbox…");
        themesEntry.category = QStringLiteral("Theme");
        themesEntry.icon = QStringLiteral("palette");
        themesEntry.actionKind = QStringLiteral("query");
        themesEntry.actionPayload = QStringLiteral("theme ");
        themesEntry.enterLabel = QStringLiteral("Browse");
        themesEntry.score = 395;
        out.append(themesEntry);

        // Add the most useful desktop & session menu actions beneath.
        const QList<Result> sys = Providers::searchSystemActions(QString(), false);
        static const QStringList quickIds = {
            QStringLiteral("sys:settings"),
            QStringLiteral("sys:network"),
            QStringLiteral("sys:bluetooth"),
            QStringLiteral("sys:keybinds"),
            QStringLiteral("sys:about"),
            QStringLiteral("sys:update"),
            QStringLiteral("sys:lock"),
            QStringLiteral("sys:session-menu"),
        };
        for (const QString &id : quickIds) {
            for (const Result &r : sys) {
                if (r.id == id) {
                    out.append(r);
                    break;
                }
            }
        }

        setResults(out, QStringLiteral("MENU"), QStringLiteral("search"));
        return;
    }

    // 2. Built-in help (`?` or `? <filter>`)
    if (trimmed == QLatin1String("?") || trimmed.startsWith(QLatin1String("? "))) {
        setResults(Providers::helpItems(trimmed.mid(1)), QStringLiteral("HELP"), QStringLiteral("info"));
        return;
    }

    // 3. Emoji & symbols (`:<query>`)
    if (trimmed.startsWith(':')) {
        setResults(Emoji::search(trimmed.mid(1)), QStringLiteral("EMOJI"), QStringLiteral("circle-dot"));
        return;
    }

    // 4. Directory browsing (`~/...`, `/...`, or `~`)
    if (trimmed == QLatin1String("~") || trimmed.startsWith(QLatin1String("~/"))
        || trimmed.startsWith('/')) {
        setResults(Providers::browsePath(trimmed), QStringLiteral("FILES"), QStringLiteral("folder-open"));
        return;
    }

    // 5. File search by extension (`.pdf`, `.md`) or `f <query>`
    static const QRegularExpression extRe(QStringLiteral("^\\.([a-zA-Z0-9]{1,8})(?:\\s+(.*))?$"));
    if (const auto m = extRe.match(trimmed); m.hasMatch()) {
        const QString ext = m.captured(1).toLower();
        const QString pat = m.captured(2).trimmed();
        if (allowAsync) {
            m_pendingFdPattern = pat;
            m_pendingFdExt = ext;
            setResults({}, QStringLiteral("FILES"), QStringLiteral("folder-open"));
            m_fdDebounce.start();
        } else {
            QProcess fd;
            QStringList args = {QStringLiteral("--max-results"), QStringLiteral("30"),
                                QStringLiteral("--color"), QStringLiteral("never"),
                                QStringLiteral("--extension"), ext,
                                pat.isEmpty() ? QStringLiteral(".") : pat, QDir::homePath()};
            fd.start(QStringLiteral("fd"), args);
            fd.waitForFinished(1500);
            const QStringList lines = QString::fromUtf8(fd.readAllStandardOutput()).split('\n', Qt::SkipEmptyParts);
            setResults(Providers::formatFileSearchResults(lines, QDir::homePath()),
                       QStringLiteral("FILES"), QStringLiteral("folder-open"));
        }
        return;
    }
    if (lower == QLatin1String("f") || lower.startsWith(QLatin1String("f "))) {
        const QString pat = trimmed.mid(1).trimmed();
        if (allowAsync) {
            m_pendingFdPattern = pat;
            m_pendingFdExt.clear();
            setResults({}, QStringLiteral("FILES"), QStringLiteral("folder-open"));
            m_fdDebounce.start();
        } else {
            QProcess fd;
            QStringList args = {QStringLiteral("--max-results"), QStringLiteral("30"),
                                QStringLiteral("--color"), QStringLiteral("never"),
                                pat.isEmpty() ? QStringLiteral(".") : pat, QDir::homePath()};
            fd.start(QStringLiteral("fd"), args);
            fd.waitForFinished(1500);
            const QStringList lines = QString::fromUtf8(fd.readAllStandardOutput()).split('\n', Qt::SkipEmptyParts);
            setResults(Providers::formatFileSearchResults(lines, QDir::homePath()),
                       QStringLiteral("FILES"), QStringLiteral("folder-open"));
        }
        return;
    }

    // 6. Window switcher (`w` or `w <query>`) — reads cached windows for zero lag
    if (lower == QLatin1String("w") || lower.startsWith(QLatin1String("w "))) {
        setResults(Providers::searchWindows(m_windows, trimmed.mid(1)),
                   QStringLiteral("WINDOWS"), QStringLiteral("app-window"));
        return;
    }

    // 7. Browser bookmarks (`b` or `b <query>`)
    if (lower == QLatin1String("b") || lower.startsWith(QLatin1String("b "))) {
        setResults(Providers::searchBookmarks(m_bookmarks, trimmed.mid(1)),
                   QStringLiteral("BOOKMARKS"), QStringLiteral("book-open"));
        return;
    }

    // 8. Kill processes (`kill` or `kill <query>`)
    if (lower == QLatin1String("kill") || lower.startsWith(QLatin1String("kill "))) {
        setResults(Providers::searchProcesses(trimmed.mid(4)), QStringLiteral("KILL"), QStringLiteral("cpu"));
        return;
    }

    // 9. Clipboard history (`cb`, `cb <q>`, `clip`, `clip <q>`)
    if (lower == QLatin1String("cb") || lower.startsWith(QLatin1String("cb "))
        || lower == QLatin1String("clip") || lower.startsWith(QLatin1String("clip "))) {
        const QString rest = lower.startsWith(QLatin1String("clip")) ? trimmed.mid(4) : trimmed.mid(2);
        setResults(Providers::searchClipboard(rest), QStringLiteral("CLIPBOARD"), QStringLiteral("clipboard-list"));
        return;
    }

    // 10. AI agent (`ai` or `ai <prompt>`)
    if (lower == QLatin1String("ai") || lower.startsWith(QLatin1String("ai "))) {
        setResults(Providers::evaluateAi(trimmed.mid(2), m_agentConfig, m_installedAgents),
                   QStringLiteral("AI"), QStringLiteral("bot"));
        return;
    }

    // 11. Theme switcher (`theme` or `theme <query>`)
    if (lower == QLatin1String("theme") || lower.startsWith(QLatin1String("theme "))) {
        setResults(Providers::searchThemes(trimmed.mid(5)), QStringLiteral("THEMES"), QStringLiteral("palette"));
        return;
    }

    // 12. System & command palette mode (`>` or `> <query>`)
    if (trimmed.startsWith('>')) {
        setResults(Providers::searchSystemActions(trimmed.mid(1), true),
                   QStringLiteral("SYSTEM"), QStringLiteral("settings"));
        return;
    }

    // 13. Dev generators, hashes, base64, hex, colour swatches
    if (const QList<Result> dev = DevTools::evaluate(trimmed); !dev.isEmpty()) {
        setResults(dev, QStringLiteral("DEV"), QStringLiteral("file-code"));
        return;
    }

    // 14. Custom & built-in web keyword commands (exact keyword match takes priority)
    bool exactCustom = false;
    const QList<Result> customMatches = Providers::matchCustomCommands(m_customCommands, rawQuery, &exactCustom);
    if (exactCustom) {
        const bool isWeb = !customMatches.isEmpty() && customMatches.first().category == QLatin1String("Web");
        setResults(customMatches,
                   isWeb ? QStringLiteral("WEB") : QStringLiteral("CUSTOM"),
                   isWeb ? QStringLiteral("search") : QStringLiteral("terminal"));
        return;
    }

    // 15. Universal mode: combine instant answers + apps + system/theme actions + custom commands.
    QList<Result> combined;
    QString badge = QStringLiteral("SEARCH");
    QString icon = QStringLiteral("search");

    if (auto unit = Convert::evaluateUnits(trimmed)) {
        combined.append(*unit);
        badge = QStringLiteral("UNITS");
        icon = QStringLiteral("stretch-horizontal");
    }

    bool isCurrency = false;
    if (auto cur = Convert::evaluateCurrency(trimmed, m_rates, &isCurrency)) {
        combined.append(*cur);
        if (badge == QLatin1String("SEARCH")) {
            badge = QStringLiteral("CURRENCY");
            icon = QStringLiteral("refresh-cw");
        }
        if (allowAsync && isCurrency)
            maybeRefreshRates();
    }

    if (auto tz = Convert::evaluateTimeAndDate(trimmed)) {
        combined.append(*tz);
        if (badge == QLatin1String("SEARCH")) {
            badge = QStringLiteral("TIME");
            icon = QStringLiteral("alarm-clock");
        }
    }

    if (auto ans = Calc::evaluate(trimmed)) {
        Result r;
        r.id = QStringLiteral("calc:") + trimmed;
        r.title = ans->formatted;
        r.subtitle = ans->detail.isEmpty() ? QStringLiteral("%1  ·  press Enter to copy").arg(trimmed)
                                           : QStringLiteral("%1  ·  %2").arg(trimmed, ans->detail);
        r.category = QStringLiteral("Calc");
        r.icon = QStringLiteral("stretch-horizontal");
        r.actionKind = QStringLiteral("copy");
        r.actionPayload = ans->formatted;
        r.enterLabel = QStringLiteral("Copy");
        r.score = 1980;
        combined.append(r);
        badge = QStringLiteral("CALC");
        icon = QStringLiteral("stretch-horizontal");
    }

    if (auto url = Providers::detectWebUrl(trimmed)) {
        combined.append(*url);
        if (badge == QLatin1String("SEARCH")) {
            badge = QStringLiteral("WEB");
            icon = QStringLiteral("book-open");
        }
    }

    combined.append(customMatches);
    combined.append(Providers::searchWindows(m_windows, trimmed));
    combined.append(Providers::searchApps(m_apps, trimmed, m_frecency));
    combined.append(Providers::searchSystemActions(trimmed, true));

    std::stable_sort(combined.begin(), combined.end(), [](const Result &a, const Result &b) {
        return a.score > b.score;
    });
    if (combined.size() > 40)
        combined.resize(40);

    setResults(combined, badge, icon);
}

void CommandBar::recordUse(const QString &id)
{
    if (!id.startsWith(QLatin1String("app:")) && !id.startsWith(QLatin1String("sys:")))
        return;
    m_frecency[id] = m_frecency.value(id, 0) + 1;
    Providers::saveFrecency(m_frecencyPath, m_frecency);
}

void CommandBar::copyToClipboard(const QString &text)
{
    if (QClipboard *cb = QGuiApplication::clipboard())
        cb->setText(text);
    // Also hand to wl-copy so the clipboard stays populated after hiding/quitting.
    auto *proc = new QProcess(this);
    connect(proc, QOverload<int, QProcess::ExitStatus>::of(&QProcess::finished), proc, &QObject::deleteLater);
    proc->start(QStringLiteral("wl-copy"), {QStringLiteral("--"), text});
}

void CommandBar::typeTextOrCopy(const QString &text)
{
    const QString wtype = QStandardPaths::findExecutable(QStringLiteral("wtype"));
    if (wtype.isEmpty() || qEnvironmentVariableIsEmpty("WAYLAND_DISPLAY")) {
        copyToClipboard(text);
        showStatus(QStringLiteral("Copied: %1").arg(text.left(48)));
        requestHide();
        return;
    }

    // Hide first so Hyprland returns keyboard focus to the previous window,
    // then type with wtype (falling back to clipboard if wtype exits non-zero).
    requestHide();
    QTimer::singleShot(120, this, [this, wtype, text] {
        auto *proc = new QProcess(this);
        connect(proc, QOverload<int, QProcess::ExitStatus>::of(&QProcess::finished), this,
                [this, proc, text](int exitCode, QProcess::ExitStatus status) {
                    if (status != QProcess::NormalExit || exitCode != 0)
                        copyToClipboard(text);
                    proc->deleteLater();
                });
        connect(proc, &QProcess::errorOccurred, this, [this, proc, text](QProcess::ProcessError) {
            copyToClipboard(text);
            proc->deleteLater();
        });
        proc->start(wtype, {QStringLiteral("--"), text});
    });
}

void CommandBar::showStatus(const QString &message)
{
    m_statusMessage = message;
    emit statusChanged();
    m_statusClearTimer.start();
}

void CommandBar::complete(int index)
{
    if (index < 0 || index >= m_results.size())
        return;
    const Result &r = m_results.at(index);
    if (!r.completeText.isEmpty())
        setQuery(r.completeText);
}

void CommandBar::activate(int index, bool secondary)
{
    if (index < 0 || index >= m_results.size())
        return;
    const Result r = m_results.at(index);

    if (r.actionKind == QLatin1String("query")) {
        setQuery(r.actionPayload);
        return;
    }

    if (r.actionKind == QLatin1String("type")) {
        if (secondary) {
            copyToClipboard(r.actionPayload);
            showStatus(QStringLiteral("Copied: %1").arg(r.actionPayload.left(48)));
            requestHide();
        } else {
            typeTextOrCopy(r.actionPayload);
        }
        return;
    }

    if (r.actionKind == QLatin1String("copy")) {
        const QString text = (secondary && !r.secondaryPayload.isEmpty()) ? r.secondaryPayload : r.actionPayload;
        copyToClipboard(text);
        showStatus(QStringLiteral("Copied: %1").arg(text.left(48)));
        requestHide();
        return;
    }

    if (r.actionKind == QLatin1String("clipboard")) {
        QProcess::startDetached(QStringLiteral("tenrin"),
                                {QStringLiteral("clipboard"), QStringLiteral("copy"), r.actionPayload});
        showStatus(QStringLiteral("Copied from clipboard history"));
        requestHide();
        return;
    }

    if (r.actionKind == QLatin1String("theme")) {
        // Tenrin's theme is a file of ours; the rest are built into Noctalia.
        const bool ownTheme = r.actionPayload == QLatin1String("Matte-Black");
        QProcess::startDetached(QStringLiteral("noctalia"),
                                {QStringLiteral("msg"), QStringLiteral("color-scheme-set"),
                                 ownTheme ? QStringLiteral("custom") : QStringLiteral("builtin"), r.actionPayload});
        showStatus(QStringLiteral("Theme switched to %1").arg(r.title));
        return;
    }

    if (r.actionKind == QLatin1String("window")) {
        QProcess::startDetached(QStringLiteral("hyprctl"),
                                {QStringLiteral("dispatch"),
                                 QStringLiteral("hl.dsp.focus({ window = \"address:%1\" })").arg(r.actionPayload)});
        requestHide();
        return;
    }

    if (r.actionKind == QLatin1String("url")) {
        if (secondary && !r.secondaryPayload.isEmpty()) {
            copyToClipboard(r.secondaryPayload);
            showStatus(QStringLiteral("Copied URL"));
        } else {
            QProcess::startDetached(QStringLiteral("xdg-open"), {r.actionPayload});
        }
        requestHide();
        return;
    }

    if (r.actionKind == QLatin1String("url-copy")) {
        if (secondary) {
            copyToClipboard(r.secondaryPayload);
            showStatus(QStringLiteral("Copied prompt"));
        } else {
            if (!r.secondaryPayload.isEmpty())
                copyToClipboard(r.secondaryPayload);
            QProcess::startDetached(QStringLiteral("xdg-open"), {r.actionPayload});
            showStatus(QStringLiteral("Opened in browser · prompt copied"));
        }
        requestHide();
        return;
    }

    if (r.actionKind == QLatin1String("file")) {
        if (secondary) {
            QProcess::startDetached(QStringLiteral("flea"),
                                    {QStringLiteral("--gui"), QStringLiteral("--select"), r.actionPayload});
        } else {
            QProcess::startDetached(QStringLiteral("xdg-open"), {r.actionPayload});
        }
        requestHide();
        return;
    }

    if (r.actionKind == QLatin1String("folder")) {
        QProcess::startDetached(QStringLiteral("flea"), {QStringLiteral("--gui"), r.actionPayload});
        requestHide();
        return;
    }

    if (r.actionKind == QLatin1String("kill")) {
        bool ok = false;
        const pid_t pid = r.actionPayload.toInt(&ok);
        if (ok && pid > 1) {
            const int sig = secondary ? SIGKILL : SIGTERM;
            ::kill(pid, sig);
            showStatus(QStringLiteral("Sent %1 to %2 (PID %3)")
                           .arg(secondary ? QStringLiteral("SIGKILL") : QStringLiteral("SIGTERM"),
                                r.title)
                           .arg(pid));
            QTimer::singleShot(250, this, [this] { evaluate(m_query, false); });
        }
        return;
    }

    if (r.actionKind == QLatin1String("ai")) {
        const qsizetype sep = r.actionPayload.indexOf(QChar(0x1f));
        const QString agentId = sep >= 0 ? r.actionPayload.left(sep) : QString();
        const QString promptText = sep >= 0 ? r.actionPayload.mid(sep + 1) : r.actionPayload;
        QStringList args = {QStringLiteral("agent"), QStringLiteral("launch")};
        if (!agentId.isEmpty())
            args.append(agentId);
        if (!promptText.isEmpty())
            args << QStringLiteral("--prompt") << promptText;
        QProcess::startDetached(QStringLiteral("tenrin"), args);
        requestHide();
        return;
    }

    if (r.actionKind == QLatin1String("terminal")) {
        recordUse(r.id);
        QProcess::startDetached(QStringLiteral("foot"),
                                {QStringLiteral("sh"), QStringLiteral("-c"), r.actionPayload});
        requestHide();
        return;
    }

    if (r.actionKind == QLatin1String("desktop") || r.actionKind == QLatin1String("command")) {
        recordUse(r.id);
        QProcess::startDetached(QStringLiteral("sh"), {QStringLiteral("-c"), r.actionPayload});
        requestHide();
        return;
    }
}
