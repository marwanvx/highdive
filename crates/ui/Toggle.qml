import QtQuick

// A switch. The parent owns `checked` and changes it in response to `toggled`, so the switch
// always shows the value that was really saved in config.toml, never a guess.
Rectangle {
    id: sw
    property bool checked
    property string label
    property string description
    signal toggled

    readonly property bool hovered: press.containsMouse

    implicitWidth: 46
    implicitHeight: 26
    width: implicitWidth
    height: implicitHeight
    radius: 13
    opacity: enabled ? 1 : 0.42
    color: checked ? "#f2f4f8" : hovered ? "#333844" : "#262a33"
    border.width: activeFocus && Window.window !== null && Window.window.byKeys === true ? 2 : 0
    border.color: "#8cc4ff"
    Behavior on color { ColorAnimation { duration: 140 } }

    activeFocusOnTab: enabled
    Accessible.role: Accessible.CheckBox
    Accessible.name: label
    Accessible.description: description
    Accessible.checkable: true
    Accessible.checked: checked
    Accessible.onPressAction: if (enabled) sw.toggled()
    Keys.onReturnPressed: if (enabled) sw.toggled()
    Keys.onSpacePressed: if (enabled) sw.toggled()

    Rectangle {
        // It stretches under the finger, like something you push.
        width: press.pressed ? 24 : 20
        height: 20
        radius: 10
        anchors.verticalCenter: parent.verticalCenter
        x: sw.checked ? sw.width - width - 3 : 3
        color: sw.checked ? "#0a0b0f" : "#a4abb8"

        Behavior on x { NumberAnimation { duration: 160; easing.type: Easing.OutCubic } }
        Behavior on width { NumberAnimation { duration: 110 } }
        Behavior on color { ColorAnimation { duration: 120 } }
    }

    MouseArea {
        id: press
        anchors.fill: parent
        enabled: sw.enabled
        hoverEnabled: true
        cursorShape: Qt.PointingHandCursor
        onClicked: {
            sw.forceActiveFocus()
            sw.toggled()
        }
    }
}
