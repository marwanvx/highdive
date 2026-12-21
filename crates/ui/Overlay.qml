pragma ComponentBehavior: Bound
import QtQuick
import Highdive

// The agent's annotations. A window of its own (not a child of the bar, which is hidden when idle), as big as what is drawn and no bigger, above every
// window and blind to the pointer (an empty input region), so clicks go through to the app below.
// The shapes use global logical pixels and match gnome-extension/overlay.js.
Window {
    id: overlay
    title: "Highdive overlay"
    flags: Qt.FramelessWindowHint | Qt.X11BypassWindowManagerHint
         | Qt.WindowStaysOnTopHint | Qt.WindowDoesNotAcceptFocus | Qt.WindowTransparentForInput
    color: "transparent"
    // Drawn shapes: {kind, x, y, w, h | tx, ty | text}. Empty hides the window.
    property var shapes: []
    readonly property color stroke: "#ff4d45"
    readonly property real reach: 10
    readonly property real head: 18
    visible: shapes.length > 0
    // What the shapes cover, set with them: the window is no bigger (a transparent window is black without a compositor).
    property rect area: Qt.rect(0, 0, 0, 0)
    x: area.x
    y: area.y
    width: area.width
    height: area.height

    Status {
        Component.onCompleted: subscribe(false)
        onAnnotate: function(json, seconds) {
            overlay.show(json, seconds)
        }
        onDisconnected: Qt.quit()
    }

    // The union of the shapes' boxes, the same ones gnome-extension/overlay.js reports.
    function cover(list) {
        var x0 = 1e9, y0 = 1e9, x1 = -1e9, y1 = -1e9
        for (var i = 0; i < list.length; i++) {
            var s = list[i], b
            if (s.kind === "circle") b = [s.x - reach, s.y - reach, s.w + 2 * reach, s.h + 2 * reach]
            else if (s.kind === "highlight") b = [s.x, s.y, s.w, s.h]
            else if (s.kind === "arrow") b = [Math.min(s.x, s.tx) - head, Math.min(s.y, s.ty) - head,
                                              Math.abs(s.x - s.tx) + 2 * head, Math.abs(s.y - s.ty) + 2 * head]
            else { ruler.text = s.text; b = [s.x, s.y, Math.ceil(ruler.advanceWidth) + 20, 42] }
            x0 = Math.min(x0, b[0]); y0 = Math.min(y0, b[1])
            x1 = Math.max(x1, b[0] + b[2]); y1 = Math.max(y1, b[1] + b[3])
        }
        return list.length > 0 ? Qt.rect(x0, y0, x1 - x0, y1 - y0) : Qt.rect(0, 0, 0, 0)
    }

    function show(json, seconds) {
        var list = JSON.parse(json)
        area = cover(list)
        shapes = list
        if (list.length > 0 && seconds > 0) {
            clear.interval = seconds * 1000
            clear.restart()
        } else clear.stop()
    }

    TextMetrics {
        id: ruler
        font.pixelSize: 22
        font.bold: true
    }

    Timer {
        id: clear
        onTriggered: overlay.shapes = []
    }

    Item {
        id: holder
        // Children sit at global coordinates; the window moves to where they are.
        x: -overlay.x
        y: -overlay.y

        Repeater {
            model: overlay.shapes
            delegate: Item {
                id: item
                required property var modelData
                readonly property bool circle: modelData.kind === "circle"
                readonly property bool arrow: modelData.kind === "arrow"
                x: circle ? modelData.x - overlay.reach
                   : arrow ? Math.min(modelData.x, modelData.tx) - overlay.head
                   : modelData.x
                y: circle ? modelData.y - overlay.reach
                   : arrow ? Math.min(modelData.y, modelData.ty) - overlay.head
                   : modelData.y
                width: circle ? modelData.w + 2 * overlay.reach
                     : arrow ? Math.abs(modelData.x - modelData.tx) + 2 * overlay.head
                     : modelData.kind === "text" ? label.implicitWidth + 20
                     : modelData.w
                height: circle ? modelData.h + 2 * overlay.reach
                      : arrow ? Math.abs(modelData.y - modelData.ty) + 2 * overlay.head
                      : modelData.kind === "text" ? 42
                      : modelData.h

                Rectangle {
                    anchors.fill: parent
                    visible: item.modelData.kind === "highlight"
                    color: "#59ffd63b"
                }

                Rectangle {
                    anchors.fill: parent
                    visible: item.modelData.kind === "text"
                    color: "#eb161c26"
                    Text {
                        id: label
                        x: 10
                        anchors.verticalCenter: parent.verticalCenter
                        font.pixelSize: 22
                        font.bold: true
                        color: "white"
                        textFormat: Text.PlainText
                        text: item.modelData.kind === "text" ? item.modelData.text : ""
                    }
                }

                Canvas {
                    anchors.fill: parent
                    visible: item.circle || item.arrow
                    onPaint: {
                        var c = getContext("2d")
                        c.clearRect(0, 0, width, height)
                        c.strokeStyle = overlay.stroke
                        c.lineWidth = 4
                        c.lineCap = "round"
                        var s = item.modelData
                        c.beginPath()
                        if (item.circle) {
                            c.ellipse(overlay.reach - 6, overlay.reach - 6, s.w + 12, s.h + 12)
                        } else if (item.arrow) {
                            var x0 = s.x - item.x, y0 = s.y - item.y, x1 = s.tx - item.x, y1 = s.ty - item.y
                            var a = Math.atan2(y1 - y0, x1 - x0)
                            c.moveTo(x0, y0)
                            c.lineTo(x1, y1)
                            for (var side = -1; side <= 1; side += 2) {
                                c.moveTo(x1, y1)
                                c.lineTo(x1 - overlay.head * Math.cos(a + side * 0.5), y1 - overlay.head * Math.sin(a + side * 0.5))
                            }
                        }
                        c.stroke()
                    }
                }
            }
        }
    }
}
