// SPDX-License-Identifier: GPL-3.0-or-later
// True while a maximized or full-screen window hides this screen's wallpaper.
import QtQuick
import org.kde.taskmanager as TaskManager

Item {
    id: watcher

    property rect screenGeometry
    property bool covered: false

    function update() {
        for (let i = 0; i < tasks.count; i++) {
            const task = tasks.index(i, 0)
            if (tasks.data(task, TaskManager.AbstractTasksModel.IsMinimized))
                continue
            if (tasks.data(task, TaskManager.AbstractTasksModel.IsFullScreen)
                    || tasks.data(task, TaskManager.AbstractTasksModel.IsMaximized)) {
                covered = true
                return
            }
        }
        covered = false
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
