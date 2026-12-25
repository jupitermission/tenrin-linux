// Fast case-insensitive fuzzy and word-boundary scoring for Tenrin Command Bar.
#pragma once

#include <QString>

namespace Fuzzy {

// Returns a positive score when `query` matches `candidate`, or 0 if not.
// Exact match > prefix match > word-boundary match > substring > subsequence.
int matchScore(const QString &query, const QString &candidate);

// Scores a result against its title and optional extra searchable text
// (keywords, subtitle, generic name), weighting title matches higher.
int scoreItem(const QString &query, const QString &title, const QString &extra = {});

} // namespace Fuzzy
