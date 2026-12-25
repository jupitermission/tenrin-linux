#include "look.h"

#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QUrl>

namespace {

QColor parseColor(const QJsonObject &obj, const char *key, const QColor &fallback)
{
    const QColor c(obj.value(QLatin1String(key)).toString());
    return c.isValid() ? c : fallback;
}

QColor tinted(const QColor &under, const QColor &over, double amount)
{
    const auto mix = [amount](int a, int b) { return qRound(a + (b - a) * amount); };
    return QColor(mix(under.red(), over.red()), mix(under.green(), over.green()), mix(under.blue(), over.blue()));
}

QVariantList defaultAccents()
{
    return {
        QColor(QStringLiteral("#e57373")),
        QColor(QStringLiteral("#ffc107")),
        QColor(QStringLiteral("#8fae6b")),
        QColor(QStringLiteral("#bebebe")),
        QColor(QStringLiteral("#e68e0d")),
        QColor(QStringLiteral("#c77d8a")),
    };
}

} // namespace

Look::Look(QObject *parent) : QObject(parent), m_accents(defaultAccents())
{
    QString data = qEnvironmentVariable("XDG_DATA_HOME");
    if (data.isEmpty())
        data = QDir::homePath() + QStringLiteral("/.local/share");
    m_themePath = data + QStringLiteral("/tenrin/current/theme/tenrin-ui.json");

    QString state = qEnvironmentVariable("XDG_STATE_HOME");
    if (state.isEmpty())
        state = QDir::homePath() + QStringLiteral("/.local/state");
    m_settingsPath = state + QStringLiteral("/tenrin/appearance");

    // A file replaced atomically by Noctalia or `tenrin text-size` stops being
    // watched, and one that doesn't exist yet can't be: watch parent folders too.
    connect(&m_watcher, &QFileSystemWatcher::fileChanged, this, [this] { reload(); watch(); });
    connect(&m_watcher, &QFileSystemWatcher::directoryChanged, this, [this] { reload(); watch(); });
    reload();
    watch();
}

void Look::watch()
{
    const QFileInfo themeInfo(m_themePath);
    const QFileInfo settingsInfo(m_settingsPath);
    const QStringList paths = {
        m_themePath,
        themeInfo.absolutePath(),
        QFileInfo(themeInfo.absolutePath()).absolutePath(),
        m_settingsPath,
        settingsInfo.absolutePath(),
        QFileInfo(settingsInfo.absolutePath()).absolutePath(),
    };
    for (const QString &path : paths)
        if (QFileInfo::exists(path) && !m_watcher.files().contains(path) && !m_watcher.directories().contains(path))
            m_watcher.addPath(path);
}

void Look::reload()
{
    QString mode = QStringLiteral("dark");
    QColor field(QStringLiteral("#141414"));
    QColor surfaceLow(QStringLiteral("#181818"));
    QColor window(QStringLiteral("#121212"));
    QColor raised(QStringLiteral("#1e1e1e"));
    QColor foreground(QStringLiteral("#e0e0e0"));
    QColor secondary(QStringLiteral("#a0a0a0"));
    QColor boundary(QStringLiteral("#333333"));
    QColor focus(QStringLiteral("#e68e0d"));
    QColor error(QStringLiteral("#e57373"));
    QColor success(QStringLiteral("#8fae6b"));
    QColor warning(QStringLiteral("#ffc107"));
    QColor link(QStringLiteral("#e68e0d"));
    QColor inUse(QStringLiteral("#e68e0d"));
    QColor textSelection(QStringLiteral("#513710"));
    QColor textSelectionText(QStringLiteral("#e0e0e0"));
    QVariantList accents = defaultAccents();

    QFile themeFile(m_themePath);
    if (themeFile.open(QIODevice::ReadOnly)) {
        const QJsonObject obj = QJsonDocument::fromJson(themeFile.readAll()).object();
        if (!obj.isEmpty()) {
            const QString parsedMode = obj.value(QLatin1String("mode")).toString();
            mode = parsedMode == QLatin1String("light") ? parsedMode : QStringLiteral("dark");
            field = parseColor(obj, "field", field);
            surfaceLow = parseColor(obj, "surfaceLow", surfaceLow);
            window = parseColor(obj, "window", window);
            raised = parseColor(obj, "raised", raised);
            foreground = parseColor(obj, "foreground", foreground);
            secondary = parseColor(obj, "secondary", secondary);
            boundary = parseColor(obj, "boundary", boundary);
            focus = parseColor(obj, "focus", focus);
            error = parseColor(obj, "error", error);
            success = parseColor(obj, "success", success);
            warning = parseColor(obj, "warning", warning);
            link = parseColor(obj, "link", link);
            inUse = parseColor(obj, "inUse", inUse);
            textSelection = parseColor(obj, "textSelection", textSelection);
            textSelectionText = parseColor(obj, "textSelectionText", textSelectionText);
            const QJsonArray arr = obj.value(QLatin1String("accents")).toArray();
            if (!arr.isEmpty()) {
                QVariantList parsedAccents;
                for (const QJsonValue &v : arr) {
                    const QColor c(v.toString());
                    if (c.isValid())
                        parsedAccents.append(c);
                }
                if (!parsedAccents.isEmpty())
                    accents = parsedAccents;
            }
        }
    }

    // Where you are in a list: a tint of the accent, as Files has it.
    const QColor selection = tinted(window, focus, 0.18);

    bool reduceMotion = false;
    int textSize = 16;
    QFile settingsFile(m_settingsPath);
    if (settingsFile.open(QIODevice::ReadOnly | QIODevice::Text)) {
        for (const QString &line : QString::fromUtf8(settingsFile.readAll()).split('\n')) {
            const qsizetype at = line.indexOf('=');
            if (at <= 0)
                continue;
            const QString key = line.left(at).trimmed();
            const QString value = line.mid(at + 1).trimmed();
            if (key == QLatin1String("reduce_motion"))
                reduceMotion = value == QLatin1String("yes");
            else if (key == QLatin1String("text_size") && QList<int>{9, 10, 11, 12, 14, 16, 20}.contains(value.toInt()))
                textSize = value.toInt();
        }
    }

    if (mode != m_mode || reduceMotion != m_reduceMotion || textSize != m_textSize
        || field != m_field || surfaceLow != m_surfaceLow || window != m_window || raised != m_raised
        || selection != m_selection || foreground != m_foreground || secondary != m_secondary
        || boundary != m_boundary || focus != m_focus || error != m_error
        || success != m_success || warning != m_warning || link != m_link
        || inUse != m_inUse || textSelection != m_textSelection
        || textSelectionText != m_textSelectionText || accents != m_accents) {
        m_mode = mode;
        m_reduceMotion = reduceMotion;
        m_textSize = textSize;
        m_field = field;
        m_surfaceLow = surfaceLow;
        m_window = window;
        m_raised = raised;
        m_selection = selection;
        m_foreground = foreground;
        m_secondary = secondary;
        m_boundary = boundary;
        m_focus = focus;
        m_error = error;
        m_success = success;
        m_warning = warning;
        m_link = link;
        m_inUse = inUse;
        m_textSelection = textSelection;
        m_textSelectionText = textSelectionText;
        m_accents = accents;
        emit changed();
    }
}

QString Look::icon(const QString &name, const QColor &colour) const
{
    if (!colour.isValid())
        return QString();
    const QString key = name + '|' + colour.name(QColor::HexArgb);
    if (const auto found = m_icons.constFind(key); found != m_icons.cend())
        return found.value();
    QFile file(QStringLiteral(":/tenrin-ui/icons/%1.svg").arg(name));
    if (!file.open(QIODevice::ReadOnly))
        return QString();
    const QString svg = QString::fromUtf8(file.readAll()).replace(QLatin1String("currentColor"), colour.name());
    const QString drawn = QStringLiteral("data:image/svg+xml;utf8,") + QString::fromUtf8(QUrl::toPercentEncoding(svg));
    m_icons.insert(key, drawn);
    return drawn;
}
