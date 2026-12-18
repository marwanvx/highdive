import QtQuick

// The text box: type a request instead of saying it. It is the one window of the bar that takes the
// keyboard, so it exists only while the user is typing; Enter sends, Escape or losing focus closes it. The bar
// puts it right under the pill, never over it: separate windows have no stacking order of their own.
Window {
    id: box
    property color textColor: "#f5f8ff"
    property color background: "#161c26"
    property color accent: "#46d4c4"
    property string placeholder: qsTr("Type a request…")
    property string accessibleName: qsTr("Type a request")
    property bool reduced: false
    property string sendLabel: qsTr("Send")
    property bool rtl: false
    property real unit: 1
    property bool contrast: false
    signal submitted(string text)
    signal dismissed

    title: "Highdive input"
    flags: Qt.FramelessWindowHint | Qt.WindowStaysOnTopHint
    color: "transparent"
    height: Math.round(50 * unit)

    onVisibleChanged: {
        if (visible) {
            requestActivate()
            field.forceActiveFocus()
        }
    }
    onActiveChanged: if (!active && visible) dismissed()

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
        border.color: box.contrast ? "#ffffff" : box.accent
        border.width: box.contrast ? 2 : 1
        LayoutMirroring.enabled: box.rtl
        LayoutMirroring.childrenInherit: true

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
            Accessible.name: box.accessibleName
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
