#include "devtools.h"

#include <QCryptographicHash>
#include <QRegularExpression>
#include <QUrl>
#include <QUuid>

namespace DevTools {

namespace {

Result copyResult(const QString &id, const QString &title, const QString &subtitle,
                  const QString &payload, const QString &category = QStringLiteral("Dev"))
{
    Result r;
    r.id = id;
    r.title = title;
    r.subtitle = subtitle;
    r.category = category;
    r.icon = QStringLiteral("file-code");
    r.actionKind = QStringLiteral("copy");
    r.actionPayload = payload;
    r.enterLabel = QStringLiteral("Copy");
    r.score = 1960;
    return r;
}

} // namespace

QList<Result> evaluate(const QString &input)
{
    const QString trimmed = input.trimmed();
    if (trimmed.isEmpty())
        return {};
    const QString lower = trimmed.toLower();

    if (lower == "uuid" || lower == "uuid4") {
        const QString v4 = QUuid::createUuid().toString(QUuid::WithoutBraces);
        return {
            copyResult(QStringLiteral("dev:uuid4"), v4, QStringLiteral("Random UUID v4"), v4),
            copyResult(QStringLiteral("dev:uuid4-upper"), v4.toUpper(), QStringLiteral("Random UUID v4 (uppercase)"), v4.toUpper()),
        };
    }

    auto splitCmd = [&](const QString &prefix, QString &rest) -> bool {
        if (lower.startsWith(prefix + ' ')) {
            rest = trimmed.mid(prefix.size() + 1);
            return !rest.isEmpty();
        }
        return false;
    };

    QString arg;
    if (splitCmd(QStringLiteral("sha256"), arg)) {
        const QString hex = QString::fromLatin1(
            QCryptographicHash::hash(arg.toUtf8(), QCryptographicHash::Sha256).toHex());
        return {copyResult(QStringLiteral("dev:sha256"), hex,
                           QStringLiteral("SHA-256 of “%1”").arg(arg), hex)};
    }
    if (splitCmd(QStringLiteral("sha1"), arg)) {
        const QString hex = QString::fromLatin1(
            QCryptographicHash::hash(arg.toUtf8(), QCryptographicHash::Sha1).toHex());
        return {copyResult(QStringLiteral("dev:sha1"), hex,
                           QStringLiteral("SHA-1 of “%1”").arg(arg), hex)};
    }
    if (splitCmd(QStringLiteral("md5"), arg)) {
        const QString hex = QString::fromLatin1(
            QCryptographicHash::hash(arg.toUtf8(), QCryptographicHash::Md5).toHex());
        return {copyResult(QStringLiteral("dev:md5"), hex,
                           QStringLiteral("MD5 of “%1”").arg(arg), hex)};
    }
    if (splitCmd(QStringLiteral("base64"), arg) || splitCmd(QStringLiteral("b64"), arg)) {
        const QString enc = QString::fromLatin1(arg.toUtf8().toBase64());
        return {copyResult(QStringLiteral("dev:b64"), enc,
                           QStringLiteral("Base64 encoded from “%1”").arg(arg), enc)};
    }
    if (splitCmd(QStringLiteral("b64d"), arg) || splitCmd(QStringLiteral("base64d"), arg)) {
        const auto decoded = QByteArray::fromBase64Encoding(arg.toUtf8(), QByteArray::AbortOnBase64DecodingErrors);
        if (decoded.decodingStatus == QByteArray::Base64DecodingStatus::Ok) {
            const QString text = QString::fromUtf8(decoded.decoded);
            return {copyResult(QStringLiteral("dev:b64d"), text,
                               QStringLiteral("Base64 decoded"), text)};
        }
    }
    if (splitCmd(QStringLiteral("url"), arg) || splitCmd(QStringLiteral("urlencode"), arg)) {
        const QString enc = QString::fromLatin1(QUrl::toPercentEncoding(arg));
        return {copyResult(QStringLiteral("dev:url"), enc,
                           QStringLiteral("URL-encoded"), enc)};
    }
    if (splitCmd(QStringLiteral("urld"), arg) || splitCmd(QStringLiteral("urldecode"), arg)) {
        const QString dec = QUrl::fromPercentEncoding(arg.toUtf8());
        return {copyResult(QStringLiteral("dev:urld"), dec,
                           QStringLiteral("URL-decoded"), dec)};
    }
    if (splitCmd(QStringLiteral("hex"), arg)) {
        const QString enc = QString::fromLatin1(arg.toUtf8().toHex());
        return {copyResult(QStringLiteral("dev:hex"), enc,
                           QStringLiteral("UTF-8 hex bytes"), enc)};
    }
    if (splitCmd(QStringLiteral("hexd"), arg)) {
        QString clean = arg;
        clean.remove(' ');
        if (clean.startsWith(QLatin1String("0x"), Qt::CaseInsensitive))
            clean = clean.mid(2);
        if (!clean.isEmpty() && clean.size() % 2 == 0) {
            const QByteArray bytes = QByteArray::fromHex(clean.toLatin1());
            const QString text = QString::fromUtf8(bytes);
            return {copyResult(QStringLiteral("dev:hexd"), text,
                               QStringLiteral("Decoded from hex"), text)};
        }
    }

    // Hex colour preview: "#7aa2f7" or "#fff"
    static const QRegularExpression hexColour(QStringLiteral("^#([0-9a-fA-F]{6}|[0-9a-fA-F]{3})$"));
    if (const auto m = hexColour.match(trimmed); m.hasMatch()) {
        QString hex = m.captured(1).toLower();
        if (hex.size() == 3)
            hex = QStringLiteral("%1%1%2%2%3%3").arg(hex.at(0), hex.at(1), hex.at(2));
        const int r = hex.mid(0, 2).toInt(nullptr, 16);
        const int g = hex.mid(2, 2).toInt(nullptr, 16);
        const int b = hex.mid(4, 2).toInt(nullptr, 16);
        const QString norm = QStringLiteral("#%1").arg(hex);
        const QString rgb = QStringLiteral("rgb(%1, %2, %3)").arg(r).arg(g).arg(b);
        Result res = copyResult(QStringLiteral("dev:colour:%1").arg(norm), norm, rgb, norm, QStringLiteral("Colour"));
        res.icon.clear();
        res.swatchColor = norm;
        res.secondaryPayload = rgb;
        res.enterLabel = QStringLiteral("Copy hex");
        res.shiftEnterLabel = QStringLiteral("Copy RGB");
        return {res};
    }

    return {};
}

} // namespace DevTools
