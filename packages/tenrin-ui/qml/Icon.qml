// An interface icon from Lucide (its own files, unchanged), drawn at its size
// in the colour of its role.
import QtQuick
import Tenrin.UI

Item {
    id: root
    required property string name
    property color colour: Look.foreground
    property int size: 20

    implicitWidth: size
    implicitHeight: size
    width: size
    height: size

    Image {
        anchors.fill: parent
        sourceSize: Qt.size(root.size * 4, root.size * 4) // sharp at any scale
        fillMode: Image.PreserveAspectFit
        smooth: true
        source: Look.icon(root.name, root.colour)
    }
}
