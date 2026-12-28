// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//
// wallkiln-play: a wallpaper as a game, in a window over the desktop, where it
// gets the mouse and the keyboard itself. `wallkiln play` starts it with the
// plugin's Play.qml and says what to play in WALLKILN_PLAY_* variables.
#include <QDir>
#include <QGuiApplication>
#include <QQmlApplicationEngine>
#include <QQmlContext>
#include <QUrl>
#include <QVariantMap>
#ifdef WALLKILN_WEBENGINE
#include <QtWebEngineQuick/qtwebenginequickglobal.h>
#endif

int main(int argc, char **argv)
{
#ifdef WALLKILN_WEBENGINE
    QtWebEngineQuick::initialize();
#endif
    QGuiApplication app(argc, argv);
    app.setApplicationName(QStringLiteral("wallkiln-play"));
    app.setDesktopFileName(QStringLiteral("wallkiln"));
    if (argc < 2)
        return 2;

    QVariantMap play;
    for (const char *key : {"KIND", "SOURCE", "PROGRAM", "PROPERTIES", "RULES", "TITLE", "WORDS", "OPEN", "DATA"})
        play.insert(QString::fromLatin1(key).toLower(), qEnvironmentVariable((QByteArray("WALLKILN_PLAY_") + key).constData()));
    play.insert(QStringLiteral("x"), qEnvironmentVariableIntValue("WALLKILN_PLAY_X"));
    play.insert(QStringLiteral("y"), qEnvironmentVariableIntValue("WALLKILN_PLAY_Y"));

    QQmlApplicationEngine engine;
    // The binary lies in qml/org/wallkiln/live, beside the module it uses.
    engine.addImportPath(QDir(QCoreApplication::applicationDirPath() + QStringLiteral("/../../..")).absolutePath());
    engine.rootContext()->setContextProperty(QStringLiteral("play"), play);
    QObject::connect(&engine, &QQmlApplicationEngine::objectCreationFailed, &app, [] { QCoreApplication::exit(1); }, Qt::QueuedConnection);
    engine.load(QUrl::fromLocalFile(QString::fromLocal8Bit(argv[1])));
    return app.exec();
}
