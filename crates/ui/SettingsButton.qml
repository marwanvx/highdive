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
    signal clicked

    readonly property bool hovered: hover.hovered
    readonly property bool pressed: press.pressed
    readonly property bool primary: kind === "primary"
    readonly property bool ghost: kind === "ghost"
    readonly property bool danger: kind === "danger"
    readonly property color ink: primary ? "#081512" : danger ? "#ff9a9a" : "#dbe6f4"
    readonly property real textHeight: Math.round(14)

    implicitWidth: Math.ceil((glyph === "" ? 0 : 16 + 7) + caption.implicitWidth + 30)
    implicitHeight: 36
    radius: 8
    opacity: enabled ? 1 : 0.42
    color: primary
           ? (pressed ? "#4fcdb4" : hovered ? "#74edd0" : "#63e6be")
           : danger
             ? (pressed ? "#3f1f25" : hovered ? "#3a1e23" : "#2a171c")
             : ghost
               ? (pressed ? "#1e2c3d" : hovered ? "#1a2736" : "transparent")
               : (pressed ? "#1e2c3f" : hovered ? "#1c2a3b" : "#182331")
    border.width: activeFocus ? 2 : 1
    border.color: activeFocus ? "#ffffff"
                  : primary ? "transparent"
                  : danger ? "#6b333b"
                  : ghost ? "transparent"
                  : "#304157"

    activeFocusOnTab: enabled
    Accessible.role: Accessible.Button
    Accessible.name: label !== "" ? label : glyph
    Accessible.description: primary ? qsTr("Suggested action") : ""
    Accessible.onPressAction: if (enabled) button.clicked()
    Keys.onReturnPressed: if (enabled) button.clicked()
    Keys.onSpacePressed: if (enabled) button.clicked()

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
