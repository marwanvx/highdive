pragma ComponentBehavior: Bound
import QtQuick

// A grid of named colour swatches, keyboard operable as one radio group.
Flow {
    id: grid
    // [{id, label, swatch}]
    property var options: []
    property string value
    signal picked(string id)

    width: parent ? parent.width : 320
    spacing: 7

    Repeater {
        model: grid.options

        delegate: Rectangle {
            id: tile
            required property var modelData
            readonly property bool current: modelData.id === grid.value
            readonly property bool hovered: press.containsMouse

            width: 52
            height: 60
            radius: 9
            color: current ? "#1c3146" : hovered ? "#16212e" : "#101923"
            border.width: activeFocus || current ? 2 : 1
            border.color: activeFocus ? "#ffffff" : current ? "#7ebfff" : "#28384c"
            activeFocusOnTab: true
            Accessible.role: Accessible.RadioButton
            Accessible.name: modelData.label
            Accessible.checkable: true
            Accessible.checked: current
            Accessible.onPressAction: grid.picked(modelData.id)
            Keys.onReturnPressed: grid.picked(modelData.id)
            Keys.onSpacePressed: grid.picked(modelData.id)

            Rectangle {
                anchors.horizontalCenter: parent.horizontalCenter
                y: 9
                width: 21
                height: 21
                radius: 10.5
                color: tile.modelData.swatch
                border.width: 1
                border.color: "#7b8ca2"

                Rectangle {
                    visible: tile.current
                    anchors.centerIn: parent
                    width: 29
                    height: 29
                    radius: 14.5
                    color: "transparent"
                    border.width: 2
                    border.color: "#7ebfff"
                }
            }

            Text {
                x: 3
                y: 37
                width: parent.width - 6
                text: tile.modelData.label
                color: tile.current ? "#ffffff" : "#9dadc1"
                font.pixelSize: 11
                font.weight: tile.current ? Font.DemiBold : Font.Normal
                horizontalAlignment: Text.AlignHCenter
                elide: Text.ElideRight
                textFormat: Text.PlainText
            }

            MouseArea {
                id: press
                anchors.fill: parent
                hoverEnabled: true
                cursorShape: Qt.PointingHandCursor
                onClicked: {
                    tile.forceActiveFocus()
                    grid.picked(tile.modelData.id)
                }
            }
        }
    }
}
