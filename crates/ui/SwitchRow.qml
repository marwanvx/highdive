import QtQuick

// A labelled switch row. The whole label area is clickable, and the switch itself is the tab stop.
Item {
    id: row
    property string title
    property string hint
    property bool checked
    signal toggled

    width: parent ? parent.width : 300
    height: Math.max(body.implicitHeight, toggle.implicitHeight)

    Column {
        id: body
        width: row.width - toggle.width - 20
        spacing: 4

        Text {
            width: parent.width
            text: row.title
            color: "#edf3fb"
            font.pixelSize: 15
            font.weight: Font.DemiBold
            wrapMode: Text.Wrap
            textFormat: Text.PlainText
        }

        Text {
            visible: row.hint !== ""
            width: parent.width
            text: row.hint
            color: "#97a7bc"
            font.pixelSize: 13
            lineHeight: 1.14
            wrapMode: Text.WordWrap
            textFormat: Text.PlainText
        }
    }

    Toggle {
        id: toggle
        anchors.right: parent.right
        anchors.verticalCenter: parent.verticalCenter
        checked: row.checked
        label: row.title
        description: row.hint
        onToggled: row.toggled()
    }

    MouseArea {
        anchors.left: parent.left
        anchors.right: toggle.left
        anchors.top: parent.top
        anchors.bottom: parent.bottom
        anchors.rightMargin: 12
        hoverEnabled: true
        cursorShape: Qt.PointingHandCursor
        onClicked: row.toggled()
    }
}
