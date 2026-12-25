#include "portalfilepicker.h"

#include <QCoreApplication>
#include <QDBusArgument>
#include <QDBusConnection>
#include <QDBusInterface>
#include <QDBusMessage>
#include <QDBusMetaType>
#include <QDBusObjectPath>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>
#include <QDir>
#include <QFileInfo>
#include <QRandomGenerator>
#include <QRegularExpression>
#include <QStandardPaths>
#include <QUrl>

namespace {

struct PortalFilterRule {
    uint type = 0;
    QString pattern;
};

using PortalFilterRules = QList<PortalFilterRule>;

struct PortalFileFilter {
    QString name;
    PortalFilterRules rules;
};

using PortalFileFilters = QList<PortalFileFilter>;

QDBusArgument &operator<<(QDBusArgument &argument, const PortalFilterRule &rule)
{
    argument.beginStructure();
    argument << rule.type << rule.pattern;
    argument.endStructure();
    return argument;
}

const QDBusArgument &operator>>(const QDBusArgument &argument, PortalFilterRule &rule)
{
    argument.beginStructure();
    argument >> rule.type >> rule.pattern;
    argument.endStructure();
    return argument;
}

QDBusArgument &operator<<(QDBusArgument &argument, const PortalFileFilter &filter)
{
    argument.beginStructure();
    argument << filter.name << filter.rules;
    argument.endStructure();
    return argument;
}

const QDBusArgument &operator>>(const QDBusArgument &argument, PortalFileFilter &filter)
{
    argument.beginStructure();
    argument >> filter.name >> filter.rules;
    argument.endStructure();
    return argument;
}

void registerPortalFilterTypes()
{
    static const bool registered = [] {
        qDBusRegisterMetaType<PortalFilterRule>();
        qDBusRegisterMetaType<PortalFilterRules>();
        qDBusRegisterMetaType<PortalFileFilter>();
        qDBusRegisterMetaType<PortalFileFilters>();
        return true;
    }();
    Q_UNUSED(registered);
}

// "Markdown files (*.md *.markdown)" → name + glob rules (type 0).
PortalFileFilter filterFromNameFilter(const QString &nameFilter)
{
    static const QRegularExpression re(QStringLiteral(R"(^(.+?)\s*\(([^)]*)\)\s*$)"));
    const auto match = re.match(nameFilter.trimmed());
    if (!match.hasMatch())
        return {nameFilter, {{0, QStringLiteral("*")}}};

    PortalFileFilter filter;
    filter.name = match.captured(1).trimmed();
    const QStringList parts = match.captured(2).split(QLatin1Char(' '), Qt::SkipEmptyParts);
    for (const QString &part : parts) {
        if (part == QLatin1String("*") || part.startsWith(QLatin1Char('*')))
            filter.rules.append({0, part});
        else if (part.contains(QLatin1Char('/')))
            filter.rules.append({1, part}); // mime
        else
            filter.rules.append({0, part});
    }
    if (filter.rules.isEmpty())
        filter.rules.append({0, QStringLiteral("*")});
    return filter;
}

PortalFileFilters filtersFromNameFilters(const QStringList &nameFilters)
{
    PortalFileFilters out;
    for (const QString &entry : nameFilters)
        out.append(filterFromNameFilter(entry));
    if (out.isEmpty())
        out.append({QCoreApplication::translate("PortalFilePicker", "All files"),
                    {{0, QStringLiteral("*")}}});
    return out;
}

QString portalToken()
{
    return QStringLiteral("tenrin_%1").arg(QRandomGenerator::global()->generate());
}

QByteArray portalPathBytes(const QString &path)
{
    QByteArray bytes = QDir::toNativeSeparators(path).toUtf8();
    bytes.append('\0');
    return bytes;
}

QString folderPath(const QUrl &folder)
{
    if (folder.isValid() && folder.isLocalFile()) {
        const QString path = folder.toLocalFile();
        if (QDir(path).exists())
            return path;
    }
    return QDir::homePath();
}

} // namespace

PortalFilePicker::PortalFilePicker(QObject *parent)
    : QObject(parent)
{
    registerPortalFilterTypes();
}

PortalFilePicker::~PortalFilePicker()
{
    closePendingRequest();
}

void PortalFilePicker::setPending(Action action)
{
    const bool wasBusy = busy();
    m_pendingAction = action;
    if (wasBusy != busy())
        emit busyChanged();
}

void PortalFilePicker::openFile(const QString &title, const QStringList &nameFilters,
                                const QUrl &currentFolder)
{
    const auto filters = filtersFromNameFilters(nameFilters);
    QVariantMap options;
    options.insert(QStringLiteral("accept_label"), tr("Open"));
    options.insert(QStringLiteral("modal"), true);
    options.insert(QStringLiteral("multiple"), false);
    options.insert(QStringLiteral("current_folder"), portalPathBytes(folderPath(currentFolder)));
    options.insert(QStringLiteral("filters"), QVariant::fromValue(filters));
    options.insert(QStringLiteral("current_filter"), QVariant::fromValue(filters.first()));
    requestFile(QStringLiteral("OpenFile"), title, options, Action::Open);
}

void PortalFilePicker::saveFile(const QString &title, const QStringList &nameFilters,
                                const QString &suggestedName, const QUrl &currentFolder)
{
    const auto filters = filtersFromNameFilters(nameFilters);
    QString folder = folderPath(currentFolder);
    QString name = suggestedName;
    if (name.isEmpty())
        name = QStringLiteral("Untitled");

    // If the caller passed a full path as suggestedName, split it.
    const QFileInfo asFile(name);
    if (asFile.isAbsolute()) {
        folder = asFile.absolutePath();
        name = asFile.fileName();
    }

    QVariantMap options;
    options.insert(QStringLiteral("accept_label"), tr("Save"));
    options.insert(QStringLiteral("modal"), true);
    options.insert(QStringLiteral("current_folder"), portalPathBytes(folder));
    options.insert(QStringLiteral("current_name"), name);
    options.insert(QStringLiteral("filters"), QVariant::fromValue(filters));
    options.insert(QStringLiteral("current_filter"), QVariant::fromValue(filters.first()));
    requestFile(QStringLiteral("SaveFile"), title, options, Action::Save);
}

bool PortalFilePicker::connectToRequestPath(const QString &path)
{
    m_pendingPath = path;
    return QDBusConnection::sessionBus().connect(
        QStringLiteral("org.freedesktop.portal.Desktop"), m_pendingPath,
        QStringLiteral("org.freedesktop.portal.Request"), QStringLiteral("Response"),
        this, SLOT(handleResponse(uint, QVariantMap)));
}

void PortalFilePicker::closePendingRequest()
{
    if (m_pendingPath.isEmpty())
        return;
    QDBusConnection::sessionBus().send(QDBusMessage::createMethodCall(
        QStringLiteral("org.freedesktop.portal.Desktop"), m_pendingPath,
        QStringLiteral("org.freedesktop.portal.Request"), QStringLiteral("Close")));
}

void PortalFilePicker::requestFile(const QString &method, const QString &title,
                                   QVariantMap options, Action action)
{
    if (m_pendingAction != Action::None) {
        closePendingRequest();
        clearPending();
    }

    QDBusConnection bus = QDBusConnection::sessionBus();
    QDBusInterface portal(QStringLiteral("org.freedesktop.portal.Desktop"),
                          QStringLiteral("/org/freedesktop/portal/desktop"),
                          QStringLiteral("org.freedesktop.portal.FileChooser"), bus);
    if (!portal.isValid()) {
        emit failed(tr("The XDG desktop portal file chooser is not available."));
        return;
    }

    const QString token = portalToken();
    options.insert(QStringLiteral("handle_token"), token);
    QString sender = bus.baseService().mid(1);
    sender.replace(QLatin1Char('.'), QLatin1Char('_'));
    const QString predictedPath =
        QStringLiteral("/org/freedesktop/portal/desktop/request/%1/%2").arg(sender, token);

    setPending(action);
    if (!connectToRequestPath(predictedPath)) {
        clearPending();
        emit failed(tr("Could not listen for the portal file picker response."));
        return;
    }

    const int generation = ++m_pendingGeneration;
    auto *watcher = new QDBusPendingCallWatcher(
        portal.asyncCall(method, QString(), title, options), this);
    m_pendingWatcher = watcher;

    connect(watcher, &QDBusPendingCallWatcher::finished, this, [this, watcher, generation]() {
        QDBusPendingReply<QDBusObjectPath> reply = *watcher;
        watcher->deleteLater();
        if (m_pendingWatcher == watcher)
            m_pendingWatcher = nullptr;

        if (generation != m_pendingGeneration || m_pendingAction == Action::None)
            return;

        if (reply.isError()) {
            clearPending();
            emit failed(tr("The portal file picker failed: %1").arg(reply.error().message()));
            return;
        }

        const QString actualPath = reply.value().path();
        if (actualPath != m_pendingPath) {
            QDBusConnection::sessionBus().disconnect(
                QStringLiteral("org.freedesktop.portal.Desktop"), m_pendingPath,
                QStringLiteral("org.freedesktop.portal.Request"), QStringLiteral("Response"),
                this, SLOT(handleResponse(uint, QVariantMap)));
            if (!connectToRequestPath(actualPath)) {
                clearPending();
                emit failed(tr("Could not listen for the portal file picker response."));
            }
        }
    });
}

void PortalFilePicker::handleResponse(uint response, const QVariantMap &results)
{
    clearPending();

    if (response != 0) {
        emit rejected();
        return;
    }

    const QStringList uris = results.value(QStringLiteral("uris")).toStringList();
    if (uris.isEmpty()) {
        emit rejected();
        return;
    }

    emit accepted(QUrl(uris.first()));
}

void PortalFilePicker::clearPending()
{
    if (m_pendingWatcher) {
        m_pendingWatcher->deleteLater();
        m_pendingWatcher = nullptr;
    }
    if (!m_pendingPath.isEmpty()) {
        QDBusConnection::sessionBus().disconnect(
            QStringLiteral("org.freedesktop.portal.Desktop"), m_pendingPath,
            QStringLiteral("org.freedesktop.portal.Request"), QStringLiteral("Response"),
            this, SLOT(handleResponse(uint, QVariantMap)));
    }

    m_pendingPath.clear();
    const bool wasBusy = busy();
    m_pendingAction = Action::None;
    if (wasBusy)
        emit busyChanged();
}
