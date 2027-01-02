// SPDX-License-Identifier: GPL-3.0-or-later
// What the windows on this screen are like: whether one has the keyboard, is maximized or fills the screen,
// and which programs those are, for WallKiln's rules.
import QtQuick
import org.kde.taskmanager as TaskManager
import "Cover.js" as Cover

Item {
    id: watcher

    property rect screenGeometry
    property bool focused: false
    property bool maximized: false
    property bool fullscreen: false
    // What panels cover at each side, [top, right, bottom, left]: windows leave it free.
    property var insets: [0, 0, 0, 0]
    // The windows that are any of these, as JSON for `wallkiln windows-seen`.
    property string windows: "[]"

    function update() {
        let front = false, large = false, full = false
        const places = []
        const found = []
        for (let i = 0; i < tasks.count; i++) {
            const task = tasks.index(i, 0)
            if (tasks.data(task, TaskManager.AbstractTasksModel.IsMinimized))
                continue
            const at = tasks.data(task, TaskManager.AbstractTasksModel.Geometry)
            if (at && at.width > 0 && at.height > 0)
                places.push(at)
            const one = {
                // Nothing that a shell would read as more than text.
                app: String(tasks.data(task, TaskManager.AbstractTasksModel.AppId) || "").replace(/[^A-Za-z0-9._-]/g, ""),
                pid: Number(tasks.data(task, TaskManager.AbstractTasksModel.AppPid)) || 0,
                focused: tasks.data(task, TaskManager.AbstractTasksModel.IsActive) === true,
                maximized: tasks.data(task, TaskManager.AbstractTasksModel.IsMaximized) === true,
                fullscreen: tasks.data(task, TaskManager.AbstractTasksModel.IsFullScreen) === true
            }
            if (!one.focused && !one.maximized && !one.fullscreen)
                continue
            front = front || one.focused
            large = large || one.maximized
            full = full || one.fullscreen
            found.push(one)
        }
        focused = front
        // Several windows that hide the wallpaper together are as one that does.
        maximized = large || Cover.covered(Cover.within(screenGeometry, insets), places)
        fullscreen = full
        windows = JSON.stringify(found)
    }

    TaskManager.VirtualDesktopInfo { id: desktop }
    TaskManager.ActivityInfo { id: activity }

    TaskManager.TasksModel {
        id: tasks

        groupMode: TaskManager.TasksModel.GroupDisabled
        screenGeometry: watcher.screenGeometry
        virtualDesktop: desktop.currentDesktop
        activity: activity.currentActivity
        filterByScreen: true
        filterByVirtualDesktop: true
        filterByActivity: true

        // A window that is moved says so many times.
        onDataChanged: Qt.callLater(watcher.update)
        onCountChanged: watcher.update()
        onModelReset: watcher.update()
    }

    onInsetsChanged: update()
    onScreenGeometryChanged: update()
    Component.onCompleted: update()
}
