import QtQuick

// A one-line field. `secret` hides what is typed (an API key), `prefix` sits inside on the left.
Rectangle {
    id: field
    property alias text: input.text
    property string label
    property string placeholder
    property string prefix
    property bool secret: false
    property bool invalid: false
    readonly property bool editing: input.activeFocus
    signal accepted

    implicitWidth: 300
    implicitHeight: 40
    radius: 8
    color: "#0b1119"
    border.width: input.activeFocus ? 2 : 1
    border.color: invalid ? "#ff8a8a" : input.activeFocus ? "#7ebfff" : "#33445b"

    MouseArea {
        anchors.fill: parent
        onClicked: input.forceActiveFocus()
    }

    Text {
        id: prefix
        visible: field.prefix !== ""
        x: 13
        anchors.verticalCenter: parent.verticalCenter
        text: field.prefix
        color: "#8291a6"
        font.pixelSize: 14
        textFormat: Text.PlainText
    }

    Item {
        id: area
        anchors {
            left: parent.left
            right: parent.right
            top: parent.top
            bottom: parent.bottom
            leftMargin: field.prefix !== "" ? prefix.x + prefix.implicitWidth + 7 : 13
            rightMargin: 13
        }

        Text {
            visible: input.text === "" && !input.inputMethodComposing
            anchors.verticalCenter: parent.verticalCenter
            width: parent.width
            text: field.placeholder
            color: "#6d7d92"
            font: input.font
            elide: Text.ElideRight
            textFormat: Text.PlainText
        }

        TextInput {
            id: input
            anchors.fill: parent
            clip: true
            verticalAlignment: TextInput.AlignVCenter
            font.pixelSize: 15
            color: "#f2f6fc"
            selectionColor: "#7ebfff"
            selectedTextColor: "#0b1119"
            echoMode: field.secret ? TextInput.Password : TextInput.Normal
            activeFocusOnTab: field.enabled
            Accessible.role: Accessible.EditableText
            Accessible.name: field.label
            // Leaving a field applies it, except a secret: half a key must not replace the saved one.
            onAccepted: if (field.secret) field.accepted()
            onEditingFinished: if (!field.secret) field.accepted()
        }
    }
}
