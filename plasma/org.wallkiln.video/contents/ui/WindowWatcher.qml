// SPDX-License-Identifier: GPL-3.0-or-later
// What the windows on this screen are like: whether one has the keyboard, is maximized or fills the screen,
// and which programs those are, for WallKiln's rules.
import QtQuick
import org.kde.taskmanager as TaskManager

Item {
    id: watcher

    property rect screenGeometry
    property bool focused: false
    property bool maximized: false
    property bool fullscreen: false
    // The windows that are any of these, as JSON for `wallkiln windows-seen`.
    property string windows: "[]"

    function update() {
        let front = false, large = false, full = false
        const found = []
        for (let i = 0; i < tasks.count; i++) {
            const task = tasks.index(i, 0)
            if (tasks.data(task, TaskManager.AbstractTasksModel.IsMinimized))
                continue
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
        maximized = large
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

        onDataChanged: watcher.update()
        onCountChanged: watcher.update()
        onModelReset: watcher.update()
    }

    Component.onCompleted: update()
}
