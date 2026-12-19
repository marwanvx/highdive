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
    color: checked ? "#63e6be" : "#223044"
    border.width: activeFocus ? 2 : 1
    border.color: activeFocus ? "#ffffff" : checked ? "#63e6be" : "#3a4a60"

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
        width: 20
        height: 20
        radius: 10
        anchors.verticalCenter: parent.verticalCenter
        x: sw.checked ? sw.width - width - 3 : 3
        color: sw.checked ? "#081512" : sw.hovered ? "#eef4fc" : "#cfdbe9"

        Behavior on x { NumberAnimation { duration: 120; easing.type: Easing.OutQuad } }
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
