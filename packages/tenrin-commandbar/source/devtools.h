// Developer generators, hashes, encoders and colour previews for Tenrin Command Bar.
#pragma once

#include "result.h"

#include <QList>
#include <QString>

namespace DevTools {

// Evaluates uuid, sha256, sha1, md5, base64/b64, b64d, url, urld, hex, hexd,
// and #rrggbb colour previews. Returns empty if `input` is not a dev command.
QList<Result> evaluate(const QString &input);

} // namespace DevTools
