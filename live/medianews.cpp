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
        qWarning("WallKiln media: cannot run %s (%d)", qPrintable(process->program()), int(error));
    });
    m_process = process;
    process->start(m_program, {QStringLiteral("media")});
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
