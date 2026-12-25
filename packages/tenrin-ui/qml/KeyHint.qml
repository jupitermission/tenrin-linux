// A key and what it does, for the row of hints along the bottom of a window.
// It's also a button: a click does what the key does, so nothing is
// keyboard-only. Hover underlines it.
import QtQuick
import Tenrin.UI

Item {
    id: hint

    required property string keys   // "Space", "+"
    property string action: ""      // "Pause"; none for a key that speaks for itself
    property string name: action    // for screen readers, when there's no action shown
    signal activated()

    // A click area of at least 24 × 24 px.
    implicitWidth: Math.max(24, words.implicitWidth)
    implicitHeight: Math.max(24, words.implicitHeight)

    Accessible.role: Accessible.Button
    Accessible.name: `${name} (${keys})`
    Accessible.onPressAction: hint.activated()

    Row {
        id: words
        anchors.centerIn: parent
        spacing: 6

        Text {
            anchors.verticalCenter: parent.verticalCenter
            text: hint.keys
            color: area.containsMouse ? Look.inUse : Look.foreground
            font.family: Look.monoFont
            font.pixelSize: Math.max(11, Look.metaSize - 1)
            font.weight: Font.Medium
            font.underline: area.containsMouse
        }

        Label {
            visible: hint.action !== ""
            anchors.verticalCenter: parent.verticalCenter
            kind: "meta"
            wrapMode: Text.NoWrap
            color: area.containsMouse ? Look.inUse : Look.secondary
            font.underline: area.containsMouse
            text: hint.action
        }
    }

    MouseArea {
        id: area
        anchors.fill: parent
        hoverEnabled: true
        cursorShape: Qt.PointingHandCursor
        onClicked: hint.activated()
    }
}
