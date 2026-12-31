// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <QHash>
#include <QPointer>
#include <QQuickWindow>
#include <qqmlintegration.h>

// The keys that come to the desktop's own window, for a web page that wants
// them. Nothing is seen of what is typed in another window, in a text field on
// the desktop, or together with Ctrl, Alt or Meta. A key the page gets does
// nothing else: letters would open Plasma's search.
class KeyWatcher : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(QQuickWindow *window READ window WRITE setWindow NOTIFY windowChanged)

public:
    using QObject::QObject;
    ~KeyWatcher() override;

    QQuickWindow *window() const { return m_window; }
    void setWindow(QQuickWindow *window);

Q_SIGNALS:
    void windowChanged();
    // `code` as KeyboardEvent.code of a page names the place on the keyboard.
    void key(bool down, const QString &code, const QString &letter);

protected:
    bool eventFilter(QObject *watched, QEvent *event) override;

private:
    void letGo();

    QPointer<QQuickWindow> m_window;
    // Those the page believes to be down, with their letters.
    QHash<QString, QString> m_held;
};
