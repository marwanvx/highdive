import QtQuick

// A number with less and more on either side. One tab stop: the arrow keys change it.
Rectangle {
    id: stepper
    property string label
    property int value
    property int from
    property int to
    readonly property bool ring: activeFocus && Window.window !== null && Window.window.byKeys === true
    signal stepped(int by)

    function step(by) { if (by < 0 ? value > from : value < to) stepped(by) }

    implicitWidth: 128
    implicitHeight: 36
    radius: 18
    color: "#1f222b"
    border.width: ring ? 2 : 0
    border.color: "#8cc4ff"
    activeFocusOnTab: true
    Accessible.role: Accessible.SpinBox
    Accessible.name: label
    Accessible.description: String(value)
    Accessible.onIncreaseAction: step(1)
    Accessible.onDecreaseAction: step(-1)
    Keys.onUpPressed: step(1)
    Keys.onRightPressed: step(1)
    Keys.onDownPressed: step(-1)
    Keys.onLeftPressed: step(-1)

    component End: Rectangle {
        id: end
        property string sign
        property int by
        readonly property bool on: by < 0 ? stepper.value > stepper.from : stepper.value < stepper.to
        y: 3
        width: 30
        height: 30
        radius: 15
        color: press.pressed ? "#4a5262" : press.containsMouse && on ? "#333844" : "transparent"
        Text {
            anchors.centerIn: parent
            text: end.sign
            color: end.on ? "#f2f4f8" : "#4a5262"
            font.pixelSize: 17
        }
        MouseArea {
            id: press
            anchors.fill: parent
            hoverEnabled: true
            cursorShape: Qt.PointingHandCursor
            onClicked: { stepper.forceActiveFocus(); stepper.step(end.by) }
        }
    }

    End { x: 3; sign: "−"; by: -1 }
    End { x: stepper.width - 33; sign: "+"; by: 1 }
    Text {
        anchors.centerIn: parent
        text: stepper.value
        color: "#f2f4f8"
        font.pixelSize: 14
        font.weight: Font.DemiBold
    }
}
