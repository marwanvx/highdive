pragma ComponentBehavior: Bound
import QtQuick

// What Highdive says, on the same black as the bar: all of it at once, lit word by word at the pace of speech. It
// stands under the bar, steps aside for a drawing, and lives where the user drags it. Rolling the wheel over it
// changes its size, a click sends it away, and it stays as long as the pointer rests on it.
Window {
    id: reply
    title: "Highdive reply"
    flags: Qt.FramelessWindowHint | Qt.X11BypassWindowManagerHint
         | Qt.WindowStaysOnTopHint | Qt.WindowDoesNotAcceptFocus | (Qt.platform.os === "windows" ? Qt.Tool : 0)
    color: "transparent"

    property real unit: 1
    property bool reduced: false
    property bool contrast: false
    // It is being spoken, so it stays.
    property bool talking: false
    property color ink: "#ffffff"
    property color base: "#000000"
    // Before the desktop's text scale.
    property int size: 24
    property rect work: Qt.rect(0, 0, 800, 600)
    // The middle and the lower edge of the bar, its upper edge, and the drawing on screen now.
    property point under: Qt.point(400, 60)
    property real over: 0
    property rect drawing: Qt.rect(0, 0, 0, 0)
    // Where the user put it, as "x y" in thousandths of the work area; empty lets it choose.
    property string spot: ""
    // () => the pointer's place on the screens.
    property var pointer
    signal moved(string spot)
    signal resized(int size)

    property string text
    property bool bad: false
    // It waits for an answer, so it does not leave by itself.
    property bool stays: false
    // Said while the task goes on: the task's next steps do not take it away.
    property bool answer: false
    property bool open: false
    property int spoken: 0
    readonly property bool held: hand.containsMouse || hand.pressed

    // Very long answers are set smaller; what does not fit a screen is cut with a mark.
    readonly property string shown: text.length > 1200 ? text.slice(0, 1200) + "…" : text
    readonly property real letter: Math.round(Math.min(size, shown.length > 600 ? 16 : shown.length > 280 ? 20 : 48) * unit)
    readonly property real most: Math.min((shown.length > 280 ? 760 : 560) * unit, work.width - 120)
    Bidi { id: bidi }
    // Each line runs its own way.
    readonly property var lines: bidi.paragraphs(shown)
    // Every word in the order it is read; a line break is an empty one.
    readonly property var said: lines.reduce((all, line, i) => all.concat(i > 0 ? [""] : [], line.words), [])

    function say(words, wrong, waits, during) {
        gone.stop()
        voice.stop()
        if (words.trim() === "") { open = false; return }
        // More of what is being said: the words on the screen stay lit.
        if (open && !bad && !stays && !wrong && !waits && text !== "" && words.trim().startsWith(text)) {
            text = words.trim()
            if (reduced) { spoken = said.length; rest(0) }
            else { voice.took = 0; voice.interval = 60; voice.restart() }
            return
        }
        bad = wrong === true
        stays = waits === true
        answer = during === true
        text = words.trim()
        spoken = 0
        open = true
        place()
        if (reduced) {
            spoken = said.length
            rest(0)
            return
        }
        // At the pace of speech, but no answer takes longer than three seconds to light up.
        const all = said.reduce((sum, w) => sum + pause(w), 0)
        voice.pace = Math.min(1, 3000 / Math.max(1, all))
        voice.took = all * voice.pace
        voice.interval = 60
        voice.restart()
    }
    function pause(word) {
        return 60 + Math.min(12, word.length) * 22 + (/[.!?\u061f\u3002]$/.test(word) ? 220 : /[,\u060c:]$/.test(word) ? 110 : 0)
    }
    // The words are on the screen for as long as it takes to read them, `over` milliseconds of which are gone.
    function rest(over) {
        if (stays) return
        gone.interval = Math.max(1200, Math.max(bad ? 6000 : 2500, 1200 + said.length * 250) - over)
        gone.restart()
    }
    function hush() {
        voice.stop()
        gone.stop()
        open = false
    }
    Timer { id: gone; onTriggered: reply.held || reply.talking ? restart() : reply.hush() }
    Timer {
        id: voice
        property real pace: 1
        property real took: 0
        repeat: true
        onTriggered: {
            const word = reply.said[reply.spoken]
            if (word === undefined) { stop(); reply.rest(took); return }
            reply.spoken++
            interval = Math.max(8, reply.pause(word) * pace)
        }
    }

    visible: open || ground.opacity > 0
    readonly property real padX: Math.round(18 * unit)
    readonly property real padY: Math.round(11 * unit)
    // The left and right edge of the words. Measured when a line has laid its words out: bound to the lines,
    // reading their rectangles for the first time would loop.
    property point extent
    function measure() {
        let left = body.width, right = 0
        for (let i = 0; i < rep.count; i++) {
            const words = rep.itemAt(i)?.childrenRect
            if (!words || words.width <= 0) continue
            left = Math.min(left, words.x)
            right = Math.max(right, words.x + words.width)
        }
        extent = Qt.point(Math.min(left, right), right)
    }
    readonly property int wide: Math.ceil(extent.y - extent.x) + 2 * padX
    readonly property int high: Math.ceil(body.height) + 2 * padY
    // Until its first frame is drawn a window is a black box: one pixel is not seen.
    property bool drawn: false
    signal ready
    onFrameSwapped: if (!drawn) { ready(); drawn = true }
    width: drawn ? wide : 1
    height: drawn ? high : 1
    onWideChanged: if (open && !hand.pressed) place()
    onHighChanged: if (open && !hand.pressed) place()
    onUnderChanged: if (open && spot === "" && !hand.pressed) place()
    onOverChanged: if (open && spot === "" && !hand.pressed) place()
    onDrawingChanged: if (open && !hand.pressed) place()

    // Below the bar, or above it when only there is room.
    function auto() {
        const bottom = work.y + work.height
        const above = under.y + 8 + high > bottom && over - work.y > bottom - under.y
        return Qt.point(under.x, above ? over - 8 - high / 2 : under.y + 8 + high / 2)
    }
    // The window goes to its place at once; only what is in it moves.
    function place() {
        let c = auto()
        const at = spot.split(" ").map(Number)
        if (spot !== "" && at.length === 2) c = Qt.point(work.x + work.width * at[0] / 1000, work.y + work.height * at[1] / 1000)
        const clampX = v => Math.max(work.x + wide / 2 + 8, Math.min(work.x + work.width - wide / 2 - 8, v))
        const clampY = v => Math.max(work.y + high / 2 + 8, Math.min(work.y + work.height - high / 2 - 8, v))
        let x_ = clampX(c.x), y_ = clampY(c.y)
        // Never over what it has just drawn for the user.
        const r = drawing
        const hits = r.width > 0 && Math.abs(x_ - r.x - r.width / 2) < (wide + r.width) / 2
            && Math.abs(y_ - r.y - r.height / 2) < (high + r.height) / 2
        if (hits) {
            const below = r.y + r.height + high / 2 + 12, above = r.y - high / 2 - 12
            y_ = clampY(below) === below ? below : clampY(above)
        }
        x = Math.round(x_ - wide / 2)
        y = Math.round(y_ - high / 2)
    }

    Rectangle {
        id: ground
        anchors.fill: parent
        opacity: reply.open ? 1 : 0
        radius: Math.min(height / 2, Math.round(22 * reply.unit))
        color: reply.contrast ? "#000000" : reply.base
        border.color: reply.contrast ? "#ffffff" : Qt.rgba(reply.ink.r, reply.ink.g, reply.ink.b, reply.held ? 0.4 : 0.14)
        border.width: reply.contrast ? 2 : 1
        Behavior on opacity { enabled: !reply.reduced; NumberAnimation { duration: 170 } }
    }

    Text { id: one; visible: false; text: reply.shown; textFormat: Text.PlainText; font { pixelSize: reply.letter; weight: Font.DemiBold; letterSpacing: -0.3 } }
    Column {
        id: body
        opacity: ground.opacity
        x: reply.padX - reply.extent.x
        y: reply.padY
        spacing: 1
        // Even lines: never one word left alone at the end.
        readonly property int lines: Math.ceil(one.implicitWidth / reply.most)
        width: Math.ceil(lines < 2 || reply.shown.includes("\n") ? Math.min(reply.most, one.implicitWidth + 6)
                                    : Math.min(reply.most, one.implicitWidth / lines + reply.letter * 2.6))
        Accessible.role: Accessible.StaticText
        Accessible.name: reply.text

        Repeater {
            id: rep
            model: reply.lines
            onItemAdded: Qt.callLater(reply.measure)
            delegate: Flow {
                id: line
                required property var modelData
                property alias words: inner
                width: body.width
                // A second line break leaves a gap.
                height: modelData.words.length === 0 ? reply.letter * 0.6 : implicitHeight
                LayoutMirroring.enabled: modelData.rtl
                onChildrenRectChanged: Qt.callLater(reply.measure)

                Repeater {
                    id: inner
                    model: line.modelData.words
                    delegate: Item {
                        id: word
                        required property string modelData
                        required property int index
                        readonly property int place: line.modelData.from + index
                        readonly property bool on: place < reply.spoken
                        readonly property bool glued: modelData.endsWith("\u2060")
                        width: Math.min(body.width, t.implicitWidth + (glued || place === reply.said.length - 1 ? 0 : Math.max(5, reply.letter * 0.25)))
                        height: Math.max(one.contentHeight / one.lineCount, t.y + t.contentHeight)
                        Text {
                            id: t
                            x: line.modelData.rtl ? word.width - width : 0
                            // Fonts of different scripts stand on one line.
                            y: one.baselineOffset - baselineOffset
                            // One long word, or a whole sentence in the other direction, wraps by itself.
                            width: Math.min(implicitWidth, body.width)
                            text: word.modelData
                            textFormat: Text.PlainText
                            wrapMode: Text.Wrap
                            Accessible.ignored: true
                            color: reply.contrast ? "#ffffff" : reply.ink
                            opacity: word.on || reply.contrast ? 1 : 0.4
                            font { pixelSize: reply.letter; weight: Font.DemiBold; letterSpacing: -0.3 }
                            Behavior on opacity { enabled: !reply.reduced; NumberAnimation { duration: 170 } }
                        }
                    }
                }
            }
        }
    }

    MouseArea {
        id: hand
        property real fromX
        property real fromY
        property bool drags: false
        anchors.fill: parent
        hoverEnabled: true
        cursorShape: pressed && drags ? Qt.ClosedHandCursor : Qt.OpenHandCursor
        function follow(mouse) {
            if (!drags && Math.hypot(mouse.x - fromX, mouse.y - fromY) < 5) return
            drags = true
            // Not x plus the offset: moves queued before the window has moved would each add it again.
            const at = reply.pointer()
            reply.x = Math.round(at.x - fromX)
            reply.y = Math.round(at.y - fromY)
        }
        onPressed: mouse => { fromX = mouse.x; fromY = mouse.y; drags = false }
        onPositionChanged: mouse => { if (pressed) follow(mouse) }
        onReleased: mouse => {
            if (!drags) { reply.hush(); return }
            follow(mouse)
            const w = reply.work, home = reply.auto()
            let cx = reply.x + reply.width / 2
            const cy = reply.y + reply.height / 2
            // Near the middle line it settles onto it; back under the bar it is free again.
            if (Math.abs(cx - w.x - w.width / 2) < 30) cx = w.x + w.width / 2
            const free = Math.hypot(cx - home.x, cy - home.y) < 50
            const part = v => Math.max(0, Math.min(1000, Math.round(v * 1000)))
            reply.spot = free ? "" : part((cx - w.x) / w.width) + " " + part((cy - w.y) / w.height)
            reply.place()
            reply.moved(reply.spot)
        }
        onWheel: wheel => {
            const next = Math.max(14, Math.min(48, reply.size + (wheel.angleDelta.y > 0 ? 2 : -2)))
            if (next === reply.size) return
            reply.resized(next)
        }
    }
}
