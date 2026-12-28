import QtQuick

// Two to four short answers side by side, one of them chosen. One tab stop: the arrow keys move the choice.
Rectangle {
    id: choice
    // [{id, label}]
    property var options: []
    property string value
    property string label
    signal picked(string id)

    readonly property int at: options.findIndex(o => o.id === value)
    readonly property real part: (width - 6) / Math.max(1, options.length)
    readonly property bool ring: activeFocus && Window.window !== null && Window.window.byKeys === true
    property real widest: 0

    function step(by) {
        const to = Math.max(0, Math.min(options.length - 1, at + by))
        if (to !== at) picked(options[to].id)
    }

    implicitWidth: Math.ceil(widest + 28) * options.length + 6
    implicitHeight: 36
    width: implicitWidth
    height: implicitHeight
    radius: 18
    color: "#1f222b"
    border.width: ring ? 2 : 0
    border.color: "#8cc4ff"
    activeFocusOnTab: true
    Accessible.role: Accessible.Grouping
    Accessible.name: label
    Keys.onLeftPressed: step(-1)
    Keys.onRightPressed: step(1)

    Rectangle {
        visible: choice.at >= 0
        x: 3 + choice.at * choice.part
        y: 3
        width: choice.part
        height: 30
        radius: 15
        color: "#f2f4f8"
        Behavior on x { NumberAnimation { duration: 180; easing.type: Easing.OutCubic } }
    }

    Repeater {
        model: choice.options

        delegate: Item {
            id: segment
            required property var modelData
            required property int index
            readonly property bool current: index === choice.at
            x: 3 + index * choice.part
            width: choice.part
            height: choice.height
            Accessible.role: Accessible.RadioButton
            Accessible.name: modelData.label
            Accessible.checkable: true
            Accessible.checked: current
            Accessible.onPressAction: choice.picked(modelData.id)

            Text {
                anchors.centerIn: parent
                width: Math.min(implicitWidth, segment.width - 8)
                elide: Text.ElideRight
                text: segment.modelData.label
                color: segment.current ? "#0a0b0f" : press.containsMouse ? "#ffffff" : "#b4bac6"
                font.pixelSize: 13
                font.weight: Font.Medium
                textFormat: Text.PlainText
                onImplicitWidthChanged: choice.widest = Math.max(choice.widest, implicitWidth)
                Component.onCompleted: choice.widest = Math.max(choice.widest, implicitWidth)
            }

            MouseArea {
                id: press
                anchors.fill: parent
                hoverEnabled: true
                cursorShape: Qt.PointingHandCursor
                onClicked: {
                    choice.forceActiveFocus()
                    if (!segment.current) choice.picked(segment.modelData.id)
                }
            }
        }
    }
}
