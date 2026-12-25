// tenrin-commandbar: dedicated draggable floating square command bar for
// Tenrin Linux, replacing the traditional desktop menu.
//
//   tenrin-commandbar [--daemon]         start background daemon (or show now)
//   tenrin-commandbar toggle             toggle the floating bar open/closed
//   tenrin-commandbar show [QUERY]       open the bar (optionally pre-filled)
//   tenrin-commandbar hide               hide the bar
//   tenrin-commandbar query [--json] Q   evaluate a query headlessly
#include "engine.h"

#include <QCoreApplication>
#include <QGuiApplication>
#include <QJsonArray>
#include <QJsonDocument>
#include <QLocalSocket>
#include <QProcess>
#include <QQmlApplicationEngine>
#include <QQuickWindow>
#include <QTimer>
#include <QtQml/QQmlExtensionPlugin>
#include <cstdio>

Q_IMPORT_QML_PLUGIN(Tenrin_UIPlugin)

namespace {

const char *kUsage =
    "Usage: tenrin-commandbar [COMMAND]\n"
    "Without a command, opens the Command Bar.\n\n"
    "  toggle                 Toggle the Command Bar open or closed\n"
    "  show [QUERY]           Show the Command Bar, optionally pre-filled\n"
    "  hide                   Hide the Command Bar\n"
    "  --daemon               Start silently in the background for instant toggle\n"
    "  query [--json] TEXT    Evaluate a query headlessly and print matches\n"
    "  --help, -h             Show this help\n";

bool sendToDaemon(const QStringList &words)
{
    QLocalSocket sock;
    sock.connectToServer(commandBarSocketPath());
    if (!sock.waitForConnected(400))
        return false;
    sock.write(words.join('\t').toUtf8() + '\n');
    sock.flush();
    sock.waitForReadyRead(1000);
    return true;
}

void focusWindow(QWindow *window)
{
    if (!window->isVisible())
        window->resize(640, 550);
    window->show();
    window->raise();
    window->requestActivate();
    if (qEnvironmentVariableIsEmpty("HYPRLAND_INSTANCE_SIGNATURE"))
        return;
    QProcess::startDetached(
        QStringLiteral("hyprctl"),
        {QStringLiteral("dispatch"),
         QStringLiteral("hl.dsp.focus({ window = \"pid:%1\" })").arg(QCoreApplication::applicationPid())});
}

int runHeadlessQuery(QStringList args)
{
    const bool json = args.removeAll(QStringLiteral("--json")) > 0;
    const QString text = args.join(' ');
    CommandBar bar(nullptr);
    const QList<Result> results = bar.evaluateSync(text);
    if (json) {
        QJsonArray arr;
        for (const Result &r : results)
            arr.append(r.toJsonObject());
        std::fputs(QJsonDocument(arr).toJson(QJsonDocument::Indented).constData(), stdout);
    } else {
        for (const Result &r : results) {
            const QString line = QStringLiteral("[%1] %2 — %3\n").arg(r.category, r.title, r.subtitle);
            std::fputs(line.toUtf8().constData(), stdout);
        }
    }
    return 0;
}

} // namespace

int main(int argc, char *argv[])
{
    QStringList args;
    for (int i = 1; i < argc; ++i)
        args.append(QString::fromLocal8Bit(argv[i]));

    const QString first = args.value(0);
    if (first == QLatin1String("-h") || first == QLatin1String("--help") || first == QLatin1String("help")) {
        std::fputs(kUsage, stdout);
        return 0;
    }

    if (first == QLatin1String("query")) {
        QCoreApplication app(argc, argv);
        return runHeadlessQuery(args.mid(1));
    }

    if (first == QLatin1String("hide")) {
        QCoreApplication app(argc, argv);
        sendToDaemon({QStringLiteral("hide")});
        return 0;
    }

    const bool daemonOnly = (first == QLatin1String("--daemon"));
    const bool isToggle = (first == QLatin1String("toggle"));
    const bool isShow = (first == QLatin1String("show"));
    QString initialQuery = isShow ? args.mid(1).join(' ') : qEnvironmentVariable("TENRIN_COMMANDBAR_QUERY");

    // If a daemon is already running, forward the request and exit immediately.
    if (isToggle) {
        QCoreApplication probe(argc, argv);
        if (sendToDaemon({QStringLiteral("toggle")}))
            return 0;
    } else if (isShow || (!daemonOnly && args.isEmpty())) {
        QCoreApplication probe(argc, argv);
        QStringList msg = {QStringLiteral("show")};
        if (!initialQuery.isEmpty())
            msg.append(initialQuery);
        if (sendToDaemon(msg))
            return 0;
    } else if (daemonOnly) {
        QCoreApplication probe(argc, argv);
        if (sendToDaemon({QStringLiteral("hide")}))
            return 0;
    }

    QGuiApplication app(argc, argv);
    app.setApplicationName(QStringLiteral("tenrin-commandbar"));
    app.setApplicationDisplayName(QStringLiteral("Command Bar"));
    app.setDesktopFileName(QStringLiteral("tenrin-commandbar"));
    app.setQuitOnLastWindowClosed(false);

    CommandBar bar(nullptr);
    if (!bar.listen())
        qWarning("tenrin-commandbar: could not listen on IPC socket");

    QQmlApplicationEngine engine;
    QObject::connect(
        &engine, &QQmlApplicationEngine::objectCreationFailed, &app,
        [] { QCoreApplication::exit(1); }, Qt::QueuedConnection);
    engine.loadFromModule("Tenrin.CommandBar", "Main");
    if (engine.rootObjects().isEmpty())
        return 1;

    auto *window = qobject_cast<QQuickWindow *>(engine.rootObjects().first());
    Q_ASSERT(window != nullptr);

    auto showBar = [window, &bar](const QString &q) {
        bar.prepareForShow(q);
        focusWindow(window);
        QMetaObject::invokeMethod(window, "focusSearch");
    };
    auto hideBar = [window] {
        window->hide();
    };

    QObject::connect(&bar, &CommandBar::showRequested, window, showBar);
    QObject::connect(&bar, &CommandBar::hideRequested, window, hideBar);
    QObject::connect(&bar, &CommandBar::toggleRequested, window, [window, showBar, hideBar] {
        if (window->isVisible())
            hideBar();
        else
            showBar(QString());
    });

    if (!daemonOnly) {
        showBar(initialQuery);
    }

    // For automated VM screenshots: TENRIN_COMMANDBAR_PICTURE=file.png
    if (const QString picture = qEnvironmentVariable("TENRIN_COMMANDBAR_PICTURE"); !picture.isEmpty()) {
        const int after = qEnvironmentVariableIntValue("TENRIN_COMMANDBAR_PICTURE_AFTER");
        QTimer::singleShot(after > 0 ? after : 1000, window, [window, picture] {
            window->grabWindow().save(picture);
            QCoreApplication::quit();
        });
    }

    return app.exec();
}
