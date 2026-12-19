import QtQuick

// One choice out of a few, as pills: a radio group that works by mouse, Tab and Space or Enter.
// Qt's own controls would bring a style along, and the settings look is its own.
Flow {
    id: choice
    // [{id, label}]
    property var options: []
    property string value
    signal picked(string id)

    spacing: 8

    Repeater {
        model: choice.options

        delegate: Rectangle {
            id: pill
            required property var modelData
            readonly property bool current: modelData.id === choice.value

            implicitWidth: caption.implicitWidth + 28
            implicitHeight: 36
            width: implicitWidth
            height: implicitHeight
            radius: 8
            color: current ? "#2d4a6e" : press.containsMouse ? "#1c2a3b" : "#17222f"
            border.color: activeFocus ? "#ffffff" : current ? "#4f7fae" : "#2c3b50"
            border.width: activeFocus ? 2 : 1
            activeFocusOnTab: true
            Accessible.role: Accessible.RadioButton
            Accessible.name: modelData.label
            Accessible.checkable: true
            Accessible.checked: current
            Accessible.onPressAction: choice.picked(modelData.id)
            Keys.onReturnPressed: choice.picked(modelData.id)
            Keys.onSpacePressed: choice.picked(modelData.id)

            Text {
                id: caption
                anchors.centerIn: parent
                text: pill.modelData.label
                color: pill.current ? "#ffffff" : "#c6d2e2"
                font.pixelSize: 14
                font.weight: pill.current ? Font.DemiBold : Font.Normal
                textFormat: Text.PlainText
            }

            MouseArea {
                id: press
                anchors.fill: parent
                hoverEnabled: true
                cursorShape: Qt.PointingHandCursor
                onClicked: {
                    pill.forceActiveFocus()
                    choice.picked(pill.modelData.id)
                }
            }
        }
    }
}
