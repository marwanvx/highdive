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
    signal accepted
    // Return only: what is typed in a search must not be applied by leaving the field.
    signal entered

    function edit() { input.forceActiveFocus() }

    implicitWidth: 300
    implicitHeight: 40
    radius: 12
    color: input.activeFocus ? "#08090c" : "#262a33"
    border.width: input.activeFocus || invalid ? 2 : 0
    border.color: invalid ? "#ff8f8a" : "#8cc4ff"
    Behavior on color { ColorAnimation { duration: 120 } }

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
        color: "#8f96a4"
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
            color: "#7d8593"
            font: input.font
            elide: Text.ElideRight
            textFormat: Text.PlainText
        }

        TextInput {
            id: input
            anchors.fill: parent
            clip: true
            verticalAlignment: TextInput.AlignVCenter
            font.pixelSize: 14
            color: "#f2f6fc"
            selectionColor: "#8cc4ff"
            selectedTextColor: "#0b1119"
            echoMode: field.secret ? TextInput.Password : TextInput.Normal
            activeFocusOnTab: field.enabled
            Accessible.role: Accessible.EditableText
            Accessible.name: field.label
            Keys.onPressed: function(event) {
                if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter) field.entered()
                event.accepted = false
            }
            // Leaving a field applies it, except a secret: half a key must not replace the saved one.
            onAccepted: if (field.secret) field.accepted()
            onEditingFinished: if (!field.secret) field.accepted()
        }
    }
}
