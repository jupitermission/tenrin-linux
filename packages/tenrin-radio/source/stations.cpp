#include "stations.h"

#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QRegularExpression>
#include <QSaveFile>

namespace {
// "Name = scheme://address": the address is the first word after " = " that
// has a scheme, so names may hold "=" and addresses may too.
const QRegularExpression line(QStringLiteral(R"(^(.+?)\s*=\s*([A-Za-z][A-Za-z0-9+.-]*://\S+)\s*$)"));

const char *header =
    "# Your radio stations, one a line: the name, then \" = \", then the\n"
    "# stream's address. Radio shows them in this order.\n";
} // namespace

QString Stations::path()
{
    QString config = qEnvironmentVariable("XDG_CONFIG_HOME");
    if (config.isEmpty())
        config = QDir::homePath() + QStringLiteral("/.config");
    return config + QStringLiteral("/tenrin/radio/stations");
}

QList<Station> Stations::parse(const QString &text)
{
    QList<Station> list;
    for (const QString &raw : text.split('\n')) {
        const QString trimmed = raw.trimmed();
        if (trimmed.isEmpty() || trimmed.startsWith('#'))
            continue;
        const auto match = line.match(trimmed);
        if (match.hasMatch())
            list.append({match.captured(1), match.captured(2)});
    }
    return list;
}

QList<Station> Stations::read()
{
    QFile file(path());
    if (!file.open(QIODevice::ReadOnly | QIODevice::Text))
        return {};
    return parse(QString::fromUtf8(file.readAll()));
}

static QString load(QString *text)
{
    QFile file(Stations::path());
    if (!file.exists()) {
        *text = QString::fromUtf8(header);
        return {};
    }
    if (!file.open(QIODevice::ReadOnly | QIODevice::Text))
        return file.errorString();
    *text = QString::fromUtf8(file.readAll());
    return {};
}

static QString save(const QString &text)
{
    QDir().mkpath(QFileInfo(Stations::path()).absolutePath());
    QSaveFile file(Stations::path());
    if (!file.open(QIODevice::WriteOnly | QIODevice::Text))
        return file.errorString();
    file.write(text.toUtf8());
    return file.commit() ? QString() : file.errorString();
}

QString Stations::add(const QString &name, const QString &url)
{
    const QString cleanName = name.simplified();
    if (cleanName.isEmpty() || cleanName.startsWith('#'))
        return QStringLiteral("A station needs a name.");
    if (parse(QStringLiteral("x = ") + url.trimmed()).isEmpty())
        return QStringLiteral("“%1” isn't a stream's address: it should start like https://").arg(url.trimmed());
    for (const Station &s : read())
        if (s.name.compare(cleanName, Qt::CaseInsensitive) == 0)
            return QStringLiteral("There's already a station called “%1”.").arg(s.name);

    QString text;
    if (QString failed = load(&text); !failed.isEmpty())
        return failed;
    if (!text.isEmpty() && !text.endsWith('\n'))
        text += '\n';
    text += cleanName + QStringLiteral(" = ") + url.trimmed() + '\n';
    return save(text);
}

QString Stations::remove(const QString &name)
{
    QString text;
    if (QString failed = load(&text); !failed.isEmpty())
        return failed;
    QStringList kept;
    bool found = false;
    for (const QString &raw : text.split('\n')) {
        const auto match = line.match(raw.trimmed());
        if (!raw.trimmed().startsWith('#') && match.hasMatch()
            && match.captured(1).compare(name.simplified(), Qt::CaseInsensitive) == 0) {
            found = true;
            continue;
        }
        kept.append(raw);
    }
    if (!found)
        return QStringLiteral("There's no station called “%1”.").arg(name.simplified());
    return save(kept.join('\n'));
}
