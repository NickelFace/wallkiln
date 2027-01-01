# SPDX-FileCopyrightText: WallKiln Contributors
# SPDX-License-Identifier: GPL-3.0-or-later
#
# org.wallkiln.live: QML types for the Plasma plugin. LiveScene shows a scene
# drawn live by `wallkiln live` (a separate process) through a shared frame
# file; AudioSpectrum gives web pages the spectrum `wallkiln spectrum` measures,
# MediaNews what `wallkiln media` says about the media player and `wallkiln
# system` about the load of the computer.
# WebScene shows a page that wallkiln-web (also a separate process) draws.
# wallkiln-play: a wallpaper as a game in a window of its own (Play.qml).
# org.wallkiln.web: PageGuard, which lets web wallpapers reach the network but
# not the disk. Built only with Qt WebEngine's headers (qt6-webengine-dev);
# without it pages stay off the network and are drawn inside Plasma.
cmake_minimum_required(VERSION 3.21)
project(wallkiln_live LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_AUTOMOC ON)

find_package(Qt6 6.5 REQUIRED COMPONENTS Quick)
find_package(OpenGL REQUIRED COMPONENTS EGL)
qt_standard_project_setup()

qt_add_qml_module(wallkiln_live
    URI org.wallkiln.live
    VERSION 1.0
    PLUGIN_TARGET wallkiln_live
    OUTPUT_DIRECTORY ${CMAKE_BINARY_DIR}/qml/org/wallkiln/live
    SOURCES livescene.h livescene.cpp audiospectrum.h audiospectrum.cpp medianews.h medianews.cpp webscene.h webscene.cpp webframe.h keywatcher.h keywatcher.cpp
)
target_link_libraries(wallkiln_live PRIVATE Qt6::Quick OpenGL::EGL)

qt_add_executable(wallkiln-play play.cpp)
set_target_properties(wallkiln-play PROPERTIES RUNTIME_OUTPUT_DIRECTORY ${CMAKE_BINARY_DIR}/qml/org/wallkiln/live)
target_link_libraries(wallkiln-play PRIVATE Qt6::Quick)

find_package(Qt6 6.5 QUIET COMPONENTS WebEngineQuick)
if(Qt6WebEngineQuick_FOUND)
    qt_add_qml_module(wallkiln_web
        URI org.wallkiln.web
        VERSION 1.0
        PLUGIN_TARGET wallkiln_web
        OUTPUT_DIRECTORY ${CMAKE_BINARY_DIR}/qml/org/wallkiln/web
        SOURCES pageguard.h pageguard.cpp
    )
    target_link_libraries(wallkiln_web PRIVATE Qt6::Quick Qt6::WebEngineQuick)
    target_link_libraries(wallkiln-play PRIVATE Qt6::WebEngineQuick)
    target_compile_definitions(wallkiln-play PRIVATE WALLKILN_WEBENGINE)

    qt_add_executable(wallkiln-web web.cpp)
    set_target_properties(wallkiln-web PROPERTIES RUNTIME_OUTPUT_DIRECTORY ${CMAKE_BINARY_DIR}/qml/org/wallkiln/live)
    target_link_libraries(wallkiln-web PRIVATE Qt6::Quick Qt6::WebEngineQuick OpenGL::EGL)
else()
    message(STATUS "Qt WebEngine headers not found: web wallpapers stay off the network (install qt6-webengine-dev)")
endif()
