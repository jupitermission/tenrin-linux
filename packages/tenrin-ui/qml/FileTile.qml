// One file in a grid: a 120 × 75 picture of it (or its icon at 48 px,
// centred), and its name under it, wrapping to three lines. Chosen is the
// selection tint, the 2 px marker; the keyboard's place
// is the 2 px focus ring.
import QtQuick
import Tenrin.UI

Rectangle {
    id: tile

    required property string name
    property string iconName: "file"
    property bool accent: false
    property url picture: ""
    property bool chosen: false
    property bool ring: false
    property bool dimmed: false
    signal clicked()
    signal clickedWith(int modifiers)
    signal doubleClicked()
    signal contextMenu(real x, real y)

    implicitWidth: 136
    implicitHeight: 8 + 76 + 8 + 48 + 8
    color: chosen ? Look.selection : area.containsMouse ? Look.raised : "transparent"

    Accessible.role: Accessible.ListItem
    Accessible.name: name
    Accessible.selected: chosen

    Item {
        id: frame
        x: (parent.width - 120) / 2
        y: 8
        width: 120
        height: 75
        opacity: tile.dimmed ? 0.55 : 1

        Icon {
            anchors.centerIn: parent
            visible: shot.status !== Image.Ready
            name: tile.iconName
            size: 48
            colour: tile.dimmed ? Look.secondary : tile.chosen ? Look.foreground : Look.secondary
        }
        Image {
            id: shot
            anchors.fill: parent
            visible: status === Image.Ready
            source: tile.picture
            asynchronous: true
            fillMode: Image.PreserveAspectCrop
            sourceSize: Qt.size(256, 256)
            smooth: true
        }
        Rectangle {
            visible: shot.visible
            anchors.fill: parent
            color: "transparent"
            border.width: 1
            border.color: Look.raised
        }
    }

    Label {
        x: 8
        y: frame.y + frame.height + 8
        width: parent.width - 16
        kind: "meta"
        horizontalAlignment: Text.AlignHCenter
        wrapMode: Text.WrapAtWordBoundaryOrAnywhere
        maximumLineCount: 3
        elide: Text.ElideRight // the full name is in the list view and read aloud
        color: tile.dimmed ? Look.secondary : Look.foreground
        text: tile.name
    }

    Rectangle {
        visible: tile.chosen
        width: 2
        height: parent.height
        color: Look.focus
    }
    Rectangle {
        visible: tile.ring
        anchors.fill: parent
        color: "transparent"
        border.width: 2
        border.color: Look.focus
    }

    MouseArea {
        id: area
        anchors.fill: parent
        hoverEnabled: true
        acceptedButtons: Qt.LeftButton | Qt.RightButton
        onClicked: mouse => {
            if (mouse.button === Qt.RightButton) {
                tile.contextMenu(mouse.x, mouse.y)
                return
            }
            tile.clicked()
            tile.clickedWith(mouse.modifiers)
        }
        onDoubleClicked: mouse => { if (mouse.button === Qt.LeftButton) tile.doubleClicked() }
    }
}
