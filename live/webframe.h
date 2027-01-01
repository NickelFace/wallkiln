// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//
// What wallkiln-web and WebScene agree on. Two ways lead a frame to Plasma:
// textures both processes hold (dma-buf), which copy nothing, and a shared
// file for graphics that cannot do that. The page starts with the file;
// Plasma asks for the textures once it could open them.
#pragma once

#include <QtGlobal>
#include <atomic>

namespace webframe
{
constexpr quint32 Magic = 0x31574b57; // "WKW1", written last
constexpr int WidthAt = 4;
constexpr int HeightAt = 8;
// Written by Plasma: 0 wants the file, otherwise the textures, and then 1 + the
// one it shows, or None.
constexpr int HeldAt = 12;
// The last frame in the file, a still of seconds ago while the textures are
// used; frame n is in slot n mod 2, RGBA, top row first.
constexpr int SeqAt = 16;
// The last texture finished: number of the frame * 8 + texture.
constexpr int TextureAt = 24;
// The same as HeldAt for more screens that show parts of one page; there 0
// says that nobody is, and File that this one cannot open the textures.
constexpr int MoreHeldAt = 32;
constexpr int MoreHeld = 4;
constexpr quint32 File = 15;
constexpr int DataAt = 64;

// One shown, one it showed before, one finished and one to draw into.
constexpr int Textures = 4;
constexpr quint32 None = Textures + 1;

// Sent once over the socket, with a descriptor for each texture. After that
// every byte from the page's process means that there is a new frame.
struct Offer {
    quint32 magic;
    quint32 width;
    quint32 height;
    quint32 format;
    quint64 modifier;
    qint32 stride[Textures];
    qint32 offset[Textures];
};

template<typename T>
std::atomic<T> &at(uchar *map, int offset)
{
    return *reinterpret_cast<std::atomic<T> *>(map + offset);
}
}
