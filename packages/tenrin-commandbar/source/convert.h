// Unit, currency, time-zone and date conversions for Tenrin Command Bar.
#pragma once

#include "result.h"

#include <QDate>
#include <QDateTime>
#include <QHash>
#include <QList>
#include <QLocale>
#include <QString>
#include <optional>

namespace Convert {

struct CurrencyTable {
    QHash<QString, double> perUsd; // currency code (uppercase) -> units per 1 USD
    QString updatedDate;           // "YYYY-MM-DD" or empty for built-in fallback
    bool fromCache = false;
};

// Built-in offline fallback rates (approximate; refreshed once daily when a
// currency query is made online).
CurrencyTable defaultRates();

// Loads cached rates from `cachePath`, falling back to defaultRates().
CurrencyTable loadRates(const QString &cachePath);

// True if the cached rates are missing or older than today (UTC).
bool ratesNeedRefresh(const CurrencyTable &table, const QDate &todayUtc = QDate::currentDate());

// Parses Frankfurter/open-er-api JSON (`{"rates": {...}}`) and saves to cachePath.
std::optional<CurrencyTable> parseAndSaveRates(const QByteArray &json, const QString &cachePath,
                                               const QDate &todayUtc = QDate::currentDate());

// Evaluates unit conversion (e.g. "5 km to mi", "72 f to c", "2 gb to mb").
std::optional<Result> evaluateUnits(const QString &input);

// Returns the 3-letter ISO currency code for `locale` (falls back to "USD").
QString homeCurrency(const QLocale &locale = QLocale::system());

// Evaluates currency conversion (e.g. "100 usd to eur", "50 gbp in jpy")
// and bare shorthand ("$50", "£50", "€50", "¥5000" -> home currency).
std::optional<Result> evaluateCurrency(const QString &input, const CurrencyTable &rates,
                                       bool *outIsCurrencyQuery = nullptr,
                                       const QString &homeCurrencyOverride = {});

// Evaluates time-zone queries (e.g. "time in tokyo", "time in new york")
// and date/timestamp queries (e.g. "days until dec 25", "unix 1700000000", "epoch").
std::optional<Result> evaluateTimeAndDate(const QString &input,
                                          const QDateTime &now = QDateTime::currentDateTime());

} // namespace Convert
