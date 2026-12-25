// One file in a list: its icon (or its picture), its name, then columns of
// details on the right (size, date…). Built on ListRow, so selection, hover
// and the focus ring look the same everywhere. The name wraps, never cut
// off. `compact` puts the details under the name, for narrow windows.
//
// details: [{ text: "4 KB", width: 72, right: true }, { text: "Today 18:40", width: 104 }]
import QtQuick
import Tenrin.UI

ListRow {
    id: row

    required property string name
    property string iconName: "file"   // a Lucide icon
    property bool accent: false        // its icon always in Jade (folders)
    property url picture: ""           // a small picture of it, over the icon once ready
    property var details: []
    property bool compact: false
    property bool dimmed: false        // there, but not to be picked

    readonly property color iconColour: dimmed ? Look.secondary : chosen ? Look.foreground : Look.secondary
    readonly property real detailsWidth: {
        let w = 0
        for (const d of details) w += d.width + 16
        return w
    }

    minimumHeight: 33
    verticalPadding: 6
    Accessible.name: [name].concat(details.map(d => d.text).filter(t => t)).join(", ")

    Item {
        id: body
        width: parent.width
        height: parent.height
        implicitHeight: row.compact ? title.implicitHeight + line.implicitHeight : Math.max(20, title.implicitHeight)

        Item {
            id: glyph
            width: 20
            height: 20
            y: row.compact ? (title.lineHeight - 20) / 2 + (parent.height - body.implicitHeight) / 2
                           : (parent.height - 20) / 2
            opacity: row.dimmed ? 0.55 : 1

            Icon {
                anchors.fill: parent
                visible: shot.status !== Image.Ready
                name: row.iconName
                size: 20
                colour: row.iconColour
            }
            Image {
                id: shot
                anchors.fill: parent
                visible: status === Image.Ready
                source: row.picture
                asynchronous: true
                fillMode: Image.PreserveAspectCrop
                sourceSize: Qt.size(128, 128)
                smooth: true
            }
            Rectangle { // a 1 px edge so a pale picture still has a shape
                visible: shot.visible
                anchors.fill: parent
                color: "transparent"
                border.width: 1
                border.color: Look.raised
            }
        }

        Label {
            id: title
            x: 32
            width: parent.width - x - (row.compact ? 0 : row.detailsWidth)
            y: row.compact ? (parent.height - body.implicitHeight) / 2 : (parent.height - height) / 2
            kind: "label"
            wrapMode: Text.WrapAtWordBoundaryOrAnywhere
            color: row.dimmed ? Look.secondary : row.labelColour
            text: row.name
        }

        // Narrow: the details under the name, joined.
        Label {
            id: line
            visible: row.compact
            x: 32
            y: title.y + title.height
            width: parent.width - x
            kind: "meta"
            color: Look.secondary
            text: row.details.map(d => d.text).filter(t => t).join(" · ")
        }

        Row {
            visible: !row.compact
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            spacing: 16
            Repeater {
                model: row.details
                Label {
                    required property var modelData
                    width: modelData.width
                    kind: "meta"
                    wrapMode: Text.NoWrap
                    elide: Text.ElideRight // a secondary column may be shortened
                    horizontalAlignment: modelData.right ? Text.AlignRight : Text.AlignLeft
                    color: Look.secondary
                    text: modelData.text
                }
            }
        }
    }
}
