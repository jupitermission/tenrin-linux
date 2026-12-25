// Tells a pointer that moved from one that only had a list scroll beneath it,
// so a list can show one highlight that follows whatever you used last: the
// keys, or the pointer. One for each list; its rows ask `moved` whenever the
// pointer is over them.
import QtQuick

QtObject {
    id: pointer

    property real lastX: NaN
    property real lastY: NaN

    // Has the pointer really moved since a row last asked? x and y are where
    // it is in `item`. The first answer is no: a window that opens under a
    // still pointer hasn't been pointed at.
    function moved(item, x, y) {
        const at = item.mapToItem(null, x, y)
        const known = !isNaN(lastX)
        const far = Math.abs(at.x - lastX) >= 1 || Math.abs(at.y - lastY) >= 1
        if (!known || far) {
            lastX = at.x
            lastY = at.y
        }
        return known && far
    }

    // The window was hidden, so where the pointer was says nothing now.
    function forget() {
        lastX = NaN
        lastY = NaN
    }
}
