// Tenrin Command Bar: draggable floating square command bar replacing the
// traditional desktop menu. Uses Tenrin.UI live Noctalia theme tokens and
// monochrome Lucide icons.
pragma ComponentBehavior: Bound
import QtQuick
import Tenrin.UI
import Tenrin.CommandBar

Window {
    id: window

    width: 640
    height: 550
    minimumWidth: 440
    minimumHeight: 360
    visible: false
    flags: Qt.Window | Qt.FramelessWindowHint
    title: "Tenrin Command Bar"
    color: Look.window

    property bool hadFocus: false

    function focusSearch() {
        list.currentIndex = 0
        searchInput.forceActiveFocus()
        searchInput.cursorPosition = searchInput.text.length
    }

    onVisibleChanged: {
        if (!visible) {
            hadFocus = false
            list.pointer.forget()
        }
    }

    onActiveChanged: {
        if (active) {
            hadFocus = true
            searchInput.forceActiveFocus()
        } else if (hadFocus && visible && !CommandBar.stayOpen) {
            CommandBar.requestHide()
        }
    }

    Connections {
        target: CommandBar
        function onQueryChanged() {
            if (searchInput.text !== CommandBar.query) {
                searchInput.text = CommandBar.query
                searchInput.cursorPosition = searchInput.text.length
            }
        }
        function onResultsChanged() {
            list.currentIndex = CommandBar.results.length > 0 ? 0 : -1
        }
    }

    readonly property var currentItem: (list.currentIndex >= 0 && list.currentIndex < CommandBar.results.length)
        ? CommandBar.results[list.currentIndex] : null

    // Moves the window, by a press on it.
    component DragArea: MouseArea {
        acceptedButtons: Qt.LeftButton
        cursorShape: Qt.SizeAllCursor
        onPressed: {
            searchInput.forceActiveFocus()
            window.startSystemMove()
        }
    }

    // Top search & drag header strip (56 px). It moves the window, the search
    // field too while it's empty; with text in it, a drag there selects.
    Item {
        id: header
        anchors.top: parent.top
        anchors.left: parent.left
        anchors.right: parent.right
        height: 56

        DragArea { anchors.fill: parent }

        Icon {
            id: leadIcon
            anchors.left: parent.left
            anchors.leftMargin: 18
            anchors.verticalCenter: parent.verticalCenter
            name: CommandBar.modeIcon
            colour: Look.focus
            size: 20
        }

        TextInput {
            id: searchInput
            anchors.left: leadIcon.right
            anchors.leftMargin: 14
            anchors.right: badgeRow.left
            anchors.rightMargin: 12
            anchors.verticalCenter: parent.verticalCenter
            height: 36
            verticalAlignment: TextInput.AlignVCenter
            color: Look.foreground
            selectionColor: Look.textSelection
            selectedTextColor: Look.textSelectionText
            font.family: Look.uiFont
            font.pixelSize: Look.bodySize
            clip: true
            text: CommandBar.query
            onTextEdited: CommandBar.query = text

            Label {
                anchors.fill: parent
                visible: searchInput.text.length === 0
                kind: "body"
                color: Look.secondary
                opacity: 0.65
                wrapMode: Text.NoWrap
                elide: Text.ElideRight
                text: "Search apps, files, maths, commands…"
            }

            DragArea {
                anchors.fill: parent
                visible: searchInput.text.length === 0
            }

            Keys.onPressed: event => {
                const k = event.key
                const ctrl = (event.modifiers & Qt.ControlModifier) !== 0
                const shift = (event.modifiers & Qt.ShiftModifier) !== 0

                if (k === Qt.Key_Escape) {
                    CommandBar.requestHide()
                    event.accepted = true
                } else if (k === Qt.Key_Down || (ctrl && (k === Qt.Key_N || k === Qt.Key_J))) {
                    if (list.count > 0)
                        list.currentIndex = (list.currentIndex + 1) % list.count
                    event.accepted = true
                } else if (k === Qt.Key_Up || (ctrl && (k === Qt.Key_P || k === Qt.Key_K))) {
                    if (list.count > 0)
                        list.currentIndex = list.currentIndex <= 0 ? list.count - 1 : list.currentIndex - 1
                    event.accepted = true
                } else if (k === Qt.Key_PageDown) {
                    if (list.count > 0)
                        list.currentIndex = Math.min(list.count - 1, list.currentIndex + 6)
                    event.accepted = true
                } else if (k === Qt.Key_PageUp) {
                    if (list.count > 0)
                        list.currentIndex = Math.max(0, list.currentIndex - 6)
                    event.accepted = true
                } else if (k === Qt.Key_Return || k === Qt.Key_Enter) {
                    if (list.currentIndex >= 0)
                        CommandBar.activate(list.currentIndex, shift)
                    event.accepted = true
                } else if (k === Qt.Key_Tab) {
                    if (window.currentItem && window.currentItem.completeText) {
                        CommandBar.complete(list.currentIndex)
                    } else if (list.count > 0) {
                        list.currentIndex = (list.currentIndex + 1) % list.count
                    }
                    event.accepted = true
                } else if (ctrl && (k === Qt.Key_U || k === Qt.Key_L)) {
                    CommandBar.query = ""
                    event.accepted = true
                }
            }
        }

        Row {
            id: badgeRow
            anchors.right: parent.right
            anchors.rightMargin: 14
            anchors.verticalCenter: parent.verticalCenter
            spacing: 10

            // Compact square mode badge (clicking toggles Help when in MENU).
            Rectangle {
                id: modePill
                height: 24
                width: Math.max(50, badgeText.implicitWidth + 16)
                color: Look.raised
                border.width: 1
                border.color: Look.boundary
                anchors.verticalCenter: parent.verticalCenter

                Text {
                    id: badgeText
                    anchors.centerIn: parent
                    text: CommandBar.busy ? "…" : CommandBar.modeBadge
                    color: Look.secondary
                    font.family: "JetBrains Mono"
                    font.pixelSize: 11
                    font.weight: Font.Medium
                }

                MouseArea {
                    anchors.fill: parent
                    cursorShape: Qt.PointingHandCursor
                    onClicked: {
                        CommandBar.query = CommandBar.query === "?" ? "" : "?"
                        searchInput.forceActiveFocus()
                    }
                }
            }

            // Subtle close button for mouse users.
            Item {
                width: 24
                height: 24
                anchors.verticalCenter: parent.verticalCenter

                Icon {
                    anchors.centerIn: parent
                    name: "x"
                    size: 16
                    colour: closeMouse.containsMouse ? Look.foreground : Look.secondary
                }

                MouseArea {
                    id: closeMouse
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    onClicked: CommandBar.requestHide()
                }
            }
        }

        Rectangle {
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.bottom: parent.bottom
            height: 1
            color: Look.boundary
        }
    }

    // Results list
    ListView {
        id: list
        anchors.top: header.bottom
        anchors.bottom: footer.top
        anchors.left: parent.left
        anchors.right: parent.right
        topMargin: 4
        bottomMargin: 4
        clip: true
        boundsBehavior: Flickable.StopAtBounds
        highlightMoveDuration: 0
        keyNavigationEnabled: false
        model: CommandBar.results
        onCurrentIndexChanged: {
            if (currentIndex >= 0)
                positionViewAtIndex(currentIndex, ListView.Contain)
        }
        Accessible.role: Accessible.List
        Accessible.name: "Command Bar results"
        // One highlight, wherever the keys or the pointer last went.
        readonly property PointerMoves pointer: PointerMoves {}

        delegate: Item {
            id: rowRoot
            required property var modelData
            required property int index

            readonly property bool selected: ListView.isCurrentItem

            width: list.width
            height: 50

            Rectangle {
                anchors.fill: parent
                color: rowRoot.selected ? Look.selection : "transparent"
            }

            // 2 px active accent leading bar on the selected row.
            Rectangle {
                visible: rowRoot.selected
                width: 2
                height: parent.height
                color: Look.focus
            }

            // Leading monochrome Lucide icon, emoji glyph, or hex colour swatch.
            Item {
                id: iconSlot
                anchors.left: parent.left
                anchors.leftMargin: 18
                anchors.verticalCenter: parent.verticalCenter
                width: 22
                height: 22

                Rectangle {
                    visible: rowRoot.modelData.swatchColor !== ""
                    anchors.centerIn: parent
                    width: 18
                    height: 18
                    color: rowRoot.modelData.swatchColor || "transparent"
                    border.width: 1
                    border.color: Look.boundary
                }

                Text {
                    visible: rowRoot.modelData.glyph !== "" && rowRoot.modelData.swatchColor === ""
                    anchors.centerIn: parent
                    text: rowRoot.modelData.glyph
                    color: Look.foreground
                    font.pixelSize: 18
                }

                Icon {
                    visible: rowRoot.modelData.icon !== "" && rowRoot.modelData.glyph === "" && rowRoot.modelData.swatchColor === ""
                    anchors.centerIn: parent
                    name: rowRoot.modelData.icon || "circle-dot"
                    size: 20
                    colour: rowRoot.selected ? Look.foreground : Look.secondary
                }
            }

            Column {
                anchors.left: iconSlot.right
                anchors.leftMargin: 14
                anchors.right: catTag.left
                anchors.rightMargin: 12
                anchors.verticalCenter: parent.verticalCenter
                spacing: 2

                Label {
                    width: parent.width
                    kind: "label"
                    font.pixelSize: Look.labelSize
                    font.weight: Font.Medium
                    wrapMode: Text.NoWrap
                    elide: Text.ElideRight
                    color: Look.foreground
                    text: rowRoot.modelData.title
                }

                Label {
                    width: parent.width
                    visible: rowRoot.modelData.subtitle !== ""
                    kind: "meta"
                    wrapMode: Text.NoWrap
                    elide: Text.ElideRight
                    color: Look.secondary
                    text: rowRoot.modelData.subtitle
                }
            }

            Text {
                id: catTag
                anchors.right: parent.right
                anchors.rightMargin: 18
                anchors.verticalCenter: parent.verticalCenter
                text: rowRoot.modelData.category
                color: Look.secondary
                opacity: 0.7
                font.family: "JetBrains Mono"
                font.pixelSize: 11
            }

            MouseArea {
                id: rowMouse
                anchors.fill: parent
                hoverEnabled: true
                cursorShape: Qt.PointingHandCursor
                function ask() {
                    if (containsMouse && list.pointer.moved(rowMouse, mouseX, mouseY))
                        list.currentIndex = rowRoot.index
                }
                onEntered: ask()
                onPositionChanged: ask()
                onClicked: mouse => {
                    list.currentIndex = rowRoot.index
                    const shift = (mouse.modifiers & Qt.ShiftModifier) !== 0
                    CommandBar.activate(rowRoot.index, shift)
                }
            }
        }

        // Empty query-miss state.
        Column {
            anchors.centerIn: parent
            width: parent.width - 64
            spacing: 6
            visible: list.count === 0 && !CommandBar.busy

            Label {
                width: parent.width
                horizontalAlignment: Text.AlignHCenter
                kind: "label"
                color: Look.foreground
                text: "Nothing matched"
            }

            Label {
                width: parent.width
                horizontalAlignment: Text.AlignHCenter
                kind: "meta"
                color: Look.secondary
                text: "Type ? to see all commands, prefixes and live examples."
            }
        }
    }

    // The footer moves the window too, around its key hints.
    DragArea { anchors.fill: footer }

    // Footer bar (32 px): shared Tenrin.UI FooterBar with status bottom-left
    // and context-aware clickable key hints anchored bottom-right.
    FooterBar {
        id: footer
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        height: 32
        statusText: CommandBar.statusMessage !== "" ? CommandBar.statusMessage
            : (CommandBar.results.length === 1 ? "1 result" : `${CommandBar.results.length} results`)
        statusColor: CommandBar.statusMessage !== "" ? Look.foreground : Look.secondary
        statusOpacity: CommandBar.statusMessage !== "" ? 1.0 : 0.75
        statusIcon: CommandBar.statusMessage !== "" ? "circle-check" : ""
        statusIconColor: Look.success
        showHints: CommandBar.statusMessage === ""

        KeyHint {
            visible: window.currentItem !== null
            keys: "Enter"
            action: (window.currentItem && window.currentItem.enterLabel) ? window.currentItem.enterLabel : "Open"
            onActivated: CommandBar.activate(list.currentIndex, false)
        }

        KeyHint {
            visible: window.currentItem !== null && window.currentItem.shiftEnterLabel !== ""
            keys: "Shift+Enter"
            action: window.currentItem ? window.currentItem.shiftEnterLabel : ""
            onActivated: CommandBar.activate(list.currentIndex, true)
        }

        KeyHint {
            visible: window.currentItem !== null && window.currentItem.completeText !== ""
            keys: "Tab"
            action: "Complete"
            onActivated: CommandBar.complete(list.currentIndex)
        }

        KeyHint {
            visible: CommandBar.query !== "?"
            keys: "?"
            action: "All commands"
            onActivated: {
                CommandBar.query = "?"
                searchInput.forceActiveFocus()
            }
        }

        KeyHint {
            keys: "Esc"
            action: "Close"
            onActivated: CommandBar.requestHide()
        }
    }
}
