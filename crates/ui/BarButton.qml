pragma ComponentBehavior: Bound
import QtQuick

// A button on the bar, a round icon or a labelled pill: Qt's own controls would add a style, and the bar must
// not take focus. A pill that is not `ready` ignores clicks (an approval waits a moment after it appears).
Rectangle {
    id: button
    property string label
    property string glyph
    property color tone: "#f2f4f8"
    property color textColor: "#f5f8ff"
    property color ink: "#08090c"
    // A filled button: the one the user is most likely to want.
    property bool strong: false
    // Drawn with a ring: the way out.
    property bool ringed: false
    property bool ready: true
    // No disc until the pointer is on it.
    property bool quiet: false
    property real unit: 1
    property bool reduced: false
    signal clicked
    readonly property alias hovered: hover.hovered

    readonly property bool round: glyph !== "" && label === ""
    implicitWidth: round ? 34 * unit : caption.implicitWidth + 28 * unit
    implicitHeight: round ? 34 * unit : 34 * unit
    radius: height / 2
    color: strong ? (press.pressed ? Qt.darker(tone, 1.25) : tone)
         : Qt.rgba(textColor.r, textColor.g, textColor.b, press.pressed ? 0.3 : hover.hovered ? 0.2 : quiet ? 0 : 0.1)
    border.color: ringed ? textColor : "transparent"
    border.width: ringed ? Math.max(1, Math.round(1.5 * unit)) : 0
    opacity: ready ? 1 : 0.45
    scale: !reduced && ready && press.pressed ? 0.92 : 1
    Behavior on scale {
        enabled: !button.reduced
        NumberAnimation { duration: 100; easing.type: Easing.OutQuad }
    }
    activeFocusOnTab: true
    Keys.onReturnPressed: if (ready) clicked()
    Keys.onSpacePressed: if (ready) clicked()
    Accessible.role: Accessible.Button
    Accessible.name: label !== "" ? label : glyph
    Accessible.onPressAction: if (ready) clicked()

    Behavior on color {
        enabled: !button.reduced
        ColorAnimation { duration: 200; easing.type: Easing.OutQuad }
    }
    Behavior on opacity {
        enabled: !button.reduced
        NumberAnimation { duration: 200 }
    }

    Glyph {
        anchors.centerIn: parent
        visible: button.round
        kind: button.glyph
        size: 16 * button.unit
        color: button.strong ? button.ink : button.textColor
    }

    Text {
        id: caption
        anchors.centerIn: parent
        visible: !button.round
        text: button.label
        color: button.strong ? button.ink : button.textColor
        font.pixelSize: Math.round(14 * button.unit)
        font.weight: Font.DemiBold
        textFormat: Text.PlainText
    }

    HoverHandler { id: hover }

    MouseArea {
        id: press
        cursorShape: Qt.PointingHandCursor
        anchors.fill: parent
        onClicked: if (button.ready) button.clicked()
    }
}
