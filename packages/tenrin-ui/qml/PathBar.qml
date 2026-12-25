// Where you are, along the top of a window: Back and Up, then the path as
// parts you can click, then the window's own tools (put inside it). When the
// path is too long it shortens from the left with "…", so where you are
// always shows. `editing` swaps the parts for a text box to type a path in.
//
// crumbs: [{ name: "Home", path: "/home/you" }, { name: "Documents", path: … }]
import QtQuick
import Tenrin.UI

Rectangle {
    id: bar

    property var crumbs: []
    property bool canGoBack: false
    property bool canGoUp: true
    property bool editing: false
    property string editText: ""
    property string backKeys: "Alt Left"
    property string upKeys: "Backspace"
    default property alias tools: toolRow.data
    signal back()
    signal up()
    signal crumbClicked(string path)
    signal typed(string text)
    signal editCancelled()

    function startEditing(text) {
        editText = text
        editing = true
        field.text = text
        field.selectAll()
        field.forceActiveFocus()
    }

    implicitHeight: 48
    color: Look.window

    Rectangle { // the line under it
        anchors.bottom: parent.bottom
        width: parent.width
        height: 1
        color: Look.raised
    }

    Row {
        id: start
        x: 12
        anchors.verticalCenter: parent.verticalCenter
        spacing: 4
        IconButton {
            icon: "arrow-left"; name: "Back"; keys: bar.backKeys
            enabled: bar.canGoBack
            onActivated: bar.back()
        }
        IconButton {
            icon: "arrow-up"; name: "Up"; keys: bar.upKeys
            enabled: bar.canGoUp
            onActivated: bar.up()
        }
    }

    Row {
        id: toolRow
        anchors.right: parent.right
        anchors.rightMargin: 12
        anchors.verticalCenter: parent.verticalCenter
        spacing: 4
    }

    // The parts of the path, measured so the ones that fit are shown, last first.
    Item {
        id: path
        anchors.left: start.right
        anchors.leftMargin: 8
        anchors.right: toolRow.left
        anchors.rightMargin: 8
        height: parent.height
        visible: !bar.editing
        clip: true

        readonly property real gap: 4 + 14 + 4 // between parts: a chevron and its spacing
        readonly property int first: {
            const n = measure.count === bar.crumbs.length ? n_ : 0
            const room = width - 8
            let total = 0
            for (let i = 0; i < n; ++i)
                total += measure.itemAt(i).implicitWidth + (i > 0 ? gap : 0)
            if (total <= room)
                return 0
            // Too long: keep as many of the last parts as fit after "… ›".
            let used = 0
            for (let i = n - 1; i >= 0; --i) {
                used += measure.itemAt(i).implicitWidth + (i < n - 1 ? gap : 0)
                if (used + ellipsis.implicitWidth + gap > room)
                    return Math.min(n - 1, i + 1)
            }
            return 0
        }
        readonly property int n_: bar.crumbs.length

        Row { // measuring only
            visible: false
            Repeater {
                id: measure
                model: bar.crumbs
                Label {
                    required property var modelData
                    required property int index
                    kind: "label"
                    wrapMode: Text.NoWrap
                    font.weight: index === bar.crumbs.length - 1 ? Font.DemiBold : Font.Normal
                    text: modelData.name
                }
            }
        }

        Row {
            x: 8
            anchors.verticalCenter: parent.verticalCenter
            spacing: 4

            Label {
                id: ellipsis
                visible: path.first > 0
                kind: "label"
                wrapMode: Text.NoWrap
                color: Look.secondary
                text: "…"
                anchors.verticalCenter: parent.verticalCenter
            }
            Icon {
                visible: path.first > 0
                name: "chevron-right"; size: 14; colour: Look.secondary
                anchors.verticalCenter: parent.verticalCenter
            }

            Repeater {
                model: bar.crumbs
                Row {
                    id: crumb
                    required property var modelData
                    required property int index
                    readonly property bool last: index === bar.crumbs.length - 1
                    visible: index >= path.first
                    spacing: 4
                    anchors.verticalCenter: parent ? parent.verticalCenter : undefined

                    Label {
                        kind: "label"
                        wrapMode: Text.NoWrap
                        anchors.verticalCenter: parent.verticalCenter
                        color: crumb.last ? Look.foreground : area.containsMouse ? Look.inUse : Look.secondary
                        font.weight: crumb.last ? Font.DemiBold : Font.Normal
                        font.underline: area.containsMouse && !crumb.last
                        text: crumb.modelData.name
                        Accessible.role: crumb.last ? Accessible.StaticText : Accessible.Button
                        Accessible.name: crumb.last ? `In ${crumb.modelData.name}` : `Go to ${crumb.modelData.name}`
                        Accessible.onPressAction: bar.crumbClicked(crumb.modelData.path)
                        MouseArea {
                            id: area
                            anchors.fill: parent
                            anchors.margins: -4
                            enabled: !crumb.last
                            hoverEnabled: true
                            cursorShape: Qt.PointingHandCursor
                            onClicked: bar.crumbClicked(crumb.modelData.path)
                        }
                    }
                    Icon {
                        visible: !crumb.last
                        name: "chevron-right"; size: 14; colour: Look.secondary
                        anchors.verticalCenter: parent.verticalCenter
                    }
                }
            }
        }

        MouseArea { // a click on the empty part of the bar types a path
            z: -1
            anchors.fill: parent
            onDoubleClicked: bar.startEditing(bar.crumbs.length ? bar.crumbs[bar.crumbs.length - 1].path : "")
        }
    }

    // Typing a path (Ctrl L): Enter goes, Esc puts the parts back.
    Rectangle {
        visible: bar.editing
        anchors.left: start.right
        anchors.leftMargin: 8
        anchors.right: toolRow.left
        anchors.rightMargin: 8
        anchors.verticalCenter: parent.verticalCenter
        height: 32
        color: Look.field
        border.width: 2
        border.color: Look.focus

        TextInput {
            id: field
            anchors.fill: parent
            anchors.leftMargin: 10
            anchors.rightMargin: 10
            verticalAlignment: TextInput.AlignVCenter
            clip: true
            selectByMouse: true
            color: Look.foreground
            selectionColor: Look.textSelection
            selectedTextColor: Look.textSelectionText
            font.family: Look.uiFont
            font.pixelSize: Look.labelSize
            Accessible.role: Accessible.EditableText
            Accessible.name: "Go to a folder"
            Keys.onReturnPressed: { bar.editing = false; bar.typed(text) }
            Keys.onEnterPressed: { bar.editing = false; bar.typed(text) }
            Keys.onEscapePressed: { bar.editing = false; bar.editCancelled() }
            onActiveFocusChanged: if (!activeFocus && bar.editing) { bar.editing = false; bar.editCancelled() }
        }
    }
}
