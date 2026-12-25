// Curated offline emoji and symbol lookup (triggered with ":<query>").
#pragma once

#include "result.h"

#include <QList>
#include <QString>

namespace Emoji {

// Searches emojis and useful symbols by name/keywords. Empty query returns
// popular picks.
QList<Result> search(const QString &query);

} // namespace Emoji
