// A menu of actions, each with its key shown on the right, drawn inside the
// window (never a popup over another app). Entries are plain objects:
//   { text: "Rename", keys: "F2" }
//   { text: "Open with", more: true }          leads to another menu (›)
//   { text: "Always for Markdown", check: true, checked: false }
//   { separator: true }
//   { text: "Paste", keys: "Ctrl V", enabled: false }
// ↑ ↓ move, Enter or → chooses, ← or Esc goes back, Space ticks a tick box.
// The pointer chooses too. Long menus scroll.
import QtQuick
import Tenrin.UI

FocusScope {
    id: menu

    property var entries: []
    property int current: firstUsable()
    property int maxHeight: 420
    property string name: "Menu"
    signal triggered(int index)
    signal checkToggled(int index, bool checked)
    signal back()

    implicitWidth: 230
    implicitHeight: Math.min(list.contentHeight + 10, maxHeight)
    width: implicitWidth
    height: implicitHeight

    Accessible.role: Accessible.PopupMenu
    Accessible.name: name

    function usable(i) {
        const e = entries[i]
        return e && !e.separator && e.enabled !== false
    }
    function firstUsable() {
        for (let i = 0; i < entries.length; ++i)
            if (usable(i)) return i
        return -1
    }
    function move(step) {
        let i = current
        for (let n = 0; n < entries.length; ++n) {
            i = (i + step + entries.length) % entries.length
            if (usable(i)) { current = i; list.positionViewAtIndex(i, ListView.Contain); return }
        }
    }
    function choose(i) {
        if (!usable(i)) return
        if (entries[i].check) {
            const now = !(entries[i].checked === true)
            entries[i].checked = now
            entries = entries.slice() // redraw
            checkToggled(i, now)
            return
        }
        triggered(i)
    }

    onEntriesChanged: if (!usable(current)) current = firstUsable()

    Rectangle {
        anchors.fill: parent
        color: Look.raised
        border.width: 1
        border.color: Look.boundary
    }

    ListView {
        id: list
        anchors.fill: parent
        anchors.margins: 1
        anchors.topMargin: 5
        anchors.bottomMargin: 5
        clip: true
        model: menu.entries
        interactive: contentHeight > height
        boundsBehavior: Flickable.StopAtBounds
        highlightMoveDuration: 0
        currentIndex: menu.current

        delegate: Item {
            id: entry
            required property var modelData
            required property int index
            readonly property bool here: index === menu.current
            readonly property bool usable: !modelData.separator && modelData.enabled !== false
            width: ListView.view.width
            height: modelData.separator ? 9 : Math.max(33, words.implicitHeight + 10)

            Accessible.role: modelData.check ? Accessible.CheckBox : Accessible.MenuItem
            Accessible.name: modelData.separator ? "" : (modelData.keys ? `${modelData.text} (${modelData.keys})` : modelData.text)
            Accessible.checkable: modelData.check === true
            Accessible.checked: modelData.checked === true
            Accessible.selected: here

            Rectangle {
                visible: entry.modelData.separator === true
                anchors.verticalCenter: parent.verticalCenter
                width: parent.width
                height: 1
                color: Look.boundary
            }

            Rectangle {
                visible: !entry.modelData.separator
                anchors.fill: parent
                color: entry.here && entry.usable ? Look.selection : "transparent"
                Rectangle { // the marker where you are
                    visible: entry.here && entry.usable
                    width: 2
                    height: parent.height
                    color: Look.focus
                }
            }

            Item {
                visible: !entry.modelData.separator
                anchors.fill: parent
                anchors.leftMargin: 12
                anchors.rightMargin: 12
                opacity: entry.usable ? 1 : 0.45

                // A tick box entry: the box, then its words.
                Rectangle {
                    id: tick
                    visible: entry.modelData.check === true
                    width: 16; height: 16
                    anchors.verticalCenter: parent.verticalCenter
                    color: entry.modelData.checked ? Look.inUse : "transparent"
                    border.width: 2
                    border.color: entry.modelData.checked ? Look.inUse : Look.boundary
                    Item {
                        visible: entry.modelData.checked === true
                        anchors.fill: parent
                        Rectangle { x: 3; y: 7; width: 5; height: 2; color: Look.window; rotation: 45; transformOrigin: Item.Left }
                        Rectangle { x: 6; y: 10; width: 8; height: 2; color: Look.window; rotation: -50; transformOrigin: Item.Left }
                    }
                }

                Label {
                    id: words
                    x: tick.visible ? 24 : 0
                    width: parent.width - x - keys.implicitWidth - (keys.text ? 16 : 0)
                    anchors.verticalCenter: parent.verticalCenter
                    kind: entry.modelData.check ? "meta" : "label"
                    text: entry.modelData.text || ""
                    color: Look.foreground
                }
                Label {
                    id: keys
                    anchors.right: parent.right
                    anchors.verticalCenter: parent.verticalCenter
                    kind: "meta"
                    wrapMode: Text.NoWrap
                    color: Look.secondary
                    text: entry.modelData.more ? "›" : (entry.modelData.keys || "")
                }
            }

            MouseArea {
                anchors.fill: parent
                enabled: entry.usable
                hoverEnabled: true
                cursorShape: Qt.PointingHandCursor
                onEntered: menu.current = entry.index
                onClicked: menu.choose(entry.index)
            }
        }
    }

    Keys.onPressed: event => {
        const k = event.key
        if (k === Qt.Key_Down) menu.move(1)
        else if (k === Qt.Key_Up) menu.move(-1)
        else if (k === Qt.Key_Home) { current = firstUsable(); list.positionViewAtBeginning() }
        else if (k === Qt.Key_Return || k === Qt.Key_Enter) menu.choose(current)
        else if (k === Qt.Key_Space && entries[current] && entries[current].check) menu.choose(current)
        else if (k === Qt.Key_Right && entries[current] && entries[current].more) menu.choose(current)
        else if (k === Qt.Key_Left || k === Qt.Key_Escape) menu.back()
        else return
        event.accepted = true
    }
}
