#include "convert.h"
#include "calc.h"

#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QJsonDocument>
#include <QJsonObject>
#include <QRegularExpression>
#include <QTimeZone>
#include <cmath>

namespace Convert {

namespace {

enum class Family { Length, Mass, Data, Speed, Time, Volume, Area, Temp };

struct UnitDef {
    const char *canonical;
    const char *label;
    Family family;
    double toBase; // base: m, g, bytes, m/s, s, L, m^2 (unused for Temp)
};

const QHash<QString, UnitDef> &unitTable()
{
    static const QHash<QString, UnitDef> table = {
        // Length (base: metre)
        {"mm", {"mm", "millimetres", Family::Length, 0.001}},
        {"millimetre", {"mm", "millimetres", Family::Length, 0.001}},
        {"millimetres", {"mm", "millimetres", Family::Length, 0.001}},
        {"millimeter", {"mm", "millimetres", Family::Length, 0.001}},
        {"millimeters", {"mm", "millimetres", Family::Length, 0.001}},
        {"cm", {"cm", "centimetres", Family::Length, 0.01}},
        {"centimetre", {"cm", "centimetres", Family::Length, 0.01}},
        {"centimetres", {"cm", "centimetres", Family::Length, 0.01}},
        {"centimeter", {"cm", "centimetres", Family::Length, 0.01}},
        {"centimeters", {"cm", "centimetres", Family::Length, 0.01}},
        {"m", {"m", "metres", Family::Length, 1.0}},
        {"metre", {"m", "metres", Family::Length, 1.0}},
        {"metres", {"m", "metres", Family::Length, 1.0}},
        {"meter", {"m", "metres", Family::Length, 1.0}},
        {"meters", {"m", "metres", Family::Length, 1.0}},
        {"km", {"km", "kilometres", Family::Length, 1000.0}},
        {"kilometre", {"km", "kilometres", Family::Length, 1000.0}},
        {"kilometres", {"km", "kilometres", Family::Length, 1000.0}},
        {"kilometer", {"km", "kilometres", Family::Length, 1000.0}},
        {"kilometers", {"km", "kilometres", Family::Length, 1000.0}},
        {"in", {"in", "inches", Family::Length, 0.0254}},
        {"inch", {"in", "inches", Family::Length, 0.0254}},
        {"inches", {"in", "inches", Family::Length, 0.0254}},
        {"ft", {"ft", "feet", Family::Length, 0.3048}},
        {"foot", {"ft", "feet", Family::Length, 0.3048}},
        {"feet", {"ft", "feet", Family::Length, 0.3048}},
        {"yd", {"yd", "yards", Family::Length, 0.9144}},
        {"yard", {"yd", "yards", Family::Length, 0.9144}},
        {"yards", {"yd", "yards", Family::Length, 0.9144}},
        {"mi", {"mi", "miles", Family::Length, 1609.344}},
        {"mile", {"mi", "miles", Family::Length, 1609.344}},
        {"miles", {"mi", "miles", Family::Length, 1609.344}},
        {"nmi", {"nmi", "nautical miles", Family::Length, 1852.0}},

        // Mass (base: gram)
        {"mg", {"mg", "milligrams", Family::Mass, 0.001}},
        {"g", {"g", "grams", Family::Mass, 1.0}},
        {"gram", {"g", "grams", Family::Mass, 1.0}},
        {"grams", {"g", "grams", Family::Mass, 1.0}},
        {"kg", {"kg", "kilograms", Family::Mass, 1000.0}},
        {"kilogram", {"kg", "kilograms", Family::Mass, 1000.0}},
        {"kilograms", {"kg", "kilograms", Family::Mass, 1000.0}},
        {"t", {"t", "tonnes", Family::Mass, 1000000.0}},
        {"tonne", {"t", "tonnes", Family::Mass, 1000000.0}},
        {"tonnes", {"t", "tonnes", Family::Mass, 1000000.0}},
        {"oz", {"oz", "ounces", Family::Mass, 28.349523125}},
        {"ounce", {"oz", "ounces", Family::Mass, 28.349523125}},
        {"ounces", {"oz", "ounces", Family::Mass, 28.349523125}},
        {"lb", {"lb", "pounds", Family::Mass, 453.59237}},
        {"lbs", {"lb", "pounds", Family::Mass, 453.59237}},
        {"pound", {"lb", "pounds", Family::Mass, 453.59237}},
        {"pounds", {"lb", "pounds", Family::Mass, 453.59237}},
        {"st", {"st", "stone", Family::Mass, 6350.29318}},
        {"stone", {"st", "stone", Family::Mass, 6350.29318}},

        // Temperature
        {"c", {"°C", "Celsius", Family::Temp, 0.0}},
        {"°c", {"°C", "Celsius", Family::Temp, 0.0}},
        {"celsius", {"°C", "Celsius", Family::Temp, 0.0}},
        {"f", {"°F", "Fahrenheit", Family::Temp, 1.0}},
        {"°f", {"°F", "Fahrenheit", Family::Temp, 1.0}},
        {"fahrenheit", {"°F", "Fahrenheit", Family::Temp, 1.0}},
        {"k", {"K", "Kelvin", Family::Temp, 2.0}},
        {"kelvin", {"K", "Kelvin", Family::Temp, 2.0}},

        // Data (base: byte; SI + IEC)
        {"b", {"B", "bytes", Family::Data, 1.0}},
        {"byte", {"B", "bytes", Family::Data, 1.0}},
        {"bytes", {"B", "bytes", Family::Data, 1.0}},
        {"bit", {"bit", "bits", Family::Data, 0.125}},
        {"bits", {"bit", "bits", Family::Data, 0.125}},
        {"kb", {"KB", "kilobytes", Family::Data, 1000.0}},
        {"mb", {"MB", "megabytes", Family::Data, 1e6}},
        {"gb", {"GB", "gigabytes", Family::Data, 1e9}},
        {"tb", {"TB", "terabytes", Family::Data, 1e12}},
        {"kib", {"KiB", "kibibytes", Family::Data, 1024.0}},
        {"mib", {"MiB", "mebibytes", Family::Data, 1048576.0}},
        {"gib", {"GiB", "gibibytes", Family::Data, 1073741824.0}},
        {"tib", {"TiB", "tebibytes", Family::Data, 1099511627776.0}},

        // Speed (base: m/s)
        {"mps", {"m/s", "metres/sec", Family::Speed, 1.0}},
        {"m/s", {"m/s", "metres/sec", Family::Speed, 1.0}},
        {"kmh", {"km/h", "km/h", Family::Speed, 1000.0 / 3600.0}},
        {"kph", {"km/h", "km/h", Family::Speed, 1000.0 / 3600.0}},
        {"km/h", {"km/h", "km/h", Family::Speed, 1000.0 / 3600.0}},
        {"mph", {"mph", "miles/hour", Family::Speed, 1609.344 / 3600.0}},
        {"knot", {"kn", "knots", Family::Speed, 1852.0 / 3600.0}},
        {"knots", {"kn", "knots", Family::Speed, 1852.0 / 3600.0}},
        {"kn", {"kn", "knots", Family::Speed, 1852.0 / 3600.0}},

        // Time (base: second)
        {"ms", {"ms", "milliseconds", Family::Time, 0.001}},
        {"s", {"s", "seconds", Family::Time, 1.0}},
        {"sec", {"s", "seconds", Family::Time, 1.0}},
        {"secs", {"s", "seconds", Family::Time, 1.0}},
        {"second", {"s", "seconds", Family::Time, 1.0}},
        {"seconds", {"s", "seconds", Family::Time, 1.0}},
        {"min", {"min", "minutes", Family::Time, 60.0}},
        {"mins", {"min", "minutes", Family::Time, 60.0}},
        {"minute", {"min", "minutes", Family::Time, 60.0}},
        {"minutes", {"min", "minutes", Family::Time, 60.0}},
        {"h", {"h", "hours", Family::Time, 3600.0}},
        {"hr", {"h", "hours", Family::Time, 3600.0}},
        {"hrs", {"h", "hours", Family::Time, 3600.0}},
        {"hour", {"h", "hours", Family::Time, 3600.0}},
        {"hours", {"h", "hours", Family::Time, 3600.0}},
        {"d", {"d", "days", Family::Time, 86400.0}},
        {"day", {"d", "days", Family::Time, 86400.0}},
        {"days", {"d", "days", Family::Time, 86400.0}},
        {"wk", {"wk", "weeks", Family::Time, 604800.0}},
        {"week", {"wk", "weeks", Family::Time, 604800.0}},
        {"weeks", {"wk", "weeks", Family::Time, 604800.0}},

        // Volume (base: litre)
        {"ml", {"mL", "millilitres", Family::Volume, 0.001}},
        {"l", {"L", "litres", Family::Volume, 1.0}},
        {"litre", {"L", "litres", Family::Volume, 1.0}},
        {"litres", {"L", "litres", Family::Volume, 1.0}},
        {"liter", {"L", "litres", Family::Volume, 1.0}},
        {"liters", {"L", "litres", Family::Volume, 1.0}},
        {"pt", {"pt", "UK pints", Family::Volume, 0.56826125}},
        {"pint", {"pt", "UK pints", Family::Volume, 0.56826125}},
        {"pints", {"pt", "UK pints", Family::Volume, 0.56826125}},
        {"gal", {"gal", "US gallons", Family::Volume, 3.785411784}},
        {"gallon", {"gal", "US gallons", Family::Volume, 3.785411784}},
        {"gallons", {"gal", "US gallons", Family::Volume, 3.785411784}},
        {"cup", {"cup", "cups", Family::Volume, 0.2365882365}},
        {"cups", {"cup", "cups", Family::Volume, 0.2365882365}},
        {"floz", {"fl oz", "fluid ounces", Family::Volume, 0.0295735295625}},

        // Area (base: m^2)
        {"sqm", {"m²", "sq metres", Family::Area, 1.0}},
        {"m2", {"m²", "sq metres", Family::Area, 1.0}},
        {"sqft", {"ft²", "sq feet", Family::Area, 0.09290304}},
        {"ft2", {"ft²", "sq feet", Family::Area, 0.09290304}},
        {"acre", {"acre", "acres", Family::Area, 4046.8564224}},
        {"acres", {"acre", "acres", Family::Area, 4046.8564224}},
        {"ha", {"ha", "hectares", Family::Area, 10000.0}},
        {"hectare", {"ha", "hectares", Family::Area, 10000.0}},
        {"hectares", {"ha", "hectares", Family::Area, 10000.0}},
    };
    return table;
}

QString normaliseCurrency(QString raw)
{
    raw = raw.trimmed().toLower();
    if (raw == "£" || raw == "pound" || raw == "pounds")
        return QStringLiteral("GBP");
    if (raw == "$" || raw == "dollar" || raw == "dollars")
        return QStringLiteral("USD");
    if (raw == "€" || raw == "euro" || raw == "euros")
        return QStringLiteral("EUR");
    if (raw == "¥" || raw == "yen")
        return QStringLiteral("JPY");
    return raw.toUpper();
}

const QHash<QString, QByteArray> &cityZones()
{
    static const QHash<QString, QByteArray> zones = {
        {"utc", "UTC"},
        {"gmt", "UTC"},
        {"london", "Europe/London"},
        {"uk", "Europe/London"},
        {"dublin", "Europe/Dublin"},
        {"edinburgh", "Europe/London"},
        {"manchester", "Europe/London"},
        {"paris", "Europe/Paris"},
        {"berlin", "Europe/Berlin"},
        {"amsterdam", "Europe/Amsterdam"},
        {"madrid", "Europe/Madrid"},
        {"rome", "Europe/Rome"},
        {"zurich", "Europe/Zurich"},
        {"stockholm", "Europe/Stockholm"},
        {"oslo", "Europe/Oslo"},
        {"helsinki", "Europe/Helsinki"},
        {"warsaw", "Europe/Warsaw"},
        {"athens", "Europe/Athens"},
        {"lisbon", "Europe/Lisbon"},
        {"istanbul", "Europe/Istanbul"},
        {"dubai", "Asia/Dubai"},
        {"mumbai", "Asia/Kolkata"},
        {"delhi", "Asia/Kolkata"},
        {"india", "Asia/Kolkata"},
        {"bengaluru", "Asia/Kolkata"},
        {"bangkok", "Asia/Bangkok"},
        {"singapore", "Asia/Singapore"},
        {"hong kong", "Asia/Hong_Kong"},
        {"hongkong", "Asia/Hong_Kong"},
        {"shanghai", "Asia/Shanghai"},
        {"beijing", "Asia/Shanghai"},
        {"taipei", "Asia/Taipei"},
        {"seoul", "Asia/Seoul"},
        {"tokyo", "Asia/Tokyo"},
        {"japan", "Asia/Tokyo"},
        {"sydney", "Australia/Sydney"},
        {"melbourne", "Australia/Melbourne"},
        {"auckland", "Pacific/Auckland"},
        {"new york", "America/New_York"},
        {"nyc", "America/New_York"},
        {"est", "America/New_York"},
        {"edt", "America/New_York"},
        {"boston", "America/New_York"},
        {"toronto", "America/Toronto"},
        {"chicago", "America/Chicago"},
        {"cst", "America/Chicago"},
        {"denver", "America/Denver"},
        {"mst", "America/Denver"},
        {"los angeles", "America/Los_Angeles"},
        {"la", "America/Los_Angeles"},
        {"san francisco", "America/Los_Angeles"},
        {"sf", "America/Los_Angeles"},
        {"seattle", "America/Los_Angeles"},
        {"pst", "America/Los_Angeles"},
        {"pdt", "America/Los_Angeles"},
        {"vancouver", "America/Vancouver"},
        {"mexico city", "America/Mexico_City"},
        {"sao paulo", "America/Sao_Paulo"},
        {"buenos aires", "America/Argentina/Buenos_Aires"},
        {"cairo", "Africa/Cairo"},
        {"johannesburg", "Africa/Johannesburg"},
        {"lagos", "Africa/Lagos"},
        {"honolulu", "Pacific/Honolulu"},
        {"anchorage", "America/Anchorage"},
        {"reykjavik", "Atlantic/Reykjavik"},
    };
    return zones;
}

std::optional<QDate> parseFriendlyDate(const QString &raw, const QDate &reference)
{
    const QString s = raw.trimmed().toLower();
    if (s == "today")
        return reference;
    if (s == "tomorrow")
        return reference.addDays(1);
    if (s == "yesterday")
        return reference.addDays(-1);
    if (s == "christmas" || s == "xmas") {
        QDate d(reference.year(), 12, 25);
        return d < reference ? d.addYears(1) : d;
    }
    if (s == "new year" || s == "new years" || s == "new year's") {
        return QDate(reference.year() + 1, 1, 1);
    }

    // ISO YYYY-MM-DD
    if (const QDate iso = QDate::fromString(s, Qt::ISODate); iso.isValid())
        return iso;

    static const QHash<QString, int> months = {
        {"jan", 1}, {"january", 1},   {"feb", 2}, {"february", 2},
        {"mar", 3}, {"march", 3},     {"apr", 4}, {"april", 4},
        {"may", 5},                   {"jun", 6}, {"june", 6},
        {"jul", 7}, {"july", 7},      {"aug", 8}, {"august", 8},
        {"sep", 9}, {"sept", 9}, {"september", 9},
        {"oct", 10}, {"october", 10}, {"nov", 11}, {"november", 11},
        {"dec", 12}, {"december", 12},
    };

    // "dec 25" or "dec 25 2027"
    static const QRegularExpression mdy(
        QStringLiteral("^([a-z]+)\\s+(\\d{1,2})(?:st|nd|rd|th)?(?:,?\\s+(\\d{4}))?$"));
    if (const auto m = mdy.match(s); m.hasMatch() && months.contains(m.captured(1))) {
        const int month = months.value(m.captured(1));
        const int day = m.captured(2).toInt();
        const bool hasYear = !m.captured(3).isEmpty();
        int year = hasYear ? m.captured(3).toInt() : reference.year();
        QDate d(year, month, day);
        if (!hasYear && d.isValid() && d < reference)
            d = QDate(year + 1, month, day);
        if (d.isValid())
            return d;
    }

    // "25 dec" or "25 dec 2027"
    static const QRegularExpression dmy(
        QStringLiteral("^(\\d{1,2})(?:st|nd|rd|th)?\\s+([a-z]+)(?:,?\\s+(\\d{4}))?$"));
    if (const auto m = dmy.match(s); m.hasMatch() && months.contains(m.captured(2))) {
        const int day = m.captured(1).toInt();
        const int month = months.value(m.captured(2));
        const bool hasYear = !m.captured(3).isEmpty();
        int year = hasYear ? m.captured(3).toInt() : reference.year();
        QDate d(year, month, day);
        if (!hasYear && d.isValid() && d < reference)
            d = QDate(year + 1, month, day);
        if (d.isValid())
            return d;
    }
    return std::nullopt;
}

} // namespace

CurrencyTable defaultRates()
{
    CurrencyTable t;
    t.perUsd = {
        {"USD", 1.0},    {"EUR", 0.92},   {"GBP", 0.79},   {"JPY", 155.0},
        {"CAD", 1.38},   {"AUD", 1.54},   {"NZD", 1.68},   {"CHF", 0.88},
        {"SEK", 10.6},   {"NOK", 10.9},   {"DKK", 6.86},   {"PLN", 4.02},
        {"CZK", 23.4},   {"HUF", 368.0},  {"CNY", 7.24},   {"HKD", 7.80},
        {"SGD", 1.34},   {"KRW", 1380.0}, {"INR", 84.0},   {"BRL", 5.65},
        {"MXN", 19.5},   {"ZAR", 18.0},   {"TRY", 34.0},   {"AED", 3.67},
    };
    t.updatedDate = QString();
    t.fromCache = false;
    return t;
}

CurrencyTable loadRates(const QString &cachePath)
{
    CurrencyTable fallback = defaultRates();
    QFile file(cachePath);
    if (!file.open(QIODevice::ReadOnly))
        return fallback;
    const QJsonObject root = QJsonDocument::fromJson(file.readAll()).object();
    const QJsonObject ratesObj = root.value(QLatin1String("rates")).toObject();
    if (ratesObj.isEmpty())
        return fallback;

    CurrencyTable loaded;
    loaded.updatedDate = root.value(QLatin1String("date")).toString();
    loaded.fromCache = true;
    loaded.perUsd.insert(QStringLiteral("USD"), 1.0);
    for (auto it = ratesObj.constBegin(); it != ratesObj.constEnd(); ++it) {
        const double v = it.value().toDouble(0.0);
        if (v > 0.0)
            loaded.perUsd.insert(it.key().toUpper(), v);
    }
    return loaded.perUsd.size() >= 3 ? loaded : fallback;
}

bool ratesNeedRefresh(const CurrencyTable &table, const QDate &todayUtc)
{
    return !table.fromCache || table.updatedDate != todayUtc.toString(Qt::ISODate);
}

std::optional<CurrencyTable> parseAndSaveRates(const QByteArray &json, const QString &cachePath,
                                               const QDate &todayUtc)
{
    const QJsonObject root = QJsonDocument::fromJson(json).object();
    const QJsonObject ratesObj = root.value(QLatin1String("rates")).toObject();
    if (ratesObj.isEmpty())
        return std::nullopt;

    CurrencyTable table;
    table.updatedDate = todayUtc.toString(Qt::ISODate);
    table.fromCache = true;
    table.perUsd.insert(QStringLiteral("USD"), 1.0);

    QJsonObject cleanRates;
    cleanRates.insert(QStringLiteral("USD"), 1.0);
    for (auto it = ratesObj.constBegin(); it != ratesObj.constEnd(); ++it) {
        const double v = it.value().toDouble(0.0);
        if (v > 0.0) {
            const QString code = it.key().toUpper();
            table.perUsd.insert(code, v);
            cleanRates.insert(code, v);
        }
    }
    if (table.perUsd.size() < 3)
        return std::nullopt;

    if (!cachePath.isEmpty()) {
        QDir().mkpath(QFileInfo(cachePath).absolutePath());
        QFile out(cachePath);
        if (out.open(QIODevice::WriteOnly | QIODevice::Truncate)) {
            const QJsonObject saved{
                {QStringLiteral("date"), table.updatedDate},
                {QStringLiteral("rates"), cleanRates},
            };
            out.write(QJsonDocument(saved).toJson(QJsonDocument::Compact));
        }
    }
    return table;
}

std::optional<Result> evaluateUnits(const QString &input)
{
    static const QRegularExpression re(
        QStringLiteral("^(-?[0-9]+(?:\\.[0-9]+)?)\\s*([a-zA-Z°/0-9]+)\\s+(?:to|in|as|->)\\s+([a-zA-Z°/0-9]+)$"),
        QRegularExpression::CaseInsensitiveOption);
    const auto m = re.match(input.trimmed());
    if (!m.hasMatch())
        return std::nullopt;

    const double amount = m.captured(1).toDouble();
    const QString fromKey = m.captured(2).toLower();
    const QString toKey = m.captured(3).toLower();
    const auto &units = unitTable();
    if (!units.contains(fromKey) || !units.contains(toKey))
        return std::nullopt;

    const UnitDef from = units.value(fromKey);
    const UnitDef to = units.value(toKey);
    if (from.family != to.family)
        return std::nullopt;

    double converted = 0.0;
    if (from.family == Family::Temp) {
        double celsius = amount;
        if (from.toBase == 1.0)
            celsius = (amount - 32.0) * 5.0 / 9.0;
        else if (from.toBase == 2.0)
            celsius = amount - 273.15;

        if (to.toBase == 0.0)
            converted = celsius;
        else if (to.toBase == 1.0)
            converted = celsius * 9.0 / 5.0 + 32.0;
        else
            converted = celsius + 273.15;
    } else {
        converted = (amount * from.toBase) / to.toBase;
    }

    const QString valueText = Calc::formatNumber(converted);
    const QString fullText = QStringLiteral("%1 %2").arg(valueText, QString::fromUtf8(to.canonical));

    Result r;
    r.id = QStringLiteral("unit:%1").arg(input.trimmed().toLower());
    r.title = fullText;
    r.subtitle = QStringLiteral("%1 %2 = %3 %4")
                     .arg(Calc::formatNumber(amount), QString::fromUtf8(from.label), valueText, QString::fromUtf8(to.label));
    r.category = QStringLiteral("Units");
    r.icon = QStringLiteral("stretch-horizontal");
    r.actionKind = QStringLiteral("copy");
    r.actionPayload = valueText;
    r.secondaryPayload = fullText;
    r.enterLabel = QStringLiteral("Copy number");
    r.shiftEnterLabel = QStringLiteral("Copy with unit");
    r.score = 1950;
    return r;
}

QString homeCurrency(const QLocale &locale)
{
    const QString iso = locale.currencySymbol(QLocale::CurrencyIsoCode).trimmed().toUpper();
    if (iso.size() == 3 && iso[0].isLetter() && iso[1].isLetter() && iso[2].isLetter())
        return iso;
    return QStringLiteral("USD");
}

std::optional<Result> evaluateCurrency(const QString &input, const CurrencyTable &rates,
                                       bool *outIsCurrencyQuery,
                                       const QString &homeCurrencyOverride)
{
    if (outIsCurrencyQuery)
        *outIsCurrencyQuery = false;

    const QString trimmed = input.trimmed();
    double amount = 0.0;
    QString fromCode;
    QString toCode;

    // 1. Explicit conversion: "100 usd to eur", "$50 in gbp", "50 £ -> usd"
    static const QRegularExpression explicitRe(
        QStringLiteral("^([£$€¥]?)\\s*([0-9]+(?:\\.[0-9]+)?)\\s*([a-zA-Z£$€¥]*)\\s+(?:to|in|->)\\s+([a-zA-Z£$€¥]+)$"),
        QRegularExpression::CaseInsensitiveOption);
    if (const auto m = explicitRe.match(trimmed); m.hasMatch()) {
        const QString sym = m.captured(1);
        amount = m.captured(2).toDouble();
        const QString fromRaw = !m.captured(3).isEmpty() ? m.captured(3) : sym;
        const QString toRaw = m.captured(4);
        if (fromRaw.isEmpty() || toRaw.isEmpty())
            return std::nullopt;
        fromCode = normaliseCurrency(fromRaw);
        toCode = normaliseCurrency(toRaw);
    } else {
        // 2. Bare currency shorthand: "$50", "£50", "€50", "¥5000", "50€", etc.
        static const QRegularExpression prefixSymRe(
            QStringLiteral("^([£$€¥])\\s*([0-9]+(?:\\.[0-9]+)?)$"));
        static const QRegularExpression suffixSymRe(
            QStringLiteral("^([0-9]+(?:\\.[0-9]+)?)\\s*([£$€¥])$"));
        QString sym;
        if (const auto m = prefixSymRe.match(trimmed); m.hasMatch()) {
            sym = m.captured(1);
            amount = m.captured(2).toDouble();
        } else if (const auto m = suffixSymRe.match(trimmed); m.hasMatch()) {
            amount = m.captured(1).toDouble();
            sym = m.captured(2);
        } else {
            return std::nullopt;
        }
        fromCode = normaliseCurrency(sym);
        QString targetHome = homeCurrencyOverride.isEmpty()
            ? homeCurrency()
            : homeCurrencyOverride.trimmed().toUpper();
        if (!rates.perUsd.contains(targetHome))
            targetHome = QStringLiteral("USD");
        if (fromCode == targetHome)
            toCode = (targetHome == QLatin1String("USD")) ? QStringLiteral("EUR") : QStringLiteral("USD");
        else
            toCode = targetHome;
    }

    if (!rates.perUsd.contains(fromCode) || !rates.perUsd.contains(toCode))
        return std::nullopt;

    if (outIsCurrencyQuery)
        *outIsCurrencyQuery = true;

    const double inUsd = amount / rates.perUsd.value(fromCode);
    const double converted = inUsd * rates.perUsd.value(toCode);
    const QString valueText = QString::number(converted, 'f', 2);
    const QString fullText = QStringLiteral("%1 %2").arg(valueText, toCode);

    Result r;
    r.id = QStringLiteral("currency:%1:%2").arg(fromCode, toCode);
    r.title = fullText;
    r.subtitle = QStringLiteral("%1 %2 → %3  ·  %4")
                     .arg(Calc::formatNumber(amount), fromCode, toCode,
                          rates.fromCache ? QStringLiteral("Cached %1").arg(rates.updatedDate)
                                          : QStringLiteral("Offline estimate"));
    r.category = QStringLiteral("Currency");
    r.icon = QStringLiteral("refresh-cw");
    r.actionKind = QStringLiteral("copy");
    r.actionPayload = valueText;
    r.secondaryPayload = fullText;
    r.enterLabel = QStringLiteral("Copy amount");
    r.shiftEnterLabel = QStringLiteral("Copy with code");
    r.score = 1940;
    return r;
}

std::optional<Result> evaluateTimeAndDate(const QString &input, const QDateTime &now)
{
    const QString trimmed = input.trimmed();
    const QString lower = trimmed.toLower();

    // "time in <city>" or "time <city>"
    static const QRegularExpression tzRe(
        QStringLiteral("^time\\s+(?:in\\s+)?(.+)$"), QRegularExpression::CaseInsensitiveOption);
    if (const auto m = tzRe.match(trimmed); m.hasMatch()) {
        const QString place = m.captured(1).trimmed().toLower();
        QByteArray iana = cityZones().value(place);
        if (iana.isEmpty()) {
            // Try matching against system IANA zones directly (e.g. "Europe/Berlin" or "tokyo").
            const QList<QByteArray> all = QTimeZone::availableTimeZoneIds();
            for (const QByteArray &id : all) {
                const QString s = QString::fromLatin1(id).toLower();
                if (s == place || s.endsWith('/' + place)
                    || s.endsWith('/' + QString(place).replace(' ', '_'))) {
                    iana = id;
                    break;
                }
            }
        }
        if (!iana.isEmpty()) {
            const QTimeZone tz(iana);
            if (tz.isValid()) {
                const QDateTime there = now.toTimeZone(tz);
                const QString clock = there.toString(QStringLiteral("HH:mm"));
                const QString detail = there.toString(QStringLiteral("ddd d MMM yyyy"))
                    + QStringLiteral(" · %1 (UTC%2)")
                          .arg(QString::fromLatin1(iana),
                               there.offsetFromUtc() >= 0
                                   ? QStringLiteral("+%1").arg(there.offsetFromUtc() / 3600.0, 0, 'g', 3)
                                   : QString::number(there.offsetFromUtc() / 3600.0, 'g', 3));
                Result r;
                r.id = QStringLiteral("tz:%1").arg(QString::fromLatin1(iana));
                r.title = clock;
                r.subtitle = detail;
                r.category = QStringLiteral("Time");
                r.icon = QStringLiteral("alarm-clock");
                r.actionKind = QStringLiteral("copy");
                r.actionPayload = clock;
                r.secondaryPayload = there.toString(Qt::ISODate);
                r.enterLabel = QStringLiteral("Copy time");
                r.shiftEnterLabel = QStringLiteral("Copy ISO");
                r.score = 1960;
                return r;
            }
        }
    }

    // "days until <date>" or "days since <date>"
    static const QRegularExpression daysRe(
        QStringLiteral("^days\\s+(until|to|since)\\s+(.+)$"), QRegularExpression::CaseInsensitiveOption);
    if (const auto m = daysRe.match(trimmed); m.hasMatch()) {
        const QString dir = m.captured(1).toLower();
        if (const auto target = parseFriendlyDate(m.captured(2), now.date())) {
            const qint64 diff = (dir == "since") ? target->daysTo(now.date()) : now.date().daysTo(*target);
            const QString absText = QStringLiteral("%1 %2").arg(std::abs(diff)).arg(std::abs(diff) == 1 ? QStringLiteral("day") : QStringLiteral("days"));
            QString headline = absText;
            if (diff == 0)
                headline = QStringLiteral("Today (0 days)");
            else if (dir != "since" && diff < 0)
                headline = QStringLiteral("%1 ago").arg(absText);
            else if (dir == "since" && diff < 0)
                headline = QStringLiteral("In %1").arg(absText);

            Result r;
            r.id = QStringLiteral("days:%1").arg(target->toString(Qt::ISODate));
            r.title = headline;
            r.subtitle = target->toString(QStringLiteral("dddd, d MMMM yyyy"));
            r.category = QStringLiteral("Date");
            r.icon = QStringLiteral("calendar");
            r.actionKind = QStringLiteral("copy");
            r.actionPayload = QString::number(diff);
            r.secondaryPayload = target->toString(Qt::ISODate);
            r.enterLabel = QStringLiteral("Copy days");
            r.shiftEnterLabel = QStringLiteral("Copy ISO date");
            r.score = 1950;
            return r;
        }
    }

    // "<date> - <date>"
    static const QRegularExpression diffRe(QStringLiteral("^(.+?)\\s+-\\s+(.+)$"));
    if (const auto m = diffRe.match(trimmed); m.hasMatch()) {
        const auto a = parseFriendlyDate(m.captured(1), now.date());
        const auto b = parseFriendlyDate(m.captured(2), now.date());
        if (a && b) {
            const qint64 days = b->daysTo(*a);
            Result r;
            r.id = QStringLiteral("datediff:%1:%2").arg(a->toString(Qt::ISODate), b->toString(Qt::ISODate));
            r.title = QStringLiteral("%1 %2").arg(days).arg(std::abs(days) == 1 ? QStringLiteral("day") : QStringLiteral("days"));
            r.subtitle = QStringLiteral("%1 to %2").arg(b->toString(Qt::ISODate), a->toString(Qt::ISODate));
            r.category = QStringLiteral("Date");
            r.icon = QStringLiteral("calendar");
            r.actionKind = QStringLiteral("copy");
            r.actionPayload = QString::number(days);
            r.enterLabel = QStringLiteral("Copy days");
            r.score = 1945;
            return r;
        }
    }

    // "unix" / "epoch" / "unix 1700000000"
    if (lower == "unix" || lower == "epoch" || lower == "timestamp") {
        const QString ts = QString::number(now.toSecsSinceEpoch());
        Result r;
        r.id = QStringLiteral("unix:now");
        r.title = ts;
        r.subtitle = QStringLiteral("Current Unix timestamp · %1").arg(now.toUTC().toString(Qt::ISODate));
        r.category = QStringLiteral("Time");
        r.icon = QStringLiteral("alarm-clock");
        r.actionKind = QStringLiteral("copy");
        r.actionPayload = ts;
        r.secondaryPayload = now.toUTC().toString(Qt::ISODate);
        r.enterLabel = QStringLiteral("Copy timestamp");
        r.shiftEnterLabel = QStringLiteral("Copy ISO");
        r.score = 1950;
        return r;
    }

    static const QRegularExpression unixRe(
        QStringLiteral("^(?:unix|epoch)\\s+(-?\\d{1,13})$"), QRegularExpression::CaseInsensitiveOption);
    if (const auto m = unixRe.match(trimmed); m.hasMatch()) {
        bool ok = false;
        qint64 raw = m.captured(1).toLongLong(&ok);
        if (ok) {
            // Treat 13-digit numbers as milliseconds.
            const QDateTime dt = (std::abs(raw) >= 100000000000LL)
                ? QDateTime::fromMSecsSinceEpoch(raw, QTimeZone::utc())
                : QDateTime::fromSecsSinceEpoch(raw, QTimeZone::utc());
            const QString iso = dt.toString(Qt::ISODate);
            Result r;
            r.id = QStringLiteral("unix:%1").arg(raw);
            r.title = iso;
            r.subtitle = QStringLiteral("Local: %1").arg(dt.toLocalTime().toString(QStringLiteral("ddd d MMM yyyy, HH:mm:ss")));
            r.category = QStringLiteral("Time");
            r.icon = QStringLiteral("alarm-clock");
            r.actionKind = QStringLiteral("copy");
            r.actionPayload = iso;
            r.enterLabel = QStringLiteral("Copy UTC ISO");
            r.score = 1950;
            return r;
        }
    }

    return std::nullopt;
}

} // namespace Convert
