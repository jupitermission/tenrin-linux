// One row of a list, matching Tenrin Command Bar: the row in use has a tint of
// the accent, or grey while the keyboard is somewhere else, and a row under the
// pointer is raised. Put the row's content inside it.
//
// Rows of a dense list (files) set a smaller `minimumHeight` and
// `verticalPadding`; lists where several rows can be chosen at once set
// `ring` to the row the keyboard is on.
//
// Give a list's rows one shared `pointer` (PointerMoves) and handle `pointed`
// by choosing the row: the list then has one highlight, not a second for hover.
import QtQuick
import Tenrin.UI

Rectangle {
    id: row

    property bool chosen: false     // where you are
    property bool keyboard: false   // the list has the keyboard focus
    property bool ring: chosen && keyboard // where the focus ring is drawn
    property PointerMoves pointer: null    // shared by the list's rows
    property int minimumHeight: 33
    property int verticalPadding: 6
    readonly property color labelColour: Look.foreground
    readonly property alias hovered: hover.containsMouse
    readonly property bool hoverLit: hovered && !pointer
    default property alias content: inside.data
    signal clicked()
    signal pointed()                           // the pointer moved onto or over it
    signal clickedWith(int modifiers)          // the same click, with Ctrl or Shift held
    signal doubleClicked()
    signal contextMenu(real x, real y)         // the right button

    // From what the content needs (its implicit heights), not where it sits:
    // content centred in the row moves with the row's height, so measuring
    // where it ends would chase itself (Qt's "binding loop").
    implicitHeight: {
        let tallest = 0
        for (const child of inside.children)
            if (child.visible) tallest = Math.max(tallest, child.implicitHeight)
        return Math.max(minimumHeight, tallest + 2 * verticalPadding)
    }
    color: chosen && keyboard ? Look.selection : chosen || hoverLit ? Look.raised : "transparent"

    Accessible.role: Accessible.ListItem
    Accessible.selected: chosen

    Item {
        id: inside
        anchors.fill: parent
        anchors.leftMargin: 16
        anchors.rightMargin: 16
    }

    // Subtle 1 px border on the keyboard's row, where several can be chosen.
    Rectangle {
        visible: row.ring
        anchors.fill: parent
        color: "transparent"
        border.width: 1
        border.color: Look.focus
        opacity: 0.45
    }

    MouseArea {
        id: hover
        anchors.fill: parent
        hoverEnabled: true
        acceptedButtons: Qt.LeftButton | Qt.RightButton
        function ask() {
            if (row.pointer && containsMouse && row.pointer.moved(hover, mouseX, mouseY))
                row.pointed()
        }
        onEntered: ask()
        onPositionChanged: ask()
        onClicked: mouse => {
            if (mouse.button === Qt.RightButton) {
                row.contextMenu(mouse.x, mouse.y)
                return
            }
            row.clicked()
            row.clickedWith(mouse.modifiers)
        }
        onDoubleClicked: mouse => {
            if (mouse.button === Qt.LeftButton)
                row.doubleClicked()
        }
    }
}
