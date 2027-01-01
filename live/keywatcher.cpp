// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
#include "keywatcher.h"

#include <QKeyEvent>
#include <QQuickItem>

namespace
{
// By the numbers of the Linux kernel. Esc, Tab, Delete and F1 to F12 stay with the desktop.
QString codeOf(quint32 number)
{
    static const QHash<quint32, const char *> names {
        {2, "Digit1"},
        {3, "Digit2"},
        {4, "Digit3"},
        {5, "Digit4"},
        {6, "Digit5"},
        {7, "Digit6"},
        {8, "Digit7"},
        {9, "Digit8"},
        {10, "Digit9"},
        {11, "Digit0"},
        {12, "Minus"},
        {13, "Equal"},
        {14, "Backspace"},
        {16, "KeyQ"},
        {17, "KeyW"},
        {18, "KeyE"},
        {19, "KeyR"},
        {20, "KeyT"},
        {21, "KeyY"},
        {22, "KeyU"},
        {23, "KeyI"},
        {24, "KeyO"},
        {25, "KeyP"},
        {26, "BracketLeft"},
        {27, "BracketRight"},
        {28, "Enter"},
        {30, "KeyA"},
        {31, "KeyS"},
        {32, "KeyD"},
        {33, "KeyF"},
        {34, "KeyG"},
        {35, "KeyH"},
        {36, "KeyJ"},
        {37, "KeyK"},
        {38, "KeyL"},
        {39, "Semicolon"},
        {40, "Quote"},
        {41, "Backquote"},
        {42, "ShiftLeft"},
        {43, "Backslash"},
        {44, "KeyZ"},
        {45, "KeyX"},
        {46, "KeyC"},
        {47, "KeyV"},
        {48, "KeyB"},
        {49, "KeyN"},
        {50, "KeyM"},
        {51, "Comma"},
        {52, "Period"},
        {53, "Slash"},
        {54, "ShiftRight"},
        {55, "NumpadMultiply"},
        {57, "Space"},
        {71, "Numpad7"},
        {72, "Numpad8"},
        {73, "Numpad9"},
        {74, "NumpadSubtract"},
        {75, "Numpad4"},
        {76, "Numpad5"},
        {77, "Numpad6"},
        {78, "NumpadAdd"},
        {79, "Numpad1"},
        {80, "Numpad2"},
        {81, "Numpad3"},
        {82, "Numpad0"},
        {83, "NumpadDecimal"},
        {96, "NumpadEnter"},
        {98, "NumpadDivide"},
        {103, "ArrowUp"},
        {105, "ArrowLeft"},
        {106, "ArrowRight"},
        {108, "ArrowDown"},
    };
    return QString::fromLatin1(names.value(number, ""));
}

// As a page names keys without a letter.
QString letterOf(const QKeyEvent &event, const QString &code)
{
    if (code.startsWith(QLatin1String("Arrow")) || code == QLatin1String("Backspace"))
        return code;
    if (code.startsWith(QLatin1String("Shift")))
        return QStringLiteral("Shift");
    if (code.endsWith(QLatin1String("Enter")))
        return QStringLiteral("Enter");
    return event.text();
}
}

KeyWatcher::~KeyWatcher()
{
    if (m_window)
        m_window->removeEventFilter(this);
}

void KeyWatcher::setWindow(QQuickWindow *window)
{
    if (m_window == window)
        return;
    letGo();
    if (m_window)
        m_window->removeEventFilter(this);
    m_window = window;
    if (m_window)
        m_window->installEventFilter(this);
    Q_EMIT windowChanged();
}

void KeyWatcher::letGo()
{
    const auto held = std::exchange(m_held, {});
    for (auto it = held.cbegin(); it != held.cend(); ++it)
        Q_EMIT key(false, it.key(), it.value());
}

bool KeyWatcher::eventFilter(QObject *watched, QEvent *event)
{
    if (event->type() == QEvent::FocusOut)
        letGo();
    if (event->type() != QEvent::KeyPress && event->type() != QEvent::KeyRelease)
        return QObject::eventFilter(watched, event);
    const auto &pressed = *static_cast<QKeyEvent *>(event);
    // Both X11 and Wayland count from 8.
    const QString code = pressed.nativeScanCode() > 8 ? codeOf(pressed.nativeScanCode() - 8) : QString();
    if (code.isEmpty())
        return false;
    if (event->type() == QEvent::KeyRelease) {
        if (!m_held.contains(code))
            return false;
        if (!pressed.isAutoRepeat())
            Q_EMIT key(false, code, m_held.take(code));
        return true;
    }
    const QQuickItem *in = m_window ? m_window->activeFocusItem() : nullptr;
    if ((in && in->flags().testFlag(QQuickItem::ItemAcceptsInputMethod))
        || (pressed.modifiers() & (Qt::ControlModifier | Qt::AltModifier | Qt::MetaModifier)))
        return false;
    if (!pressed.isAutoRepeat() && !m_held.contains(code)) {
        const QString letter = letterOf(pressed, code);
        m_held.insert(code, letter);
        Q_EMIT key(true, code, letter);
    }
    return true;
}
