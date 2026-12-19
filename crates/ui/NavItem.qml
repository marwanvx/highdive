pragma ComponentBehavior: Bound
import QtQuick

// One destination in the settings window: a sidebar row on a wide window, a chip on a narrow one.
Rectangle {
    id: item
    property string label
    property string glyph
    property bool selected
    property bool compact: false
    signal picked

    readonly property bool hovered: press.containsMouse

    width: compact ? implicitWidth : (parent ? parent.width : 200)
    height: compact ? 34 : 40
    implicitWidth: compact
        ? caption.implicitWidth + (glyph !== "" ? 31 : 0) + 24
        : 0
    radius: compact ? 8 : 9
    color: selected
           ? (compact ? "#1a3148" : "#172a3d")
           : hovered ? "#121c28" : "transparent"
    border.width: activeFocus ? 2 : 1
    border.color: activeFocus ? "#ffffff"
                  : selected ? (compact ? "#2b4f70" : "transparent")
                  : compact ? "#253548" : "transparent"

    activeFocusOnTab: true
    Accessible.role: Accessible.PageTab
    Accessible.name: label
    Accessible.description: selected ? qsTr("Current page") : ""
    Accessible.checkable: true
    Accessible.checked: selected
    Accessible.onPressAction: item.picked()
    Keys.onReturnPressed: item.picked()
    Keys.onSpacePressed: item.picked()

    Rectangle {
        visible: item.selected && !item.compact
        x: 0
        y: 9
        width: 3
        height: parent.height - 18
        radius: 1.5
        color: "#63e6be"
    }

    Glyph {
        id: icon
        visible: item.glyph !== ""
        x: item.compact ? 10 : 15
        anchors.verticalCenter: parent.verticalCenter
        kind: item.glyph
        size: item.compact ? 15 : 18
        color: item.selected ? "#c9e8ff" : item.hovered ? "#b8c9dd" : "#8fa2b9"
    }

    Text {
        id: caption
        x: icon.visible ? icon.x + icon.width + (item.compact ? 6 : 11) : (item.compact ? 12 : 15)
        anchors.verticalCenter: parent.verticalCenter
        text: item.label
        color: item.selected ? "#ffffff" : "#aebdd0"
        font.pixelSize: item.compact ? 12 : 14
        font.weight: item.selected ? Font.DemiBold : Font.Normal
        textFormat: Text.PlainText
    }

    MouseArea {
        id: press
        anchors.fill: parent
        hoverEnabled: true
        cursorShape: Qt.PointingHandCursor
        onClicked: {
            item.forceActiveFocus()
            item.picked()
        }
    }
}
