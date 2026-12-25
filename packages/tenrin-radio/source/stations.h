// The person's own stations: a plain-text file, one station a line, the name,
// then " = ", then the stream's address. People and agents can read and
// change it; Radio only ever adds or removes whole lines in it.
//
//   # Your radio stations
//   BBC Radio 3 = https://example.org/radio3.m3u8
#pragma once

#include <QList>
#include <QString>

struct Station {
    QString name;
    QString url;
};

namespace Stations {
QString path();                    // $XDG_CONFIG_HOME/tenrin/radio/stations
QList<Station> read();
QList<Station> parse(const QString &text);
// Both return an empty string on success, otherwise what went wrong.
QString add(const QString &name, const QString &url);
QString remove(const QString &name);
} // namespace Stations
