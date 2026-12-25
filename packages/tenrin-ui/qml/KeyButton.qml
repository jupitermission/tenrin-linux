// A button that shows its key first: "Esc Cancel", "Enter Save". For the
// buttons of a box or a question. Three kinds:
//   plain     a 1 px edge
//   primary   filled with the foreground colour: what Enter does
//   danger    a 2 px Coral edge and Coral words, for what can't be undone
// (the words say it too: colour is never the only cue). Tab reaches it;
// Space or Enter presses it, and so does a click.
import QtQuick
import Tenrin.UI

Rectangle {
    id: button

    required property string keys
    required property string label
    property string kind: "plain"
    signal activated()

    readonly property color ink: kind === "primary" ? Look.window : kind === "danger" ? Look.error : Look.foreground

    implicitWidth: words.implicitWidth + 28
    implicitHeight: Math.max(32, words.implicitHeight + 12)
    color: kind === "primary" ? Look.foreground : area.containsMouse ? Look.raised : "transparent"
    border.width: kind === "danger" ? 2 : 1
    border.color: kind === "primary" ? Look.foreground : kind === "danger" ? Look.error : Look.boundary
    opacity: enabled ? 1 : 0.4
    activeFocusOnTab: true

    Accessible.role: Accessible.Button
    Accessible.name: `${label} (${keys})`
    Accessible.onPressAction: if (enabled) activated()

    Label {
        id: words
        anchors.centerIn: parent
        kind: "label"
        wrapMode: Text.NoWrap
        textFormat: Text.StyledText
        color: button.ink
        font.underline: area.containsMouse && button.kind !== "primary"
        // The key a little quieter than what it does.
        text: `<font color="${button.kind === "plain" ? Look.secondary : button.ink}">${button.keys}</font>&nbsp;&nbsp;${button.label}`
    }

    // Keyboard focus: a 2 px ring inside, in the focus colour; on the filled
    // button it sits inside its edge so it still shows.
    Rectangle {
        visible: button.activeFocus
        anchors.fill: parent
        anchors.margins: button.kind === "primary" ? 2 : 0
        color: "transparent"
        border.width: 2
        border.color: button.kind === "primary" ? Look.window : Look.focus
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
