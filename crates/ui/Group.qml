import QtQuick

// One part of the settings page: a heading over a card that holds its settings.
Column {
    id: group
    property string title
    default property alias content: card.data

    spacing: 10

    Text {
        text: group.title.toUpperCase()
        color: "#7ebfff"
        font.pixelSize: 13
        font.bold: true
        font.letterSpacing: 1.2
        textFormat: Text.PlainText
        Accessible.role: Accessible.Heading
        Accessible.name: group.title
    }

    Rectangle {
        width: group.width
        height: card.implicitHeight + 40
        radius: 14
        color: "#1c2330"
        border.color: "#2b3442"

        Column {
            id: card
            x: 20
            y: 20
            width: parent.width - 40
            spacing: 24
        }
    }
}
