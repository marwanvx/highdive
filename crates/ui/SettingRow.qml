import QtQuick

// A titled setting with a line of explanation; whatever is declared inside goes under them.
Column {
    id: row
    property string title
    property string hint
    default property alias content: slot.data

    spacing: 6

    Text {
        text: row.title
        color: "#f5f8ff"
        font.pixelSize: 17
        font.bold: true
        textFormat: Text.PlainText
    }

    Text {
        visible: row.hint !== ""
        width: row.width
        text: row.hint
        color: "#9aa7bb"
        font.pixelSize: 13
        wrapMode: Text.WordWrap
        textFormat: Text.PlainText
    }

    Column {
        id: slot
        width: row.width
        spacing: 8
    }
}
