// tenrin-radio: Tenrin's Radio. With no words it opens the window, or brings
// back the one that's open. With words it does what the window does, so
// everything done by mouse is also a command:
//
//   tenrin-radio play [NAME]     play a station (the last one, without a name)
//   tenrin-radio pause | toggle | stop | next | previous
//   tenrin-radio volume [up|down|0-100]
//   tenrin-radio status [--json]
//   tenrin-radio list [--json]
//   tenrin-radio add NAME ADDRESS
//   tenrin-radio remove NAME
#include "radio.h"
#include "stations.h"

#include <QCoreApplication>
#include <QGuiApplication>
#include <QHash>
#include <QJsonArray>
#include <QKeyEvent>
#include <QMouseEvent>
#include <QJsonDocument>
#include <QJsonObject>
#include <QLocalSocket>
#include <QProcess>
#include <QQmlApplicationEngine>
#include <QQuickWindow>
#include <QTimer>
#include <QtQml/QQmlExtensionPlugin>
#include <cstdio>

Q_IMPORT_QML_PLUGIN(Tenrin_UIPlugin)

namespace {
const char *usage =
    "Usage: tenrin-radio [COMMAND]\n"
    "Without a command, opens Radio.\n\n"
    "  play [NAME]          Play a station; without a name, the last one\n"
    "  pause                Pause\n"
    "  toggle               Pause, or play the last station again\n"
    "  stop                 Stop\n"
    "  next, previous       Play the next or previous station\n"
    "  volume [up|down|N]   Show the volume, or change it (0 to 100)\n"
    "  status               What's playing (--json for JSON)\n"
    "  list                 Your stations (--json for JSON)\n"
    "  add NAME ADDRESS     Add a station\n"
    "  remove NAME          Remove a station\n\n"
    "Your stations are in ~/.config/tenrin/radio/stations, one a line:\n"
    "the name, then \" = \", then the stream's address.\n";

void out(const QString &text) { std::fputs(qPrintable(text + '\n'), stdout); }
void err(const QString &text) { std::fputs(qPrintable(text + '\n'), stderr); }

// Brings the open window into sight, with the keyboard, from any workspace.
// The standard request comes first, but Qt can only sign it with a key press
// or the pointer having been in this window, and Hyprland ignores it unsigned:
// a Radio started by a command and never touched would stay hidden. So
// Hyprland is asked directly too. On another desktop only the first applies.
void bringForward(QWindow *window)
{
    window->show();
    window->raise();
    window->requestActivate();
    if (qEnvironmentVariableIsEmpty("HYPRLAND_INSTANCE_SIGNATURE"))
        return;
    QProcess hyprctl;
    hyprctl.setProgram(QStringLiteral("hyprctl"));
    hyprctl.setArguments({QStringLiteral("dispatch"),
                          QStringLiteral("hl.dsp.focus({ window = \"pid:%1\" })").arg(QCoreApplication::applicationPid())});
    hyprctl.setStandardOutputFile(QProcess::nullDevice());
    hyprctl.setStandardErrorFile(QProcess::nullDevice());
    hyprctl.startDetached();
}

// Sends one command to the Radio that's open. Empty if none is.
QString send(const QStringList &words)
{
    QLocalSocket socket;
    socket.connectToServer(radioSocketPath());
    if (!socket.waitForConnected(500))
        return {};
    socket.write(words.join('\t').toUtf8() + '\n');
    socket.flush();
    while (!socket.canReadLine() && socket.waitForReadyRead(3000)) {}
    return QString::fromUtf8(socket.readLine()).trimmed();
}

int answer(const QString &reply)
{
    const QString kind = reply.section('\t', 0, 0), words = reply.section('\t', 1);
    if (kind == QLatin1String("error")) {
        err(words);
        return 1;
    }
    if (!words.isEmpty())
        out(words);
    return 0;
}

QString describe(const QJsonObject &s)
{
    const QString situation = s.value("situation").toString(), station = s.value("station").toString();
    QString line = situation == QLatin1String("playing")      ? QStringLiteral("Playing %1").arg(station)
                   : situation == QLatin1String("connecting") ? QStringLiteral("Connecting to %1").arg(station)
                   : situation == QLatin1String("paused")     ? QStringLiteral("Paused: %1").arg(station)
                   : situation == QLatin1String("failed")
                       ? QStringLiteral("Couldn't play %1. %2").arg(station, s.value("failure").toString().chopped(s.value("failure").toString().endsWith('.') ? 1 : 0))
                       : QStringLiteral("Stopped");
    if (!s.value("now_playing").toString().isEmpty())
        line += QStringLiteral(" (%1)").arg(s.value("now_playing").toString());
    return line + QStringLiteral(". Volume %1 %.").arg(s.value("volume").toInt());
}

int commandLine(QStringList args)
{
    const bool json = args.removeAll(QStringLiteral("--json")) > 0;
    const QString verb = args.value(0);

    if (verb == QLatin1String("help") || verb == QLatin1String("--help") || verb == QLatin1String("-h")) {
        std::fputs(usage, stdout);
        return 0;
    }
    if (verb == QLatin1String("list")) {
        const QList<Station> stations = Stations::read();
        if (json) {
            QJsonArray list;
            for (const Station &s : stations)
                list.append(QJsonObject{{"name", s.name}, {"url", s.url}});
            out(QString::fromUtf8(QJsonDocument(list).toJson(QJsonDocument::Indented)).trimmed());
        } else if (stations.isEmpty()) {
            out(QStringLiteral("No stations yet. Add one with: tenrin radio add NAME ADDRESS"));
        } else {
            for (const Station &s : stations)
                out(s.name);
        }
        return 0;
    }
    if (verb == QLatin1String("add")) {
        if (args.size() < 3) {
            err(QStringLiteral("Add a station with: tenrin radio add NAME ADDRESS"));
            return 2;
        }
        const QString name = args.mid(1, args.size() - 2).join(' '), url = args.last();
        if (QString failed = Stations::add(name, url); !failed.isEmpty()) {
            err(failed);
            return 1;
        }
        out(QStringLiteral("Added %1.").arg(name.simplified()));
        return 0;
    }
    if (verb == QLatin1String("remove")) {
        if (args.size() < 2) {
            err(QStringLiteral("Remove a station with: tenrin radio remove NAME"));
            return 2;
        }
        if (QString failed = Stations::remove(args.mid(1).join(' ')); !failed.isEmpty()) {
            err(failed);
            return 1;
        }
        out(QStringLiteral("Removed %1.").arg(args.mid(1).join(' ').simplified()));
        return 0;
    }

    static const QStringList known{"play", "pause", "toggle", "stop", "next", "previous", "volume", "status"};
    if (!known.contains(verb)) {
        err(QStringLiteral("Radio doesn't know “%1”.\n").arg(verb));
        std::fputs(usage, stderr);
        return 2;
    }

    const QString reply = send(args);
    if (reply.isEmpty()) { // Radio isn't open
        if (verb == QLatin1String("status")) {
            out(json ? QStringLiteral(R"({"open":false})") : QStringLiteral("Radio isn't open."));
            return 0;
        }
        if (verb == QLatin1String("play") || verb == QLatin1String("toggle") || verb == QLatin1String("next")
            || verb == QLatin1String("previous")) {
            // Open Radio and have it do this as it starts.
            if (!QProcess::startDetached(QCoreApplication::applicationFilePath(), QStringList{QStringLiteral("--open-and")} + args)) {
                err(QStringLiteral("Radio didn't open."));
                return 1;
            }
            return 0;
        }
        out(QStringLiteral("Radio isn't open."));
        return 0;
    }
    if (verb == QLatin1String("status") && reply.startsWith(QLatin1String("ok\t"))) {
        const QJsonObject s = QJsonDocument::fromJson(reply.section('\t', 1).toUtf8()).object();
        out(json ? QString::fromUtf8(QJsonDocument(s).toJson(QJsonDocument::Indented)).trimmed() : describe(s));
        return 0;
    }
    return answer(reply);
}

// Tells Radio when the window can't be seen (another workspace, the screen
// off), so it isn't measuring for a picture nobody gets.
class Watcher : public QObject
{
public:
    Watcher(Radio *radio, QQuickWindow *window) : QObject(window), m_radio(radio), m_window(window) { window->installEventFilter(this); }
    bool eventFilter(QObject *, QEvent *event) override
    {
        if (event->type() == QEvent::Expose)
            m_radio->setSeen(m_window->isExposed());
        return false;
    }

private:
    Radio *m_radio;
    QQuickWindow *m_window;
};
} // namespace

int main(int argc, char *argv[])
{
    QStringList args;
    for (int i = 1; i < argc; ++i)
        args.append(QString::fromLocal8Bit(argv[i]));

    QStringList onOpen; // a command to run once the window is up
    if (args.value(0) == QLatin1String("--open-and"))
        onOpen = args.mid(1);
    else if (!args.isEmpty()) {
        QCoreApplication app(argc, argv);
        return commandLine(args);
    }

    QGuiApplication app(argc, argv);
    app.setApplicationName(QStringLiteral("tenrin-radio"));
    app.setApplicationDisplayName(QStringLiteral("Radio"));
    app.setDesktopFileName(QStringLiteral("tenrin-radio")); // the window's app id

    // One Radio at a time: a second start brings the first one back.
    if (!send({QStringLiteral("show")}).isEmpty()) {
        if (!onOpen.isEmpty())
            return answer(send(onOpen));
        return 0;
    }

    Radio radio(nullptr);
    if (!radio.listen())
        qWarning("Radio: commands from the command line won't reach this window");

    QQmlApplicationEngine engine;
    QObject::connect(&engine, &QQmlApplicationEngine::objectCreationFailed, &app, [] { QCoreApplication::exit(1); },
                     Qt::QueuedConnection);
    engine.loadFromModule("Tenrin.Radio", "Main");
    if (engine.rootObjects().isEmpty())
        return 1;
    auto *window = qobject_cast<QQuickWindow *>(engine.rootObjects().first());
    new Watcher(&radio, window);
    QObject::connect(&radio, &Radio::showRequested, window, [window] { bringForward(window); });

    if (!onOpen.isEmpty())
        QTimer::singleShot(0, &radio, [&radio, onOpen] { radio.command(onOpen); });

    // For checking the design: TENRIN_RADIO_PICTURE_KEYS presses keys first,
    // a third of a second apart, comma-separated: "ctrl+n", "delete",
    // "enter", "space", "esc", "tab", "down", "up", "type:words" to type
    // words, or "click:x:y" to click there.
    if (const QString keys = qEnvironmentVariable("TENRIN_RADIO_PICTURE_KEYS"); !keys.isEmpty()) {
        int delay = 800;
        for (const QString &key : keys.split(',')) {
            QTimer::singleShot(delay += 330, window, [window, key] {
                auto press = [window](int code, Qt::KeyboardModifiers mods = Qt::NoModifier, const QString &text = {}) {
                    QKeyEvent down(QEvent::KeyPress, code, mods, text), up(QEvent::KeyRelease, code, mods, text);
                    QCoreApplication::sendEvent(window, &down);
                    QCoreApplication::sendEvent(window, &up);
                };
                static const QHash<QString, int> named{{"delete", Qt::Key_Delete}, {"enter", Qt::Key_Return},
                    {"esc", Qt::Key_Escape}, {"tab", Qt::Key_Tab}, {"down", Qt::Key_Down}, {"up", Qt::Key_Up},
                    {"space", Qt::Key_Space}};
                if (key.startsWith(QLatin1String("type:"))) {
                    for (const QChar c : key.mid(5))
                        press(0, Qt::NoModifier, QString(c));
                } else if (key.startsWith(QLatin1String("click:"))) {
                    const QPointF at(key.section(':', 1, 1).toDouble(), key.section(':', 2, 2).toDouble());
                    for (const auto type : {QEvent::MouseButtonPress, QEvent::MouseButtonRelease}) {
                        QMouseEvent event(type, at, window->mapToGlobal(at), Qt::LeftButton,
                                          type == QEvent::MouseButtonPress ? Qt::LeftButton : Qt::NoButton, Qt::NoModifier);
                        QCoreApplication::sendEvent(window, &event);
                    }
                } else if (key.startsWith(QLatin1String("ctrl+"))) {
                    press(Qt::Key_A + (key.at(5).toLower().unicode() - 'a'), Qt::ControlModifier);
                } else if (named.contains(key)) {
                    press(named.value(key));
                }
            });
        }
    }

    // For checking the design: TENRIN_RADIO_PICTURE=file.png saves a picture
    // of the window after TENRIN_RADIO_PICTURE_AFTER milliseconds, then quits.
    if (const QString picture = qEnvironmentVariable("TENRIN_RADIO_PICTURE"); !picture.isEmpty()) {
        const int after = qEnvironmentVariableIntValue("TENRIN_RADIO_PICTURE_AFTER");
        QTimer::singleShot(after > 0 ? after : 1500, window, [window, picture] {
            window->grabWindow().save(picture);
            QCoreApplication::quit();
        });
    }
    return app.exec();
}
