#include "fileio.h"

#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QSaveFile>
#include <QStringDecoder>
#include <QTemporaryFile>

WriteFile::Read WriteFile::read(const QString &path)
{
    Read result;
    const QFileInfo info(path);
    if (!info.isFile()) {
        result.error = QStringLiteral("Choose an existing file.");
        return result;
    }
    result.path = info.canonicalFilePath();
    if (result.path.isEmpty()) {
        result.error = QStringLiteral("The file could not be resolved.");
        return result;
    }
    QFile file(result.path);
    if (!file.open(QIODevice::ReadOnly)) {
        result.error = QStringLiteral("Couldn't open the file: %1").arg(file.errorString());
        return result;
    }
    result.bytes = file.read(MaxBytes + 1);
    if (file.error() != QFileDevice::NoError) {
        result.error = QStringLiteral("Couldn't read the file: %1").arg(file.errorString());
        return result;
    }
    if (result.bytes.size() > MaxBytes) {
        result.error = QStringLiteral("This development build opens files up to 8 MiB.");
        return result;
    }
    // This is the whole file. Treat an incomplete final sequence as invalid.
    QStringDecoder decoder(QStringDecoder::Utf8, QStringConverter::Flag::Stateless);
    result.text = decoder(result.bytes);
    if (decoder.hasError() || result.text.contains(QChar(u'\0'))) {
        result.error = QStringLiteral("This isn't a UTF-8 text file.");
    }
    return result;
}

QString WriteFile::save(const QString &path, const QByteArray &bytes,
                        const std::optional<QByteArray> &expected)
{
    if (bytes.size() > MaxBytes)
        return QStringLiteral("This development build saves files up to 8 MiB.");

    QFileInfo target(path);
    if (target.isSymLink())
        return QStringLiteral("Choose a file directly, not a symbolic link.");

    auto unchanged = [&]() {
        const Read current = read(path);
        return current.ok() && current.path == target.absoluteFilePath()
            && expected.has_value() && current.bytes == *expected;
    };

    if (expected) {
        if (!unchanged())
            return QStringLiteral("The file changed outside Write. Save your work as a new file.");
        QSaveFile file(path);
        file.setDirectWriteFallback(false);
        if (!file.open(QIODevice::WriteOnly))
            return file.errorString();
        if (file.write(bytes) != bytes.size()) {
            file.cancelWriting();
            return QStringLiteral("Couldn't write the whole document.");
        }
        // Check again just before replacing the file. This is not a system-wide editor lock.
        if (!unchanged()) {
            file.cancelWriting();
            return QStringLiteral("The file changed while saving. Save as a new file.");
        }
        if (!file.commit())
            return file.errorString();
        return {};
    }

    if (target.exists())
        return QStringLiteral("That file already exists. Choose a new name to keep it safe.");

    // Stage new files beside the destination. QFile::rename refuses an existing
    // destination; the temporary file is cleaned up on ordinary errors.
    QTemporaryFile pending(target.absolutePath() + QStringLiteral("/.tenrin-write-XXXXXX"));
    if (!pending.open())
        return pending.errorString();
    if (pending.write(bytes) != bytes.size() || !pending.flush())
        return QStringLiteral("Couldn't write the whole document.");
    pending.close();
    if (!pending.rename(target.absoluteFilePath()))
        return QStringLiteral("Couldn't create that file. It may already exist.");
    pending.setAutoRemove(false);
    return {};
}
