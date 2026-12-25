// Radio: your own stations, and the one that's playing. One window, one job.
// Styled to match Flea and Tenrin Command Bar with live Noctalia theme tokens,
// adapting cleanly across full, half and quarter window sizes.
//
// Keys: ↑ ↓ (or j k) choose, Enter plays, Space pauses or plays again,
// + and − change the volume, Ctrl + M mutes, typing finds a station, Esc clears what you
// typed, Ctrl + N adds a station, Delete removes the chosen one (after
// asking), Tab puts the stations away or brings them back, Ctrl + Q quits. The hints along the bottom are also buttons.
pragma ComponentBehavior: Bound
import QtQuick
import Tenrin.UI
import Tenrin.Radio

Window {
    id: window

    width: 920
    height: 620
    minimumWidth: 320
    minimumHeight: 340
    visible: true
    title: Radio.currentName && Radio.situation === "playing" ? `${Radio.currentName} – Radio` : "Radio"
    color: Look.window

    // Responsive geometry:
    //  - Full window (~1900x1030): generous two-pane split (stage | stations)
    //  - Landscape quarter (~945x510): compact two-pane split so both stage and list breathe
    //  - Half window (~945x1030) or narrow quarter (~470x510): clean vertical stack
    readonly property bool wideSplit: width >= 1000 && height >= 560
    readonly property bool quarterSplit: !wideSplit && width >= 720 && height < 620
    readonly property bool splitLayout: wideSplit || quarterSplit
    readonly property bool compact: width < 560 || height < 560

    property bool alone: false        // the equaliser on its own, the stations put away
    property string finding: ""
    property string task: ""          // "", "adding" or "removing"
    property string removing: ""      // the station Delete asked about
    property string addFailure: ""    // why the last add didn't work, in words
    property string selectAfter: ""   // a station just added, to move to

    // Space and the Play button are about the station you were hearing, wherever
    // the highlight has moved since; Enter plays the highlighted one.
    function pauseOrResume() {
        Radio.toggle(Radio.current >= 0 ? Radio.current : chosenStation())
    }

    function startAdding() {
        alone = false
        task = "adding"
        addFailure = ""
        newName.text = ""
        newAddress.text = ""
        newName.forceActiveFocus()
    }

    function finishAdding() {
        selectAfter = newName.text.trim()
        addFailure = Radio.addStation(newName.text, newAddress.text)
        if (addFailure) {
            selectAfter = ""
            return
        }
        finding = ""
        task = ""
        list.forceActiveFocus()
    }

    function startRemoving() {
        const chosen = chosenStation()
        if (chosen < 0) return
        removing = Radio.stations[chosen].name
        task = "removing"
    }

    function finishRemoving() {
        const at = list.currentIndex
        Radio.removeStation(removing)
        list.currentIndex = Math.min(at, list.count - 1)
        cancel()
    }

    function cancel() {
        task = ""
        removing = ""
        addFailure = ""
        list.forceActiveFocus()
    }

    function stepStation(delta) {
        if (Radio.stations.length === 0) return
        const base = Radio.current >= 0 ? Radio.current : Math.max(0, chosenStation())
        const next = (base + delta + Radio.stations.length) % Radio.stations.length
        Radio.play(next)
        const shownIdx = shown.findIndex(s => s.index === next)
        if (shownIdx >= 0) list.currentIndex = shownIdx
    }

    Connections {
        target: Radio
        function onStationsChanged() {
            if (!window.selectAfter) return
            const at = window.shown.findIndex(s => s.name.toLowerCase() === window.selectAfter.toLowerCase())
            if (at >= 0) {
                list.currentIndex = at
                Qt.callLater(() => list.positionViewAtIndex(list.currentIndex, ListView.Contain))
            }
            window.selectAfter = ""
        }
    }

    // The stations that match what's typed, each with its place in the file.
    readonly property var shown: {
        const all = Radio.stations.map((s, i) => ({ name: s.name, index: i }))
        const words = finding.toLowerCase()
        return words ? all.filter(s => s.name.toLowerCase().includes(words)) : all
    }

    function chosenStation() {
        return list.currentIndex >= 0 && list.currentIndex < shown.length ? shown[list.currentIndex].index : -1
    }

    function situationWords() {
        switch (Radio.situation) {
        case "playing": return "Playing"
        case "connecting": return "Connecting…"
        case "paused": return "Paused"
        case "failed": return `Couldn't play this station. ${Radio.failure}`.trim()
        default: return Radio.currentName ? "Press Space to play." : Radio.stations.length ? "Choose a station and press Enter." : "No stations added yet."
        }
    }

    function statusTag() {
        switch (Radio.situation) {
        case "playing": return "PLAYING"
        case "connecting": return "CONNECTING"
        case "paused": return "PAUSED"
        case "failed": return "FAILED"
        default: return "IDLE"
        }
    }

    // Compact square chrome button matching Flea and Tenrin Command Bar.
    component ChromeButton: Item {
        id: btn
        property string iconName: ""
        property string label: ""
        property bool active: false
        property bool mono: false
        property string tip: ""
        property bool solid: false // over the equaliser, where words need a ground
        signal clicked()

        implicitWidth: Math.max(28, btnRow.implicitWidth + (label !== "" ? 18 : 10))
        implicitHeight: 26

        Accessible.role: Accessible.Button
        Accessible.name: tip || label || iconName
        Accessible.onPressAction: btn.clicked()

        Rectangle {
            anchors.fill: parent
            color: btn.active ? Look.selection : btnArea.containsMouse ? Look.raised : btn.solid ? Look.window : "transparent"
            border.width: 1
            border.color: btn.active ? Look.focus : btnArea.containsMouse || btn.solid ? Look.boundary : "transparent"
        }

        Row {
            id: btnRow
            anchors.centerIn: parent
            spacing: 6

            Icon {
                visible: btn.iconName !== ""
                anchors.verticalCenter: parent.verticalCenter
                name: btn.iconName
                size: 14
                colour: btn.active ? Look.focus : btnArea.containsMouse ? Look.foreground : Look.secondary
            }

            Text {
                visible: btn.label !== ""
                anchors.verticalCenter: parent.verticalCenter
                text: btn.label
                color: btn.active ? Look.inUse : btnArea.containsMouse ? Look.foreground : Look.secondary
                font.family: btn.mono ? Look.monoFont : Look.uiFont
                font.pixelSize: btn.mono ? 11 : Look.metaSize
                font.weight: Font.Medium
            }
        }

        MouseArea {
            id: btnArea
            anchors.fill: parent
            hoverEnabled: true
            cursorShape: Qt.PointingHandCursor
            onClicked: btn.clicked()
        }
    }

    // Top chrome header bar (matches Flea & Command Bar rhythm).
    Rectangle {
        id: headerBar
        anchors.top: parent.top
        anchors.left: parent.left
        anchors.right: parent.right
        height: 32
        color: Look.surfaceLow

        WindowMover {}

        Row {
            id: headerLeft
            anchors.left: parent.left
            anchors.leftMargin: window.compact ? 12 : 16
            anchors.verticalCenter: parent.verticalCenter
            spacing: 10

            Icon {
                anchors.verticalCenter: parent.verticalCenter
                name: "headphones"
                size: 16
                colour: Radio.situation === "playing" || Radio.situation === "connecting" ? Look.focus : Look.secondary
            }

            Label {
                anchors.verticalCenter: parent.verticalCenter
                kind: "label"
                font.weight: Font.Medium
                wrapMode: Text.NoWrap
                text: "Radio"
            }

            // Live status pill in JetBrains Mono.
            Rectangle {
                anchors.verticalCenter: parent.verticalCenter
                height: 20
                width: statusPillText.implicitWidth + 12
                color: Radio.situation === "playing" || Radio.situation === "connecting" ? Look.selection : Look.raised
                border.width: 1
                border.color: Radio.situation === "failed" ? Look.error
                    : (Radio.situation === "playing" || Radio.situation === "connecting") ? Look.focus : Look.boundary

                Text {
                    id: statusPillText
                    anchors.centerIn: parent
                    text: window.statusTag()
                    color: Radio.situation === "failed" ? Look.error
                        : (Radio.situation === "playing" || Radio.situation === "connecting") ? Look.inUse : Look.secondary
                    font.family: Look.monoFont
                    font.pixelSize: 10
                    font.weight: Font.Medium
                }
            }
        }

        // Volume controls right-aligned in the top bar (wheel adjusts volume too).
        Item {
            id: volumeBox
            anchors.right: parent.right
            anchors.rightMargin: window.compact ? 8 : 12
            anchors.verticalCenter: parent.verticalCenter
            width: volumeRow.implicitWidth
            height: parent.height

            MouseArea {
                anchors.fill: parent
                acceptedButtons: Qt.NoButton // the bar behind moves the window
                onWheel: wheel => Radio.changeVolume(wheel.angleDelta.y > 0 ? 5 : -5)
            }

            Row {
                id: volumeRow
                anchors.verticalCenter: parent.verticalCenter
                spacing: 4

                ChromeButton {
                    anchors.verticalCenter: parent.verticalCenter
                    iconName: Radio.muted || Radio.volume === 0 ? "volume-x" : Radio.volume < 50 ? "volume-1" : "volume-2"
                    active: Radio.muted
                    tip: Radio.muted ? "Sound on" : "Mute"
                    onClicked: Radio.toggleMute()
                }

                ChromeButton {
                    anchors.verticalCenter: parent.verticalCenter
                    label: "−"
                    mono: true
                    tip: "Quieter"
                    onClicked: Radio.changeVolume(-5)
                }

                // Slim volume bar on wider windows.
                Rectangle {
                    visible: window.width >= 600
                    anchors.verticalCenter: parent.verticalCenter
                    width: 48
                    height: 4
                    color: Look.raised
                    border.width: 1
                    border.color: Look.boundary

                    Rectangle {
                        anchors.left: parent.left
                        anchors.top: parent.top
                        anchors.bottom: parent.bottom
                        width: Math.round(parent.width * Math.max(0, Math.min(100, Radio.volume)) / 100)
                        color: Radio.muted ? Look.boundary : Look.focus
                    }
                }

                Text {
                    anchors.verticalCenter: parent.verticalCenter
                    text: Radio.muted ? "Muted" : `${Radio.volume}%`
                    color: Look.secondary
                    font.family: Look.monoFont
                    font.pixelSize: 11
                    horizontalAlignment: Text.AlignRight
                    width: 36
                }

                ChromeButton {
                    anchors.verticalCenter: parent.verticalCenter
                    label: "+"
                    mono: true
                    tip: "Louder"
                    onClicked: Radio.changeVolume(5)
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

    // Main responsive workspace between top bar and footer.
    Item {
        id: contentArea
        anchors.top: headerBar.bottom
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: window.task === "removing" ? confirmBar.top : footerBar.top

        readonly property int sidebarWidth: window.wideSplit
            ? Math.min(360, Math.max(280, Math.round(width * 0.24)))
            : Math.min(310, Math.max(250, Math.round(width * 0.34)))

        // The stage: the equaliser fills it, with the station's name over the top
        // and the controls along the bottom.
        Rectangle {
            id: stagePane
            color: Look.window
            x: window.splitLayout && !window.alone ? contentArea.sidebarWidth + 1 : 0
            y: 0
            width: contentArea.width - x
            height: window.splitLayout || window.alone ? contentArea.height : Math.round(contentArea.height * 0.52)
            clip: true

            readonly property int margin: window.compact ? 16 : width >= 900 ? 48 : 28
            readonly property bool busy: Radio.situation === "playing" || Radio.situation === "connecting"

            Equaliser {
                anchors.fill: parent
                reach: window.compact ? 0.88 : 1.0
                watched: window.active
            }

            // The bars fade behind the words, so they stay easy to read.
            Rectangle {
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.top: parent.top
                height: Math.min(parent.height, words.y + words.height + 56)
                gradient: Gradient {
                    GradientStop { position: 0; color: Look.window }
                    GradientStop { position: 0.55; color: Qt.alpha(Look.window, 0.82) }
                    GradientStop { position: 1; color: Qt.alpha(Look.window, 0) }
                }
            }

            MouseArea {
                anchors.fill: parent
                hoverEnabled: true // so the pointer never reaches the stations put away behind
                onWheel: wheel => Radio.changeVolume(wheel.angleDelta.y > 0 ? 5 : -5)
            }

            Column {
                id: words
                x: stagePane.margin
                y: window.compact ? 12 : Math.round(stagePane.margin * 0.75)
                width: stagePane.width - stagePane.margin * 2 - (clock.visible ? clock.width + 24 : 0)
                spacing: window.compact ? 2 : 8

                Text {
                    width: parent.width
                    text: Radio.currentName || "Radio"
                    color: Look.foreground
                    font.family: Look.uiFont
                    font.pixelSize: Math.round(Look.headingSize * (window.compact ? 0.8 : window.alone && stagePane.width >= 1200 ? 2.4 : stagePane.width >= 900 ? 1.8 : 1.2))
                    font.weight: Font.DemiBold
                    elide: Text.ElideRight
                    Accessible.role: Accessible.Heading
                    Accessible.name: text
                }

                Row {
                    width: parent.width
                    spacing: 8

                    Icon {
                        visible: Radio.situation === "failed"
                        name: "circle-exclamation-point"
                        colour: Look.error
                        size: 16
                        anchors.verticalCenter: parent.verticalCenter
                    }

                    Label {
                        width: parent.width - (Radio.situation === "failed" ? 24 : 0)
                        kind: window.compact ? "meta" : stagePane.width >= 900 ? "body" : "label"
                        color: Radio.situation === "failed" ? Look.error : Look.secondary
                        maximumLineCount: window.compact ? 1 : 2
                        elide: Text.ElideRight
                        text: (Radio.situation === "playing" && Radio.nowPlaying !== "")
                            ? Radio.nowPlaying : window.situationWords()
                    }
                }
            }

            // The time, with the stations put away.
            Text {
                id: clock
                visible: window.alone && stagePane.width >= 700
                anchors.right: parent.right
                anchors.rightMargin: stagePane.margin
                anchors.top: words.top
                color: Look.secondary
                font.family: Look.uiFont
                font.pixelSize: Math.round(Look.headingSize * (stagePane.width >= 1200 ? 2.4 : 1.2))
                function tell() { text = Qt.formatTime(new Date(), "hh:mmap").toLowerCase() }
                Component.onCompleted: tell()
                Timer {
                    interval: 1000
                    repeat: true
                    running: clock.visible
                    triggeredOnStart: true
                    onTriggered: clock.tell()
                }
            }

            Row {
                x: stagePane.margin
                anchors.bottom: parent.bottom
                anchors.bottomMargin: window.compact ? 12 : Math.round(stagePane.margin * 0.6)
                spacing: 6

                ChromeButton {
                    solid: true
                    iconName: "chevron-left"
                    tip: "Previous station"
                    onClicked: window.stepStation(-1)
                }

                ChromeButton {
                    solid: true
                    label: stagePane.busy ? "Pause" : "Play"
                    mono: true
                    active: stagePane.busy
                    tip: label
                    onClicked: window.pauseOrResume()
                }

                ChromeButton {
                    solid: true
                    iconName: "chevron-right"
                    tip: "Next station"
                    onClicked: window.stepStation(1)
                }
            }
        }

        // Crisp 1 px pane divider (vertical right of sidebar in split mode, horizontal in stacked mode).
        Rectangle {
            id: paneDivider
            visible: !window.alone
            color: Look.boundary
            x: window.splitLayout ? contentArea.sidebarWidth : 0
            y: window.splitLayout ? 0 : stagePane.height
            width: window.splitLayout ? 1 : contentArea.width
            height: window.splitLayout ? contentArea.height : 1
        }

        // Stations & Add Station pane (Flea-style left sidebar in split mode; bottom list in stacked mode).
        Rectangle {
            id: stationsPane
            opacity: window.alone ? 0 : 1 // still there for the keys
            color: window.splitLayout ? Look.surfaceLow : Look.window
            x: 0
            y: window.splitLayout ? 0 : stagePane.height + 1
            width: window.splitLayout ? contentArea.sidebarWidth : contentArea.width
            height: window.splitLayout ? contentArea.height : Math.max(0, contentArea.height - stagePane.height - 1)
            z: -1

            // Pane sub-header bar.
            Rectangle {
                id: listHeader
                anchors.top: parent.top
                anchors.left: parent.left
                anchors.right: parent.right
                height: window.compact ? 30 : 34
                color: window.splitLayout ? Look.surfaceLow : Look.window

                Text {
                    anchors.left: parent.left
                    anchors.leftMargin: window.compact ? 14 : 18
                    anchors.verticalCenter: parent.verticalCenter
                    text: window.task === "adding" ? "ADD A STATION"
                        : window.finding ? `MATCHING “${window.finding.toUpperCase()}” · ${window.shown.length}`
                        : `STATIONS · ${Radio.stations.length}`
                    color: Look.secondary
                    font.family: Look.monoFont
                    font.pixelSize: 11
                    font.letterSpacing: 0.6
                }

                ChromeButton {
                    visible: window.task === ""
                    anchors.right: parent.right
                    anchors.rightMargin: window.compact ? 8 : 12
                    anchors.verticalCenter: parent.verticalCenter
                    iconName: "plus"
                    label: window.compact ? "" : "Add"
                    mono: true
                    tip: "Add station (Ctrl+N)"
                    onClicked: window.startAdding()
                }

                ChromeButton {
                    visible: window.task === "adding"
                    anchors.right: parent.right
                    anchors.rightMargin: window.compact ? 8 : 12
                    anchors.verticalCenter: parent.verticalCenter
                    iconName: "x"
                    label: "Cancel"
                    mono: true
                    tip: "Cancel adding station"
                    onClicked: window.cancel()
                }

                Rectangle {
                    anchors.left: parent.left
                    anchors.right: parent.right
                    anchors.bottom: parent.bottom
                    height: 1
                    color: Look.boundary
                }
            }

            // Scrollable stations list.
            ListView {
                id: list
                anchors.top: listHeader.bottom
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.bottom: parent.bottom
                topMargin: 4
                bottomMargin: 4
                clip: true
                interactive: true
                focus: true
                visible: window.task !== "adding"
                model: window.shown
                currentIndex: Math.max(0, window.shown.findIndex(s => s.index === Radio.current))
                highlightMoveDuration: 0
                boundsBehavior: Flickable.StopAtBounds
                keyNavigationEnabled: false // handled below
                onCurrentIndexChanged: {
                    if (currentIndex >= 0)
                        positionViewAtIndex(currentIndex, ListView.Contain)
                }
                Accessible.role: Accessible.List
                Accessible.name: "Stations"
                // One highlight, wherever the keys or the pointer last went.
                readonly property PointerMoves pointer: PointerMoves {}

                delegate: ListRow {
                    id: row
                    required property var modelData
                    required property int index
                    readonly property bool live: modelData.index === Radio.current
                    width: list.width
                                        chosen: ListView.isCurrentItem
                    keyboard: list.activeFocus
                    ring: false
                    pointer: list.pointer
                    // Not while Radio asks about removing the chosen station.
                    onPointed: if (window.task !== "removing") list.currentIndex = index
                    Accessible.name: live ? `${modelData.name}, ${window.situationWords()}` : modelData.name
                    onClicked: {
                        list.currentIndex = index
                        Radio.play(modelData.index)
                    }

                    Icon {
                        id: symbol
                        anchors.left: parent.left
                        anchors.verticalCenter: parent.verticalCenter
                        name: row.live && Radio.situation === "playing" ? "volume-2" : "radio"
                        size: 16
                        colour: row.chosen ? Look.foreground : Look.secondary
                    }

                    Label {
                        anchors.left: symbol.right
                        anchors.leftMargin: 10
                        anchors.right: mark.visible ? mark.left : parent.right
                        anchors.rightMargin: mark.visible ? 12 : 0
                        anchors.verticalCenter: parent.verticalCenter
                        kind: "label"
                        font.weight: row.live ? Font.Medium : Font.Normal
                        wrapMode: Text.NoWrap
                        elide: Text.ElideRight
                        text: row.modelData.name
                        color: row.labelColour
                    }

                    Text {
                        id: mark
                        anchors.right: parent.right
                        anchors.verticalCenter: parent.verticalCenter
                        visible: row.live && Radio.situation !== "stopped"
                        font.family: Look.monoFont
                        font.pixelSize: 11
                        font.weight: Font.Medium
                        color: Radio.situation === "playing" || Radio.situation === "connecting" ? Look.inUse
                            : Radio.situation === "failed" ? Look.error : Look.secondary
                        text: Radio.situation === "playing" ? "PLAYING"
                            : Radio.situation === "connecting" ? "CONNECTING"
                            : Radio.situation === "failed" ? "FAILED" : "PAUSED"
                    }
                }

                Keys.onPressed: event => {
                    const k = event.key
                    if (window.task === "removing") {
                        if (k === Qt.Key_Return || k === Qt.Key_Enter) window.finishRemoving()
                        else if (k === Qt.Key_Escape) window.cancel()
                        event.accepted = true
                        return
                    }
                    if (event.modifiers & Qt.ControlModifier) {
                        if (k === Qt.Key_Q) Qt.quit()
                        else if (k === Qt.Key_N) window.startAdding()
                        else if (k === Qt.Key_M) Radio.toggleMute()
                        event.accepted = k === Qt.Key_Q || k === Qt.Key_N || k === Qt.Key_M
                        return
                    }
                    if (k === Qt.Key_Tab) {
                        window.alone = !window.alone
                        event.accepted = true
                        return
                    }
                    if (k === Qt.Key_Delete && !window.alone) {
                        window.startRemoving()
                        event.accepted = true
                        return
                    }
                    if (k === Qt.Key_Down || (k === Qt.Key_J && !window.finding)) {
                        list.currentIndex = Math.min(list.count - 1, list.currentIndex + 1)
                    } else if (k === Qt.Key_Up || (k === Qt.Key_K && !window.finding)) {
                        list.currentIndex = Math.max(0, list.currentIndex - 1)
                    } else if (k === Qt.Key_Home) {
                        list.currentIndex = 0
                    } else if (k === Qt.Key_End) {
                        list.currentIndex = list.count - 1
                    } else if (k === Qt.Key_Return || k === Qt.Key_Enter) {
                        Radio.play(window.chosenStation())
                    } else if (k === Qt.Key_Space) {
                        window.pauseOrResume()
                    } else if (k === Qt.Key_Plus || k === Qt.Key_Equal) {
                        Radio.changeVolume(5)
                    } else if (k === Qt.Key_Minus || k === Qt.Key_Underscore) {
                        Radio.changeVolume(-5)
                    } else if (k === Qt.Key_Escape) {
                        window.alone = false
                        window.finding = ""
                    } else if (k === Qt.Key_Backspace) {
                        window.finding = window.finding.slice(0, -1)
                    } else if (event.text.length === 1 && event.text >= " " && (window.finding || !"jk".includes(event.text))) {
                        window.finding += event.text
                        list.currentIndex = 0
                    } else {
                        return
                    }
                    event.accepted = true
                }
            }

            // Empty state when no stations exist or filter misses.
            Label {
                anchors.centerIn: parent
                width: Math.min(parent.width - 36, 420)
                visible: list.count === 0 && window.task !== "adding"
                horizontalAlignment: Text.AlignHCenter
                kind: "label"
                color: Look.secondary
                text: Radio.stations.length === 0
                    ? `No stations yet. Press Ctrl + N, run “tenrin radio add NAME ADDRESS”, or edit ${Radio.stationsPath}.`
                    : `No station matches “${window.finding}”. Press Esc to show all stations.`
            }

            // Inline Add Station form (scrollable on compact heights).
            Flickable {
                anchors.top: listHeader.bottom
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.bottom: parent.bottom
                clip: true
                visible: window.task === "adding"
                contentWidth: width
                contentHeight: form.height + 32
                boundsBehavior: Flickable.StopAtBounds

                FocusScope {
                    id: form
                    x: window.compact ? 14 : 20
                    y: 16
                    width: parent.width - (window.compact ? 28 : 40)
                    height: fields.implicitHeight
                    Keys.onEscapePressed: window.cancel()

                    Column {
                        id: fields
                        width: parent.width
                        spacing: 14

                        TextField {
                            id: newName
                            width: parent.width
                            label: "Name"
                            placeholder: "As it shows in the list"
                            KeyNavigation.tab: newAddress
                            onAccepted: newAddress.forceActiveFocus()
                            onCancelled: window.cancel()
                        }

                        TextField {
                            id: newAddress
                            width: parent.width
                            label: "Stream address"
                            placeholder: "https://…"
                            KeyNavigation.tab: newName
                            onAccepted: window.finishAdding()
                            onCancelled: window.cancel()
                        }

                        Row {
                            width: parent.width
                            spacing: 8
                            visible: window.addFailure !== ""

                            Icon {
                                name: "circle-exclamation-point"
                                colour: Look.error
                                size: 18
                            }

                            Label {
                                width: parent.width - 26
                                kind: "label"
                                color: Look.error
                                text: window.addFailure
                            }
                        }
                    }
                }
            }
        }
    }

    // Remove station confirmation strip above the footer.
    Rectangle {
        id: confirmBar
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: footerBar.top
        height: window.task === "removing" ? 38 : 0
        visible: window.task === "removing"
        color: Look.raised

        Rectangle {
            anchors.top: parent.top
            anchors.left: parent.left
            anchors.right: parent.right
            height: 1
            color: Look.error
        }

        Row {
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.leftMargin: window.compact ? 12 : 16
            anchors.rightMargin: window.compact ? 12 : 16
            anchors.verticalCenter: parent.verticalCenter
            spacing: 8

            Icon {
                anchors.verticalCenter: parent.verticalCenter
                name: "triangle-exclamation-point"
                colour: Look.error
                size: 16
            }

            Label {
                anchors.verticalCenter: parent.verticalCenter
                width: parent.width - 24
                kind: "label"
                wrapMode: Text.NoWrap
                elide: Text.ElideRight
                text: `Remove “${window.removing}” from your stations?`
                Accessible.role: Accessible.StaticText
                Accessible.name: text
            }
        }
    }

    // Shared Tenrin.UI bottom chrome strip (status bottom-left, key hints bottom-right).
    FooterBar {
        id: footerBar
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        compact: window.compact
        statusText: window.width >= 540
            ? (Radio.stations.length === 1 ? "1 station" : `${Radio.stations.length} stations`)
            : ""

        KeyHint {
            visible: window.task === "adding"
            keys: "Enter"; action: "Add"
            onActivated: window.finishAdding()
        }
        KeyHint {
            visible: window.task === "removing"
            keys: "Enter"; action: "Remove"
            onActivated: window.finishRemoving()
        }
        KeyHint {
            visible: window.task !== ""
            keys: "Esc"; action: window.task === "removing" ? "Keep" : "Cancel"
            onActivated: window.cancel()
        }
        KeyHint {
            visible: window.task === "" && list.count > 0
            keys: "Enter"; action: "Play"
            onActivated: Radio.play(window.chosenStation())
        }
        KeyHint {
            visible: window.task === "" && Radio.stations.length > 0
            keys: "Space"
            action: Radio.situation === "playing" || Radio.situation === "connecting" ? "Pause"
                : Radio.situation === "paused" ? "Resume" : "Play"
            onActivated: window.pauseOrResume()
        }
        KeyHint {
            visible: window.task === "" && window.finding !== ""
            keys: "Esc"; action: "Clear"
            onActivated: window.finding = ""
        }
        KeyHint {
            visible: window.task === "" && window.width >= 420
            keys: "Tab"; action: window.alone ? "Stations" : "Just the bars"
            onActivated: window.alone = !window.alone
        }
        KeyHint {
            visible: window.task === "" && window.width >= 760
            keys: "Ctrl M"; action: Radio.muted ? "Sound on" : "Mute"
            onActivated: Radio.toggleMute()
        }
        KeyHint {
            visible: window.task === "" && !window.alone && window.width >= 560
            keys: "Ctrl N"; action: "Add"
            onActivated: window.startAdding()
        }
        KeyHint {
            visible: window.task === "" && !window.alone && list.count > 0 && window.width >= 640
            keys: "Del"; action: "Remove"
            onActivated: window.startRemoving()
        }
    }
}
