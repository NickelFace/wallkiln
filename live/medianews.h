// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <QImage>
#include <QObject>
#include <QPointer>
#include <QProcess>
#include <QQmlEngine>

// What the media player is playing, for web wallpapers that show it:
// `wallkiln media` watches the players in its own process and writes a line of
// JSON for every change. `wallkiln system` tells the load of the computer the
// same way.
class MediaNews : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    // The wallkiln program to start; empty runs nothing.
    Q_PROPERTY(QString program READ program WRITE setProgram NOTIFY programChanged)
    // What to ask of it; set it before the program.
    Q_PROPERTY(QString command MEMBER m_command NOTIFY commandChanged)

public:
    using QObject::QObject;
    ~MediaNews() override;

    QString program() const { return m_program; }
    void setProgram(const QString &program);

    // A line for the program to read, for those that listen (`wallkiln led`).
    Q_INVOKABLE void say(const QString &line);
    // A picture for `wallkiln led`, made small and said as `width height hex`.
    Q_INVOKABLE void picture(const QImage &image);

Q_SIGNALS:
    void programChanged();
    void commandChanged();
    // The event's name and what it says, both as JSON.
    void news(const QString &event, const QString &value);

private:
    void stop();
    void listen();

    QString m_program;
    QString m_command = QStringLiteral("media");
    QPointer<QProcess> m_process;
};
