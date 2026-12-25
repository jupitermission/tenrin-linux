#pragma once

#include <QObject>
#include <QtQml/qqmlregistration.h>
#include <QTextDocument>
#include <QTimer>
#include <QUrl>
#include <QVariantList>

#include <QQuickTextDocument>

class Writer : public QObject
{
    Q_OBJECT
    QML_NAMED_ELEMENT(Writer)
    QML_UNCREATABLE("Write supplies the document controller")
    Q_PROPERTY(QString title READ title NOTIFY changed)
    Q_PROPERTY(bool dirty READ dirty NOTIFY changed)
    Q_PROPERTY(bool needsCopy READ needsCopy NOTIFY changed)
    Q_PROPERTY(bool named READ named NOTIFY changed)
    Q_PROPERTY(QString message READ message NOTIFY changed)
    Q_PROPERTY(int words READ words NOTIFY changed)
    Q_PROPERTY(QUrl recoveryFolder READ recoveryFolder CONSTANT)
public:
    explicit Writer(const QString &initialPath, QObject *parent = nullptr);
    QString title() const;
    bool dirty() const;
    bool needsCopy() const { return m_needsCopy; }
    bool named() const { return !m_path.isEmpty(); }
    QString message() const { return m_message; }
    int words() const { return m_words; }
    QUrl recoveryFolder() const;

    Q_INVOKABLE void attach(QQuickTextDocument *quick);
    Q_INVOKABLE bool open(const QUrl &file);
    Q_INVOKABLE bool recover(const QUrl &file);
    Q_INVOKABLE bool save();
    Q_INVOKABLE bool saveAs(const QUrl &file);
    Q_INVOKABLE void fresh();
    Q_INVOKABLE void discardRecovery();
    Q_INVOKABLE int paste(int start, int end, bool primary);
    Q_INVOKABLE int transform(int position, const QString &key);
    Q_INVOKABLE int format(int start, int end, const QString &kind);
    Q_INVOKABLE QVariantList find(const QString &query, int from, bool backwards);

signals:
    void changed();

private:
    void setMessage(const QString &message);
    bool importFile(const QUrl &file, bool recovery);
    bool saveTo(const QString &path, bool existing);
    void scheduleRecovery();
    void checkpoint();
    void countWords();

    QString m_path;
    QByteArray m_original;
    bool m_needsCopy = false;
    bool m_loading = false;
    QString m_message;
    QString m_initialPath;
    QString m_recoveryPath;
    int m_words = 0;
    QTextDocument *m_doc = nullptr;
    QTimer m_checkpointTimer;
    QTimer m_countTimer;
};
