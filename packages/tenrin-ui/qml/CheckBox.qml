// A tick box and its words: "Always for Markdown". Checked is the box filled
// in Jade with a tick in it (the tick is the second cue). Click anywhere on
// it, or Space when it has the keyboard.
import QtQuick
import Tenrin.UI

Item {
    id: box

    required property string label
    property bool checked: false
    property string kind: "label"   // the Label size of its words
    signal toggled(bool checked)

    function toggle() {
        checked = !checked
        toggled(checked)
    }

    implicitWidth: 16 + 8 + words.implicitWidth
    implicitHeight: Math.max(24, words.implicitHeight)
    activeFocusOnTab: true

    Accessible.role: Accessible.CheckBox
    Accessible.name: label
    Accessible.checkable: true
    Accessible.checked: checked
    Accessible.onToggleAction: toggle()
    Accessible.onPressAction: toggle()

    Rectangle {
        id: square
        width: 16
        height: 16
        anchors.verticalCenter: parent.verticalCenter
        color: box.checked ? Look.inUse : "transparent"
        border.width: 2
        border.color: box.checked ? Look.inUse : Look.boundary

        // The tick: two strokes, square-ended.
        Item {
            visible: box.checked
            anchors.fill: parent
            Rectangle {
                x: 3; y: 7; width: 5; height: 2
                color: Look.window
                rotation: 45
                transformOrigin: Item.Left
            }
            Rectangle {
                x: 6; y: 10; width: 8; height: 2
                color: Look.window
                rotation: -50
                transformOrigin: Item.Left
            }
        }
    }

    Label {
        id: words
        x: 24
        width: parent.width - 24
        anchors.verticalCenter: parent.verticalCenter
        kind: box.kind
        text: box.label
        font.underline: area.containsMouse
    }

    Rectangle {
        visible: box.activeFocus
        x: -4; y: -2
        width: parent.width + 8
        height: parent.height + 4
        color: "transparent"
        border.width: 2
        border.color: Look.focus
    }

    Keys.onSpacePressed: toggle()

    MouseArea {
        id: area
        anchors.fill: parent
        hoverEnabled: true
        cursorShape: Qt.PointingHandCursor
        onClicked: box.toggle()
    }
}
