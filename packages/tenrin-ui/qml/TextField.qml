// A one-line text box: its label above, the text on the raised surface with
// a crisp 1 px edge that highlights in the active theme's accent while it has
// keyboard focus. Tab moves to the next box. Paste works as anywhere.
import QtQuick
import Tenrin.UI

FocusScope {
    id: field

    required property string label
    property alias text: input.text
    property alias echoMode: input.echoMode // TextInput.Password for a password
    property string placeholder: ""
    signal accepted()
    signal cancelled() // Esc

    function select(start, end) { input.select(start, end) }
    function selectAll() { input.selectAll() }

    implicitWidth: 240
    implicitHeight: column.implicitHeight
    activeFocusOnTab: true

    Column {
        id: column
        width: parent.width
        spacing: 4

        Label {
            width: parent.width
            kind: "meta"
            color: Look.secondary
            text: field.label
        }

        Rectangle {
            width: parent.width
            height: 40
            color: Look.raised
            border.width: 1
            border.color: input.activeFocus ? Look.focus : Look.boundary

            MouseArea { // a click anywhere in the box puts the cursor in it
                anchors.fill: parent
                cursorShape: Qt.IBeamCursor
                onClicked: input.forceActiveFocus()
            }

            TextInput {
                id: input
                Accessible.name: field.label
                anchors.fill: parent
                anchors.leftMargin: 12
                anchors.rightMargin: 12
                verticalAlignment: TextInput.AlignVCenter
                focus: true
                clip: true
                selectByMouse: true
                color: Look.foreground
                selectionColor: Look.textSelection
                selectedTextColor: Look.textSelectionText
                font.family: Look.uiFont
                font.pixelSize: Look.labelSize
                onAccepted: field.accepted()
                Keys.onEscapePressed: field.cancelled()

                Label {
                    anchors.fill: parent
                    visible: input.text === ""
                    kind: "label"
                    wrapMode: Text.NoWrap
                    elide: Text.ElideRight
                    color: Look.secondary
                    opacity: 0.65
                    text: field.placeholder
                }
            }
        }
    }
}
