// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// The parts of a divided monitor. `grid` is columns x rows, as "2x1"; place.rs cuts it the same way.
.pragma library

function cut(grid, width, height) {
    const [columns, rows] = String(grid || "").split("x").map(Number)
    if (!(columns >= 1 && rows >= 1 && columns * rows > 1 && columns * rows <= 4))
        return [Qt.rect(0, 0, width, height)]
    const at = (whole, i, n) => Math.round(whole * i / n)
    const parts = []
    for (let r = 0; r < rows; r++)
        for (let c = 0; c < columns; c++) {
            const x = at(width, c, columns), y = at(height, r, rows)
            parts.push(Qt.rect(x, y, at(width, c + 1, columns) - x, at(height, r + 1, rows) - y))
        }
    return parts
}
