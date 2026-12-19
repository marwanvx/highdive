import QtQuick

// A short explanatory fact with an icon, for the security and storage overview.
Row {
    id: row
    property string glyph
    property string title
    property string text

    width: parent ? parent.width : 320
    spacing: 12

    Rectangle {
        width: 32
        height: 32
        radius: 9
        color: "#172738"
        border.color: "#2b425a"

        Glyph {
            anchors.centerIn: parent
            kind: row.glyph
            size: 17
            color: "#8ecbff"
        }
    }

    Column {
        width: row.width - 44
        spacing: 3

        Text {
            width: parent.width
            text: row.title
            color: "#eef4fc"
            font.pixelSize: 14
            font.weight: Font.DemiBold
            wrapMode: Text.Wrap
            textFormat: Text.PlainText
        }

        Text {
            width: parent.width
            text: row.text
            color: "#96a7bc"
            font.pixelSize: 13
            lineHeight: 1.16
            wrapMode: Text.WordWrap
            textFormat: Text.PlainText
        }
    }
}
