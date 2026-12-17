// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//
// PageGuard lets a web wallpaper reach the network and keeps it away from the
// disk. A page opened from a file may read any file, and with the network it
// could send one away; so every request of its profile is looked at: https and
// wss go out, files are read only from the folders and files in `allowed`
// (its own copy and the files the user chose), anything else is refused.
#pragma once

#include <QMutex>
#include <QObject>
#include <QPointer>
#include <QQmlEngine>
#include <QStringList>
#include <QWebEngineUrlRequestInterceptor>

class QQuickWebEngineProfile;

class Gate : public QWebEngineUrlRequestInterceptor
{
public:
    using QWebEngineUrlRequestInterceptor::QWebEngineUrlRequestInterceptor;
    void interceptRequest(QWebEngineUrlRequestInfo &info) override;
    void setAllowed(const QStringList &paths);
    static bool passes(const QUrl &url, const QStringList &allowed);

private:
    QMutex m_lock;
    QStringList m_allowed;
};

class PageGuard : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(QObject *profile READ profile WRITE setProfile NOTIFY profileChanged)
    Q_PROPERTY(QStringList allowed READ allowed WRITE setAllowed NOTIFY allowedChanged)

public:
    explicit PageGuard(QObject *parent = nullptr);
    ~PageGuard() override;

    QObject *profile() const;
    void setProfile(QObject *profile);
    QStringList allowed() const { return m_allowed; }
    void setAllowed(const QStringList &paths);

Q_SIGNALS:
    void profileChanged();
    void allowedChanged();

private:
    QPointer<QQuickWebEngineProfile> m_profile;
    QStringList m_allowed;
    Gate m_gate;
};
