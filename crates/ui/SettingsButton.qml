pragma ComponentBehavior: Bound
import QtQuick

// A labelled button for the settings window. Keys, hover and focus are all drawn here so the
// window needs no control style or extra module.
Rectangle {
    id: button
    property string label
    property string glyph
    // "primary": the suggested action · "secondary": normal card action · "ghost": quiet action
    // "danger": removal or a destructive choice.
    property string kind: "secondary"
    // How much of it is filled, for a button that shows progress.
    property real fraction: 0
    signal clicked

    readonly property bool hovered: hover.hovered
    readonly property bool pressed: press.pressed
    readonly property bool primary: kind === "primary"
    readonly property bool ghost: kind === "ghost"
    readonly property bool danger: kind === "danger"
    readonly property color ink: !enabled ? "#8f96a4" : primary ? "#0a0b0f" : danger ? "#ff8f8a" : "#e6e9ef"
    readonly property real textHeight: 13

    implicitWidth: Math.ceil((glyph === "" ? 0 : 16 + 7) + caption.implicitWidth + 30)
    implicitHeight: 36
    radius: 18
    opacity: enabled ? 1 : 0.6
    color: !enabled ? (ghost ? "transparent" : "#262a33")
         : primary
           ? (pressed ? "#c9cdd6" : hovered ? "#ffffff" : "#f2f4f8")
           : danger
             ? (pressed ? "#3a1e1f" : hovered ? "#2f191a" : "transparent")
             : ghost
               ? (pressed ? "#2a2e38" : hovered ? "#1b1e26" : "transparent")
               : (pressed ? "#3d434f" : hovered ? "#333844" : "#262a33")
    border.width: activeFocus && Window.window !== null && Window.window.byKeys === true ? 2 : 0
    border.color: "#8cc4ff"
    Behavior on color { ColorAnimation { duration: 120 } }

    activeFocusOnTab: enabled
    Accessible.role: Accessible.Button
    Accessible.name: label !== "" ? label : glyph
    Accessible.description: primary ? qsTr("Suggested action") : ""
    Accessible.onPressAction: if (enabled) button.clicked()
    Keys.onReturnPressed: if (enabled) button.clicked()
    Keys.onSpacePressed: if (enabled) button.clicked()

    Rectangle {
        visible: button.fraction > 0
        anchors.fill: parent
        radius: button.radius
        // A hard edge, so that the fill keeps the round ends.
        gradient: Gradient {
            orientation: Gradient.Horizontal
            GradientStop { position: Math.min(0.999, button.fraction); color: "#4a5262" }
            GradientStop { position: Math.min(1, button.fraction + 0.001); color: "transparent" }
        }
    }

    Row {
        anchors.centerIn: parent
        spacing: 7
        visible: button.visible
        Glyph {
            visible: button.glyph !== ""
            anchors.verticalCenter: parent.verticalCenter
            kind: button.glyph
            size: 15
            color: button.ink
        }
        Text {
            id: caption
            anchors.verticalCenter: parent.verticalCenter
            text: button.label
            color: button.ink
            font.pixelSize: button.textHeight
            font.weight: Font.DemiBold
            textFormat: Text.PlainText
        }
    }

    HoverHandler { id: hover }

    MouseArea {
        id: press
        anchors.fill: parent
        enabled: button.enabled
        hoverEnabled: true
        cursorShape: Qt.PointingHandCursor
        onClicked: {
            button.forceActiveFocus()
            button.clicked()
        }
    }
}
