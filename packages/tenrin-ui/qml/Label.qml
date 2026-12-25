// Text in Tenrin's type, at one of the kit's sizes, in a role's
// colour. It wraps rather than being cut off.
import QtQuick
import Tenrin.UI

Text {
    // meta 12/16, label 14/20, body 16/24, subheading 20/28, heading 28/36
    property string kind: "body"

    readonly property var sizes: ({
        meta: [Look.metaSize, Look.metaLine],
        label: [Look.labelSize, Look.labelLine],
        body: [Look.bodySize, Look.bodyLine],
        subheading: [Look.subheadingSize, Look.subheadingLine],
        heading: [Look.headingSize, Look.headingLine]
    })

    color: Look.foreground
    font.family: Look.uiFont
    font.pixelSize: (sizes[kind] || sizes.body)[0]
    font.features: { "tnum": 1, "liga": 0 } // figures that line up; no ligatures
    lineHeightMode: Text.FixedHeight
    lineHeight: (sizes[kind] || sizes.body)[1]
    wrapMode: Text.Wrap
    verticalAlignment: Text.AlignVCenter
}
