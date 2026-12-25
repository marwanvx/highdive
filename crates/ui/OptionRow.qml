import QtQuick

// One way to do something, out of a few that need a word of explanation: a radio button with its row.
Item {
    id: row
    property string title
    property string subtitle
    // Said at the right: a size, a state.
    property string detail
    property bool selected
    readonly property bool ruled: true
    readonly property bool ring: activeFocus && Window.window !== null && Window.window.byKeys === true
    signal picked

    width: parent ? parent.width : 320
    implicitHeight: Math.max(48, words.implicitHeight + 24)
    height: implicitHeight
    activeFocusOnTab: true
    Accessible.role: Accessible.RadioButton
    Accessible.name: title
    Accessible.description: [subtitle, detail].filter(t => t !== "").join(". ")
    Accessible.checkable: true
    Accessible.checked: selected
    Accessible.onPressAction: picked()
    Keys.onReturnPressed: picked()
    Keys.onSpacePressed: picked()

    Rectangle {
        anchors.fill: parent
        anchors.margins: 4
        radius: 14
        color: over.pressed ? "#262a33" : over.containsMouse ? "#1a1d25" : "transparent"
        border.width: row.ring ? 2 : 0
        border.color: "#8cc4ff"
        Behavior on color { ColorAnimation { duration: 120 } }
    }

    Rectangle {
        x: 16
        anchors.verticalCenter: parent.verticalCenter
        width: 18
        height: 18
        radius: 9
        color: row.selected ? "#f2f4f8" : "transparent"
        border.width: row.selected ? 0 : 2
        border.color: "#4a5262"
        Rectangle {
            anchors.centerIn: parent
            width: 8
            height: 8
            radius: 4
            color: "#0a0b0f"
            scale: row.selected ? 1 : 0
            Behavior on scale { NumberAnimation { duration: 140; easing.type: Easing.OutCubic } }
        }
    }

    Column {
        id: words
        x: 47
        width: parent.width - x - 16 - (row.detail !== "" ? side.implicitWidth + 12 : 0)
        anchors.verticalCenter: parent.verticalCenter
        spacing: 3

        Text {
            width: parent.width
            text: row.title
            color: "#f2f4f8"
            font.pixelSize: 14
            elide: Text.ElideRight
            textFormat: Text.PlainText
        }
        Text {
            visible: row.subtitle !== ""
            width: parent.width
            text: row.subtitle
            color: "#8f96a4"
            font.pixelSize: 12
            wrapMode: Text.Wrap
            textFormat: Text.PlainText
        }
    }

    Text {
        id: side
        x: parent.width - width - 16
        anchors.verticalCenter: parent.verticalCenter
        text: row.detail
        color: "#8f96a4"
        font.pixelSize: 12
        textFormat: Text.PlainText
    }

    MouseArea {
        id: over
        anchors.fill: parent
        hoverEnabled: true
        cursorShape: Qt.PointingHandCursor
        onClicked: {
            row.forceActiveFocus()
            row.picked()
        }
    }
}
