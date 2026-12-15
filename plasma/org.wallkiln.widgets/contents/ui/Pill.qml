// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import org.kde.kirigami as Kirigami

Rectangle {
    id: pill

    property string icon
    property string label
    property bool active: false
    default property alias extra: row.data
    signal clicked()
    signal secondary()
    signal wheeled(int steps)

    implicitWidth: Math.max(44, row.implicitWidth + 28)
    implicitHeight: 44
    radius: height / 2
    color: active || mouse.containsMouse ? "#66203040" : "#4d101820"
    border.color: "#33ffffff"

    Row {
        id: row

        anchors.centerIn: parent
        spacing: 8

        Kirigami.Icon {
            width: 18
            height: 18
            source: pill.icon
            isMask: true
            color: "white"
        }

        Text {
            visible: pill.label !== ""
            anchors.verticalCenter: parent.verticalCenter
            text: pill.label
            color: "white"
            font.pixelSize: 15
        }
    }

    MouseArea {
        id: mouse

        anchors.fill: parent
        hoverEnabled: true
        acceptedButtons: Qt.LeftButton | Qt.RightButton
        onClicked: event => event.button === Qt.RightButton ? pill.secondary() : pill.clicked()
        onWheel: event => pill.wheeled(event.angleDelta.y > 0 ? 1 : -1)
    }
}
