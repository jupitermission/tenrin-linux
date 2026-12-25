#include "writer.h"

#include <QDir>
#include <QGuiApplication>
#include <QQmlApplicationEngine>
#include <QQuickStyle>
#include <QtQml/QQmlExtensionPlugin>
#include <cstdio>
#include <cstring>

Q_IMPORT_QML_PLUGIN(Tenrin_UIPlugin)

int main(int argc, char *argv[])
{
    if (argc == 2 && (!std::strcmp(argv[1], "--help") || !std::strcmp(argv[1], "-h"))) {
        std::puts("Usage: tenrin-write [FILE]\nOpen a Markdown document, or start with an empty page.");
        return 0;
    }
    if (argc == 2 && !std::strcmp(argv[1], "--version")) {
        std::puts("tenrin-write 0.1.0");
        return 0;
    }
    if (argc > 2) {
        std::fputs("Usage: tenrin-write [FILE]\n", stderr);
        return 2;
    }

    QGuiApplication app(argc, argv);
    app.setApplicationName(QStringLiteral("tenrin-write"));
    app.setApplicationDisplayName(QStringLiteral("Write"));
    app.setDesktopFileName(QStringLiteral("tenrin-write"));
    QQuickStyle::setStyle(QStringLiteral("Basic"));
    Writer writer(argc == 2 ? QDir::current().absoluteFilePath(QString::fromLocal8Bit(argv[1])) : QString());
    QQmlApplicationEngine engine;
    engine.setInitialProperties({{QStringLiteral("writer"), QVariant::fromValue(&writer)}});
    engine.loadFromModule(QStringLiteral("Tenrin.Write"), QStringLiteral("Main"));
    return engine.rootObjects().isEmpty() ? 1 : app.exec();
}
