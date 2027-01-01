// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//
// wallkiln-web: a web wallpaper in a process of its own. The page is drawn
// without a window, and every finished frame goes into textures or a file
// that WebScene shows in Plasma (webframe.h), so a crash of the web engine leaves Plasma alone.
//
//   wallkiln-web <WebHost.qml> <shared file> <width> <height> <scale> <x> <y> <store> <socket>
//
// Orders come as lines of JSON on the standard input: {"set": {...}} changes
// properties of the page, {"call": "name", "with": [...]} calls WebHost.qml.
// What the page asks for goes out the same way. The end of the input is the
// end of this process.
#include "webframe.h"

#include <EGL/egl.h>
#include <EGL/eglext.h>
#include <QDir>
#include <QElapsedTimer>
#include <QGuiApplication>
#include <QOffscreenSurface>
#include <QOpenGLContext>
#include <QOpenGLExtraFunctions>
#include <QPointer>
#include <QQmlComponent>
#include <QQmlContext>
#include <QQmlEngine>
#include <QQuickGraphicsDevice>
#include <QQuickItem>
#include <QQuickRenderControl>
#include <QQuickRenderTarget>
#include <QQuickWindow>
#include <QScreen>
#include <QSocketNotifier>
#include <QStandardPaths>
#include <QTimer>
#include <QtWebEngineQuick/qtwebenginequickglobal.h>
#include <cstdio>
#include <cerrno>
#include <cstring>
#include <fcntl.h>
#include <sys/file.h>
#include <sys/mman.h>
#include <sys/socket.h>
#include <unistd.h>

namespace
{
// No more than 60 frames a second.
constexpr int FrameMs = 16;
// How old the frame in the file may be while Plasma shows the textures; less
// at first, when the page has only begun to draw.
constexpr qint64 StillMs = 10000;

uchar *share(const char *path, quint32 width, quint32 height)
{
    const qint64 size = webframe::DataAt + 2 * qint64(width) * height * 4;
    const int fd = open(path, O_RDWR | O_CREAT | O_EXCL | O_CLOEXEC, 0600);
    if (fd < 0 || ftruncate(fd, size) != 0)
        return nullptr;
    void *at = mmap(nullptr, size, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
    close(fd);
    if (at == MAP_FAILED)
        return nullptr;
    auto *map = static_cast<uchar *>(at);
    std::memcpy(map + webframe::WidthAt, &width, 4);
    std::memcpy(map + webframe::HeightAt, &height, 4);
    webframe::at<quint32>(map, 0).store(webframe::Magic);
    return map;
}

// Two engines must not share a store: the last page of this screen may still
// be on its way out.
void waitForStore(const QString &folder)
{
    QDir().mkpath(folder);
    const int fd = open((folder + QStringLiteral("/wallkiln.lock")).toLocal8Bit().constData(), O_RDWR | O_CREAT | O_CLOEXEC, 0600);
    for (int i = 0; fd >= 0 && i < 100 && flock(fd, LOCK_EX | LOCK_NB) != 0; i++)
        usleep(50000);
}
}

// Draws the window's scene into a texture and hands it over.
class Painter : public QObject
{
    Q_OBJECT
public:
    Painter(QQuickWindow *window, QQuickRenderControl *control, QOpenGLContext *gl, QOffscreenSurface *surface, uchar *map, int socket, QSize pixels, qreal scale)
        : m_window(window)
        , m_control(control)
        , m_gl(gl)
        , m_surface(surface)
        , m_map(map)
        , m_socket(socket)
        , m_pixels(pixels)
        , m_bytes(qint64(pixels.width()) * pixels.height() * 4)
    {
        auto *f = m_gl->extraFunctions();
        f->glGenTextures(1, &m_texture);
        f->glBindTexture(GL_TEXTURE_2D, m_texture);
        f->glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA8, pixels.width(), pixels.height(), 0, GL_RGBA, GL_UNSIGNED_BYTE, nullptr);
        f->glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
        f->glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
        f->glGenFramebuffers(1, &m_frame);
        f->glBindFramebuffer(GL_FRAMEBUFFER, m_frame);
        f->glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, m_texture, 0);
        f->glBindFramebuffer(GL_FRAMEBUFFER, 0);
        f->glGenBuffers(1, &m_buffer);
        f->glBindBuffer(GL_PIXEL_PACK_BUFFER, m_buffer);
        f->glBufferData(GL_PIXEL_PACK_BUFFER, m_bytes, nullptr, GL_STREAM_READ);
        f->glBindBuffer(GL_PIXEL_PACK_BUFFER, 0);

        offer();

        QQuickRenderTarget target = QQuickRenderTarget::fromOpenGLTexture(m_texture, GL_RGBA8, pixels);
        target.setDevicePixelRatio(scale);
        // The shared picture has its top row first.
        target.setMirrorVertically(true);
        m_window->setRenderTarget(target);

        m_tick.setSingleShot(true);
        m_tick.setTimerType(Qt::PreciseTimer);
        connect(&m_tick, &QTimer::timeout, this, &Painter::draw);
        m_fetch.setInterval(1);
        m_fetch.setTimerType(Qt::PreciseTimer);
        connect(&m_fetch, &QTimer::timeout, this, &Painter::fetch);
        connect(control, &QQuickRenderControl::renderRequested, this, &Painter::ask);
        connect(control, &QQuickRenderControl::sceneChanged, this, &Painter::ask);
        m_since.start();
        m_age.start();
    }

    // The page; what changed while it was `still` is not told again.
    void setHost(QObject *host)
    {
        m_host = host;
        connect(host, SIGNAL(stillChanged()), this, SLOT(ask()));
    }

private:
    // Textures that Plasma can open too. Without them the file does.
    void offer()
    {
        using namespace webframe;
        const auto image = reinterpret_cast<PFNEGLCREATEIMAGEKHRPROC>(eglGetProcAddress("eglCreateImageKHR"));
        const auto query = reinterpret_cast<PFNEGLEXPORTDMABUFIMAGEQUERYMESAPROC>(eglGetProcAddress("eglExportDMABUFImageQueryMESA"));
        const auto hand = reinterpret_cast<PFNEGLEXPORTDMABUFIMAGEMESAPROC>(eglGetProcAddress("eglExportDMABUFImageMESA"));
        const EGLDisplay display = eglGetCurrentDisplay();
        if (display == EGL_NO_DISPLAY || !image || !query || !hand || !strstr(eglQueryString(display, EGL_EXTENSIONS), "EGL_MESA_image_dma_buf_export"))
            return;
        auto *f = m_gl->extraFunctions();
        Offer offer {Magic, quint32(m_pixels.width()), quint32(m_pixels.height()), 0, 0, {}, {}};
        int fds[Textures] = {-1, -1, -1, -1};
        bool good = true;
        f->glGenTextures(Textures, m_shared);
        f->glGenFramebuffers(Textures, m_sharedFrames);
        for (int i = 0; i < Textures && good; i++) {
            f->glBindTexture(GL_TEXTURE_2D, m_shared[i]);
            f->glTexStorage2D(GL_TEXTURE_2D, 1, GL_RGBA8, m_pixels.width(), m_pixels.height());
            f->glBindFramebuffer(GL_FRAMEBUFFER, m_sharedFrames[i]);
            f->glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, m_shared[i], 0);
            const EGLImageKHR made = image(display, eglGetCurrentContext(), EGL_GL_TEXTURE_2D_KHR, reinterpret_cast<EGLClientBuffer>(quintptr(m_shared[i])), nullptr);
            int format = 0;
            int planes = 0;
            EGLuint64KHR modifier = 0;
            good = made != EGL_NO_IMAGE_KHR && query(display, made, &format, &planes, &modifier) && planes == 1
                && hand(display, made, &fds[i], &offer.stride[i], &offer.offset[i]) && fds[i] >= 0;
            offer.format = quint32(format);
            offer.modifier = modifier;
        }
        f->glBindFramebuffer(GL_FRAMEBUFFER, 0);
        f->glBindTexture(GL_TEXTURE_2D, 0);
        if (good) {
            iovec part {&offer, sizeof offer};
            alignas(cmsghdr) char room[CMSG_SPACE(sizeof fds)] = {};
            msghdr message {};
            message.msg_iov = &part;
            message.msg_iovlen = 1;
            message.msg_control = room;
            message.msg_controllen = sizeof room;
            cmsghdr *head = CMSG_FIRSTHDR(&message);
            head->cmsg_level = SOL_SOCKET;
            head->cmsg_type = SCM_RIGHTS;
            head->cmsg_len = CMSG_LEN(sizeof fds);
            std::memcpy(CMSG_DATA(head), fds, sizeof fds);
            m_offered = sendmsg(m_socket, &message, MSG_NOSIGNAL) == ssize_t(sizeof offer);
        }
        for (const int fd : fds) {
            if (fd >= 0)
                close(fd);
        }
    }

    // One that Plasma neither shows nor has just shown, nor is about to.
    int freeTexture(quint32 held)
    {
        if (held != m_held) {
            m_heldBefore = m_held;
            m_held = held;
        }
        const quint32 last = quint32(webframe::at<quint64>(m_map, webframe::TextureAt).load() % 8) + 1;
        const auto free = [&](quint32 i) { return i != held && !more(i) && (i != last || m_seq == 0); };
        for (quint32 i = 1; i <= webframe::Textures; i++) {
            if (free(i) && i != m_heldBefore)
                return int(i) - 1;
        }
        // Several screens hold different ones: the one shown before will do.
        for (quint32 i = 1; i <= webframe::Textures; i++) {
            if (free(i))
                return int(i) - 1;
        }
        return 0;
    }

    // Whether one of the other screens that show this page holds `what`.
    bool more(quint32 what) const
    {
        for (int i = 0; i < webframe::MoreHeld; i++) {
            if (webframe::at<quint32>(m_map, webframe::MoreHeldAt + 4 * i).load() == what)
                return true;
        }
        return false;
    }

    Q_SLOT void ask()
    {
        // A page may be told to draw less often (WebHost.qml, `fps`).
        const int wanted = m_host ? m_host->property("fps").toInt() : 0;
        const int between = wanted > 0 ? qMax(FrameMs, 1000 / wanted) : FrameMs;
        if (!m_tick.isActive())
            m_tick.start(qMax<qint64>(0, between - m_since.elapsed()));
    }

    void draw()
    {
        // The last frame is still being copied by the graphics card.
        if (m_fence) {
            m_again = true;
            return;
        }
        if (m_host && m_host->property("still").toBool())
            return;
        m_since.start();
        m_gl->makeCurrent(m_surface);
        m_control->polishItems();
        m_control->beginFrame();
        m_control->sync();
        m_control->render();
        m_control->endFrame();

        auto *f = m_gl->extraFunctions();
        const quint32 held = webframe::at<quint32>(m_map, webframe::HeldAt).load();
        f->glBindFramebuffer(GL_READ_FRAMEBUFFER, m_frame);
        m_target = -1;
        if (held != 0 && m_offered) {
            m_target = freeTexture(held);
            f->glBindFramebuffer(GL_DRAW_FRAMEBUFFER, m_sharedFrames[m_target]);
            f->glBlitFramebuffer(0, 0, m_pixels.width(), m_pixels.height(), 0, 0, m_pixels.width(), m_pixels.height(), GL_COLOR_BUFFER_BIT, GL_NEAREST);
            f->glBindFramebuffer(GL_DRAW_FRAMEBUFFER, 0);
        }
        // Textures die with this process, so the file gets a frame now and
        // then as well: Plasma shows that one after a crash.
        m_toFile = m_target < 0 || m_fileSeq == 0 || more(webframe::File) || m_sinceFile.elapsed() > qBound<qint64>(500, m_age.elapsed() / 2, StillMs);
        if (m_toFile) {
            m_sinceFile.start();
            // Copied aside first, so that nothing here waits for the card.
            f->glBindBuffer(GL_PIXEL_PACK_BUFFER, m_buffer);
            f->glReadPixels(0, 0, m_pixels.width(), m_pixels.height(), GL_RGBA, GL_UNSIGNED_BYTE, nullptr);
            f->glBindBuffer(GL_PIXEL_PACK_BUFFER, 0);
        }
        f->glBindFramebuffer(GL_READ_FRAMEBUFFER, 0);
        m_fence = f->glFenceSync(GL_SYNC_GPU_COMMANDS_COMPLETE, 0);
        f->glFlush();
        m_fetch.start(2);
    }

    void fetch()
    {
        m_gl->makeCurrent(m_surface);
        auto *f = m_gl->extraFunctions();
        if (f->glGetGraphicsResetStatus() != GL_NO_ERROR) {
            // The card was reset and every picture on it is lost: start anew.
            fprintf(stderr, "WallKiln web: the graphics card was reset\n");
            _exit(3);
        }
        const GLenum done = f->glClientWaitSync(m_fence, 0, 0);
        if (done == GL_TIMEOUT_EXPIRED) {
            m_fetch.start(1);
            return;
        }
        m_fetch.stop();
        f->glDeleteSync(m_fence);
        m_fence = nullptr;
        m_seq++;
        if (m_target >= 0)
            webframe::at<quint64>(m_map, webframe::TextureAt).store(m_seq * 8 + quint64(m_target));
        if (m_toFile) {
            f->glBindBuffer(GL_PIXEL_PACK_BUFFER, m_buffer);
            if (const void *at = f->glMapBufferRange(GL_PIXEL_PACK_BUFFER, 0, m_bytes, GL_MAP_READ_BIT)) {
                const quint64 next = m_fileSeq + 1;
                std::memcpy(m_map + webframe::DataAt + (next % 2) * m_bytes, at, size_t(m_bytes));
                f->glUnmapBuffer(GL_PIXEL_PACK_BUFFER);
                m_fileSeq = next;
                webframe::at<quint64>(m_map, webframe::SeqAt).store(next);
            }
            f->glBindBuffer(GL_PIXEL_PACK_BUFFER, 0);
        }
        const char news = 1;
        (void)!send(m_socket, &news, 1, MSG_NOSIGNAL | MSG_DONTWAIT);
        if (m_again) {
            m_again = false;
            ask();
        }
    }

    QPointer<QObject> m_host;
    QQuickWindow *m_window;
    QQuickRenderControl *m_control;
    QOpenGLContext *m_gl;
    QOffscreenSurface *m_surface;
    uchar *m_map;
    int m_socket;
    QSize m_pixels;
    qint64 m_bytes;
    GLuint m_texture = 0;
    GLuint m_frame = 0;
    GLuint m_buffer = 0;
    GLuint m_shared[webframe::Textures] = {};
    GLuint m_sharedFrames[webframe::Textures] = {};
    bool m_offered = false;
    // The texture being drawn into; -1 while there is only the file.
    int m_target = -1;
    quint32 m_held = 0;
    quint32 m_heldBefore = 0;
    GLsync m_fence = nullptr;
    quint64 m_seq = 0;
    quint64 m_fileSeq = 0;
    bool m_toFile = false;
    QElapsedTimer m_sinceFile;
    QElapsedTimer m_age;
    bool m_again = false;
    QTimer m_tick;
    QTimer m_fetch;
    QElapsedTimer m_since;
};

// Passes on what the page asks for.
class Listener : public QObject
{
    Q_OBJECT
public:
    using QObject::QObject;
public Q_SLOTS:
    void say(const QString &line)
    {
        const QByteArray bytes = line.toUtf8() + '\n';
        fwrite(bytes.constData(), 1, size_t(bytes.size()), stdout);
        fflush(stdout);
    }
};

int main(int argc, char **argv)
{
    if (argc < 10)
        return 2;
    QtWebEngineQuick::initialize();
    QQuickWindow::setGraphicsApi(QSGRendererInterface::OpenGL);
    QGuiApplication app(argc, argv);
    app.setApplicationName(QStringLiteral("wallkiln-web"));
    app.setDesktopFileName(QStringLiteral("wallkiln"));
    app.setQuitOnLastWindowClosed(false);

    const QSize size(atoi(argv[3]), atoi(argv[4]));
    const qreal scale = qBound(1.0, QByteArray(argv[5]).toDouble(), 4.0);
    const QPoint corner(atoi(argv[6]), atoi(argv[7]));
    const QString store = QString::fromLocal8Bit(argv[8]);
    // Not for the engine's own processes.
    const int socket = atoi(argv[9]);
    fcntl(socket, F_SETFD, FD_CLOEXEC);
    const QSize pixels = (QSizeF(size) * scale).toSize();
    if (size.isEmpty() || pixels.width() > 16384 || pixels.height() > 16384)
        return 2;

    // Where pages have kept their records since they ran inside Plasma.
    const QString data = QStandardPaths::writableLocation(QStandardPaths::GenericDataLocation) + QStringLiteral("/plasmashell/QtWebEngine/") + store;
    waitForStore(data);

    QOpenGLContext gl;
    gl.setShareContext(QOpenGLContext::globalShareContext());
    if (QOpenGLContext::globalShareContext())
        gl.setFormat(QOpenGLContext::globalShareContext()->format());
    QOffscreenSurface surface;
    if (!gl.create()) {
        fprintf(stderr, "WallKiln web: no OpenGL\n");
        return 4;
    }
    surface.setFormat(gl.format());
    surface.create();
    if (!gl.makeCurrent(&surface))
        return 4;
    uchar *map = share(argv[2], quint32(pixels.width()), quint32(pixels.height()));
    if (!map) {
        perror("WallKiln web: the shared file");
        return 5;
    }

    QQuickRenderControl control;
    auto window = std::make_unique<QQuickWindow>(&control);
    window->setGraphicsDevice(QQuickGraphicsDevice::fromOpenGLContext(&gl));
    window->setColor(Qt::black);
    // The page asks for the size of its screen.
    for (QScreen *s : app.screens()) {
        if (s->geometry().topLeft() == corner)
            window->setScreen(s);
    }
    window->setGeometry(QRect(corner, size));
    window->contentItem()->setSize(size);
    if (!control.initialize())
        return 4;
    Painter painter(window.get(), &control, &gl, &surface, map, socket, pixels, scale);

    auto engine = std::make_unique<QQmlEngine>();
    QObject::connect(engine.get(), &QQmlEngine::exit, &app, &QCoreApplication::exit, Qt::QueuedConnection);
    // The binary lies in qml/org/wallkiln/live, beside the module it uses.
    engine->addImportPath(QDir(QCoreApplication::applicationDirPath() + QStringLiteral("/../../..")).absolutePath());
    engine->rootContext()->setContextProperty(QStringLiteral("storeName"), store);
    engine->rootContext()->setContextProperty(QStringLiteral("storePath"), data);
    QQmlComponent component(engine.get(), QUrl::fromLocalFile(QString::fromLocal8Bit(argv[1])));
    std::unique_ptr<QObject> made(component.create());
    auto *host = qobject_cast<QQuickItem *>(made.get());
    if (!host) {
        fprintf(stderr, "WallKiln web: %s\n", qPrintable(component.errorString()));
        return 6;
    }
    painter.setHost(host);
    host->setParentItem(window->contentItem());
    host->setSize(size);

    auto *listener = new Listener(&app);
    QObject::connect(host, SIGNAL(asked(QString)), listener, SLOT(say(QString)));

    QByteArray input;
    fcntl(0, F_SETFL, fcntl(0, F_GETFL) | O_NONBLOCK);
    QSocketNotifier orders(0, QSocketNotifier::Read);
    QObject::connect(&orders, &QSocketNotifier::activated, &app, [&] {
        char piece[65536];
        ssize_t got;
        while ((got = read(0, piece, sizeof piece)) > 0)
            input.append(piece, got);
        if (got == 0 || (got < 0 && errno != EAGAIN && errno != EINTR)) {
            orders.setEnabled(false);
            // Should the engine hang on its way out.
            alarm(5);
            app.quit();
            return;
        }
        for (qsizetype end; (end = input.indexOf('\n')) >= 0; input.remove(0, end + 1)) {
            const QString line = QString::fromUtf8(input.first(end));
            QMetaObject::invokeMethod(host, "order", Q_ARG(QVariant, line));
        }
    });

    const int code = app.exec();
    // The page and its engine first, while the graphics are still there.
    made.reset();
    engine.reset();
    gl.makeCurrent(&surface);
    window.reset();
    return code;
}

#include "web.moc"
