// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <QImage>
#include <QPointer>
#include <QProcess>
#include <QQuickItem>
#include <QTimer>

// Shows a scene that `wallkiln live` draws in its own process: it starts that
// process, reads finished frames from the shared file and pauses or stops it.
// A crash of the renderer leaves Plasma alone.
class LiveScene : public QQuickItem
{
    Q_OBJECT
    QML_ELEMENT
    // Scene folder; empty shows nothing.
    Q_PROPERTY(QString folder READ folder WRITE setFolder NOTIFY folderChanged)
    // The wallkiln program to start.
    Q_PROPERTY(QString program READ program WRITE setProgram NOTIFY programChanged)
    // A paused scene keeps its last frame and its renderer sleeps.
    Q_PROPERTY(bool paused READ paused WRITE setPaused NOTIFY pausedChanged)
    // Frames are arriving: until then (or after a failure) show something else.
    Q_PROPERTY(bool running READ running NOTIFY runningChanged)
    // Where the mouse is over the item, for scenes that follow it.
    Q_PROPERTY(QPointF pointer READ pointer WRITE setPointer NOTIFY pointerChanged)
    // One scene over several monitors: this one starts nothing of its own and
    // shows the frames of `leader`, once there is one.
    Q_PROPERTY(bool follows READ follows WRITE setFollows NOTIFY followsChanged)
    Q_PROPERTY(LiveScene *leader READ leader WRITE setLeader NOTIFY leaderChanged)
    // How loud the renderer is to play the scene's spatialised sounds, which only it can place: 0 when
    // the viewer plays all sounds itself, or none.
    // The size of the frames, once there is one; and whether they fill the item whatever their shape,
    // instead of being cut to it.
    Q_PROPERTY(QSize frame READ frame NOTIFY frameChanged)
    Q_PROPERTY(bool stretched READ stretched WRITE setStretched NOTIFY stretchedChanged)
    Q_PROPERTY(qreal soundVolume READ soundVolume WRITE setSoundVolume NOTIFY soundVolumeChanged)
    // How far the renderer steps back from other work, 0 to 3: fewer frames a second.
    Q_PROPERTY(int ease READ ease WRITE setEase NOTIFY easeChanged)

public:
    explicit LiveScene(QQuickItem *parent = nullptr);
    ~LiveScene() override;

    QString folder() const { return m_folder; }
    void setFolder(const QString &folder);
    QString program() const { return m_program; }
    void setProgram(const QString &program);
    bool paused() const { return m_paused; }
    void setPaused(bool paused);
    bool running() const { return m_running; }
    QSize frame() const { return m_frameSize; }
    bool stretched() const { return m_stretched; }
    void setStretched(bool stretched);
    QPointF pointer() const { return m_pointer; }
    void setPointer(const QPointF &pointer);
    // The left button went down or up over the item.
    Q_INVOKABLE void button(bool down);
    bool follows() const { return m_follows; }
    void setFollows(bool follows);
    LiveScene *leader() const { return m_leader; }
    void setLeader(LiveScene *leader);
    qreal soundVolume() const { return m_soundVolume; }
    void setSoundVolume(qreal volume);
    int ease() const { return m_ease; }
    void setEase(int ease);

Q_SIGNALS:
    void soundVolumeChanged();
    void easeChanged();
    void frameChanged();
    void stretchedChanged();
    void followsChanged();
    void leaderChanged();
    // There is a new frame, or none any more.
    void shown();
    void folderChanged();
    void programChanged();
    void pausedChanged();
    void runningChanged();
    void pointerChanged();
    // A script of the scene wants the sound of `layer` to "play", "pause" or "stop".
    void sound(int layer, const QString &what);

protected:
    void componentComplete() override;
    QSGNode *updatePaintNode(QSGNode *old, UpdatePaintNodeData *) override;

private:
    void restart();
    void stop();
    void poll();
    bool map();
    void control(quint32 value);
    void setRunning(bool running);
    void writePointer();
    void listen();
    void follow();
    void writeSoundVolume();
    void writeEase();
    void sayFrame();

    QSize m_frameSize;
    bool m_stretched = false;
    int m_ease = 0;
    qreal m_soundVolume = 0;
    bool m_follows = false;
    QPointer<LiveScene> m_leader;
    QString m_folder;
    QString m_program;
    bool m_paused = false;
    bool m_running = false;
    QPointF m_pointer {-1, -1};
    bool m_down = false;
    quint32 m_presses = 0;
    quint32 m_releases = 0;

    QPointer<QProcess> m_process;
    QString m_path;
    uchar *m_map = nullptr;
    qint64 m_mapSize = 0;
    int m_fd = -1;
    quint32 m_width = 0;
    quint32 m_height = 0;
    quint64 m_seq = 0;
    QImage m_frame;
    // Buffers reused in turn: a fresh 8 MB one for every frame costs Plasma
    // a page fault for each of its pages.
    QImage m_spare[3];
    int m_next = 0;
    bool m_dirty = false;
    QTimer m_timer;
};
