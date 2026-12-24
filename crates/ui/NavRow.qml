import QtQuick

// A row that opens a page: what it is about, what is set there now, and an arrow.
Item {
    id: row
    property string glyph
    property string title
    property string hint
    property string value
    // Something there still needs the user.
    property bool wanting: false
    readonly property bool ruled: true
    readonly property bool ring: activeFocus && Window.window !== null && Window.window.byKeys === true
    signal opened

    width: parent ? parent.width : 300
    implicitHeight: hint !== "" ? 62 : 54
    height: implicitHeight
    activeFocusOnTab: true
    Accessible.role: Accessible.Button
    Accessible.name: title
    Accessible.description: [value, hint].filter(t => t !== "").join(". ")
    Accessible.onPressAction: opened()
    Keys.onReturnPressed: opened()
    Keys.onSpacePressed: opened()

    Rectangle {
        anchors.fill: parent
        anchors.margins: 4
        radius: 14
        color: over.pressed ? "#262a33" : over.containsMouse ? "#1a1d25" : "transparent"
        border.width: row.ring ? 2 : 0
        border.color: "#8cc4ff"
        Behavior on color { ColorAnimation { duration: 120 } }
    }

    Glyph {
        id: icon
        visible: row.glyph !== ""
        x: 16
        anchors.verticalCenter: parent.verticalCenter
        kind: row.glyph
        size: 19
        color: "#a9d2ff"
    }

    Column {
        id: words
        x: icon.visible ? 49 : 16
        anchors.verticalCenter: parent.verticalCenter
        // The name comes first; the value takes what is left.
        width: row.hint !== "" ? row.width - x - 40 - (shown.visible ? shown.implicitWidth + 12 : 0) : name.implicitWidth
        spacing: 3

        Text {
            id: name
            width: Math.min(implicitWidth, row.width - words.x - 40)
            text: row.title
            color: "#f2f4f8"
            font.pixelSize: 14
            elide: Text.ElideRight
            textFormat: Text.PlainText
        }
        Text {
            visible: row.hint !== ""
            width: parent.width
            text: row.hint
            color: "#8f96a4"
            font.pixelSize: 12
            elide: Text.ElideRight
            textFormat: Text.PlainText
        }
    }

    Text {
        id: shown
        visible: row.value !== ""
        x: arrow.x - 8 - width
        anchors.verticalCenter: parent.verticalCenter
        width: Math.min(implicitWidth, arrow.x - 8 - words.x - name.width - 16)
        text: row.value
        color: row.wanting ? "#ffbe6b" : "#8f96a4"
        font.pixelSize: 14
        elide: Text.ElideRight
        textFormat: Text.PlainText
    }

    Glyph {
        id: arrow
        x: parent.width - 16 - width
        anchors.verticalCenter: parent.verticalCenter
        kind: "next"
        size: 14
        color: "#6b7280"
    }

    MouseArea {
        id: over
        anchors.fill: parent
        hoverEnabled: true
        cursorShape: Qt.PointingHandCursor
        onClicked: {
            row.forceActiveFocus()
            row.opened()
        }
    }
}
