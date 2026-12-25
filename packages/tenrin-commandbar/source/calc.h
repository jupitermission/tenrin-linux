// Built-in recursive-descent calculator for Tenrin Command Bar.
// Supports + - * / ^ % parentheses, percentages (e.g. "12*8 + 15%", "20% of 150"),
// constants (pi, e), functions (sqrt, abs, sin, cos, tan, log, ln, round, floor,
// ceil, min, max), and hex/binary literals (0xff, 0b1010).
#pragma once

#include <QString>
#include <optional>

namespace Calc {

struct Answer {
    QString formatted; // human-friendly answer (e.g. "110.4")
    QString detail;    // optional secondary view (e.g. hex/bin for integer literals)
    double value = 0.0;
};

// Returns an Answer only when `input` looks like an actual maths expression
// (not a bare single word or plain number without an operator/function/base prefix).
std::optional<Answer> evaluate(const QString &input);

// Formats a double cleanly without trailing zeros or noisy scientific notation.
QString formatNumber(double value);

} // namespace Calc
