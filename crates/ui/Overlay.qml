pragma ComponentBehavior: Bound
import QtQuick

// The agent's drawings, in a window as big as what is drawn and no bigger, above every window and blind to the
// pointer (an empty input region), so clicks go through to the app below. They draw themselves as a hand
// would. The shapes use global logical pixels and match gnome-extension/overlay.js.
Window {
    id: overlay
    title: "Highdive overlay"
    flags: Qt.FramelessWindowHint | Qt.X11BypassWindowManagerHint
         | Qt.WindowStaysOnTopHint | Qt.WindowDoesNotAcceptFocus | Qt.WindowTransparentForInput
         | (Qt.platform.os === "windows" ? Qt.Tool : 0)
    color: "transparent"
    property bool reduced: false
    // Drawn shapes: {kind, x, y, w, h | tx, ty | text}. Empty hides the window.
    property var shapes: []
    readonly property color stroke: "#ff7a3d"
    readonly property real head: 18
    visible: shapes.length > 0
    // What the shapes cover, set with them: the window is no bigger (a transparent window is black without a compositor).
    property rect area: Qt.rect(0, 0, 0, 0)
    x: area.x
    y: area.y
    width: area.width
    height: area.height
    property real grow: 1
    NumberAnimation { id: drawing; target: overlay; property: "grow"; from: 0; to: 1; duration: 480; easing.type: Easing.InOutSine }

    // What one shape covers, the same as gnome-extension/overlay.js reports.
    function box(s) {
        if (s.kind === "circle") {
            const rx = Math.ceil(23 + s.w * 0.035), ry = Math.ceil(21 + s.h * 0.035)
            return Qt.rect(s.x - rx, s.y - ry, s.w + 2 * rx, s.h + 2 * ry)
        }
        if (s.kind === "highlight") return Qt.rect(s.x - 5, s.y - 2, s.w + 10, s.h + 4)
        if (s.kind === "arrow") {
            const pad = head + Math.ceil(0.12 * Math.hypot(s.x - s.tx, s.y - s.ty))
            return Qt.rect(Math.min(s.x, s.tx) - pad, Math.min(s.y, s.ty) - pad, Math.abs(s.x - s.tx) + 2 * pad, Math.abs(s.y - s.ty) + 2 * pad)
        }
        ruler.text = s.text
        return Qt.rect(s.x, s.y, Math.ceil(ruler.advanceWidth) + 20, 42)
    }

    // The curve of a circle or an arrow as a hand would draw it, u from 0 to 1.
    function at(s, u) {
        if (s.kind === "circle") {
            const g = -2.35 + u * 6.95, k = (((s.x * 7 + s.y * 13) % 97) + 97) % 97 / 97
            const w = 1 + 0.055 * (u - 0.45) + 0.018 * Math.sin(g * 2 + k * 9) + 0.012 * Math.sin(g * 3 + k * 4)
            return Qt.point(s.x + s.w / 2 + Math.cos(g + 0.08) * (s.w / 2 + 14) * w, s.y + s.h / 2 + Math.sin(g) * (s.h / 2 + 12) * w)
        }
        const bx = (s.x + s.tx) / 2 + (s.ty - s.y) * 0.24, by = (s.y + s.ty) / 2 - (s.tx - s.x) * 0.24, v = 1 - u
        return Qt.point(v * v * s.x + 2 * v * u * bx + u * u * s.tx, v * v * s.y + 2 * v * u * by + u * u * s.ty)
    }

    // The daemon speaks in the screen's own pixels. Qt keeps each screen's corner there and scales from it.
    function toScreen(x, y) {
        for (const s of Qt.application.screens) {
            const f = s.devicePixelRatio
            if (x >= s.virtualX && x < s.virtualX + s.width * f && y >= s.virtualY && y < s.virtualY + s.height * f)
                return { x: Math.round(s.virtualX + (x - s.virtualX) / f), y: Math.round(s.virtualY + (y - s.virtualY) / f), f: f }
        }
        return { x: x, y: y, f: 1 }
    }

    function scaled(s) {
        const at = toScreen(s.x, s.y), out = Object.assign({}, s, { x: at.x, y: at.y })
        if (s.w !== undefined) Object.assign(out, { w: Math.round(s.w / at.f), h: Math.round(s.h / at.f) })
        if (s.tx !== undefined) Object.assign(out, { tx: toScreen(s.tx, s.ty).x, ty: toScreen(s.tx, s.ty).y })
        return out
    }

    function show(json, seconds) {
        const list = JSON.parse(json).map(scaled)
        const boxes = list.map(box)
        if (boxes.length > 0) {
            const x0 = Math.min(...boxes.map(b => b.x)), y0 = Math.min(...boxes.map(b => b.y))
            area = Qt.rect(x0, y0, Math.max(...boxes.map(b => b.x + b.width)) - x0, Math.max(...boxes.map(b => b.y + b.height)) - y0)
        } else area = Qt.rect(0, 0, 0, 0)
        shapes = list
        drawing.stop()
        grow = 1
        if (list.length > 0 && !reduced) drawing.start()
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
        onTriggered: overlay.show("[]", 0)
    }

    Repeater {
        model: overlay.shapes
        delegate: Item {
            id: item
            required property var modelData
            readonly property rect place: overlay.box(modelData)
            readonly property bool line: modelData.kind === "circle" || modelData.kind === "arrow"
            x: place.x - overlay.area.x
            y: place.y - overlay.area.y
            width: place.width
            height: place.height

            Rectangle {
                visible: item.modelData.kind === "highlight"
                width: parent.width * overlay.grow
                height: parent.height
                color: Qt.rgba(overlay.stroke.r, overlay.stroke.g, overlay.stroke.b, 0.34)
            }

            Rectangle {
                visible: item.modelData.kind === "text"
                anchors.fill: parent
                radius: 14
                opacity: overlay.grow
                color: "#f008080b"
                Text {
                    x: 10
                    anchors.verticalCenter: parent.verticalCenter
                    font.pixelSize: 22
                    font.bold: true
                    color: "white"
                    textFormat: Text.PlainText
                    text: item.modelData.text ?? ""
                }
            }

            Canvas {
                id: canvas
                anchors.fill: parent
                visible: item.line
                Connections {
                    target: overlay
                    enabled: item.line
                    function onGrowChanged() { canvas.requestPaint() }
                }
                onPaint: {
                    const c = getContext("2d"), s = item.modelData, steps = Math.max(1, Math.round(64 * overlay.grow))
                    const point = i => { const p = overlay.at(s, i / 64); return [p.x - item.place.x, p.y - item.place.y] }
                    c.clearRect(0, 0, width, height)
                    c.lineCap = "round"
                    c.lineJoin = "round"
                    // A soft glow first: it keeps the line readable on any background.
                    c.beginPath()
                    c.moveTo(...point(0))
                    for (let i = 1; i <= steps; i++) c.lineTo(...point(i))
                    c.lineWidth = 12
                    c.strokeStyle = Qt.rgba(overlay.stroke.r, overlay.stroke.g, overlay.stroke.b, 0.2)
                    c.stroke()
                    c.strokeStyle = overlay.stroke
                    // Pressure: light at the start, full in the middle, lifted at the end.
                    for (let i = 1; i <= steps; i++) {
                        const u = i / 64
                        c.lineWidth = 4 * (0.5 + 0.5 * Math.min(1, u * 4) * (u > 0.72 ? 1.4 - u * 0.55 : 1))
                        c.beginPath()
                        c.moveTo(...point(i - 1))
                        c.lineTo(...point(i))
                        c.stroke()
                    }
                    if (s.kind !== "arrow" || overlay.grow < 1) return
                    const tip = point(64), before = point(57.6), a = Math.atan2(tip[1] - before[1], tip[0] - before[0])
                    c.lineWidth = 4
                    c.beginPath()
                    for (const side of [-1, 1]) {
                        c.moveTo(...tip)
                        c.lineTo(tip[0] - overlay.head * Math.cos(a + side * 0.5), tip[1] - overlay.head * Math.sin(a + side * 0.5))
                    }
                    c.stroke()
                }
            }
        }
    }
}