#include "fuzzy.h"

#include <QChar>

namespace Fuzzy {

int matchScore(const QString &rawQuery, const QString &rawCandidate)
{
    const QString query = rawQuery.trimmed().toLower();
    if (query.isEmpty())
        return 1;
    const QString text = rawCandidate.toLower();
    if (text.isEmpty())
        return 0;

    if (text == query)
        return 1000;
    if (text.startsWith(query))
        return 800 - qMin(100, static_cast<int>(text.size() - query.size()));

    const qsizetype sub = text.indexOf(query);
    if (sub >= 0) {
        const bool boundary = sub == 0 || !text.at(sub - 1).isLetterOrNumber();
        return (boundary ? 650 : 480) - qMin(100, static_cast<int>(sub));
    }

    // Subsequence match with consecutive and word-boundary bonuses.
    qsizetype qi = 0;
    int score = 150;
    int consecutive = 0;
    for (qsizetype ti = 0; ti < text.size() && qi < query.size(); ++ti) {
        if (text.at(ti) == query.at(qi)) {
            ++qi;
            ++consecutive;
            score += 12 + consecutive * 8;
            if (ti == 0 || !text.at(ti - 1).isLetterOrNumber())
                score += 24;
        } else {
            consecutive = 0;
        }
    }
    if (qi < query.size())
        return 0;
    return qMax(1, score - qMin(120, static_cast<int>(text.size() - query.size())));
}

int scoreItem(const QString &query, const QString &title, const QString &extra)
{
    const int primary = matchScore(query, title);
    if (primary > 0)
        return primary + 200;
    if (extra.isEmpty())
        return 0;
    const int secondary = matchScore(query, extra);
    return secondary > 0 ? (secondary / 2) + 1 : 0;
}

} // namespace Fuzzy
