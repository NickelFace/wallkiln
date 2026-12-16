// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
#include "audiospectrum.h"

#include <atomic>
#include <cstring>
#include <fcntl.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <unistd.h>

namespace
{
// Must match `audio::shared` in the Rust program.
constexpr quint32 Magic = 0x31534b57; // "WKS1"
constexpr int ControlAt = 4;
constexpr int SeqAt = 8;
constexpr int DataAt = 16;
constexpr int Values = 128;
constexpr qint64 Size = DataAt + Values * 4;
}

AudioSpectrum::AudioSpectrum(QObject *parent)
    : QObject(parent)
{
    m_timer.setInterval(33);
    connect(&m_timer, &QTimer::timeout, this, &AudioSpectrum::poll);
}

AudioSpectrum::~AudioSpectrum()
{
    stop();
}

void AudioSpectrum::setProgram(const QString &program)
{
    if (program == m_program)
        return;
    m_program = program;
    Q_EMIT programChanged();
    restart();
}

void AudioSpectrum::setPaused(bool paused)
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

void AudioSpectrum::restart()
{
    stop();
    if (m_program.isEmpty())
        return;
    static int count = 0;
    m_path = QStringLiteral("/dev/shm/wallkiln-spectrum-%1-%2").arg(getpid()).arg(++count);
    auto *process = new QProcess(this);
    process->setProcessChannelMode(QProcess::ForwardedErrorChannel);
    process->setStandardOutputFile(QProcess::nullDevice());
    connect(process, &QProcess::errorOccurred, this, [process](QProcess::ProcessError error) {
        qWarning("WallKiln spectrum: cannot run %s (%d)", qPrintable(process->program()), int(error));
    });
    m_process = process;
    process->start(m_program, {QStringLiteral("spectrum"), QStringLiteral("--shm"), m_path});
    if (!m_paused)
        m_timer.start();
}

void AudioSpectrum::control(quint32 value)
{
    if (m_map)
        reinterpret_cast<std::atomic<quint32> *>(m_map + ControlAt)->store(value, std::memory_order_release);
}

void AudioSpectrum::stop()
{
    m_timer.stop();
    control(2);
    if (m_map) {
        munmap(m_map, Size);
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
}

// The program writes the magic first and sizes the file before it.
bool AudioSpectrum::map()
{
    if (m_map)
        return true;
    if (m_fd < 0) {
        m_fd = open(m_path.toLocal8Bit().constData(), O_RDWR | O_CLOEXEC);
        if (m_fd < 0)
            return false;
    }
    struct stat st {};
    quint32 magic = 0;
    if (fstat(m_fd, &st) != 0 || st.st_size < Size || pread(m_fd, &magic, sizeof magic, 0) != sizeof magic || magic != Magic)
        return false;
    void *at = mmap(nullptr, Size, PROT_READ | PROT_WRITE, MAP_SHARED, m_fd, 0);
    if (at == MAP_FAILED)
        return false;
    m_map = static_cast<uchar *>(at);
    control(m_paused ? 1 : 0);
    return true;
}

void AudioSpectrum::poll()
{
    if (!m_process || !map())
        return;
    const quint64 seq = reinterpret_cast<const std::atomic<quint64> *>(m_map + SeqAt)->load(std::memory_order_acquire);
    if (seq == m_seq)
        return;
    m_seq = seq;
    float values[Values];
    std::memcpy(values, m_map + DataAt, sizeof values);
    QVariantList levels;
    levels.reserve(Values);
    for (float v : values)
        levels.append(qBound(0.0, double(v), 1.0));
    m_levels = levels;
    Q_EMIT levelsChanged();
}
