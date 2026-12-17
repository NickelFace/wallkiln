// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <QObject>
#include <QPointer>
#include <QProcess>
#include <QQmlEngine>

// What the media player is playing, for web wallpapers that show it:
// `wallkiln media` watches the players in its own process and writes a line of
// JSON for every change.
class MediaNews : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    // The wallkiln program to start; empty runs nothing.
    Q_PROPERTY(QString program READ program WRITE setProgram NOTIFY programChanged)

public:
    using QObject::QObject;
    ~MediaNews() override;

    QString program() const { return m_program; }
    void setProgram(const QString &program);

Q_SIGNALS:
    void programChanged();
    // The event's name and what it says, both as JSON.
    void news(const QString &event, const QString &value);

private:
    void stop();
    void listen();

    QString m_program;
    QPointer<QProcess> m_process;
};
