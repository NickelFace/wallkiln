// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
#include "medianews.h"

#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>

MediaNews::~MediaNews()
{
    stop();
}

void MediaNews::setProgram(const QString &program)
{
    if (program == m_program)
        return;
    m_program = program;
    Q_EMIT programChanged();
    stop();
    if (m_program.isEmpty())
        return;
    auto *process = new QProcess(this);
    process->setProcessChannelMode(QProcess::ForwardedErrorChannel);
    connect(process, &QProcess::readyReadStandardOutput, this, &MediaNews::listen);
    connect(process, &QProcess::errorOccurred, this, [process](QProcess::ProcessError error) {
        qWarning("WallKiln news: cannot run %s (%d)", qPrintable(process->program()), int(error));
    });
    m_process = process;
    process->start(m_program, {m_command});
}

void MediaNews::listen()
{
    while (m_process && m_process->canReadLine()) {
        const QJsonObject line = QJsonDocument::fromJson(m_process->readLine()).object();
        const QJsonValue event = line.value(QLatin1String("event"));
        if (!event.isString())
            continue;
        // A list of one is a document; without its brackets it is the text itself.
        const QByteArray name = QJsonDocument(QJsonArray {event}).toJson(QJsonDocument::Compact);
        const QByteArray value = QJsonDocument(line.value(QLatin1String("value")).toObject()).toJson(QJsonDocument::Compact);
        Q_EMIT news(QString::fromUtf8(name.mid(1, name.size() - 2)), QString::fromUtf8(value));
    }
}

void MediaNews::say(const QString &line)
{
    // Not kept for a program that does not read: the lights show the newest picture or none. One that
    // is still starting gets it once it runs.
    if (!m_process || m_process->state() == QProcess::NotRunning || m_process->bytesToWrite() > 1 << 16)
        return;
    m_process->write(line.toUtf8() + '\n');
}

void MediaNews::picture(const QImage &image)
{
    if (image.isNull())
        return;
    // Every light gets the mean of its part of the picture, not one point of it.
    const QImage small = image.scaled(32, 18, Qt::IgnoreAspectRatio, Qt::SmoothTransformation).convertToFormat(QImage::Format_RGB888);
    QByteArray points;
    points.reserve(small.width() * small.height() * 3);
    // Rows are padded to four bytes.
    for (int row = 0; row < small.height(); ++row)
        points.append(reinterpret_cast<const char *>(small.constScanLine(row)), small.width() * 3);
    say(QStringLiteral("%1 %2 %3").arg(small.width()).arg(small.height()).arg(QString::fromLatin1(points.toHex())));
}

void MediaNews::stop()
{
    if (!m_process)
        return;
    QProcess *process = m_process;
    m_process = nullptr;
    process->disconnect(this);
    process->kill();
    process->waitForFinished(1000);
    process->deleteLater();
}
