# SPDX-FileCopyrightText: WallKiln Contributors
# SPDX-License-Identifier: GPL-3.0-or-later
#
# org.wallkiln.live: QML types for the Plasma plugin. LiveScene shows a scene
# drawn live by `wallkiln live` (a separate process) through a shared frame
# file; AudioSpectrum gives web pages the spectrum `wallkiln spectrum` measures,
# MediaNews what `wallkiln media` says about the media player.
cmake_minimum_required(VERSION 3.21)
project(wallkiln_live LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_AUTOMOC ON)

find_package(Qt6 6.5 REQUIRED COMPONENTS Quick)
qt_standard_project_setup()

qt_add_qml_module(wallkiln_live
    URI org.wallkiln.live
    VERSION 1.0
    PLUGIN_TARGET wallkiln_live
    OUTPUT_DIRECTORY ${CMAKE_BINARY_DIR}/qml/org/wallkiln/live
    SOURCES livescene.h livescene.cpp audiospectrum.h audiospectrum.cpp medianews.h medianews.cpp
)
target_link_libraries(wallkiln_live PRIVATE Qt6::Quick)
