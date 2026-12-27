import QtQuick

// One setting: what it is on the left, its control on the right; under it when the control needs the width.
Item {
    id: row
    property string title
    property string hint
    property color hintColor: "#8f96a4"
    property bool stacked: false
    // Narrow, or in large text, a wide control goes under the words instead of squeezing them.
    readonly property bool under: stacked || slot.implicitWidth > width - 144
    readonly property bool ruled: true
    default property alias content: slot.data

    width: parent ? parent.width : 300
    implicitHeight: under ? 13 + words.implicitHeight + (slot.implicitHeight > 0 ? 10 + slot.implicitHeight : 0) + 15
                            : Math.max(54, Math.max(words.implicitHeight, slot.implicitHeight) + 24)
    height: implicitHeight

    Column {
        id: words
        x: 16
        y: row.under ? 13 : Math.round((row.height - implicitHeight) / 2)
        width: row.width - 32 - (row.under || slot.width === 0 ? 0 : slot.width + 16)
        spacing: 3

        Text {
            width: parent.width
            text: row.title
            color: "#f2f4f8"
            font.pixelSize: 14
            wrapMode: Text.Wrap
            textFormat: Text.PlainText
        }

        Text {
            visible: row.hint !== ""
            width: parent.width
            text: row.hint
            color: row.hintColor
            font.pixelSize: 12
            lineHeight: 1.15
            wrapMode: Text.Wrap
            textFormat: Text.PlainText
        }
    }

    Column {
        id: slot
        x: row.under ? 16 : row.width - 16 - width
        y: row.under ? words.y + words.implicitHeight + 10 : Math.round((row.height - implicitHeight) / 2)
        width: row.under ? row.width - 32 : implicitWidth
        spacing: 10
    }
}
