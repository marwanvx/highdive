import QtQuick

// A group of settings on one surface, with a hairline between the rows.
Column {
    id: section
    property string title
    default property alias content: inner.data

    width: parent ? parent.width : 320
    spacing: 9

    Text {
        x: 16
        visible: section.title !== ""
        width: parent.width - 32
        text: section.title
        color: "#8f96a4"
        font.pixelSize: 13
        font.weight: Font.DemiBold
        elide: Text.ElideRight
        textFormat: Text.PlainText
        Accessible.role: Accessible.Heading
        Accessible.name: section.title
    }

    Rectangle {
        width: parent.width
        height: inner.implicitHeight
        radius: 18
        color: "#111319"

        Column {
            id: inner
            width: parent.width
        }

        Repeater {
            model: inner.children.length
            delegate: Rectangle {
                required property int index
                readonly property var below: inner.children[index]
                visible: !!below && below.visible && below.ruled === true && below.y > 0
                x: 16
                y: visible ? below.y : 0
                width: inner.width - 32
                height: 1
                color: "#1f222b"
            }
        }
    }
}
