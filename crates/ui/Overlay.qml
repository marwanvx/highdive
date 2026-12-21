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
    property point tip
    property bool hasCursor: false
    visible: shapes.length > 0 || hasCursor
    // What the shapes cover, set with them: the window is no bigger (a transparent window is black without a compositor).
    property rect area: Qt.rect(0, 0, 0, 0)
    // X11 coordinates are root pixels, while Qt positions windows in device-independent units.
    readonly property real ratio: Screen.devicePixelRatio
    x: hasCursor ? Math.round((tip.x - 5) / ratio) : area.x
    y: hasCursor ? Math.round((tip.y - 5) / ratio) : area.y
    width: hasCursor ? Math.round(28 / ratio) : area.width
    height: hasCursor ? Math.round(28 / ratio) : area.height

    Status {
        Component.onCompleted: subscribe(false)
        onAnnotate: function(json, seconds) {
            overlay.show(json, seconds)
        }
        onStatus: function(text, state) {
            if (["done", "partial", "failed", "paused", "stopped", "question"].includes(state))
                overlay.hasCursor = false
        }
        onDisconnected: Qt.quit()
    }

    // The union of the shapes' boxes, the same ones gnome-extension/overlay.js reports.
    function cover(list) {
        var x0 = 1e9, y0 = 1e9, x1 = -1e9, y1 = -1e9
        for (var i = 0; i < list.length; i++) {
            var s = list[i], b
            if (s.kind === "pointer") b = [s.x - 5, s.y - 5, 28, 28]
            else if (s.kind === "circle") b = [s.x - reach, s.y - reach, s.w + 2 * reach, s.h + 2 * reach]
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
        const pointerOnly = list.length === 1 && list[0].kind === "pointer"
        if (pointerOnly) {
            if (shapes.length) shapes = []
            tip = Qt.point(list[0].x, list[0].y)
            if (list[0].pressed) press.restart()
        } else {
            area = cover(list)
            shapes = list
        }
        hasCursor = pointerOnly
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
        onTriggered: {
            overlay.shapes = []
            overlay.hasCursor = false
        }
    }

    Image {
        id: agentCursor
        anchors.fill: parent
        visible: overlay.hasCursor
        sourceSize: Qt.size(56, 56)
        source: "qrc:/highdive/pointer.png"
        onStatusChanged: if (status === Image.Error) console.error("CUACursor resource unavailable")
        transform: Scale {
            origin.x: agentCursor.width * 5 / 28
            origin.y: agentCursor.height * 5 / 28
            yScale: xScale
            SequentialAnimation on xScale {
                id: press
                running: false
                NumberAnimation { to: 0.82; duration: 65 }
                NumberAnimation { to: 1; duration: 110 }
            }
        }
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
                readonly property bool pointer: modelData.kind === "pointer"
                readonly property bool circle: modelData.kind === "circle"
                readonly property bool arrow: modelData.kind === "arrow"
                x: pointer ? modelData.x - 5
                   : circle ? modelData.x - overlay.reach
                   : arrow ? Math.min(modelData.x, modelData.tx) - overlay.head
                   : modelData.x
                y: pointer ? modelData.y - 5
                   : circle ? modelData.y - overlay.reach
                   : arrow ? Math.min(modelData.y, modelData.ty) - overlay.head
                   : modelData.y
                width: pointer ? 28
                      : circle ? modelData.w + 2 * overlay.reach
                     : arrow ? Math.abs(modelData.x - modelData.tx) + 2 * overlay.head
                     : modelData.kind === "text" ? label.implicitWidth + 20
                     : modelData.w
                height: pointer ? 28
                      : circle ? modelData.h + 2 * overlay.reach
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

                Image {
                    anchors.fill: parent
                    sourceSize: Qt.size(56, 56)
                    source: item.pointer ? "qrc:/highdive/pointer.png" : ""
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
