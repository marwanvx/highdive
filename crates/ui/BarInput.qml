import QtQuick

// The text box: type a request instead of saying it. It is the one window of the bar that takes the
// keyboard, so it exists only while the user is typing; Enter sends, Escape or losing focus closes it.
Window {
    id: box
    property color textColor: "#f5f8ff"
    property color background: "#161c26"
    signal submitted(string text)
    signal dismissed

    title: "Highdive input"
    flags: Qt.FramelessWindowHint | Qt.WindowStaysOnTopHint
    color: "transparent"
    width: Math.min(Screen.width - 32, 560)
    height: 52

    onVisibleChanged: {
        if (visible) {
            field.text = ""
            requestActivate()
            field.forceActiveFocus()
        }
    }
    onActiveChanged: if (!active && visible) dismissed()

    function send() {
        const text = field.text.trim()
        if (text !== "") submitted(text)
        else dismissed()
    }

    Rectangle {
        anchors.fill: parent
        radius: height / 2
        color: box.background
        border.color: "#7ebfff"

        TextInput {
            id: field
            anchors {
                left: parent.left
                leftMargin: 24
                right: parent.right
                rightMargin: 24
                verticalCenter: parent.verticalCenter
            }
            // Short enough for one control-socket line with room to spare.
            maximumLength: 1000
            clip: true
            font.pixelSize: 17
            color: box.textColor
            selectionColor: "#7ebfff"
            selectedTextColor: "#161c26"
            activeFocusOnPress: true
            Accessible.role: Accessible.EditableText
            Accessible.name: qsTr("Type a request")
            Keys.onReturnPressed: box.send()
            Keys.onEnterPressed: box.send()
            Keys.onEscapePressed: box.dismissed()

            Text {
                visible: field.text === "" && !field.inputMethodComposing
                text: qsTr("Type a request…")
                color: Qt.rgba(box.textColor.r, box.textColor.g, box.textColor.b, 0.55)
                font: field.font
                textFormat: Text.PlainText
            }
        }
    }
}
