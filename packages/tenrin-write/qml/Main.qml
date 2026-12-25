// Write: focused native Markdown editor for Tenrin Linux.
// Styled to match Flea and Tenrin Command Bar with live Noctalia theme tokens
// and a calm distraction-free writing canvas (98% opacity in Hyprland).
pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as C
import Tenrin.UI as T
import Tenrin.Write

C.ApplicationWindow {
    id: window
    required property Writer writer
    width: 920
    height: 720
    minimumWidth: 320
    minimumHeight: 360
    visible: true
    title: window.writer.title + (window.writer.dirty ? " •" : "") + " — Write"
    color: T.Look.window

    palette.window: T.Look.window
    palette.windowText: T.Look.foreground
    palette.base: T.Look.window
    palette.text: T.Look.foreground
    palette.button: T.Look.raised
    palette.buttonText: T.Look.foreground
    palette.highlight: T.Look.textSelection
    palette.highlightedText: T.Look.textSelectionText
    palette.mid: T.Look.boundary
    palette.link: T.Look.link

    readonly property bool compact: width < 32 * T.Look.bodySize || height < 24 * T.Look.bodySize

    function firstLine() {
        editor.cursorPosition = 0
        const view = page.contentItem as Flickable
        view.contentY = 0
    }

    property string pending: ""
    property bool allowClose: false

    // Keep a second shortcut or close request from replacing a pending save.
    readonly property bool busy: question.visible || actions.visible
        || openPicker.busy || savePicker.busy || recoveryPicker.busy

    function execute(job) {
        if (job === "new") {
            window.writer.fresh()
            window.firstLine()
            editor.forceActiveFocus()
        } else if (job === "open") {
            openPicker.openFile("Open a Markdown file",
                ["Markdown files (*.md *.markdown)", "Text files (*.txt)", "All files (*)"])
        } else if (job === "recover") {
            recoveryPicker.openFile("Open a recovery draft",
                ["Markdown files (*.md)"], window.writer.recoveryFolder)
        } else if (job === "close") {
            window.writer.discardRecovery()
            allowClose = true
            window.close()
        }
    }

    function request(job) {
        if (window.writer.dirty) {
            pending = job
            question.open()
        } else {
            execute(job)
        }
    }

    function saveDocument(afterwards, forceCopy) {
        pending = afterwards
        if (forceCopy || !window.writer.named || window.writer.needsCopy) {
            const name = window.writer.title.endsWith(".md")
                ? window.writer.title : (window.writer.title + ".md")
            savePicker.saveFile("Save document as", ["Markdown files (*.md)"], name)
        } else {
            if (window.writer.save() && afterwards !== "") {
                pending = ""
                execute(afterwards)
            }
        }
    }

    function saveAction() { saveDocument("", false) }

    function formatSelection(kind) {
        const first = editor.selectionStart
        const last = editor.selectionEnd
        if (window.writer.format(first, last, kind) >= 0)
            editor.select(first, last)
        editor.forceActiveFocus()
    }

    function search(backwards) {
        if (!findInput.text)
            return
        const match = window.writer.find(findInput.text,
                                  backwards ? editor.selectionStart : editor.selectionEnd, backwards)
        if (match.length === 2) {
            findResult.text = ""
            editor.select(match[0], match[1])
            scrollToCursor()
        } else {
            findResult.text = "No matches"
        }
    }

    function showFind() {
        findRow.visible = true
        Qt.callLater(function() {
            if (findRow.visible) {
                findInput.forceActiveFocus()
                findInput.selectAll()
            }
        })
    }

    function hideFind() {
        findRow.visible = false
        findResult.text = ""
        editor.forceActiveFocus()
    }

    function scrollToCursor() {
        const y = editor.cursorRectangle.y
        const bottom = y + editor.cursorRectangle.height
        const view = page.contentItem as Flickable
        if (y < view.contentY)
            view.contentY = Math.max(0, y - 24)
        else if (bottom > view.contentY + page.availableHeight)
            view.contentY = Math.max(0, Math.min(view.contentHeight - view.height,
                                                 bottom - page.availableHeight + 24))
    }

    onClosing: function(event) {
        if (!allowClose && window.writer.dirty) {
            event.accepted = false
            if (!busy)
                request("close")
        }
    }

    // The visible key hints and actions lead to the same operations.
    Shortcut { enabled: !window.busy; sequence: "Ctrl+N"; onActivated: window.request("new") }
    Shortcut { enabled: !window.busy; sequence: "Ctrl+O"; onActivated: window.request("open") }
    Shortcut { enabled: !window.busy; sequence: "Ctrl+S"; onActivated: window.saveAction() }
    Shortcut { enabled: !window.busy; sequence: "Ctrl+Shift+S"; onActivated: window.saveDocument("", true) }
    Shortcut { enabled: !window.busy; sequence: "Ctrl+Q"; onActivated: window.request("close") }
    Shortcut { enabled: !window.busy; sequence: "Ctrl+F"; onActivated: window.showFind() }
    Shortcut { enabled: !window.busy; sequence: "Ctrl+/"; onActivated: actions.open() }
    Shortcut { enabled: !window.busy; sequence: "Ctrl+B"; onActivated: window.formatSelection("bold") }
    Shortcut { enabled: !window.busy; sequence: "Ctrl+I"; onActivated: window.formatSelection("italic") }
    Shortcut { enabled: !window.busy; sequence: "Ctrl+Shift+X"; onActivated: window.formatSelection("strike") }

    Shortcut {
        enabled: !window.busy && findRow.visible
        sequence: "Escape"
        onActivated: window.hideFind()
    }

    // Square monochrome icon button for header and find bar.
    component ChromeIconButton: Item {
        id: cbtn
        required property string symbol
        required property string label
        signal clicked()

        implicitWidth: 28
        implicitHeight: 28
        Accessible.role: Accessible.Button
        Accessible.name: label
        Accessible.onPressAction: cbtn.clicked()

        Rectangle {
            anchors.fill: parent
            color: cbtnArea.containsMouse ? T.Look.raised : "transparent"
            border.width: 1
            border.color: cbtnArea.containsMouse ? T.Look.boundary : "transparent"
        }

        T.Icon {
            anchors.centerIn: parent
            name: cbtn.symbol
            size: 15
            colour: cbtnArea.containsMouse ? T.Look.foreground : T.Look.secondary
        }

        MouseArea {
            id: cbtnArea
            anchors.fill: parent
            hoverEnabled: true
            cursorShape: Qt.PointingHandCursor
            onClicked: cbtn.clicked()
        }
    }

    // Command-Bar-styled selectable row for the Actions popup and Save dialog.
    component PaletteRow: C.Button {
        id: prow
        property string shortcutText: ""
        property bool danger: false
        // Shared by a menu's rows: the highlight then follows the keys or the
        // pointer, whichever moved last. The save question has none: there it
        // follows the keys alone, so a nudged pointer can't put Enter on
        // "Discard changes". A click works in both.
        property T.PointerMoves pointer: null

        HoverHandler {
            enabled: prow.enabled // a dimmed row can't take the keys
            cursorShape: Qt.PointingHandCursor
            onPointChanged: {
                if (hovered && prow.pointer && prow.pointer.moved(prow, point.position.x, point.position.y))
                    prow.forceActiveFocus()
            }
        }

        // The first row of a group has a hairline above it.
        property bool startsGroup: false
        property int rowHeight: 33
        readonly property int gap: startsGroup ? 9 : 0

        implicitHeight: rowHeight + gap
        padding: 0
        topPadding: gap
        topInset: gap
        focusPolicy: Qt.StrongFocus

        Rectangle {
            visible: prow.startsGroup
            y: 4
            width: parent.width
            height: 1
            color: T.Look.boundary
        }

        contentItem: Item {
            implicitWidth: prow.width
            implicitHeight: prow.rowHeight
            opacity: prow.enabled ? 1 : 0.5

            Text {
                anchors.left: parent.left
                anchors.leftMargin: 16
                anchors.right: shortcutTag.visible ? shortcutTag.left : parent.right
                anchors.rightMargin: 12
                anchors.verticalCenter: parent.verticalCenter
                text: prow.text
                font.family: T.Look.uiFont
                font.pixelSize: T.Look.labelSize
                font.weight: prow.activeFocus ? Font.Medium : Font.Normal
                elide: Text.ElideRight
                color: !prow.enabled ? T.Look.secondary
                    : prow.danger && prow.activeFocus ? T.Look.error
                    : T.Look.foreground
            }

            Text {
                id: shortcutTag
                visible: prow.shortcutText !== ""
                anchors.right: parent.right
                anchors.rightMargin: 16
                anchors.verticalCenter: parent.verticalCenter
                text: prow.shortcutText
                font.family: T.Look.monoFont
                font.pixelSize: 11
                color: T.Look.secondary
                opacity: 0.75
            }
        }

        background: Rectangle {
            radius: 0
            color: prow.down || prow.activeFocus ? T.Look.selection : "transparent"

            Rectangle {
                visible: prow.activeFocus
                width: 2
                height: parent.height
                color: prow.danger ? T.Look.error : T.Look.focus
            }
        }
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: 0

        // Slim Flea/Command-Bar header strip.
        Rectangle {
            id: topBar
            Layout.fillWidth: true
            implicitHeight: 32
            color: T.Look.surfaceLow

            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: window.compact ? 12 : 16
                anchors.rightMargin: window.compact ? 8 : 12
                spacing: 10

                T.Icon {
                    name: "file-text"
                    size: 16
                    Layout.preferredWidth: 16
                    Layout.preferredHeight: 16
                    Layout.alignment: Qt.AlignVCenter
                    colour: window.writer.dirty ? T.Look.focus : T.Look.secondary
                }

                T.Label {
                    Layout.fillWidth: true
                    kind: "label"
                    font.weight: Font.Medium
                    textFormat: Text.PlainText
                    text: window.writer.title
                    elide: Text.ElideMiddle
                    wrapMode: Text.NoWrap
                }

                // Compact status pill in JetBrains Mono.
                Rectangle {
                    visible: window.writer.dirty || window.writer.named
                    height: 20
                    width: statusText.implicitWidth + 12
                    color: window.writer.dirty ? T.Look.raised : "transparent"
                    border.width: 1
                    border.color: window.writer.dirty ? T.Look.warning : T.Look.boundary

                    Text {
                        id: statusText
                        anchors.centerIn: parent
                        text: window.writer.dirty ? "UNSAVED" : "SAVED"
                        font.family: T.Look.monoFont
                        font.pixelSize: 10
                        font.weight: Font.Medium
                        color: window.writer.dirty ? T.Look.warning : T.Look.secondary
                    }
                }

                Text {
                    visible: window.width >= 400
                    text: window.writer.words + (window.writer.words === 1 ? " word" : " words")
                    font.family: T.Look.monoFont
                    font.pixelSize: 11
                    color: T.Look.secondary
                }

                ChromeIconButton {
                    symbol: "search"
                    label: "Find (Ctrl+F)"
                    onClicked: window.showFind()
                }

                ChromeIconButton {
                    symbol: "list"
                    label: "Actions (Ctrl+/)"
                    onClicked: actions.open()
                }
            }

            Rectangle {
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.bottom: parent.bottom
                height: 1
                color: T.Look.boundary
            }
        }

        // Inline Find bar (matching Command Bar search strip).
        Rectangle {
            id: findRow
            Layout.fillWidth: true
            implicitHeight: 42
            color: T.Look.surfaceLow
            visible: false

            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: 12
                anchors.rightMargin: 10
                spacing: 6

                T.Icon {
                    name: "search"
                    size: 15
                    Layout.preferredWidth: 15
                    Layout.preferredHeight: 15
                    Layout.alignment: Qt.AlignVCenter
                    colour: T.Look.focus
                }

                C.TextField {
                    id: findInput
                    Layout.fillWidth: true
                    Layout.minimumWidth: 0
                    implicitHeight: 30
                    font.family: T.Look.uiFont
                    font.pixelSize: T.Look.labelSize
                    placeholderText: window.compact ? "Find…" : "Find in this document…"
                    Accessible.name: "Find in this document"
                    color: T.Look.foreground
                    selectionColor: T.Look.textSelection
                    selectedTextColor: T.Look.textSelectionText
                    placeholderTextColor: T.Look.secondary
                    background: Rectangle {
                        radius: 0
                        color: T.Look.window
                        border.width: 1
                        border.color: findInput.activeFocus ? T.Look.focus : T.Look.boundary
                    }
                    Keys.onReturnPressed: window.search(false)
                    Keys.onEnterPressed: window.search(false)
                    onTextChanged: findResult.text = ""
                }

                Text {
                    id: findResult
                    visible: text.length > 0
                    font.family: T.Look.monoFont
                    font.pixelSize: 11
                    color: T.Look.warning
                }

                ChromeIconButton { symbol: "chevron-left"; label: "Previous"; onClicked: window.search(true) }
                ChromeIconButton { symbol: "chevron-right"; label: "Next"; onClicked: window.search(false) }
                ChromeIconButton { symbol: "x"; label: "Close"; onClicked: window.hideFind() }
            }

            Rectangle {
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.bottom: parent.bottom
                height: 1
                color: T.Look.boundary
            }
        }

        // Calm distraction-free prose canvas.
        C.ScrollView {
            id: page
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            contentWidth: availableWidth
            C.ScrollBar.horizontal.policy: C.ScrollBar.AlwaysOff

            C.TextArea {
                id: editor
                width: page.availableWidth
                textFormat: TextEdit.RichText
                wrapMode: TextEdit.Wrap
                selectByMouse: true
                persistentSelection: true
                font.family: T.Look.proseFont
                font.pixelSize: T.Look.bodySize
                color: T.Look.foreground
                selectionColor: T.Look.textSelection
                selectedTextColor: T.Look.textSelectionText
                leftPadding: window.compact ? 16 : Math.max(28, (width - 680 * T.Look.bodySize / 16) / 2)
                rightPadding: leftPadding
                topPadding: window.compact ? 14 : 44
                bottomPadding: topPadding
                background: Rectangle { color: T.Look.window }
                Accessible.name: "Markdown document"

                Component.onCompleted: {
                    window.writer.attach(textDocument)
                    Qt.callLater(window.firstLine)
                    forceActiveFocus()
                }

                // Rich clipboard data could introduce images or styling the
                // Markdown file cannot preserve. Insert only the plain text.
                function pasteText(first: int, last: int, primary: bool) {
                    const next = window.writer.paste(first, last, primary)
                    if (next >= 0)
                        cursorPosition = next
                }

                MouseArea {
                    anchors.fill: parent
                    acceptedButtons: Qt.MiddleButton | Qt.RightButton
                    onPressed: function(mouse) {
                        const at = editor.positionAt(mouse.x, mouse.y)
                        if (mouse.button === Qt.RightButton) {
                            if (at >= 0 && (at < editor.selectionStart || at > editor.selectionEnd))
                                editor.cursorPosition = at
                            actions.open()
                        } else if (at >= 0) {
                            editor.pasteText(at, at, true)
                        }
                    }
                }

                Keys.priority: Keys.BeforeItem
                Keys.onPressed: function(event) {
                    if (event.matches(StandardKey.Find)) {
                        window.showFind()
                        event.accepted = true
                        return
                    }
                    if (event.modifiers === Qt.ControlModifier && (event.key === Qt.Key_B || event.key === Qt.Key_I)) {
                        window.formatSelection(event.key === Qt.Key_B ? "bold" : "italic")
                        event.accepted = true
                        return
                    }
                    if (event.matches(StandardKey.Paste)) {
                        editor.pasteText(editor.selectionStart, editor.selectionEnd, false)
                        event.accepted = true
                        return
                    }
                    if (event.modifiers & (Qt.ControlModifier | Qt.AltModifier | Qt.MetaModifier))
                        return
                    if (editor.selectionStart !== editor.selectionEnd || editor.inputMethodComposing)
                        return
                    const key = event.key === Qt.Key_Return || event.key === Qt.Key_Enter ? "\n" : event.text
                    const next = window.writer.transform(editor.cursorPosition, key)
                    if (next >= 0) {
                        editor.cursorPosition = next
                        event.accepted = true
                    }
                }
                onCursorPositionChanged: Qt.callLater(window.scrollToCursor)
            }
        }

        // Notice banner if recovery/overwrite warning is active.
        Rectangle {
            visible: window.writer.message.length > 0
            Layout.fillWidth: true
            implicitHeight: noticeLabel.implicitHeight + 12
            color: T.Look.raised

            Rectangle {
                anchors.top: parent.top
                anchors.left: parent.left
                anchors.right: parent.right
                height: 1
                color: T.Look.warning
            }

            T.Label {
                id: noticeLabel
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.leftMargin: 16
                anchors.rightMargin: 16
                anchors.verticalCenter: parent.verticalCenter
                kind: "meta"
                textFormat: Text.PlainText
                maximumLineCount: window.compact ? 1 : 2
                elide: Text.ElideRight
                text: window.writer.message
                color: T.Look.warning
                Accessible.name: text
            }
        }

        // Shared Tenrin.UI bottom chrome strip (status bottom-left, key hints bottom-right).
        T.FooterBar {
            Layout.fillWidth: true
            compact: window.compact
            statusText: !window.compact ? "MARKDOWN" : ""
            statusUppercase: true
            statusOpacity: 0.7

            T.KeyHint { keys: "Ctrl S"; action: "Save"; onActivated: window.saveAction() }
            T.KeyHint { visible: !window.compact; keys: "Ctrl F"; action: "Find"; onActivated: window.showFind() }
            T.KeyHint { keys: "Ctrl /"; action: "Actions"; onActivated: actions.open() }
        }
    }

    T.PortalFilePicker {
        id: openPicker
        onAccepted: (file) => {
            if (window.writer.open(file))
                window.firstLine()
            editor.forceActiveFocus()
        }
        onRejected: editor.forceActiveFocus()
        onFailed: (message) => {
            console.warn("Write open failed:", message)
            editor.forceActiveFocus()
        }
    }
    T.PortalFilePicker {
        id: savePicker
        onAccepted: (file) => {
            const next = window.pending
            window.pending = ""
            const path = file.toString()
            const target = path.toLowerCase().endsWith(".md") ? file : Qt.url(path + ".md")
            if (window.writer.saveAs(target) && next !== "")
                window.execute(next)
            else
                editor.forceActiveFocus()
        }
        onRejected: {
            window.pending = ""
            editor.forceActiveFocus()
        }
        onFailed: (message) => {
            window.pending = ""
            console.warn("Write save failed:", message)
            editor.forceActiveFocus()
        }
    }
    T.PortalFilePicker {
        id: recoveryPicker
        onAccepted: (file) => {
            if (window.writer.recover(file))
                window.firstLine()
            editor.forceActiveFocus()
        }
        onRejected: editor.forceActiveFocus()
        onFailed: (message) => {
            console.warn("Write recover failed:", message)
            editor.forceActiveFocus()
        }
    }

    component Choice: PaletteRow {
        width: parent.width
        // Write's own shortcuts rest while it asks, so Ctrl S is read here.
        Keys.onPressed: event => {
            if (event.matches(StandardKey.Save)) {
                saveButton.click()
                event.accepted = true
            }
        }
        Keys.onReturnPressed: click()
        Keys.onEnterPressed: click()
        onActiveFocusChanged: {
            if (!activeFocus)
                return
            const view = choiceScroll.contentItem as Flickable
            if (y < view.contentY)
                view.contentY = y
            else if (y + height > view.contentY + view.height)
                view.contentY = y + height - view.height
        }
    }

    // Save changes modal dialog (Command-Bar square card aesthetic).
    C.Dialog {
        id: question
        parent: window.contentItem
        anchors.centerIn: parent
        modal: true
        focus: true
        width: Math.min(400, parent.width - 24)
        padding: 1 // the edge, which the rows would cover
        height: Math.min(parent.height - 24, 38 + 3 * 38 + 8 + 2)
        onOpened: cancelButton.forceActiveFocus()
        background: Rectangle { color: T.Look.window; border.color: T.Look.focus; border.width: 1 }

        contentItem: ColumnLayout {
            spacing: 0

            Rectangle {
                Layout.fillWidth: true
                implicitHeight: 38
                color: T.Look.surfaceLow

                Text {
                    anchors.left: parent.left
                    anchors.leftMargin: 16
                    anchors.verticalCenter: parent.verticalCenter
                    text: "SAVE CHANGES?"
                    font.family: T.Look.monoFont
                    font.pixelSize: 11
                    font.weight: Font.Medium
                    font.letterSpacing: 0.6
                    color: T.Look.secondary
                }

                Rectangle {
                    anchors.left: parent.left
                    anchors.right: parent.right
                    anchors.bottom: parent.bottom
                    height: 1
                    color: T.Look.boundary
                }
            }

            C.ScrollView {
                id: choiceScroll
                Layout.fillWidth: true
                Layout.fillHeight: true
                clip: true
                contentWidth: availableWidth

                Column {
                    width: choiceScroll.availableWidth
                    topPadding: 4
                    bottomPadding: 4
                    spacing: 0

                    Choice {
                        id: saveButton
                        KeyNavigation.down: discardButton
                        KeyNavigation.up: cancelButton
                        text: "Save"
                        shortcutText: "Ctrl S"
                        onClicked: {
                            const next = window.pending
                            question.close()
                            window.saveDocument(next, false)
                        }
                    }
                    Choice {
                        id: discardButton
                        KeyNavigation.down: cancelButton
                        KeyNavigation.up: saveButton
                        text: "Discard changes"
                        danger: true
                        onClicked: {
                            const next = window.pending
                            window.pending = ""
                            question.close()
                            window.execute(next)
                        }
                    }
                    Choice {
                        id: cancelButton
                        KeyNavigation.down: saveButton
                        KeyNavigation.up: discardButton
                        text: "Cancel"
                        shortcutText: "Esc"
                        onClicked: question.reject()
                    }
                }
            }
        }

        onRejected: {
            window.pending = ""
            editor.forceActiveFocus()
        }
    }

    // Actions palette popup (styled identically to Tenrin Command Bar).
    C.Popup {
        id: actions
        parent: window.contentItem
        anchors.centerIn: parent
        width: Math.min(440, parent.width - 24)
        // Every action, without scrolling, where the window has the room.
        height: Math.min(actionColumn.implicitHeight + 40 + 2, parent.height - 24)
        padding: 1 // the edge, which the rows would cover
        modal: true
        focus: true
        closePolicy: C.Popup.CloseOnEscape | C.Popup.CloseOnPressOutside
        background: Rectangle { color: T.Look.window; border.width: 1; border.color: T.Look.focus }
        onOpened: {
            (actionScroll.contentItem as Flickable).contentY = 0
            actionItems.itemAt(0).forceActiveFocus()
        }
        onClosed: actionPointer.forget()

        T.PointerMoves { id: actionPointer }

        // What an action needs before it can do anything.
        function ready(need) {
            if (need === "selection") return editor.selectionStart !== editor.selectionEnd
            if (need === "undo") return editor.canUndo
            if (need === "redo") return editor.canRedo
            return true
        }
        // The next action that can be used, round the ends.
        function step(from, by) {
            const count = actionItems.count
            for (let n = 1; n <= count; ++n) {
                const row = actionItems.itemAt((from + by * n + count * n) % count)
                if (row.enabled) {
                    row.forceActiveFocus()
                    return
                }
            }
        }

        contentItem: ColumnLayout {
            spacing: 0

            Rectangle {
                Layout.fillWidth: true
                implicitHeight: 32
                color: T.Look.surfaceLow

                Text {
                    anchors.left: parent.left
                    anchors.leftMargin: 16
                    anchors.verticalCenter: parent.verticalCenter
                    text: "ACTIONS"
                    font.family: T.Look.monoFont
                    font.pixelSize: 11
                    font.weight: Font.Medium
                    font.letterSpacing: 0.6
                    color: T.Look.secondary
                }

                ChromeIconButton {
                    anchors.right: parent.right
                    anchors.rightMargin: 6
                    anchors.verticalCenter: parent.verticalCenter
                    symbol: "x"
                    label: "Close"
                    onClicked: actions.close()
                }

                Rectangle {
                    anchors.left: parent.left
                    anchors.right: parent.right
                    anchors.bottom: parent.bottom
                    height: 1
                    color: T.Look.boundary
                }
            }

            C.ScrollView {
                id: actionScroll
                Layout.fillWidth: true
                Layout.fillHeight: true
                clip: true
                contentWidth: availableWidth

                Column {
                    id: actionColumn
                    width: parent.width
                    topPadding: 4
                    bottomPadding: 4
                    spacing: 0

                    Repeater {
                        id: actionItems
                        model: [
                            { name: "New document", keys: "Ctrl N", job: "new" },
                            { name: "Open", keys: "Ctrl O", job: "open" },
                            { name: "Save", keys: "Ctrl S", job: "save" },
                            { name: "Save as", keys: "Ctrl Shift S", job: "copy" },
                            { name: "Recover a draft", keys: "", job: "recover" },
                            { name: "Undo", keys: "Ctrl Z", job: "undo", need: "undo", group: true },
                            { name: "Redo", keys: "Ctrl Shift Z", job: "redo", need: "redo" },
                            { name: "Cut", keys: "Ctrl X", job: "cut", need: "selection" },
                            { name: "Copy", keys: "Ctrl C", job: "copyText", need: "selection" },
                            { name: "Paste plain text", keys: "Ctrl V", job: "paste" },
                            { name: "Select all", keys: "Ctrl A", job: "all" },
                            { name: "Find", keys: "Ctrl F", job: "find" },
                            { name: "Bold", keys: "Ctrl B", job: "bold", need: "selection", group: true },
                            { name: "Italic", keys: "Ctrl I", job: "italic", need: "selection" },
                            { name: "Strikethrough", keys: "Ctrl Shift X", job: "strike", need: "selection" },
                            { name: "Close Write", keys: "Ctrl Q", job: "close", group: true }
                        ]
                        delegate: PaletteRow {
                            required property var modelData
                            required property int index
                            Keys.onDownPressed: actions.step(index, 1)
                            Keys.onUpPressed: actions.step(index, -1)
                            Keys.onReturnPressed: click()
                            Keys.onEnterPressed: click()
                            onActiveFocusChanged: {
                                if (!activeFocus)
                                    return
                                const view = actionScroll.contentItem as Flickable
                                if (y < view.contentY)
                                    view.contentY = y
                                else if (y + height > view.contentY + view.height)
                                    view.contentY = y + height - view.height
                            }
                            width: parent.width
                            pointer: actionPointer
                            rowHeight: 33
                            startsGroup: modelData.group === true
                            enabled: actions.ready(modelData.need)
                            text: modelData.name
                            shortcutText: modelData.keys
                            onClicked: {
                                const job = modelData.job
                                actions.close()
                                if (job === "save") window.saveAction()
                                else if (job === "copy") window.saveDocument("", true)
                                else if (job === "find") window.showFind()
                                else if (job === "cut") editor.cut()
                                else if (job === "copyText") editor.copy()
                                else if (job === "paste")
                                    editor.pasteText(editor.selectionStart, editor.selectionEnd, false)
                                else if (job === "all") editor.selectAll()
                                else if (job === "undo") editor.undo()
                                else if (job === "redo") editor.redo()
                                else if (job === "bold" || job === "italic" || job === "strike")
                                    window.formatSelection(job)
                                else window.request(job)
                            }
                        }
                    }
                }
            }
        }
    }
}
