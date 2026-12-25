#pragma once
#include <QByteArray>
#include <QString>
#include <optional>

namespace WriteFile {
inline constexpr qint64 MaxBytes = 8 * 1024 * 1024;
struct Read {
    QString path;
    QByteArray bytes;
    QString text;
    QString error;
    bool ok() const { return error.isEmpty(); }
};

// Read UTF-8 regular files only. A bounded import prevents unreasonable memory use.
Read read(const QString &path);

// Expected bytes mean an existing document; no expected bytes means a new name.
// Returns an error instead of overwriting a changed or unrelated file.
QString save(const QString &path, const QByteArray &bytes,
             const std::optional<QByteArray> &expected = std::nullopt);
}
