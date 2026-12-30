import QtQuick

// The mouse wheel over a page or list. Qt's own differs by version: 6.4 speeds up by itself, and later ones drop
// what is left of a notch when the next one comes. Here every notch counts whole. Touch and dragging stay with the Flickable.
WheelHandler {
    id: wheel
    required property Flickable area
    property bool reduced: false
    property real at: 0
    property real shown: 0

    enabled: area.contentHeight > area.height
    target: null
    onWheel: event => {
        const top = area.originY, end = top + area.contentHeight - area.height
        const lines = Qt.styleHints.wheelScrollLines || 3
        const notch = Math.min(area.height * 0.8, lines * 34)
        const from = glide.running ? glide.to : area.contentY
        const to = Math.max(top, Math.min(end, from - event.angleDelta.y / 120 * notch))
        // At its end a list leaves the wheel to the page.
        if (to === from) { event.accepted = glide.running; return }
        glide.stop()
        at = shown = area.contentY
        if (reduced) { area.contentY = to; return }
        glide.to = to
        glide.start()
    }
    // Something else that moves the page meanwhile, such as another page opening, wins.
    onAtChanged: {
        if (!glide.running) return
        if (Math.abs(area.contentY - shown) > 1) { glide.stop(); return }
        area.contentY = at
        shown = area.contentY
    }
    property NumberAnimation glide: NumberAnimation { target: wheel; property: "at"; duration: 160; easing.type: Easing.OutCubic }
}
