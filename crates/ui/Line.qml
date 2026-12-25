import QtQuick

// A line of text that rolls: the old one leaves upwards as the new one arrives.
Item {
    id: line
    property string text
    property color color: "#ffffff"
    property real size: 15
    property bool shimmer: false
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
        anchors.verticalCenter: parent.verticalCenter
        anchors.verticalCenterOffset: on ? 0 : (line.flip === (side === b) ? 12 : -12)
        opacity: on ? (line.shimmer ? 0.76 + 0.24 * Math.sin(line.clock * 3.6) : 1) : 0
        Behavior on anchors.verticalCenterOffset { enabled: !line.reduced; SpringAnimation { spring: 5; damping: 0.42 } }
        Behavior on opacity { enabled: !line.reduced && (!line.shimmer || !side.on); NumberAnimation { duration: 170 } }
    }
    Side { id: a; on: !line.flip }
    Side { id: b; on: line.flip }
}
