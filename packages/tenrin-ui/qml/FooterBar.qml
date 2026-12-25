// Bottom chrome bar shared across Tenrin apps (matching Flea's footer):
// subtle mono status on the bottom-left, clickable key hints anchored
// bottom-right, on surfaceLow with a 1 px top hairline.
import QtQuick
import Tenrin.UI

Rectangle {
    id: bar

    property string statusText: ""
    property color statusColor: Look.secondary
    property real statusOpacity: 0.75
    property bool statusUppercase: false
    property string statusIcon: ""
    property color statusIconColor: Look.success
    property bool compact: false
    property bool showHints: true
    default property alias hints: hintRow.data

    implicitHeight: 32
    color: Look.surfaceLow

    WindowMover {}

    Rectangle {
        anchors.top: parent.top
        anchors.left: parent.left
        anchors.right: parent.right
        height: 1
        color: Look.boundary
    }

    Row {
        id: leftStatus
        anchors.left: parent.left
        anchors.leftMargin: bar.compact ? 12 : 16
        anchors.verticalCenter: parent.verticalCenter
        spacing: 8
        visible: bar.statusText !== ""

        Icon {
            visible: bar.statusIcon !== ""
            name: bar.statusIcon || "circle-check"
            size: 15
            colour: bar.statusIconColor
            anchors.verticalCenter: parent.verticalCenter
        }

        Text {
            anchors.verticalCenter: parent.verticalCenter
            text: bar.statusUppercase ? bar.statusText.toUpperCase() : bar.statusText
            color: bar.statusColor
            opacity: bar.statusOpacity
            font.family: Look.monoFont
            font.pixelSize: bar.statusUppercase ? 10 : 11
            font.letterSpacing: bar.statusUppercase ? 0.6 : 0
        }
    }

    Row {
        id: hintRow
        anchors.right: parent.right
        anchors.rightMargin: bar.compact ? 12 : 16
        anchors.verticalCenter: parent.verticalCenter
        spacing: bar.compact ? 14 : 20
        visible: bar.showHints
    }
}
