#include "writer.h"
#include "fileio.h"
#include "markdown.h"

#include <QClipboard>
#include <QGuiApplication>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QQuickTextDocument>
#include <QRegularExpression>
#include <QSaveFile>
#include <QStandardPaths>
#include <QTextCursor>
#include <QUuid>
#include <QVariantList>

namespace {
QString recoveryDir()
{
    const QString state = qEnvironmentVariable("XDG_STATE_HOME");
    return (!QDir::isAbsolutePath(state) ? QDir::homePath() + QStringLiteral("/.local/state") : state)
        + QStringLiteral("/tenrin/write/recovery");
}

// Rendering a document must never request remote content. For this first
// slice, images are represented by their document formats pending local
// image loading and round-trip tests.
class LocalDocument final : public QTextDocument
{
public:
    using QTextDocument::QTextDocument;
protected:
    QVariant loadResource(int, const QUrl &) override { return {}; }
};
}

Writer::Writer(const QString &initialPath, QObject *parent)
    : QObject(parent), m_initialPath(initialPath)
{
    m_recoveryPath = recoveryDir() + QStringLiteral("/") +
        QUuid::createUuid().toString(QUuid::WithoutBraces) + QStringLiteral(".md");
    m_checkpointTimer.setSingleShot(true);
    m_checkpointTimer.setInterval(800);
    connect(&m_checkpointTimer, &QTimer::timeout, this, &Writer::checkpoint);
    m_countTimer.setSingleShot(true);
    m_countTimer.setInterval(150);
    connect(&m_countTimer, &QTimer::timeout, this, &Writer::countWords);
}

QString Writer::title() const
{
    return named() ? QFileInfo(m_path).fileName() : QStringLiteral("Untitled");
}

bool Writer::dirty() const
{
    return m_doc && m_doc->isModified();
}

QUrl Writer::recoveryFolder() const
{
    return QUrl::fromLocalFile(recoveryDir());
}

void Writer::attach(QQuickTextDocument *quick)
{
    if (!quick || m_doc)
        return;
    m_doc = new LocalDocument(this);
    m_doc->setUndoRedoEnabled(true);
    quick->setTextDocument(m_doc);
    connect(m_doc, &QTextDocument::contentsChanged, this, &Writer::scheduleRecovery);
    connect(m_doc, &QTextDocument::modificationChanged, this, [this]() { scheduleRecovery(); });
    if (!m_initialPath.isEmpty())
        open(QUrl::fromLocalFile(m_initialPath));
    else
        fresh();
}

void Writer::setMessage(const QString &message)
{
    m_message = message;
    emit changed();
}

void Writer::fresh()
{
    if (!m_doc)
        return;
    m_loading = true;
    m_checkpointTimer.stop();
    discardRecovery();
    m_doc->clear();
    m_doc->clearUndoRedoStacks();
    m_doc->setModified(false);
    m_path.clear();
    m_original.clear();
    m_needsCopy = false;
    m_loading = false;
    countWords();
    setMessage({});
}

bool Writer::open(const QUrl &file) { return importFile(file, false); }
bool Writer::recover(const QUrl &file) { return importFile(file, true); }

bool Writer::importFile(const QUrl &file, bool recovery)
{
    if (!m_doc || !file.isLocalFile())
        return false;
    const auto input = WriteFile::read(file.toLocalFile());
    if (!input.ok()) {
        setMessage(input.error);
        return false;
    }

    if (input.path == QFileInfo(m_recoveryPath).canonicalFilePath()) {
        setMessage(QStringLiteral("This draft belongs to the document already open."));
        return false;
    }
    m_loading = true;
    m_checkpointTimer.stop();
    discardRecovery();
    Markdown::load(*m_doc, input.text);
    m_path = recovery ? QString() : input.path;
    m_original = recovery ? QByteArray() : input.bytes;
    m_needsCopy = !recovery && !Markdown::canReplaceOriginal(*m_doc, input.bytes);
    m_doc->setModified(recovery);
    m_loading = false;
    countWords();
    if (recovery) {
        setMessage(QStringLiteral("Recovered as an untitled document. Save it with a new name."));
        scheduleRecovery();
    } else if (m_needsCopy)
        setMessage(QStringLiteral("This file may contain formatting Write changes. Save edits as a new file to preserve the original."));
    else
        setMessage({});
    return true;
}

bool Writer::save()
{
    if (!named() || (m_needsCopy && dirty())) {
        setMessage(QStringLiteral("Choose a new file name to save your work."));
        return false;
    }
    if (!dirty())
        return true; // Never rewrite an unchanged import.
    return saveTo(m_path, true);
}

bool Writer::saveAs(const QUrl &file)
{
    if (!file.isLocalFile() || file.toLocalFile().isEmpty())
        return false;
    QString path = QFileInfo(file.toLocalFile()).absoluteFilePath();
    if (QFileInfo(path).suffix().isEmpty())
        path += QStringLiteral(".md");
    if (named() && path == m_path)
        return save();
    return saveTo(path, false);
}

bool Writer::saveTo(const QString &path, bool existing)
{
    if (!m_doc)
        return false;
    const QByteArray output = Markdown::serialise(*m_doc).toUtf8();
    const auto expected = existing ? std::optional<QByteArray>(m_original) : std::nullopt;
    const QString error = WriteFile::save(path, output, expected);
    if (!error.isEmpty()) {
        setMessage(error);
        return false;
    }
    m_path = QFileInfo(path).canonicalFilePath();
    m_original = output;
    m_needsCopy = false;
    m_doc->setModified(false);
    m_checkpointTimer.stop();
    discardRecovery();
    setMessage({});
    return true;
}

void Writer::discardRecovery()
{
    m_checkpointTimer.stop();
    QFile::remove(m_recoveryPath);
}

void Writer::scheduleRecovery()
{
    if (m_loading || !m_doc)
        return;
    m_countTimer.start();
    if (dirty())
        m_checkpointTimer.start();
    else
        discardRecovery();
    emit changed();
}

void Writer::checkpoint()
{
    if (!dirty())
        return;
    const QString folder = recoveryDir();
    const auto ownerOnly = QFileDevice::ReadOwner | QFileDevice::WriteOwner;
    if (QFileInfo(folder).isSymLink() || !QDir().mkpath(folder)
        || !QFile::setPermissions(folder, ownerOnly | QFileDevice::ExeOwner)) {
        setMessage(QStringLiteral("Couldn't prepare the recovery folder. Save your document."));
        return;
    }
    QSaveFile draft(m_recoveryPath);
    draft.setDirectWriteFallback(false);
    const QByteArray text = Markdown::serialise(*m_doc).toUtf8();
    // Keep the last readable checkpoint if edits grow beyond the import limit.
    if (text.size() > WriteFile::MaxBytes || !draft.open(QIODevice::WriteOnly) ||
        !draft.setPermissions(ownerOnly) ||
        draft.write(text) != text.size() || !draft.commit()) {
        setMessage(QStringLiteral("Couldn't write a recovery draft. Save your document."));
    }
}

void Writer::countWords()
{
    static const QRegularExpression word(QStringLiteral("\\S+"));
    int count = 0;
    if (m_doc) {
        auto matches = word.globalMatch(m_doc->toPlainText());
        while (matches.hasNext()) { matches.next(); ++count; }
    }
    m_words = count;
    emit changed();
}

int Writer::paste(int start, int end, bool primary)
{
    if (!m_doc || start < 0 || end < start || end >= m_doc->characterCount())
        return -1;
    const QString text = QGuiApplication::clipboard()->text(
        primary ? QClipboard::Selection : QClipboard::Clipboard);
    if (text.isEmpty() || text.contains(QChar(u'\0')))
        return -1;
    QTextCursor cursor(m_doc);
    cursor.setPosition(start);
    cursor.setPosition(end, QTextCursor::KeepAnchor);
    cursor.insertText(text);
    return cursor.position();
}

int Writer::transform(int position, const QString &key)
{
    return m_doc ? Markdown::transform(*m_doc, position, key) : -1;
}

int Writer::format(int start, int end, const QString &kind)
{
    return m_doc ? Markdown::formatSelection(*m_doc, start, end, kind) : -1;
}

QVariantList Writer::find(const QString &query, int from, bool backwards)
{
    if (!m_doc || query.isEmpty())
        return {};
    QTextDocument::FindFlags flags;
    if (backwards)
        flags |= QTextDocument::FindBackward;
    QTextCursor hit = m_doc->find(query, qBound(0, from, m_doc->characterCount() - 1), flags);
    if (hit.isNull())
        hit = m_doc->find(query, backwards ? m_doc->characterCount() - 1 : 0, flags);
    if (hit.isNull())
        return {};
    return {hit.selectionStart(), hit.selectionEnd()};
}
