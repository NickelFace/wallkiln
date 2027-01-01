// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include "webframe.h"

#include <QImage>
#include <QList>
#include <QPoint>
#include <QPointer>
#include <QProcess>
#include <QQuickItem>
#include <QTimer>
#include <QVariantMap>

class QSocketNotifier;

// Shows a web page that wallkiln-web draws in its own process: it starts that
// process, tells it about the mouse and the settings, shows its frames and
// starts it again when it crashes. Plasma itself never loads the web engine.
class WebScene : public QQuickItem
{
    Q_OBJECT
    QML_ELEMENT
    // WebHost.qml, which holds the page over there.
    Q_PROPERTY(QUrl host MEMBER m_host NOTIFY hostChanged)
    // The store of the page's records, one for every screen.
    Q_PROPERTY(QString store MEMBER m_store NOTIFY storeChanged)
    // The top left corner of the screen the page is on.
    Q_PROPERTY(QPoint corner MEMBER m_corner NOTIFY cornerChanged)
    // Properties of WebView.qml by name; what changes is passed on.
    Q_PROPERTY(QVariantMap state READ state WRITE setState NOTIFY stateChanged)
    // Frames are arriving.
    Q_PROPERTY(bool running READ running NOTIFY runningChanged)
    // Frames come as textures, without copying.
    Q_PROPERTY(bool direct READ direct NOTIFY directChanged)
    // One page over several monitors: this one starts nothing of its own and
    // shows the frames of `leader`, once there is one.
    Q_PROPERTY(bool follows READ follows WRITE setFollows NOTIFY followsChanged)
    Q_PROPERTY(WebScene *leader READ leader WRITE setLeader NOTIFY leaderChanged)

public:
    explicit WebScene(QQuickItem *parent = nullptr);
    ~WebScene() override;

    QVariantMap state() const { return m_state; }
    void setState(const QVariantMap &state);
    bool running() const { return m_running; }
    bool direct() const { return m_direct; }
    bool follows() const { return m_follows; }
    void setFollows(bool follows);
    WebScene *leader() const { return m_leader; }
    void setLeader(WebScene *leader);

    // Whether this installation can do it at all.
    Q_INVOKABLE bool available() const;
    // Calls `order` of WebHost.qml.
    Q_INVOKABLE void call(const QString &name, const QVariantList &with);

Q_SIGNALS:
    void hostChanged();
    void storeChanged();
    void cornerChanged();
    void stateChanged();
    void runningChanged();
    void directChanged();
    void followsChanged();
    void leaderChanged();
    // There is a new frame, or its process is gone.
    void shown();
    // The page wants a window of its own.
    void playAsked(const QString &query, const QString &data);
    // The page wants the keyboard, or no longer.
    void keysAsked(bool wants);

protected:
    void componentComplete() override;
    void geometryChange(const QRectF &now, const QRectF &before) override;
    QSGNode *updatePaintNode(QSGNode *old, UpdatePaintNodeData *) override;

private:
    void start();
    void stop();
    void say(const QVariantMap &what);
    void listen();
    void news();
    bool map();
    bool takeOffer();
    void copyFrame();
    void ended();
    void setRunning(bool running);
    void renew();
    void follow();
    std::atomic<quint32> *held();

    bool m_follows = false;
    QPointer<WebScene> m_leader;
    // Which of MoreHeldAt is this one's; a leader marks those in use.
    int m_place = -1;
    quint32 m_places = 0;
    QUrl m_host;
    QString m_store;
    QPoint m_corner;
    QVariantMap m_state;
    bool m_running = false;

    QPointer<QProcess> m_process;
    QSize m_started;
    QTimer m_soon;
    // When it stopped by itself, lately.
    QList<qint64> m_crashes;
    int m_socket = -1;
    QSocketNotifier *m_notifier = nullptr;
    QString m_path;
    uchar *m_map = nullptr;
    qint64 m_mapSize = 0;
    quint32 m_width = 0;
    quint32 m_height = 0;

    // Textures of the page's process, once it has offered some.
    webframe::Offer m_offer {};
    int m_fds[webframe::Textures] = {-1, -1, -1, -1};
    // One more for every process, so that the scene drops the old textures.
    int m_generation = 0;
    bool m_refused = false;
    bool m_direct = false;

    quint64 m_seq = 0;
    QImage m_frame;
    QImage m_spare[3];
    int m_next = 0;
    bool m_dirty = false;
};
