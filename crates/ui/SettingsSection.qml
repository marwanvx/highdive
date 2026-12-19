import QtQuick

// A titled group of related settings, with a short explanation above the card.
Column {
    id: section
    property string title
    property string hint
    default property alias content: inner.data

    width: parent ? parent.width : 320
    spacing: 9

    Text {
        width: parent.width
        text: section.title
        color: "#eef4fc"
        font.pixelSize: 16
        font.weight: Font.DemiBold
        wrapMode: Text.Wrap
        textFormat: Text.PlainText
        Accessible.role: Accessible.Heading
        Accessible.name: section.title
    }

    Text {
        visible: section.hint !== ""
        width: parent.width
        text: section.hint
        color: "#94a4ba"
        font.pixelSize: 13
        lineHeight: 1.16
        wrapMode: Text.WordWrap
        textFormat: Text.PlainText
    }

    Rectangle {
        width: parent.width
        height: inner.implicitHeight + 34
        radius: 12
        color: "#151f2c"
        border.color: "#263548"

        Column {
            id: inner
            x: 19
            y: 17
            width: parent.width - 38
            spacing: 22
        }
    }
}
