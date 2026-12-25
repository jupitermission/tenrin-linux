// tenrin-radio-check: Radio's own checks, run by the package's check() and by
// hand. No window, no sound card and no network: the stations file's format,
// the equaliser measuring a known tone, failures in plain words, and Radio
// following its stations file (the VM test, 2026-12-15). Counts failures and
// exits 1 if there were any.
#include "radio.h"
#include "reason.h"
#include "spectrum.h"
#include "stations.h"

#include <QAudioBuffer>
#include <QAudioFormat>
#include <QCoreApplication>
#include <QDir>
#include <QElapsedTimer>
#include <QFile>
#include <QNetworkReply>
#include <functional>
#include <QTemporaryDir>
#include <cmath>
#include <cstdio>
#include <numbers>
#include <vector>

static int failures = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        ++failures;
}

// Lets Radio's file watch and timers run until `done`, for up to 3 seconds.
static bool waitFor(const std::function<bool()> &done)
{
    QElapsedTimer clock;
    clock.start();
    while (!done() && clock.elapsed() < 3000)
        QCoreApplication::processEvents(QEventLoop::WaitForMoreEvents, 50);
    return done();
}

// A new home for a Radio of its own: config, state and runtime folders,
// nothing in them.
static void newHome(const QTemporaryDir &home)
{
    qputenv("XDG_CONFIG_HOME", (home.path() + "/config").toUtf8());
    qputenv("XDG_STATE_HOME", (home.path() + "/state").toUtf8());
    qputenv("XDG_RUNTIME_DIR", home.path().toUtf8());
    QDir().mkpath(home.path() + "/config");
}

static void writeFile(const QString &path, const QByteArray &text)
{
    QDir().mkpath(path.left(path.lastIndexOf('/')));
    QFile file(path);
    if (file.open(QIODevice::WriteOnly))
        file.write(text);
}

int main(int argc, char *argv[])
{
    QCoreApplication app(argc, argv);
    QTemporaryDir home;
    qputenv("XDG_CONFIG_HOME", home.path().toUtf8());

    // Reading: comments and blank lines skipped, "=" allowed in addresses.
    const auto parsed = Stations::parse(QStringLiteral(
        "# mine\n\nBBC Radio 3 = https://example.org/r3.m3u8\n"
        "RTÉ lyric fm=https://example.org/lyric?tdsdk=rte\nnot a station\nNo address = example.org\n"));
    expect(parsed.size() == 2, "reads two stations, skipping comments and broken lines");
    expect(parsed.value(1).name == QStringLiteral("RTÉ lyric fm"), "keeps accented names");
    expect(parsed.value(1).url == QStringLiteral("https://example.org/lyric?tdsdk=rte"), "keeps = inside an address");

    // Writing: add, refuse a twin or a non-address, remove.
    expect(Stations::read().isEmpty(), "no file yet: no stations");
    expect(Stations::add(QStringLiteral("Classic FM"), QStringLiteral("https://example.org/cfm")).isEmpty(), "adds a station");
    expect(QFile::exists(Stations::path()), "makes the stations file");
    expect(!Stations::add(QStringLiteral("classic fm"), QStringLiteral("https://example.org/x")).isEmpty(), "refuses a second station of the same name");
    expect(!Stations::add(QStringLiteral("Nowhere"), QStringLiteral("not-an-address")).isEmpty(), "refuses something that isn't an address");
    expect(Stations::add(QStringLiteral("talkSPORT"), QStringLiteral("https://example.org/ts")).isEmpty(), "adds a second station");
    expect(Stations::read().size() == 2 && Stations::read().value(1).name == QStringLiteral("talkSPORT"), "keeps them in order");
    expect(Stations::remove(QStringLiteral("CLASSIC FM")).isEmpty(), "removes a station, whatever its case");
    expect(Stations::read().size() == 1, "one station left");
    {
        QFile file(Stations::path());
        expect(file.open(QIODevice::ReadOnly) && file.readAll().startsWith("# Your radio stations"),
               "keeps the file's explanation");
    }
    expect(!Stations::remove(QStringLiteral("Classic FM")).isEmpty(), "says when there's no such station");

    // The equaliser: a 900 Hz tone, in the middle of a band, lights that band most.
    QAudioFormat format;
    format.setSampleRate(48000);
    format.setChannelCount(1);
    format.setSampleFormat(QAudioFormat::Float);
    std::vector<float> tone(4096);
    for (size_t i = 0; i < tone.size(); ++i)
        tone[i] = 0.5f * std::sin(2.0f * std::numbers::pi_v<float> * 900.0f * float(i) / 48000.0f);
    Spectrum spectrum;
    QList<qreal> levels;
    for (int frame = 0; frame < 10; ++frame) {
        spectrum.add(QAudioBuffer(QByteArray(reinterpret_cast<const char *>(tone.data()), int(tone.size() * sizeof(float))), format));
        levels = spectrum.step();
    }
    int loudest = 0;
    for (int b = 1; b < levels.size(); ++b)
        if (levels[b] > levels[loudest])
            loudest = b;
    // Bands are spaced evenly by pitch from 40 Hz to 16 kHz: 900 Hz is in band
    // floor(64 * log(900 / 40) / log(16000 / 40)) = 33, which runs from about
    // 880 Hz to 965 Hz.
    expect(loudest == 33, "a 900 Hz tone is loudest in its own band");
    expect(levels[loudest] > 0.5 && levels[0] < 0.2, "and the bass stays low");
    expect(spectrum.peaks()[loudest] >= levels[loudest], "a peak is never below its bar");
    for (int frame = 0; frame < 8; ++frame)
        levels = spectrum.step();
    expect(spectrum.peaks()[loudest] > levels[loudest] + 0.2, "the peak hangs while the bar falls");
    for (int frame = 0; frame < 60; ++frame)
        levels = spectrum.step();
    expect(spectrum.peaks()[loudest] == 0.0, "then falls too");
    expect(levels[loudest] == 0.0, "the bars fall to nothing once the sound stops");

    // Failures in plain words, from what the station's server answered.
    expect(plainReason(404, QNetworkReply::ContentNotFoundError).contains(QStringLiteral("wasn't found")),
           "a page that isn't there: the address wasn't found");
    expect(plainReason(403, QNetworkReply::ContentAccessDenied).contains(QStringLiteral("refused")), "refused: said so");
    expect(plainReason(503, QNetworkReply::ServiceUnavailableError).contains(QStringLiteral("503")), "a server's problem: with its number");
    expect(plainReason(200, QNetworkReply::OperationCanceledError).isEmpty(), "an answer that's fine: no reason from the server");
    expect(plainReason(0, QNetworkReply::HostNotFoundError).contains(QStringLiteral("Couldn't find the station's server")),
           "no such server: said so");
    expect(plainReason(0, QNetworkReply::ConnectionRefusedError).contains(QStringLiteral("Couldn't reach")),
           "no answer at all: couldn't reach it");

    // A first station, added from the terminal while Radio is open, in a home
    // with no ~/.config/tenrin yet: the window shows it at once.
    {
        QTemporaryDir fresh;
        newHome(fresh);
        Radio radio(nullptr);
        expect(radio.stations().isEmpty(), "a new home: no stations");
        Stations::add(QStringLiteral("Classic FM"), QStringLiteral("https://example.org/cfm"));
        expect(waitFor([&] { return radio.stations().size() == 1; }), "a first station, its folders new, appears while open");
        Stations::add(QStringLiteral("talkSPORT"), QStringLiteral("https://example.org/ts"));
        expect(waitFor([&] { return radio.stations().size() == 2; }), "and the next one too");
    }

    // The station last played is found by its very name only.
    {
        QTemporaryDir fresh;
        newHome(fresh);
        writeFile(Stations::path(), "RTE Radio 1 Extra = https://example.org/extra\n");
        writeFile(fresh.path() + "/state/tenrin/radio", "station=RTE Radio 1\nvolume=40\n");
        Radio radio(nullptr);
        expect(radio.currentName().isEmpty(), "\"RTE Radio 1\" doesn't become \"RTE Radio 1 Extra\"");
        expect(radio.volume() == 40, "the volume is kept");
        expect(radio.command({QStringLiteral("volume")}) == QStringLiteral("ok\tVolume 40 %."), "the command line answers");
        radio.toggleMute();
        expect(radio.muted() && radio.volume() == 40, "muted, with the volume remembered");
        radio.changeVolume(5);
        expect(!radio.muted() && radio.volume() == 45, "changing the volume turns the sound back on");
    }

    // Removing the current station stops it and names nothing.
    {
        QTemporaryDir fresh;
        newHome(fresh);
        writeFile(Stations::path(), "RTE Radio 1 = https://example.org/r1\nClassic FM = https://example.org/cfm\n");
        writeFile(fresh.path() + "/state/tenrin/radio", "station=RTE Radio 1\n");
        Radio radio(nullptr);
        expect(radio.currentName() == QStringLiteral("RTE Radio 1"), "the last station is remembered");
        Stations::remove(QStringLiteral("RTE Radio 1"));
        expect(waitFor([&] { return radio.currentName().isEmpty(); }), "removed: no longer named as playing");
        expect(radio.situation() == QStringLiteral("stopped") && radio.current() == -1, "and stopped");
        Stations::add(QStringLiteral("RTE Radio 1 Extra"), QStringLiteral("https://example.org/extra"));
        expect(waitFor([&] { return radio.stations().size() == 2; }) && radio.currentName().isEmpty(),
               "a station whose name starts the same doesn't take its place");
    }

    std::printf(failures ? "%d failed\n" : "All passed\n", failures);
    return failures ? 1 : 0;
}
