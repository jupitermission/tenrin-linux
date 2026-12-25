// The equaliser: the sound that's playing, as bars from the bass on the left
// to the treble on the right, in the theme's accent, each with a small mark
// where it last peaked. Measured from the real sound. With nothing playing a
// low ripple passes along it; with Reduce motion on it rests.
pragma ComponentBehavior: Bound
import QtQuick
import Tenrin.UI
import Tenrin.Radio

Item {
    id: equaliser

    property real reach: 0.8        // how much of the height the loudest bar takes
    property bool watched: true     // someone is looking: only then does the ripple move

    readonly property int count: Radio.bands.length
    // Fewer, wider bars where 64 would be hairlines.
    readonly property int step: width < 420 ? 2 : 1
    readonly property int shown: Math.floor(count / step)
    readonly property real gap: width < 700 ? 2 : 4
    readonly property bool resting: Radio.situation !== "playing" && Radio.situation !== "connecting"
    readonly property color deep: Qt.tint(Look.window, Qt.alpha(Look.focus, 0.22))
    property real phase: 0

    Accessible.role: Accessible.Animation
    Accessible.name: !Look.reduceMotion && Radio.situation === "playing" ? "Equaliser, moving with the sound" : "Equaliser, still"

    // Slow, and only 15 pictures a second: it costs next to nothing.
    Timer {
        interval: 66
        repeat: true
        running: equaliser.resting && equaliser.watched && equaliser.visible && !Look.reduceMotion
        onTriggered: equaliser.phase = (equaliser.phase + 0.05) % (Math.PI * 2)
    }

    function ripple(at) {
        const x = at / shown * Math.PI * 2
        return 0.035 + 0.022 * Math.sin(x * 2 - phase) + 0.012 * Math.sin(x * 3 + phase * 2)
    }

    Row {
        anchors.fill: parent
        spacing: equaliser.gap

        Repeater {
            model: equaliser.shown

            Item {
                id: bar
                required property int index
                readonly property int from: index * equaliser.step
                readonly property real level: Look.reduceMotion ? 0
                    : equaliser.step === 1 ? Radio.bands[from] : Math.max(Radio.bands[from], Radio.bands[from + 1])
                readonly property real peak: Look.reduceMotion ? 0
                    : equaliser.step === 1 ? Radio.peaks[from] : Math.max(Radio.peaks[from], Radio.peaks[from + 1])
                readonly property real rest: equaliser.resting ? equaliser.ripple(index) : 0.008
                readonly property real tall: height * equaliser.reach
                width: Math.max(1, (equaliser.width - equaliser.gap * (equaliser.shown - 1)) / equaliser.shown)
                height: equaliser.height

                Rectangle {
                    anchors.bottom: parent.bottom
                    width: parent.width
                    height: Math.max(2, Math.round(Math.max(bar.level, bar.rest) * bar.tall))
                    gradient: Gradient {
                        GradientStop { position: 0; color: Look.focus }
                        GradientStop { position: 1; color: equaliser.deep }
                    }
                }

                Rectangle {
                    visible: bar.peak > 0.02
                    y: Math.round(parent.height - bar.peak * bar.tall) - 5
                    width: parent.width
                    height: 2
                    color: Look.foreground
                    opacity: 0.55
                }
            }
        }
    }
}
