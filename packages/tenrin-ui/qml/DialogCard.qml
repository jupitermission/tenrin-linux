// A question or a short task, drawn inside the window over what it's about
// (never a separate popup): a title, a line or two of words, then whatever
// is put inside it (tick boxes, a text box, the buttons in a Row). Solid,
// square, with the quiet window edge. The app decides its keys.
import QtQuick
import Tenrin.UI

FocusScope {
    id: card

    property string title: ""
    property string words: ""
    property color titleColour: Look.foreground
    property string icon: ""            // a Lucide icon beside the title, e.g. for a warning
    property color iconColour: titleColour
    default property alias content: extra.data

    implicitWidth: 440
    implicitHeight: column.implicitHeight + 48

    Accessible.role: Accessible.Dialog
    Accessible.name: title
    Accessible.description: words

    Rectangle {
        anchors.fill: parent
        color: Look.window
        border.width: 1
        border.color: Look.focus
    }

    Column {
        id: column
        x: 24
        y: 24
        width: parent.width - 48
        spacing: 8

        Row {
            width: parent.width
            spacing: 8
            Icon {
                visible: card.icon !== ""
                name: card.icon || "x"
                size: 20
                colour: card.iconColour
                anchors.verticalCenter: parent.verticalCenter
            }
            Label {
                width: parent.width - (card.icon ? 28 : 0)
                kind: "body"
                font.weight: Font.DemiBold
                color: card.titleColour
                text: card.title
                Accessible.role: Accessible.Heading
                Accessible.name: text
            }
        }
        Label {
            visible: card.words !== ""
            width: parent.width
            kind: "label"
            color: Look.secondary
            text: card.words
        }
        Column {
            id: extra
            width: parent.width
            spacing: 8
            topPadding: 8
        }
    }
}
