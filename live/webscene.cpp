// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
#include "webscene.h"

#include <EGL/egl.h>
#include <EGL/eglext.h>
#include <QDateTime>
#include <QFileInfo>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QOpenGLContext>
#include <QOpenGLFunctions>
#include <QQuickWindow>
#include <QSGSimpleTextureNode>
#include <QSGTexture>
#include <QSocketNotifier>
#include <cstring>
#include <dlfcn.h>
#include <fcntl.h>
#include <sys/mman.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <unistd.h>

using namespace webframe;

namespace
{
// Crashes within a minute before the page is left standing still.
constexpr int Patience = 3;

// wallkiln-web lies beside this module.
QString program()
{
    Dl_info info;
    if (!dladdr(reinterpret_cast<const void *>(&program), &info) || !info.dli_fname)
        return {};
    return QFileInfo(QString::fromLocal8Bit(info.dli_fname)).absolutePath() + QStringLiteral("/wallkiln-web");
}

// Shows either the page's own textures or one copied from the file. It lives
// and dies on the render thread, where those textures belong.
class Node : public QSGSimpleTextureNode
{
public:
    ~Node() override { drop(); }

    void drop()
    {
        qDeleteAll(textures);
        textures.clear();
        if (auto *gl = QOpenGLContext::currentContext(); gl && !names.isEmpty())
            gl->functions()->glDeleteTextures(int(names.size()), names.constData());
        names.clear();
    }

    bool open(QQuickWindow *window, const Offer &offer, const int *fds)
    {
        auto *gl = QOpenGLContext::currentContext();
        const EGLDisplay display = eglGetCurrentDisplay();
        if (!gl || display == EGL_NO_DISPLAY)
            return false;
        const auto image = reinterpret_cast<PFNEGLCREATEIMAGEKHRPROC>(eglGetProcAddress("eglCreateImageKHR"));
        const auto forget = reinterpret_cast<PFNEGLDESTROYIMAGEKHRPROC>(eglGetProcAddress("eglDestroyImageKHR"));
        using Bind = void (*)(GLenum, void *);
        const auto bind = reinterpret_cast<Bind>(eglGetProcAddress("glEGLImageTargetTexture2DOES"));
        const char *can = eglQueryString(display, EGL_EXTENSIONS);
        if (!image || !forget || !bind || !can || !std::strstr(can, "EGL_EXT_image_dma_buf_import_modifiers"))
            return false;
        auto *f = gl->functions();
        while (f->glGetError() != GL_NO_ERROR) { }
        for (int i = 0; i < Textures; i++) {
            const EGLint want[] = {EGL_WIDTH, EGLint(offer.width), EGL_HEIGHT, EGLint(offer.height),
                                   EGL_LINUX_DRM_FOURCC_EXT, EGLint(offer.format),
                                   EGL_DMA_BUF_PLANE0_FD_EXT, fds[i],
                                   EGL_DMA_BUF_PLANE0_OFFSET_EXT, offer.offset[i],
                                   EGL_DMA_BUF_PLANE0_PITCH_EXT, offer.stride[i],
                                   EGL_DMA_BUF_PLANE0_MODIFIER_LO_EXT, EGLint(offer.modifier & 0xffffffff),
                                   EGL_DMA_BUF_PLANE0_MODIFIER_HI_EXT, EGLint(offer.modifier >> 32),
                                   EGL_NONE};
            const EGLImageKHR made = image(display, EGL_NO_CONTEXT, EGL_LINUX_DMA_BUF_EXT, nullptr, want);
            if (made == EGL_NO_IMAGE_KHR) {
                drop();
                return false;
            }
            GLuint name = 0;
            f->glGenTextures(1, &name);
            names << name;
            f->glBindTexture(GL_TEXTURE_2D, name);
            f->glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
            f->glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
            bind(GL_TEXTURE_2D, made);
            f->glBindTexture(GL_TEXTURE_2D, 0);
            // The texture keeps what it needs.
            forget(display, made);
            QSGTexture *texture = f->glGetError() == GL_NO_ERROR
                ? QNativeInterface::QSGOpenGLTexture::fromNative(name, window, QSize(int(offer.width), int(offer.height)))
                : nullptr;
            if (!texture) {
                drop();
                return false;
            }
            textures << texture;
        }
        return true;
    }

    QList<QSGTexture *> textures;
    QList<GLuint> names;
    // The process these are from.
    int generation = 0;
};
}

WebScene::WebScene(QQuickItem *parent)
    : QQuickItem(parent)
{
    setFlag(ItemHasContents, true);
    m_soon.setSingleShot(true);
    connect(&m_soon, &QTimer::timeout, this, &WebScene::start);
    const auto again = [this] {
        if (isComponentComplete())
            m_soon.start(0);
    };
    connect(this, &WebScene::hostChanged, this, again);
    connect(this, &WebScene::storeChanged, this, again);
    connect(this, &WebScene::cornerChanged, this, again);
}

WebScene::~WebScene()
{
    setLeader(nullptr);
    stop();
}

bool WebScene::available() const
{
    return QFileInfo(program()).isExecutable();
}

void WebScene::setFollows(bool follows)
{
    if (follows == m_follows)
        return;
    m_follows = follows;
    Q_EMIT followsChanged();
    if (!isComponentComplete())
        return;
    stop();
    m_soon.start(0);
}

void WebScene::setLeader(WebScene *leader)
{
    if (leader == this)
        leader = nullptr;
    if (leader == m_leader)
        return;
    if (m_leader) {
        m_leader->disconnect(this);
        if (m_place >= 0) {
            if (m_leader->m_map)
                at<quint32>(m_leader->m_map, MoreHeldAt + 4 * m_place).store(0);
            m_leader->m_places &= ~(1u << m_place);
        }
    }
    m_place = -1;
    m_leader = leader;
    if (leader) {
        for (int i = 0; i < MoreHeld && m_place < 0; i++) {
            if (!(leader->m_places & (1u << i)))
                m_place = i;
        }
        if (m_place >= 0)
            leader->m_places |= 1u << m_place;
        connect(leader, &WebScene::shown, this, &WebScene::follow);
        connect(leader, &WebScene::runningChanged, this, &WebScene::follow);
        // Another process, whose textures are not those of the last leader.
        m_generation = 0;
        m_refused = false;
    }
    Q_EMIT leaderChanged();
    follow();
}

void WebScene::follow()
{
    if (!m_follows)
        return;
    // Without a leader the last frame stays until the next one is chosen.
    if (m_leader && !m_leader->m_frame.isNull()) {
        m_frame = m_leader->m_frame;
        m_dirty = true;
    }
    setRunning(m_leader && m_leader->m_running);
    update();
}

// Where this one says which texture it shows.
std::atomic<quint32> *WebScene::held()
{
    WebScene *from = m_follows ? m_leader.data() : this;
    if (!from || !from->m_map || (m_follows && m_place < 0))
        return nullptr;
    return &at<quint32>(from->m_map, m_follows ? MoreHeldAt + 4 * m_place : HeldAt);
}

// Draw again, here and where the page is shown too.
void WebScene::renew()
{
    update();
    Q_EMIT shown();
}

void WebScene::componentComplete()
{
    QQuickItem::componentComplete();
    m_soon.start(0);
}

void WebScene::geometryChange(const QRectF &now, const QRectF &before)
{
    QQuickItem::geometryChange(now, before);
    // A desktop takes its size in steps when a monitor comes or changes.
    if (isComponentComplete() && now.size().toSize() != m_started)
        m_soon.start(300);
}

void WebScene::setState(const QVariantMap &state)
{
    QVariantMap changed;
    for (auto it = state.cbegin(); it != state.cend(); ++it) {
        if (m_state.value(it.key()) != it.value())
            changed.insert(it.key(), it.value());
    }
    if (changed.isEmpty())
        return;
    m_state = state;
    Q_EMIT stateChanged();
    say({{QStringLiteral("set"), changed}});
}

void WebScene::say(const QVariantMap &what)
{
    if (m_process)
        m_process->write(QJsonDocument(QJsonObject::fromVariantMap(what)).toJson(QJsonDocument::Compact) + '\n');
}

void WebScene::call(const QString &name, const QVariantList &with)
{
    if (m_follows) {
        // Both are as large as all the monitors together.
        if (m_leader)
            m_leader->call(name, with);
        return;
    }
    // Not kept for later: by then the mouse is elsewhere.
    if (m_running)
        say({{QStringLiteral("call"), name}, {QStringLiteral("with"), with}});
}

void WebScene::start()
{
    if (m_follows) {
        follow();
        return;
    }
    const QSize size = this->size().toSize();
    if (m_host.isEmpty() || m_store.isEmpty() || size.isEmpty() || !window()) {
        // The window comes a little after the item.
        if (!window())
            m_soon.start(200);
        return;
    }
    stop();
    int ends[2];
    if (socketpair(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0, ends) != 0)
        return;
    static int count = 0;
    m_path = QStringLiteral("/dev/shm/wallkiln-web-%1-%2").arg(getpid()).arg(++count);
    // Left by a Plasma that had this number before.
    unlink(m_path.toLocal8Bit().constData());
    m_started = size;
    m_socket = ends[0];
    fcntl(m_socket, F_SETFL, O_NONBLOCK);
    m_notifier = new QSocketNotifier(m_socket, QSocketNotifier::Read, this);
    connect(m_notifier, &QSocketNotifier::activated, this, &WebScene::news);

    auto *process = new QProcess(this);
    process->setProcessChannelMode(QProcess::ForwardedErrorChannel);
    const int theirs = ends[1];
    // Only this child keeps its end, under the same number.
    process->setChildProcessModifier([theirs] { fcntl(theirs, F_SETFD, 0); });
    connect(process, &QProcess::readyReadStandardOutput, this, &WebScene::listen);
    connect(process, &QProcess::finished, this, [this, process](int code) {
        if (process != m_process)
            return;
        qWarning("WallKiln web: the page's process stopped (%d)", code);
        ended();
    });
    connect(process, &QProcess::errorOccurred, this, [this, process](QProcess::ProcessError error) {
        if (process != m_process || error != QProcess::FailedToStart)
            return;
        qWarning("WallKiln web: cannot start %s", qPrintable(process->program()));
        ended();
    });
    m_process = process;
    process->start(program(), {m_host.toLocalFile(), m_path, QString::number(size.width()), QString::number(size.height()),
                               QString::number(window()->effectiveDevicePixelRatio()), QString::number(m_corner.x()), QString::number(m_corner.y()), m_store, QString::number(theirs)});
    close(theirs);
    say({{QStringLiteral("set"), m_state}});
}

// Never waits: the process saves the page's records on its way out, and the
// next one waits for them itself.
void WebScene::stop()
{
    m_soon.stop();
    delete m_notifier;
    m_notifier = nullptr;
    if (m_process) {
        QProcess *process = m_process;
        m_process = nullptr;
        process->disconnect(this);
        process->setParent(nullptr);
        if (process->state() == QProcess::NotRunning) {
            process->deleteLater();
        } else {
            connect(process, &QProcess::finished, process, &QObject::deleteLater);
            QTimer::singleShot(3000, process, &QProcess::kill);
            process->closeWriteChannel();
        }
    }
    if (m_socket >= 0)
        close(m_socket);
    m_socket = -1;
    if (m_map)
        munmap(m_map, m_mapSize);
    m_map = nullptr;
    if (!m_path.isEmpty())
        unlink(m_path.toLocal8Bit().constData());
    m_path.clear();
    for (int &fd : m_fds) {
        if (fd >= 0)
            close(fd);
        fd = -1;
    }
    // Told apart on every screen, also when the leader changes.
    static int generations = 0;
    m_generation = ++generations;
    m_refused = false;
    m_seq = 0;
    renew();
    setRunning(false);
}

// By itself. Its textures are black from now on, so the last frame it left in
// the file stands in while a new process gets ready.
void WebScene::ended()
{
    m_seq = 0;
    if (map())
        copyFrame();
    stop();
    const qint64 now = QDateTime::currentMSecsSinceEpoch();
    m_crashes.removeIf([now](qint64 then) { return now - then > 60000; });
    m_crashes << now;
    if (m_crashes.size() >= Patience) {
        qWarning("WallKiln web: this page stopped %d times in a minute and is not started again", Patience);
        return;
    }
    m_soon.start(1000);
}

void WebScene::listen()
{
    while (m_process && m_process->canReadLine()) {
        const QJsonObject said = QJsonDocument::fromJson(m_process->readLine()).object();
        if (said.contains(QLatin1String("keys")))
            Q_EMIT keysAsked(said.value(QLatin1String("keys")).toBool());
        const QJsonArray play = said.value(QLatin1String("play")).toArray();
        if (play.size() == 2)
            Q_EMIT playAsked(play[0].toString(), play[1].toString());
    }
}

void WebScene::setRunning(bool running)
{
    if (running == m_running)
        return;
    m_running = running;
    Q_EMIT runningChanged();
}

// The page's process writes the header last, so a valid magic means a full file.
bool WebScene::map()
{
    if (m_map)
        return true;
    const int fd = open(m_path.toLocal8Bit().constData(), O_RDWR | O_CLOEXEC);
    if (fd < 0)
        return false;
    quint32 head[3] = {};
    struct stat st {};
    void *at = MAP_FAILED;
    qint64 size = 0;
    if (pread(fd, head, sizeof head, 0) == sizeof head && head[0] == Magic && head[1] > 0 && head[2] > 0 && head[1] <= 16384 && head[2] <= 16384) {
        size = DataAt + 2 * qint64(head[1]) * head[2] * 4;
        if (fstat(fd, &st) == 0 && st.st_size >= size)
            at = mmap(nullptr, size, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
    }
    close(fd);
    if (at == MAP_FAILED)
        return false;
    m_map = static_cast<uchar *>(at);
    m_mapSize = size;
    m_width = head[1];
    m_height = head[2];
    return true;
}

// The first message, if the page's process has textures to share.
bool WebScene::takeOffer()
{
    Offer offer {};
    iovec part {&offer, sizeof offer};
    alignas(cmsghdr) char room[CMSG_SPACE(sizeof m_fds)] = {};
    msghdr message {};
    message.msg_iov = &part;
    message.msg_iovlen = 1;
    message.msg_control = room;
    message.msg_controllen = sizeof room;
    const ssize_t got = recvmsg(m_socket, &message, MSG_CMSG_CLOEXEC);
    if (got <= 0)
        return got < 0 && (errno == EAGAIN || errno == EINTR);
    for (cmsghdr *head = CMSG_FIRSTHDR(&message); head; head = CMSG_NXTHDR(&message, head)) {
        if (head->cmsg_level != SOL_SOCKET || head->cmsg_type != SCM_RIGHTS)
            continue;
        int fds[Textures] = {-1, -1, -1, -1};
        std::memcpy(fds, CMSG_DATA(head), qMin(sizeof fds, size_t(head->cmsg_len - CMSG_LEN(0))));
        const bool good = got >= ssize_t(sizeof offer) && offer.magic == Magic && fds[Textures - 1] >= 0 && m_fds[0] < 0;
        for (int i = 0; i < Textures; i++) {
            if (good)
                m_fds[i] = fds[i];
            else if (fds[i] >= 0)
                close(fds[i]);
        }
        if (good)
            m_offer = offer;
    }
    return true;
}

void WebScene::news()
{
    if (!takeOffer()) {
        // Closed; the process is on its way out.
        m_notifier->setEnabled(false);
        return;
    }
    if (!map())
        return;
    const quint64 texture = at<quint64>(m_map, TextureAt).load();
    if (texture != 0 && at<quint32>(m_map, HeldAt).load() != 0) {
        setRunning(true);
        renew();
        return;
    }
    copyFrame();
}

void WebScene::copyFrame()
{
    const quint64 seq = at<quint64>(m_map, SeqAt).load();
    if (seq == 0 || seq == m_seq)
        return;
    const qint64 bytes = qint64(m_width) * m_height * 4;
    // Buffers reused in turn; one that a texture still holds is left alone.
    QImage &image = m_spare[m_next];
    m_next = (m_next + 1) % 3;
    if (image.isNull() || !image.isDetached() || image.width() != int(m_width) || image.height() != int(m_height))
        image = QImage(int(m_width), int(m_height), QImage::Format_RGBA8888_Premultiplied);
    std::memcpy(image.bits(), m_map + DataAt + (seq % 2) * bytes, size_t(bytes));
    // The page may have gone round to this one again meanwhile.
    if (at<quint64>(m_map, SeqAt).load() > seq + 1)
        return;
    m_seq = seq;
    m_frame = image;
    m_dirty = true;
    setRunning(true);
    renew();
}

QSGNode *WebScene::updatePaintNode(QSGNode *old, UpdatePaintNodeData *)
{
    auto *node = static_cast<Node *>(old);
    // The one that has the process; the main thread waits meanwhile.
    WebScene *from = m_follows ? m_leader.data() : this;
    std::atomic<quint32> *mine = held();
    if (width() <= 0 || height() <= 0) {
        if (mine)
            mine->store(0);
        delete node;
        return nullptr;
    }

    // Asked for once a process, on the thread that has the graphics, when a
    // copied frame is there to show until the first texture is finished.
    if (m_follows && from && m_generation != from->m_generation) {
        m_generation = from->m_generation;
        m_refused = false;
    }
    if (mine && from->m_seq != 0 && from->m_fds[0] >= 0 && !m_refused && (!node || node->generation != m_generation)) {
        const bool can = window()->rendererInterface()->graphicsApi() == QSGRendererInterface::OpenGL;
        auto *fresh = new Node;
        if (can && fresh->open(window(), from->m_offer, from->m_fds)) {
            fresh->generation = m_generation;
            fresh->setFiltering(QSGTexture::Linear);
            mine->store(None);
            m_dirty = true;
            delete node;
            node = fresh;
        } else {
            delete fresh;
            m_refused = true;
            if (m_follows)
                mine->store(File);
        }
        const bool direct = !m_refused;
        if (direct != m_direct) {
            m_direct = direct;
            QMetaObject::invokeMethod(this, &WebScene::directChanged, Qt::QueuedConnection);
        }
        if (m_refused)
            qInfo("WallKiln web: frames are copied, the graphics cannot share them");
    }

    if (node && node->generation == m_generation && !node->textures.isEmpty() && mine) {
        auto &last = at<quint64>(from->m_map, TextureAt);
        // Said first, then looked at again: the page does not draw into the
        // one that is held.
        for (quint64 now = last.load(); now != 0;) {
            mine->store(quint32(now % 8) + 1);
            const quint64 after = last.load();
            if (after == now) {
                QSGTexture *texture = node->textures[int(now % 8) % Textures];
                if (node->texture() != texture) {
                    if (node->ownsTexture()) {
                        node->setOwnsTexture(false);
                        delete node->texture();
                    }
                    node->setTexture(texture);
                }
                node->setRect(boundingRect());
                node->markDirty(QSGNode::DirtyMaterial);
                m_frame = QImage();
                return node;
            }
            now = after;
        }
    }

    if (m_frame.isNull()) {
        // The last texture of a process that is gone still shows.
        if (node && node->texture()) {
            node->setRect(boundingRect());
            return node;
        }
        delete node;
        return nullptr;
    }
    if (!node) {
        node = new Node;
        node->setFiltering(QSGTexture::Linear);
        m_dirty = true;
    }
    if (m_dirty || !node->texture()) {
        QSGTexture *before = node->ownsTexture() ? node->texture() : nullptr;
        node->setOwnsTexture(false);
        node->setTexture(window()->createTextureFromImage(m_frame, QQuickWindow::TextureIsOpaque));
        node->setOwnsTexture(true);
        delete before;
        m_dirty = false;
    }
    node->setRect(boundingRect());
    return node;
}
