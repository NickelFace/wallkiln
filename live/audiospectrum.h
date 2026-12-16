// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <QObject>
#include <QPointer>
#include <QProcess>
#include <QQmlEngine>
#include <QTimer>
#include <QVariantList>

// The spectrum of the sound that is playing, for web wallpapers that ask for
// it: `wallkiln spectrum` measures it in its own process and writes it to a
// shared file, read here 30 times a second.
class AudioSpectrum : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    // The wallkiln program to start; empty runs nothing.
    Q_PROPERTY(QString program READ program WRITE setProgram NOTIFY programChanged)
    // A paused spectrum keeps its last values and its process sleeps.
    Q_PROPERTY(bool paused READ paused WRITE setPaused NOTIFY pausedChanged)
    // 64 bands of the left channel, then 64 of the right, each 0..1.
    Q_PROPERTY(QVariantList levels READ levels NOTIFY levelsChanged)

public:
    explicit AudioSpectrum(QObject *parent = nullptr);
    ~AudioSpectrum() override;

    QString program() const { return m_program; }
    void setProgram(const QString &program);
    bool paused() const { return m_paused; }
    void setPaused(bool paused);
    QVariantList levels() const { return m_levels; }

Q_SIGNALS:
    void programChanged();
    void pausedChanged();
    void levelsChanged();

private:
    void restart();
    void stop();
    void poll();
    bool map();
    void control(quint32 value);

    QString m_program;
    bool m_paused = false;
    QVariantList m_levels;
    QPointer<QProcess> m_process;
    QString m_path;
    uchar *m_map = nullptr;
    int m_fd = -1;
    quint64 m_seq = 0;
    QTimer m_timer;
};
