import QtQuick

// A setting inside a card: a title, a short hint, and the control (or controls) underneath.
Column {
    id: row
    property string title
    property string hint
    default property alias content: slot.data

    width: parent ? parent.width : 300
    spacing: 7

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

    Column {
        id: slot
        width: parent.width
        spacing: 9
    }
}
