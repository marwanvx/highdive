import QtQuick

// A slim scroll thumb for a Flickable. Dragging it scrolls; the wheel and keyboard stay with
// the Flickable. Hidden when everything fits.
Item {
    id: bar
    property var target
    readonly property real trackHeight: height
    readonly property real content: target ? Math.max(0, target.contentHeight - target.height) : 0
    readonly property real ratio: target && target.contentHeight > 0
        ? Math.max(0.06, Math.min(1, target.height / target.contentHeight))
        : 1
    readonly property real thumbHeight: Math.max(34, trackHeight * ratio)

    visible: target && content > 1
    width: 10

    Rectangle {
        id: thumb
        x: 3
        width: 4
        height: bar.thumbHeight
        radius: 2
        color: drag.pressed ? "#7394b8" : drag.containsMouse ? "#5a7a9e" : "#3c5069"
        y: bar.content > 0
           ? Math.max(0, Math.min(bar.trackHeight - height,
               (bar.target.contentY / bar.content) * (bar.trackHeight - height)))
           : 0

        MouseArea {
            id: drag
            property real grab: 0
            anchors.fill: parent
            anchors.margins: -4
            hoverEnabled: true
            cursorShape: Qt.PointingHandCursor
            preventStealing: true
            onPressed: function(mouse) { grab = mouse.y }
            onPositionChanged: function(mouse) {
                if (!pressed || !bar.target) return
                const travel = bar.trackHeight - bar.thumbHeight
                const delta = (mouse.y - grab) * (bar.content / Math.max(1, travel))
                bar.target.contentY = Math.max(0, Math.min(bar.content, bar.target.contentY + delta))
            }
        }
    }
}
