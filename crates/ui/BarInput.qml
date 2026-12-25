import QtQuick

// The text box: type a request instead of saying it. It is the one window of the bar that takes the
// keyboard, so it exists only while the user is typing; Enter sends, Escape closes it. Losing focus closes it only
// when nothing is typed: a task may open a window over it, and what was typed is not lost. The bar
// puts it right under the pill, never over it: separate windows have no stacking order of their own.
Window {
    id: box
    property color textColor: "#ffffff"
    property color background: "#08090c"
    property color accent: "#f2f4f8"
    required property string placeholder
    property bool reduced: false
    required property string sendLabel
    property real unit: 1
    property bool contrast: false
    signal submitted(string text)
    signal dismissed
    // Whether the user is typing here now: the running task waits meanwhile.
    signal composing(bool open)
    property double renewed: 0

    title: "Highdive input"
    flags: Qt.FramelessWindowHint | Qt.WindowStaysOnTopHint | (Qt.platform.os === "windows" ? Qt.Tool : 0)
    color: "transparent"
    height: Math.round(50 * unit)

    onVisibleChanged: {
        if (visible) {
            requestActivate()
            field.forceActiveFocus()
        }
    }
    onActiveChanged: {
        if (!visible) return
        if (active) composing(true)
        else if (field.text === "") dismissed()
        else composing(false)
    }

    function send() {
        const text = field.text.trim()
        if (!text || field.inputMethodComposing) return
        field.clear()
        submitted(text)
    }

    Rectangle {
        anchors.fill: parent
        radius: height / 2
        color: box.background
        border.color: box.contrast ? "#ffffff" : "#4a6f9c"
        border.width: box.contrast ? 2 : 1

        BarButton {
            anchors.right: parent.right
            anchors.rightMargin: 8 * box.unit
            anchors.verticalCenter: parent.verticalCenter
            glyph: "send"
            strong: true
            ready: field.text.trim().length > 0 && !field.inputMethodComposing
            tone: box.accent
            reduced: box.reduced
            unit: box.unit
            Accessible.name: box.sendLabel
            onClicked: box.send()
        }

        TextInput {
            id: field
            anchors {
                left: parent.left
                leftMargin: Math.round(20 * box.unit)
                right: parent.right
                rightMargin: Math.round(54 * box.unit)
                verticalCenter: parent.verticalCenter
            }
            // Short enough for one control-socket line with room to spare.
            maximumLength: 1000
            clip: true
            font.pixelSize: Math.round(16 * box.unit)
            color: box.textColor
            selectionColor: box.accent
            selectedTextColor: box.background
            activeFocusOnPress: true
            Accessible.role: Accessible.EditableText
            Accessible.name: box.placeholder
            // The daemon lets go of a silent box after a minute.
            onTextEdited: {
                if (Date.now() - box.renewed < 20000) return
                box.renewed = Date.now()
                box.composing(true)
            }
            Keys.onReturnPressed: box.send()
            Keys.onEnterPressed: box.send()
            Keys.onEscapePressed: { field.clear(); box.dismissed() }

            Text {
                // Hidden once a letter is typed, and while an input method is composing one.
                visible: field.text === "" && !field.inputMethodComposing
                anchors.left: parent.left
                text: box.placeholder
                color: Qt.rgba(box.textColor.r, box.textColor.g, box.textColor.b, 0.55)
                font: field.font
                textFormat: Text.PlainText
            }
        }
    }
}
