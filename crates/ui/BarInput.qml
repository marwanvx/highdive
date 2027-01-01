import QtQuick

// The text box: type a request instead of saying it. It is the one window of the bar that takes the
// keyboard, so it exists only while the user is typing; Enter sends, Escape closes it. Another
// window may take the keyboard for a moment, such as an app that a stopped task had opened: an empty box closes only
// when it stays without, and one with text never, so what was typed is not lost. The bar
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
    // It has had the keyboard since it opened.
    property bool held: false
    // The longest request, in characters.
    required property int longest
    // Text was cut to that length, which is said rather than done silently.
    property bool cut: false
    // One line is 50 high; up to six lines it grows with its words, then they scroll.
    readonly property real oneLine: Math.ceil(metrics.height)
    readonly property int tallest: Math.round(50 * unit) + 5 * oneLine + (cut ? notice.height : 0)
    FontMetrics { id: metrics; font: field.font }

    title: "Highdive input"
    flags: Qt.FramelessWindowHint | Qt.WindowStaysOnTopHint | (Qt.platform.os === "windows" ? Qt.Tool : 0)
    color: "transparent"
    height: Math.round(50 * unit + area.height - oneLine + (cut ? notice.height : 0))

    onVisibleChanged: {
        held = false
        if (visible) {
            requestActivate()
            field.forceActiveFocus()
        }
    }
    onActiveChanged: {
        if (!visible) return
        if (active) held = true
        composing(active)
    }
    Timer {
        interval: 5000
        running: box.visible && box.held && !box.active && field.text === ""
        onTriggered: {
            console.info("highdive: the empty text box was left and closed")
            box.dismissed()
        }
    }

    // The box hides first and is emptied after: GNOME never shows an XWayland window again that shrank as it was
    // hidden (mutter issue 5080).
    function send() {
        const text = field.text.trim()
        if (!text || field.inputMethodComposing) return
        submitted(text)
        field.clear()
    }

    // What does not fit is cut where it was put in, before the cursor, so that nothing older is lost.
    function fit() {
        const text = field.text
        // Characters, as the daemon counts them: an emoji is two of the field's (and of Qt's Array.from).
        const pair = at => /^[\ud800-\udbff][\udc00-\udfff]$/.test(text.slice(at, at + 2))
        let over = text.replace(/[\ud800-\udbff][\udc00-\udfff]/g, "x").length - longest
        if (over <= 0) {
            if (over < 0) cut = false
            return
        }
        let from = field.cursorPosition, end = from
        for (; over > 0 && from > 0; over--) from -= from > 1 && pair(from - 2) ? 2 : 1
        for (; over > 0; over--) end += pair(end) ? 2 : 1
        cut = true
        field.remove(from, end)
    }

    Rectangle {
        anchors.fill: parent
        // Round ends while it is one line.
        radius: 25 * box.unit
        color: box.background
        border.color: box.contrast ? "#ffffff" : "#4a6f9c"
        border.width: box.contrast ? 2 : 1

        BarButton {
            id: go
            anchors.right: parent.right
            anchors.rightMargin: 8 * box.unit
            anchors.bottom: parent.bottom
            anchors.bottomMargin: 8 * box.unit
            glyph: "send"
            strong: true
            ready: field.text.trim().length > 0 && !field.inputMethodComposing
            tone: box.accent
            reduced: box.reduced
            unit: box.unit
            Accessible.name: box.sendLabel
            onClicked: box.send()
        }

        // Not flicked by dragging, which selects text.
        Flickable {
            id: area
            x: Math.round(20 * box.unit)
            y: Math.round((50 * box.unit - box.oneLine) / 2)
            width: parent.width - x - Math.round(54 * box.unit)
            height: Math.max(box.oneLine, Math.min(6 * box.oneLine, Math.ceil(field.contentHeight)))
            contentWidth: width
            contentHeight: field.height
            interactive: false
            clip: true

            function follow(line) {
                if (line.y < contentY) contentY = line.y
                else if (line.y + line.height > contentY + height) contentY = line.y + line.height - height
            }
            // Shorter text must not stay scrolled past its end.
            onContentHeightChanged: contentY = Math.max(0, Math.min(contentY, contentHeight - height))
            onHeightChanged: follow(field.cursorRectangle)

            TextEdit {
                id: field
                width: area.width
                height: Math.max(Math.ceil(contentHeight), area.height)
                wrapMode: TextEdit.Wrap
                textFormat: TextEdit.PlainText
                font.pixelSize: Math.round(16 * box.unit)
                color: box.textColor
                selectionColor: box.accent
                selectedTextColor: box.background
                selectByMouse: true
                activeFocusOnPress: true
                activeFocusOnTab: true
                Accessible.role: Accessible.EditableText
                Accessible.name: box.placeholder
                Accessible.multiLine: true
                onCursorRectangleChanged: area.follow(cursorRectangle)
                // The daemon lets go of a silent box after a minute.
                onTextChanged: {
                    box.fit()
                    if (text === "" || Date.now() - box.renewed < 20000) return
                    box.renewed = Date.now()
                    box.composing(true)
                }
                Keys.onPressed: function(event) {
                    if (event.key !== Qt.Key_Return && event.key !== Qt.Key_Enter) return
                    event.accepted = true
                    if (event.modifiers & Qt.ShiftModifier) {
                        // Qt would put in a line separator of its own kind.
                        remove(selectionStart, selectionEnd)
                        insert(cursorPosition, "\n")
                    } else box.send()
                }
                Keys.onTabPressed: nextItemInFocusChain(true).forceActiveFocus()
                Keys.onBacktabPressed: nextItemInFocusChain(false).forceActiveFocus()
                Keys.onEscapePressed: { box.dismissed(); field.clear() }

                Text {
                    // Hidden once a letter is typed, and while an input method is composing one.
                    visible: field.text === "" && !field.inputMethodComposing
                    width: parent.width
                    elide: Text.ElideRight
                    text: box.placeholder
                    color: Qt.rgba(box.textColor.r, box.textColor.g, box.textColor.b, 0.55)
                    font: field.font
                    textFormat: Text.PlainText
                }
            }

            WheelHandler {
                enabled: area.contentHeight > area.height
                onWheel: event => area.contentY = Math.max(0, Math.min(area.contentHeight - area.height,
                    area.contentY - event.angleDelta.y / 2))
            }
        }

        SettingsScrollBar {
            x: area.x + area.width
            y: area.y
            height: area.height
            target: area
        }

        Text {
            id: notice
            visible: box.cut
            x: area.x
            y: area.y + area.height
            width: area.width
            height: Math.round(24 * box.unit)
            verticalAlignment: Text.AlignVCenter
            elide: Text.ElideRight
            text: qsTr("Too long: cut to %1 characters.").arg(box.longest)
            textFormat: Text.PlainText
            color: box.contrast ? "#ffe34d" : "#ffb04f"
            font.pixelSize: Math.round(13 * box.unit)
            Accessible.role: Accessible.AlertMessage
            Accessible.name: text
        }
    }
}
