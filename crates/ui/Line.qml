import QtQuick

// A line of text that rolls: the old one leaves upwards as the new one arrives.
Item {
    id: line
    property string text
    property color color: "#ffffff"
    property real size: 15
    // A soft dim band that crosses the words, or on a plain bar the whole line breathing.
    property bool shimmer: false
    property bool plain: false
    // Pixels of the screen in one of ours, so that the letters stay sharp under the band.
    property real grain: 1
    property real clock: 0
    property bool reduced: false
    property bool flip: false
    readonly property real wanted: (flip ? b : a).implicitWidth
    height: size * 1.5
    onTextChanged: { flip = !flip; (flip ? b : a).text = text }
    component Side: Text {
        id: side
        property bool on: false
        width: line.width
        elide: Text.ElideRight
        textFormat: Text.PlainText
        Accessible.role: Accessible.StaticText
        Accessible.name: text
        Accessible.ignored: !on
        color: line.color
        font { pixelSize: line.size; weight: Font.Medium; letterSpacing: -0.1 }
        layer.enabled: line.shimmer && !line.plain && on
        layer.textureSize: Qt.size(Math.ceil(width * line.grain), Math.ceil(height * line.grain))
        layer.effect: ShaderEffect {
            // Across the words in 2.4 s, then a rest.
            property real band: (line.clock % 3.6) / 2.4 * (side.contentWidth + 120) - 60
            property real wide: side.width
            fragmentShader: "shaders/sweep.frag.qsb"
        }
        anchors.verticalCenter: parent.verticalCenter
        anchors.verticalCenterOffset: on ? 0 : (line.flip === (side === b) ? 12 : -12)
        opacity: on ? (line.shimmer && line.plain ? 0.76 + 0.24 * Math.sin(line.clock * 3.6) : 1) : 0
        Behavior on anchors.verticalCenterOffset { enabled: !line.reduced; SpringAnimation { spring: 5; damping: 0.42 } }
        Behavior on opacity { enabled: !line.reduced && (!(line.shimmer && line.plain) || !side.on); NumberAnimation { duration: 170 } }
    }
    Side { id: a; on: !line.flip }
    Side { id: b; on: line.flip }
}
