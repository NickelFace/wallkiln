// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
#include "pageguard.h"

#include <QFileInfo>
#include <QMutexLocker>
#include <QQuickWebEngineProfile>
#include <QUrl>
#include <QWebEngineUrlRequestInfo>

bool Gate::passes(const QUrl &url, const QStringList &allowed)
{
    const QString scheme = url.scheme();
    if (scheme == QLatin1String("https") || scheme == QLatin1String("wss") || scheme == QLatin1String("data")
        || scheme == QLatin1String("blob"))
        return true;
    if (scheme != QLatin1String("file"))
        return false;
    // Links and `..` lead nowhere else: the real place is compared.
    const QString path = QFileInfo(url.toLocalFile()).canonicalFilePath();
    if (path.isEmpty())
        return false;
    for (const QString &place : allowed) {
        if (path == place || path.startsWith(place + QLatin1Char('/')))
            return true;
    }
    return false;
}

void Gate::interceptRequest(QWebEngineUrlRequestInfo &info)
{
    QMutexLocker hold(&m_lock);
    if (!passes(info.requestUrl(), m_allowed))
        info.block(true);
}

void Gate::setAllowed(const QStringList &paths)
{
    QStringList real;
    for (const QString &p : paths) {
        const QString c = QFileInfo(p).canonicalFilePath();
        // Never the whole disk or a home folder by mistake.
        if (!c.isEmpty() && c.count(QLatin1Char('/')) >= 3)
            real << c;
    }
    QMutexLocker hold(&m_lock);
    m_allowed = real;
}

PageGuard::PageGuard(QObject *parent)
    : QObject(parent)
{
}

PageGuard::~PageGuard()
{
    if (m_profile)
        m_profile->setUrlRequestInterceptor(nullptr);
}

QObject *PageGuard::profile() const
{
    return m_profile;
}

void PageGuard::setProfile(QObject *profile)
{
    auto *p = qobject_cast<QQuickWebEngineProfile *>(profile);
    if (p == m_profile)
        return;
    if (m_profile)
        m_profile->setUrlRequestInterceptor(nullptr);
    m_profile = p;
    if (m_profile)
        m_profile->setUrlRequestInterceptor(&m_gate);
    Q_EMIT profileChanged();
}

void PageGuard::setAllowed(const QStringList &paths)
{
    m_allowed = paths;
    m_gate.setAllowed(paths);
    Q_EMIT allowedChanged();
}
