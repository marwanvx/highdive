import QtQuick

// A pill on the bar: Qt's own controls would add a style, and the bar must not take focus.
Rectangle {
    id: button
    property string label
    property color tone: "#ff8a8a"
    signal clicked

    implicitWidth: caption.implicitWidth + 32
    implicitHeight: 40
    radius: height / 2
    color: press.pressed ? Qt.darker(tone, 1.6) : "#252d3b"
    border.color: activeFocus ? "#ffffff" : tone
    border.width: activeFocus ? 2 : 1
    activeFocusOnTab: true
    Keys.onReturnPressed: clicked()
    Keys.onSpacePressed: clicked()
    Accessible.role: Accessible.Button
    Accessible.name: label
    Accessible.onPressAction: clicked()

    Text {
        id: caption
        anchors.centerIn: parent
        text: button.label
        color: button.tone
        font.pixelSize: 17
        textFormat: Text.PlainText
    }

    MouseArea {
        id: press
        anchors.fill: parent
        onClicked: button.clicked()
    }
}
