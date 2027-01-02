// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
#include "livescene.h"

#include <QJsonDocument>
#include <QJsonObject>
#include <QQuickWindow>
#include <QSGSimpleTextureNode>
#include <atomic>
#include <cstring>
#include <fcntl.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <unistd.h>

namespace
{
// Must match `animate::shared` in the Rust renderer.
constexpr quint32 Magic = 0x324c4b57; // "WKL2"
constexpr int WidthAt = 4;
constexpr int HeightAt = 8;
constexpr int ControlAt = 12;
constexpr int SeqAt = 16;
constexpr int PointerAt = 24;
constexpr int PressesAt = 32;
constexpr int ReleasesAt = 36;
constexpr int VolumeAt = 40;
constexpr int EaseAt = 44;
constexpr int DataAt = 64;

template<typename T>
T load(const uchar *at)
{
    return reinterpret_cast<const std::atomic<T> *>(at)->load(std::memory_order_acquire);
}
}

LiveScene::LiveScene(QQuickItem *parent)
    : QQuickItem(parent)
{
    setFlag(ItemHasContents, true);
    m_timer.setInterval(10);
    connect(&m_timer, &QTimer::timeout, this, &LiveScene::poll);
}

LiveScene::~LiveScene()
{
    stop();
}

void LiveScene::setFolder(const QString &folder)
{
    if (folder == m_folder)
        return;
    m_folder = folder;
    Q_EMIT folderChanged();
    if (isComponentComplete())
        restart();
}

void LiveScene::setProgram(const QString &program)
{
    if (program == m_program)
        return;
    m_program = program;
    Q_EMIT programChanged();
    if (isComponentComplete())
        restart();
}

void LiveScene::setPaused(bool paused)
{
    if (paused == m_paused)
        return;
    m_paused = paused;
    Q_EMIT pausedChanged();
    control(paused ? 1 : 0);
    if (m_process) {
        if (paused)
            m_timer.stop();
        else
            m_timer.start();
    }
}

void LiveScene::setSoundVolume(qreal volume)
{
    if (volume == m_soundVolume)
        return;
    m_soundVolume = volume;
    Q_EMIT soundVolumeChanged();
    writeSoundVolume();
}

void LiveScene::writeSoundVolume()
{
    if (m_map)
        reinterpret_cast<std::atomic<float> *>(m_map + VolumeAt)->store(float(qBound(0.0, m_soundVolume, 1.0)), std::memory_order_relaxed);
}

void LiveScene::setEase(int ease)
{
    if (ease == m_ease)
        return;
    m_ease = ease;
    Q_EMIT easeChanged();
    writeEase();
}

void LiveScene::writeEase()
{
    if (m_map)
        reinterpret_cast<std::atomic<quint32> *>(m_map + EaseAt)->store(quint32(qBound(0, m_ease, 3)), std::memory_order_relaxed);
}

// The frame fills the item cut as in updatePaintNode, so the point is
// mapped back through that cut to a place on the scene's picture.
void LiveScene::setPointer(const QPointF &pointer)
{
    if (pointer == m_pointer)
        return;
    m_pointer = pointer;
    Q_EMIT pointerChanged();
    if (m_follows) {
        // Both are as large as all the monitors together.
        if (m_leader)
            m_leader->setPointer(pointer);
        return;
    }
    writePointer();
}

void LiveScene::setStretched(bool stretched)
{
    if (stretched == m_stretched)
        return;
    m_stretched = stretched;
    Q_EMIT stretchedChanged();
    m_dirty = true;
    update();
}

void LiveScene::sayFrame()
{
    if (m_frame.isNull() || m_frame.size() == m_frameSize)
        return;
    m_frameSize = m_frame.size();
    Q_EMIT frameChanged();
}

void LiveScene::setFollows(bool follows)
{
    if (follows == m_follows)
        return;
    m_follows = follows;
    Q_EMIT followsChanged();
    if (isComponentComplete())
        restart();
}

void LiveScene::setLeader(LiveScene *leader)
{
    if (leader == this)
        leader = nullptr;
    if (leader == m_leader)
        return;
    if (m_leader)
        m_leader->disconnect(this);
    m_leader = leader;
    if (leader) {
        connect(leader, &LiveScene::shown, this, &LiveScene::follow);
        connect(leader, &LiveScene::runningChanged, this, &LiveScene::follow);
    }
    Q_EMIT leaderChanged();
    follow();
}

void LiveScene::follow()
{
    if (!m_follows)
        return;
    // Without a leader the last frame stays until the next one is chosen.
    if (m_leader && !m_leader->m_frame.isNull()) {
        m_frame = m_leader->m_frame;
        m_dirty = true;
        sayFrame();
        update();
    }
    setRunning(m_leader && m_leader->m_running);
}

void LiveScene::writePointer()
{
    if (!m_map || m_width == 0 || m_height == 0 || width() <= 0 || height() <= 0 || m_pointer.x() < 0)
        return;
    const qreal scale = qMax(width() / m_width, height() / m_height);
    const qreal x = m_stretched ? m_pointer.x() / width() : ((m_width - width() / scale) / 2 + m_pointer.x() / scale) / m_width;
    const qreal y = m_stretched ? m_pointer.y() / height() : ((m_height - height() / scale) / 2 + m_pointer.y() / scale) / m_height;
    reinterpret_cast<std::atomic<float> *>(m_map + PointerAt)->store(float(qBound(0.0, x, 1.0)), std::memory_order_relaxed);
    reinterpret_cast<std::atomic<float> *>(m_map + PointerAt + 4)->store(float(qBound(0.0, y, 1.0)), std::memory_order_relaxed);
}

// The renderer reads when it draws: counts keep a quick click that a flag would lose.
void LiveScene::button(bool down)
{
    if (m_follows) {
        if (m_leader)
            m_leader->button(down);
        return;
    }
    if (!m_map || down == m_down)
        return;
    m_down = down;
    writePointer();
    quint32 &count = down ? m_presses : m_releases;
    reinterpret_cast<std::atomic<quint32> *>(m_map + (down ? PressesAt : ReleasesAt))->store(++count, std::memory_order_release);
}

// Requests of the scene's scripts, a line of JSON each.
void LiveScene::listen()
{
    while (m_process && m_process->canReadLine()) {
        const QJsonObject line = QJsonDocument::fromJson(m_process->readLine()).object();
        if (line.contains(QLatin1String("sound")))
            Q_EMIT sound(line.value(QLatin1String("sound")).toInt(), line.value(QLatin1String("do")).toString());
    }
}

void LiveScene::componentComplete()
{
    QQuickItem::componentComplete();
    restart();
}

void LiveScene::setRunning(bool running)
{
    if (running == m_running)
        return;
    m_running = running;
    Q_EMIT runningChanged();
}

void LiveScene::restart()
{
    stop();
    if (m_follows) {
        follow();
        return;
    }
    if (m_folder.isEmpty() || m_program.isEmpty())
        return;
    static int count = 0;
    m_path = QStringLiteral("/dev/shm/wallkiln-live-%1-%2").arg(getpid()).arg(++count);
    auto *process = new QProcess(this);
    process->setProcessChannelMode(QProcess::ForwardedErrorChannel);
    connect(process, &QProcess::readyReadStandardOutput, this, &LiveScene::listen);
    connect(process, &QProcess::finished, this, [this, process](int code) {
        if (process != m_process)
            return;
        qWarning("WallKiln live: the renderer stopped (%d)", code);
        setRunning(false);
    });
    connect(process, &QProcess::errorOccurred, this, [this, process](QProcess::ProcessError error) {
        if (process != m_process)
            return;
        qWarning("WallKiln live: cannot run the renderer (%d)", int(error));
        setRunning(false);
    });
    m_process = process;
    process->start(m_program, {QStringLiteral("live"), m_folder, QStringLiteral("--shm"), m_path});
    if (!m_paused)
        m_timer.start();
}

void LiveScene::control(quint32 value)
{
    if (m_map)
        reinterpret_cast<std::atomic<quint32> *>(m_map + ControlAt)->store(value, std::memory_order_release);
}

void LiveScene::stop()
{
    m_timer.stop();
    control(2);
    if (m_map) {
        munmap(m_map, m_mapSize);
        m_map = nullptr;
    }
    if (m_fd >= 0) {
        close(m_fd);
        m_fd = -1;
    }
    if (m_process) {
        QProcess *process = m_process;
        m_process = nullptr;
        process->disconnect(this);
        if (!process->waitForFinished(1000)) {
            process->kill();
            process->waitForFinished(1000);
        }
        process->deleteLater();
    }
    if (!m_path.isEmpty())
        unlink(m_path.toLocal8Bit().constData());
    m_path.clear();
    m_seq = 0;
    m_down = false;
    m_presses = 0;
    m_releases = 0;
    setRunning(false);
}

// The renderer writes the header last, so a valid magic means a full file.
bool LiveScene::map()
{
    if (m_map)
        return true;
    if (m_fd < 0) {
        m_fd = open(m_path.toLocal8Bit().constData(), O_RDWR | O_CLOEXEC);
        if (m_fd < 0)
            return false;
    }
    struct stat st {};
    if (fstat(m_fd, &st) != 0 || st.st_size < DataAt)
        return false;
    quint32 head[3] = {};
    if (pread(m_fd, head, sizeof head, 0) != sizeof head || head[0] != Magic)
        return false;
    const qint64 size = DataAt + 2 * qint64(head[1]) * head[2] * 4;
    if (head[1] == 0 || head[2] == 0 || st.st_size < size)
        return false;
    void *at = mmap(nullptr, size, PROT_READ | PROT_WRITE, MAP_SHARED, m_fd, 0);
    if (at == MAP_FAILED)
        return false;
    m_map = static_cast<uchar *>(at);
    m_mapSize = size;
    m_width = head[1];
    m_height = head[2];
    control(m_paused ? 1 : 0);
    writePointer();
    writeSoundVolume();
    writeEase();
    return true;
}

void LiveScene::poll()
{
    if (!m_process || !map())
        return;
    const quint64 seq = load<quint64>(m_map + SeqAt);
    if (seq == 0 || seq == m_seq)
        return;
    const qint64 frame = qint64(m_width) * m_height * 4;
    // The scene is opaque, so its bytes read the same as premultiplied ones:
    // the format Qt uploads as it is, without converting every pixel. A buffer
    // a texture still holds is left alone (writing would copy it anyway).
    QImage &image = m_spare[m_next];
    m_next = (m_next + 1) % 3;
    if (image.isNull() || !image.isDetached() || image.width() != int(m_width) || image.height() != int(m_height))
        image = QImage(int(m_width), int(m_height), QImage::Format_RGBA8888_Premultiplied);
    std::memcpy(image.bits(), m_map + DataAt + (seq % 2) * frame, size_t(frame));
    // The renderer may have gone round to this buffer again meanwhile.
    if (load<quint64>(m_map + SeqAt) > seq + 1)
        return;
    m_seq = seq;
    m_frame = image;
    m_dirty = true;
    sayFrame();
    setRunning(true);
    update();
    Q_EMIT shown();
}

QSGNode *LiveScene::updatePaintNode(QSGNode *old, UpdatePaintNodeData *)
{
    auto *node = static_cast<QSGSimpleTextureNode *>(old);
    if (m_frame.isNull() || width() <= 0 || height() <= 0) {
        delete node;
        return nullptr;
    }
    if (!node) {
        node = new QSGSimpleTextureNode;
        node->setOwnsTexture(true);
        node->setFiltering(QSGTexture::Linear);
        m_dirty = true;
    }
    if (m_dirty) {
        node->setTexture(window()->createTextureFromImage(m_frame, QQuickWindow::TextureIsOpaque));
        m_dirty = false;
    }
    // Fill the item, cutting off what sticks out (as PreserveAspectCrop).
    const qreal scale = qMax(width() / m_frame.width(), height() / m_frame.height());
    const QSizeF shown(width() / scale, height() / scale);
    node->setSourceRect(m_stretched ? QRectF(QPointF(0, 0), QSizeF(m_frame.size()))
                                    : QRectF((m_frame.width() - shown.width()) / 2, (m_frame.height() - shown.height()) / 2, shown.width(), shown.height()));
    node->setRect(boundingRect());
    return node;
}
