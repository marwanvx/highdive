import QtQuick

// A row that opens a page: what it is about, what is set there now, and an arrow.
Item {
    id: row
    property string glyph
    // The company's mark instead of the icon, where there is one.
    property var mark
    property string title
    property string hint
    property string value
    // Something there still needs the user.
    property bool wanting: false
    readonly property bool ruled: true
    readonly property bool ring: activeFocus && Window.window !== null && Window.window.byKeys === true
    signal opened

    // What the name, the value and the hint have between the icon and the arrow.
    readonly property real space: width - words.x - 38
    // The value does not fit beside the name, or would leave a hint less than half: it goes under the name.
    readonly property bool stacked: value !== "" && (name.implicitWidth + 16 + shown.implicitWidth > space
        || hint !== "" && shown.implicitWidth + 16 > space / 2)

    width: parent ? parent.width : 300
    implicitHeight: Math.max(54, words.implicitHeight + 24)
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
        visible: row.glyph !== "" && !row.mark
        x: 16
        anchors.verticalCenter: parent.verticalCenter
        kind: row.glyph
        size: 19
        color: "#a9d2ff"
    }

    Mark {
        id: brand
        visible: !!row.mark
        x: 16
        anchors.verticalCenter: parent.verticalCenter
        mark: row.mark
        size: 19
    }

    // The name comes first; a value too long even for its own line is cut short.
    Column {
        id: words
        x: icon.visible || brand.visible ? 49 : 16
        anchors.verticalCenter: parent.verticalCenter
        width: row.space
        spacing: 3

        Item {
            width: parent.width
            implicitHeight: row.stacked ? name.height + 3 + shown.height : Math.max(name.height, shown.height)

            Text {
                id: name
                width: Math.min(implicitWidth, parent.width)
                text: row.title
                color: "#f2f4f8"
                font.pixelSize: 14
                wrapMode: Text.Wrap
                textFormat: Text.PlainText
            }
            Text {
                id: shown
                visible: row.value !== ""
                x: row.stacked ? 0 : parent.width - width
                // Level with the arrow, also when a hint makes the row higher than its name.
                y: row.stacked ? name.height + 3 : (words.height - height) / 2
                width: row.stacked ? parent.width : implicitWidth
                // Words may take two lines; a model ID has nowhere to break and is elided.
                wrapMode: row.stacked ? Text.Wrap : Text.NoWrap
                maximumLineCount: 2
                text: row.value
                color: row.wanting ? "#ffbe6b" : "#8f96a4"
                font.pixelSize: 14
                elide: Text.ElideRight
                textFormat: Text.PlainText
            }
        }
        Text {
            visible: row.hint !== ""
            // Not under a value at the side.
            width: parent.width - (row.value === "" || row.stacked ? 0 : shown.width + 16)
            text: row.hint
            color: "#8f96a4"
            font.pixelSize: 12
            wrapMode: Text.Wrap
            textFormat: Text.PlainText
        }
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
