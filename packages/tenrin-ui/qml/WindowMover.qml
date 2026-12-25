// Put first in a bar, under everything else, it lets the bar move the window:
// press anywhere that isn't a button and drag.
import QtQuick

MouseArea {
    anchors.fill: parent
    acceptedButtons: Qt.LeftButton
    onPressed: {
        const window = Window.window
        if (window && window.visibility !== Window.FullScreen)
            window.startSystemMove()
    }
}
