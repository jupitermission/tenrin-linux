// Portal file open/save for Tenrin's own apps over xdg-desktop-portal
// FileChooser. Survives a portal that stops answering or is replaced
// mid-dialog. Never use QFileDialog or QtQuick.Dialogs: both can fall back to
// Qt's own non-native dialog.
#pragma once

#include <QObject>
#include <QStringList>
#include <QUrl>
#include <QVariantMap>
#include <QtQml/qqmlregistration.h>

class QDBusPendingCallWatcher;

class PortalFilePicker : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(bool busy READ busy NOTIFY busyChanged)

public:
    explicit PortalFilePicker(QObject *parent = nullptr);
    ~PortalFilePicker() override;

    bool busy() const { return m_pendingAction != Action::None; }

    // nameFilters use Qt's shape: "Markdown files (*.md *.markdown)".
    Q_INVOKABLE void openFile(const QString &title, const QStringList &nameFilters,
                              const QUrl &currentFolder = {});
    Q_INVOKABLE void saveFile(const QString &title, const QStringList &nameFilters,
                              const QString &suggestedName,
                              const QUrl &currentFolder = {});

signals:
    void accepted(const QUrl &file);
    void rejected();
    void failed(const QString &message);
    void busyChanged();

private slots:
    void handleResponse(uint response, const QVariantMap &results);

private:
    enum class Action { None, Open, Save };

    void requestFile(const QString &method, const QString &title,
                     QVariantMap options, Action action);
    bool connectToRequestPath(const QString &path);
    void clearPending();
    void closePendingRequest();
    void setPending(Action action);

    QString m_pendingPath;
    Action m_pendingAction = Action::None;
    int m_pendingGeneration = 0;
    QDBusPendingCallWatcher *m_pendingWatcher = nullptr;
};
