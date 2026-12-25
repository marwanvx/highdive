import QtQuick

// A field for several lines. It grows with its text up to a height, then scrolls. Tab leaves it, as
// from any other control; Ctrl+Return submits.
Rectangle {
    id: box
    property alias text: input.text
    property string label
    property string placeholder
    property bool invalid: false
    property int lowest: 64
    property int highest: 220
    signal submitted

    function focusText() { input.forceActiveFocus() }

    implicitWidth: 300
    implicitHeight: Math.min(highest, Math.max(lowest, Math.ceil(input.contentHeight) + 24))
    radius: 12
    color: input.activeFocus ? "#08090c" : "#262a33"
    border.width: input.activeFocus || invalid ? 2 : 0
    border.color: invalid ? "#ff8f8a" : "#8cc4ff"

    // Not flicked by dragging, which selects text.
    Flickable {
        id: area
        x: 13
        y: 12
        width: parent.width - 26
        height: parent.height - 24
        contentWidth: width
        contentHeight: input.height
        interactive: false
        clip: true

        function follow(line) {
            if (line.y < contentY) contentY = line.y
            else if (line.y + line.height > contentY + height) contentY = line.y + line.height - height
        }

        TextEdit {
            id: input
            width: area.width
            height: Math.max(Math.ceil(contentHeight), area.height)
            wrapMode: TextEdit.Wrap
            textFormat: TextEdit.PlainText
            font.pixelSize: 14
            color: "#f2f6fc"
            selectionColor: "#8cc4ff"
            selectedTextColor: "#0b1119"
            selectByMouse: true
            activeFocusOnTab: true
            Accessible.role: Accessible.EditableText
            Accessible.name: box.label
            Accessible.multiLine: true
            onCursorRectangleChanged: area.follow(cursorRectangle)
            Keys.onTabPressed: nextItemInFocusChain(true).forceActiveFocus()
            Keys.onBacktabPressed: nextItemInFocusChain(false).forceActiveFocus()
            Keys.onPressed: function(event) {
                if ((event.modifiers & Qt.ControlModifier) && (event.key === Qt.Key_Return || event.key === Qt.Key_Enter)) {
                    box.submitted()
                    event.accepted = true
                }
            }
        }

        WheelHandler {
            enabled: area.contentHeight > area.height
            onWheel: event => area.contentY = Math.max(0, Math.min(area.contentHeight - area.height,
                area.contentY - event.angleDelta.y / 2))
        }
    }

    Text {
        visible: input.text === "" && !input.inputMethodComposing
        x: 13
        y: 12
        width: parent.width - 26
        text: box.placeholder
        color: "#7d8593"
        font: input.font
        wrapMode: Text.Wrap
        textFormat: Text.PlainText
    }

    SettingsScrollBar {
        x: parent.width - width - 1
        y: 6
        height: parent.height - 12
        target: area
    }
}
