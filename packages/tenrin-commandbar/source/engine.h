// CommandBar engine: orchestrates instant and async providers, IPC socket
// toggling, frecency ranking, clipboard copy, and QML state.
#pragma once

#include "convert.h"
#include "providers.h"
#include "result.h"

#include <QLocalServer>
#include <QNetworkAccessManager>
#include <QObject>
#include <QProcess>
#include <QTimer>
#include <QVariantList>
#include <QtQml/qqmlregistration.h>

class QJSEngine;
class QQmlEngine;

QString commandBarSocketPath();

class CommandBar : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    QML_SINGLETON

    Q_PROPERTY(QString query READ query WRITE setQuery NOTIFY queryChanged)
    Q_PROPERTY(QVariantList results READ results NOTIFY resultsChanged)
    Q_PROPERTY(QString modeBadge READ modeBadge NOTIFY modeChanged)
    Q_PROPERTY(QString modeIcon READ modeIcon NOTIFY modeChanged)
    Q_PROPERTY(QString statusMessage READ statusMessage NOTIFY statusChanged)
    Q_PROPERTY(bool busy READ busy NOTIFY busyChanged)
    Q_PROPERTY(bool stayOpen READ stayOpen CONSTANT)

public:
    explicit CommandBar(QObject *parent);
    ~CommandBar() override;

    static CommandBar *create(QQmlEngine *, QJSEngine *);

    bool listen();

    QString query() const { return m_query; }
    void setQuery(const QString &q);

    QVariantList results() const { return m_resultsVariant; }
    QString modeBadge() const { return m_modeBadge; }
    QString modeIcon() const { return m_modeIcon; }
    QString statusMessage() const { return m_statusMessage; }
    bool busy() const { return m_busy; }
    bool stayOpen() const { return m_stayOpen; }

    Q_INVOKABLE void activate(int index, bool secondary = false);
    Q_INVOKABLE void complete(int index);
    Q_INVOKABLE void prepareForShow(const QString &initialQuery = {});
    Q_INVOKABLE void requestHide();

    // Headless evaluation for `tenrin-commandbar query <text> [--json]`.
    QList<Result> evaluateSync(const QString &rawQuery);

signals:
    void queryChanged();
    void resultsChanged();
    void modeChanged();
    void statusChanged();
    void busyChanged();
    void showRequested(const QString &initialQuery);
    void hideRequested();
    void toggleRequested();

private:
    void reloadCaches();
    void evaluate(const QString &rawQuery, bool allowAsync);
    void setResults(const QList<Result> &list, const QString &badge, const QString &icon);
    void startFileSearch(const QString &pattern, const QString &extFilter);
    void cancelFileSearch();
    void maybeRefreshRates();
    void recordUse(const QString &id);
    void copyToClipboard(const QString &text);
    void typeTextOrCopy(const QString &text);
    void showStatus(const QString &message);
    void handleSocketCommand(const QStringList &words);

    QString m_query;
    QList<Result> m_results;
    QVariantList m_resultsVariant;
    QString m_modeBadge = QStringLiteral("MENU");
    QString m_modeIcon = QStringLiteral("search");
    QString m_statusMessage;
    bool m_busy = false;
    bool m_stayOpen = false;

    QString m_frecencyPath;
    QString m_ratesCachePath;
    QString m_customCommandsPath;
    QString m_agentsConfigPath;

    QList<Providers::AppEntry> m_apps;
    QList<Providers::WindowEntry> m_windows;
    QList<Providers::BookmarkEntry> m_bookmarks;
    QList<Providers::CustomCommand> m_customCommands;
    Providers::AgentConfig m_agentConfig;
    QStringList m_installedAgents;
    QHash<QString, int> m_frecency;
    Convert::CurrencyTable m_rates;
    bool m_ratesFetchInFlight = false;

    QLocalServer m_server;
    QNetworkAccessManager m_net;
    QProcess *m_fdProcess = nullptr;
    QTimer m_fdDebounce;
    QString m_pendingFdPattern;
    QString m_pendingFdExt;
    QTimer m_statusClearTimer;
};
