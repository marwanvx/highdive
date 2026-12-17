import QtQuick

// One choice out of a few, as pills: a radio group that works by mouse, Tab and Space or Enter.
// Qt's own controls would bring a style along, and the bar's look is its own.
Flow {
    id: choice
    // [{id, label, swatch?}]: `swatch` is a colour drawn before the label.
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

            implicitWidth: dot.width + caption.implicitWidth + 28
            implicitHeight: 36
            radius: height / 2
            color: current ? "#2d4a6e" : "#252d3b"
            border.color: activeFocus ? "#ffffff" : current ? "#7ebfff" : "#465263"
            border.width: activeFocus ? 2 : 1
            activeFocusOnTab: true
            Accessible.role: Accessible.RadioButton
            Accessible.name: modelData.label
            Accessible.checkable: true
            Accessible.checked: current
            Accessible.onPressAction: choice.picked(modelData.id)
            Keys.onReturnPressed: choice.picked(modelData.id)
            Keys.onSpacePressed: choice.picked(modelData.id)

            Rectangle {
                id: dot
                visible: pill.modelData.swatch !== undefined
                x: 10
                anchors.verticalCenter: parent.verticalCenter
                width: visible ? 16 : 0
                height: 16
                radius: 8
                color: visible ? pill.modelData.swatch : "transparent"
                border.color: "#9aa7bb"
            }

            Text {
                id: caption
                x: dot.visible ? 32 : 14
                anchors.verticalCenter: parent.verticalCenter
                text: pill.modelData.label
                color: pill.current ? "#ffffff" : "#c5cfdf"
                font.pixelSize: 15
                textFormat: Text.PlainText
            }

            MouseArea {
                anchors.fill: parent
                onClicked: {
                    pill.forceActiveFocus()
                    choice.picked(pill.modelData.id)
                }
            }
        }
    }
}
