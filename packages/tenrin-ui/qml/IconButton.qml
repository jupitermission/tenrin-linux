// A square 32 px button with one Lucide icon, for a toolbar: Back, Up,
// List, Grid, Find. `on` marks the one in use (the selection tint and the
// icon in Jade: two cues). Its name, and its key, are for screen readers and
// the pointer's tooltip. Tab reaches it; Space or Enter presses it.
import QtQuick
import Tenrin.UI

Rectangle {
    id: button

    required property string icon
    required property string name     // "Back"
    property string keys: ""           // "Alt Left"
    property bool on: false
    signal activated()

    implicitWidth: 32
    implicitHeight: 32
    color: on ? Look.selection : area.containsMouse && enabled ? Look.raised : "transparent"
    opacity: enabled ? 1 : 0.4
    activeFocusOnTab: true

    Accessible.role: Accessible.Button
    Accessible.name: keys ? `${name} (${keys})` : name
    Accessible.checked: on
    Accessible.onPressAction: if (enabled) activated()

    Icon {
        anchors.centerIn: parent
        name: button.icon
        size: 16
        colour: button.on || (area.containsMouse && button.enabled) ? Look.inUse : Look.secondary
    }

    Rectangle {
        visible: button.activeFocus
        anchors.fill: parent
        color: "transparent"
        border.width: 2
        border.color: Look.focus
    }

    Keys.onPressed: event => {
        if (event.key === Qt.Key_Space || event.key === Qt.Key_Return || event.key === Qt.Key_Enter) {
            if (enabled) activated()
            event.accepted = true
        }
    }

    MouseArea {
        id: area
        anchors.fill: parent
        hoverEnabled: true
        cursorShape: Qt.PointingHandCursor
        onClicked: if (button.enabled) button.activated()
    }
}
