#include "calc.h"

#include <QRegularExpression>
#include <QtMath>
#include <cmath>
#include <limits>

namespace Calc {

namespace {

class Parser {
public:
    explicit Parser(QString src) : m_src(std::move(src)) {}

    bool parse(double &out)
    {
        skipSpace();
        if (atEnd())
            return false;
        out = parseAddSub();
        skipSpace();
        return !m_error && atEnd() && std::isfinite(out) && (m_hadOp || m_hadFunc || m_hadBaseLiteral);
    }

    bool hadBaseLiteral() const { return m_hadBaseLiteral; }

private:
    bool atEnd() const { return m_pos >= m_src.size(); }
    QChar peek() const { return atEnd() ? QChar() : m_src.at(m_pos); }

    void skipSpace()
    {
        while (!atEnd() && m_src.at(m_pos).isSpace())
            ++m_pos;
    }

    bool consume(QChar ch)
    {
        skipSpace();
        if (!atEnd() && m_src.at(m_pos) == ch) {
            ++m_pos;
            return true;
        }
        return false;
    }

    double parseAddSub()
    {
        double lhs = parseMulDiv();
        while (!m_error) {
            skipSpace();
            const QChar c = peek();
            if (c != '+' && c != '-')
                break;
            ++m_pos;
            m_hadOp = true;
            bool rhsPercent = false;
            const double rhs = parseMulDiv(&rhsPercent);
            if (rhsPercent) {
                const double delta = lhs * (rhs / 100.0);
                lhs = (c == '+') ? (lhs + delta) : (lhs - delta);
            } else {
                lhs = (c == '+') ? (lhs + rhs) : (lhs - rhs);
            }
        }
        return lhs;
    }

    double parseMulDiv(bool *outIsPercent = nullptr)
    {
        bool leftPercent = false;
        double lhs = parsePower(&leftPercent);
        if (outIsPercent)
            *outIsPercent = leftPercent;

        while (!m_error) {
            skipSpace();
            const QChar c = peek();
            if (c != '*' && c != '/' && c != '%' && c != QChar(0x00D7) && c != QChar(0x00F7))
                break;
            if (c == '%') {
                // Standalone trailing % handled in parsePower; modulo if followed by an operand.
                const qsizetype saved = m_pos;
                ++m_pos;
                skipSpace();
                if (atEnd() || peek() == ')' || peek() == '+' || peek() == '-' || peek() == ',') {
                    m_pos = saved;
                    break;
                }
                m_hadOp = true;
                if (outIsPercent)
                    *outIsPercent = false;
                const double rhs = parsePower();
                if (rhs == 0.0) {
                    m_error = true;
                    return 0.0;
                }
                lhs = std::fmod(lhs, rhs);
                continue;
            }
            ++m_pos;
            m_hadOp = true;
            if (outIsPercent)
                *outIsPercent = false;
            bool rhsPercent = false;
            double rhs = parsePower(&rhsPercent);
            if (rhsPercent)
                rhs /= 100.0;
            if (c == '*' || c == QChar(0x00D7)) {
                lhs *= rhs;
            } else {
                if (rhs == 0.0) {
                    m_error = true;
                    return 0.0;
                }
                lhs /= rhs;
            }
        }
        return lhs;
    }

    double parsePower(bool *outIsPercent = nullptr)
    {
        bool basePercent = false;
        double base = parseUnary(&basePercent);
        skipSpace();
        if (!m_error && peek() == '^') {
            ++m_pos;
            m_hadOp = true;
            if (basePercent)
                base /= 100.0;
            const double exp = parsePower();
            if (outIsPercent)
                *outIsPercent = false;
            return std::pow(base, exp);
        }
        if (outIsPercent)
            *outIsPercent = basePercent;
        else if (basePercent)
            base /= 100.0;
        return base;
    }

    double parseUnary(bool *outIsPercent = nullptr)
    {
        skipSpace();
        if (peek() == '+') {
            ++m_pos;
            m_hadOp = true;
            return parseUnary(outIsPercent);
        }
        if (peek() == '-') {
            ++m_pos;
            m_hadOp = true;
            return -parseUnary(outIsPercent);
        }
        double v = parsePrimary();
        skipSpace();
        // Trailing percentage sign when not followed by a number/ident/open-paren.
        if (!m_error && peek() == '%') {
            const qsizetype next = m_pos + 1;
            qsizetype after = next;
            while (after < m_src.size() && m_src.at(after).isSpace())
                ++after;
            const bool isPostfix = after >= m_src.size() || m_src.at(after) == '+'
                || m_src.at(after) == '-' || m_src.at(after) == '*' || m_src.at(after) == '/'
                || m_src.at(after) == ')' || m_src.at(after) == ',';
            if (isPostfix) {
                ++m_pos;
                m_hadOp = true;
                if (outIsPercent)
                    *outIsPercent = true;
                else
                    v /= 100.0;
            }
        }
        return v;
    }

    double parsePrimary()
    {
        skipSpace();
        if (atEnd()) {
            m_error = true;
            return 0.0;
        }
        if (consume('(')) {
            const double v = parseAddSub();
            if (!consume(')'))
                m_error = true;
            return v;
        }
        if (peek().isDigit() || peek() == '.')
            return parseNumber();
        if (peek().isLetter())
            return parseIdent();
        m_error = true;
        return 0.0;
    }

    double parseNumber()
    {
        skipSpace();
        const qsizetype start = m_pos;
        if (m_pos + 2 <= m_src.size() && m_src.at(m_pos) == '0') {
            const QChar next = m_src.at(m_pos + 1).toLower();
            if (next == 'x' || next == 'b') {
                const int base = (next == 'x') ? 16 : 2;
                m_pos += 2;
                const qsizetype digitsStart = m_pos;
                while (!atEnd()) {
                    const QChar c = m_src.at(m_pos).toLower();
                    const bool ok = (base == 16) ? (c.isDigit() || (c >= 'a' && c <= 'f')) : (c == '0' || c == '1');
                    if (!ok && c != '_')
                        break;
                    ++m_pos;
                }
                if (m_pos == digitsStart) {
                    m_error = true;
                    return 0.0;
                }
                QString digits = m_src.mid(digitsStart, m_pos - digitsStart);
                digits.remove('_');
                bool ok = false;
                const qulonglong val = digits.toULongLong(&ok, base);
                if (!ok) {
                    m_error = true;
                    return 0.0;
                }
                m_hadBaseLiteral = true;
                return static_cast<double>(val);
            }
        }

        bool seenDot = false;
        while (!atEnd()) {
            const QChar c = m_src.at(m_pos);
            if (c.isDigit()) {
                ++m_pos;
            } else if (c == '.' && !seenDot) {
                seenDot = true;
                ++m_pos;
            } else if (c == '_' || c == ',') {
                // Allow 1,000 grouping only when followed by 3 digits.
                if (c == ',' && (m_pos + 3 >= m_src.size() || !m_src.at(m_pos + 1).isDigit()
                                 || !m_src.at(m_pos + 2).isDigit() || !m_src.at(m_pos + 3).isDigit()))
                    break;
                ++m_pos;
            } else {
                break;
            }
        }
        // Optional scientific notation: 1e6, 2.5e-3
        if (!atEnd() && (peek() == 'e' || peek() == 'E')) {
            const qsizetype expPos = m_pos;
            ++m_pos;
            if (!atEnd() && (peek() == '+' || peek() == '-'))
                ++m_pos;
            const qsizetype expDigits = m_pos;
            while (!atEnd() && peek().isDigit())
                ++m_pos;
            if (m_pos == expDigits)
                m_pos = expPos;
            else
                m_hadOp = true;
        }
        QString token = m_src.mid(start, m_pos - start);
        token.remove('_');
        token.remove(',');
        bool ok = false;
        const double v = token.toDouble(&ok);
        if (!ok) {
            m_error = true;
            return 0.0;
        }
        return v;
    }

    double parseIdent()
    {
        skipSpace();
        const qsizetype start = m_pos;
        while (!atEnd() && (m_src.at(m_pos).isLetterOrNumber() || m_src.at(m_pos) == '_'))
            ++m_pos;
        const QString name = m_src.mid(start, m_pos - start).toLower();

        if (name == QLatin1String("pi")) {
            m_hadFunc = true;
            return M_PI;
        }
        if (name == QLatin1String("e")) {
            m_hadFunc = true;
            return M_E;
        }

        if (!consume('(')) {
            m_error = true;
            return 0.0;
        }
        m_hadFunc = true;
        QList<double> args;
        if (!consume(')')) {
            do {
                args.append(parseAddSub());
            } while (!m_error && consume(','));
            if (!consume(')')) {
                m_error = true;
                return 0.0;
            }
        }
        if (m_error)
            return 0.0;

        if (args.size() == 1) {
            const double x = args.at(0);
            if (name == QLatin1String("sqrt"))
                return x < 0.0 ? (m_error = true, 0.0) : std::sqrt(x);
            if (name == QLatin1String("abs"))
                return std::fabs(x);
            if (name == QLatin1String("sin"))
                return std::sin(x);
            if (name == QLatin1String("cos"))
                return std::cos(x);
            if (name == QLatin1String("tan"))
                return std::tan(x);
            if (name == QLatin1String("ln"))
                return x <= 0.0 ? (m_error = true, 0.0) : std::log(x);
            if (name == QLatin1String("log") || name == QLatin1String("log10"))
                return x <= 0.0 ? (m_error = true, 0.0) : std::log10(x);
            if (name == QLatin1String("log2"))
                return x <= 0.0 ? (m_error = true, 0.0) : std::log2(x);
            if (name == QLatin1String("round"))
                return std::round(x);
            if (name == QLatin1String("floor"))
                return std::floor(x);
            if (name == QLatin1String("ceil"))
                return std::ceil(x);
        } else if (args.size() >= 2) {
            if (name == QLatin1String("min")) {
                double best = args.at(0);
                for (double v : args)
                    best = qMin(best, v);
                return best;
            }
            if (name == QLatin1String("max")) {
                double best = args.at(0);
                for (double v : args)
                    best = qMax(best, v);
                return best;
            }
            if (name == QLatin1String("pow") && args.size() == 2)
                return std::pow(args.at(0), args.at(1));
        }
        m_error = true;
        return 0.0;
    }

    QString m_src;
    qsizetype m_pos = 0;
    bool m_error = false;
    bool m_hadOp = false;
    bool m_hadFunc = false;
    bool m_hadBaseLiteral = false;
};

} // namespace

QString formatNumber(double value)
{
    if (std::fabs(value) < 1e-12)
        value = 0.0;
    const double rounded = std::round(value);
    if (std::fabs(value - rounded) < 1e-10 && std::fabs(rounded) < 1e15)
        return QString::number(static_cast<qlonglong>(rounded));
    QString s = QString::number(value, 'g', 12);
    if (s.contains('.') && !s.contains('e') && !s.contains('E')) {
        while (s.endsWith('0'))
            s.chop(1);
        if (s.endsWith('.'))
            s.chop(1);
    }
    return s;
}

std::optional<Answer> evaluate(const QString &input)
{
    QString trimmed = input.trimmed();
    if (trimmed.isEmpty())
        return std::nullopt;
    if (trimmed.startsWith('='))
        trimmed = trimmed.mid(1).trimmed();

    // Friendly natural form: "15% of 200" -> "(15/100)*200"
    static const QRegularExpression pctOf(
        QStringLiteral("^([0-9]+(?:\\.[0-9]+)?)\\s*%\\s+of\\s+(.+)$"),
        QRegularExpression::CaseInsensitiveOption);
    if (const auto m = pctOf.match(trimmed); m.hasMatch())
        trimmed = QStringLiteral("(%1 / 100) * (%2)").arg(m.captured(1), m.captured(2));

    Parser parser(trimmed);
    double result = 0.0;
    if (!parser.parse(result))
        return std::nullopt;

    Answer ans;
    ans.value = result;
    ans.formatted = formatNumber(result);
    if (parser.hadBaseLiteral() && result >= 0.0 && result <= 4294967295.0
        && std::floor(result) == result) {
        const qulonglong n = static_cast<qulonglong>(result);
        ans.detail = QStringLiteral("hex 0x%1  ·  bin 0b%2")
                         .arg(QString::number(n, 16).toUpper(), QString::number(n, 2));
    }
    return ans;
}

} // namespace Calc
