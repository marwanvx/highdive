import QtQuick

// A one-line text field. `secret` hides what is typed (an API key).
Rectangle {
    id: field
    property alias text: input.text
    property string label
    property string placeholder
    property bool secret: false
    signal accepted

    implicitWidth: 300
    implicitHeight: 38
    radius: height / 2
    color: "#0f141c"
    border.color: input.activeFocus ? "#7ebfff" : "#465263"

    TextInput {
        id: input
        anchors {
            left: parent.left
            leftMargin: 16
            right: parent.right
            rightMargin: 16
            verticalCenter: parent.verticalCenter
        }
        clip: true
        font.pixelSize: 15
        color: "#f5f8ff"
        selectionColor: "#7ebfff"
        selectedTextColor: "#161c26"
        echoMode: field.secret ? TextInput.Password : TextInput.Normal
        activeFocusOnTab: true
        Accessible.role: Accessible.EditableText
        Accessible.name: field.label
        onEditingFinished: field.accepted()

        Text {
            visible: input.text === "" && !input.inputMethodComposing
            text: field.placeholder
            color: "#6f7b8f"
            font: input.font
            textFormat: Text.PlainText
        }
    }
}
