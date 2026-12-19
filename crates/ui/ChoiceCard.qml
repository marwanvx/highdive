pragma ComponentBehavior: Bound
import QtQuick

// A radio choice drawn as a card: title, one line of what it means, and the selected mark.
// Used for providers and approval modes, where the explanation matters as much as the label.
Rectangle {
    id: card
    property string title
    property string subtitle
    property bool selected
    property bool caution: false
    signal picked

    readonly property bool hovered: hover.hovered

    implicitWidth: 260
    implicitHeight: body.implicitHeight + 26
    height: implicitHeight
    radius: 10
    color: selected ? "#1a2d43" : hovered ? "#182432" : "#111a26"
    border.width: activeFocus || selected ? 2 : 1
    border.color: activeFocus ? "#ffffff"
                  : selected ? "#7ebfff"
                  : caution ? "#5a3c27"
                  : "#29394d"

    activeFocusOnTab: true
    Accessible.role: Accessible.RadioButton
    Accessible.name: title
    Accessible.description: subtitle
    Accessible.checkable: true
    Accessible.checked: selected
    Accessible.onPressAction: card.picked()
    Keys.onReturnPressed: card.picked()
    Keys.onSpacePressed: card.picked()

    Column {
        id: body
        x: 15
        y: 13
        width: parent.width - 56
        spacing: 4

        Text {
            width: parent.width
            text: card.title
            color: card.selected ? "#ffffff" : "#e7eef8"
            font.pixelSize: 15
            font.weight: Font.DemiBold
            wrapMode: Text.Wrap
            textFormat: Text.PlainText
        }

        Text {
            visible: card.subtitle !== ""
            width: parent.width
            text: card.subtitle
            color: "#94a4ba"
            font.pixelSize: 12
            lineHeight: 1.12
            wrapMode: Text.WordWrap
            textFormat: Text.PlainText
        }
    }

    // The radio mark.
    Rectangle {
        x: parent.width - 32
        anchors.verticalCenter: parent.verticalCenter
        width: 18
        height: 18
        radius: 9
        color: "transparent"
        border.width: 2
        border.color: card.selected ? "#7ebfff" : card.hovered ? "#7d92ac" : "#4c5e76"

        Rectangle {
            visible: card.selected
            anchors.centerIn: parent
            width: 8
            height: 8
            radius: 4
            color: "#7ebfff"
        }
    }

    HoverHandler { id: hover }

    MouseArea {
        anchors.fill: parent
        hoverEnabled: true
        cursorShape: Qt.PointingHandCursor
        onClicked: {
            card.forceActiveFocus()
            card.picked()
        }
    }
}
