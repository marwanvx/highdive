pragma ComponentBehavior: Bound
import QtQuick

// The bar's body: Highdive's drop and under it a black pill as wide as its words, which grows downward for
// its buttons and for a question. It only draws; Bar.qml owns the state. Its window never moves or changes
// size for that: a moved window shows its old picture in the new place for a frame or two. Only `area`, the
// parts that take clicks and are hidden from the agent, follows the drop and the pill, once per change: each
// change makes the agent take its picture of the screen again.
//
// Nothing under the pointer moves away: the tools appear below the words, and while the pointer is on the bar
// the right end of the words, where Stop stands, stays where it is.
Item {
    id: pill
    property string phase: "Idle"
    property real unit: 1
    property bool reduced: false
    property bool contrast: false
    property var labels: ({})
    // What it does now, if there is something to tell, and whether it only looks or waits for the model.
    property string step
    property bool pondering: false
    // Shown while it works and has no step to tell: one of labels.musings, changed now and then.
    property string musing
    property list<string> milestones: []
    property int current: 0
    property bool queued: false
    // A few words shown in the bar itself for a moment.
    property string note
    // What the agent wants to do, in words; empty when nothing waits for the user.
    property string approval
    // Buttons answer only a moment after the prompt appeared, so a click meant for the app below is not an answer.
    property bool armed: false
    property bool typing: false
    property bool voice: false
    property bool voiceReady: false
    property bool voiceFailed: false
    // The state of a live model's session, and whether it sees the screen.
    property string live
    property bool liveScreen: false
    // Loudness of the voice, 0 to 1.
    property real level: 0
    property real maxWidth: 800
    // How far the pill may reach left of the window's middle before it leaves the screen.
    property real leftRoom: most / 2
    signal microphone
    // The bar is being dragged: the point of its window where the pointer took hold.
    signal dragged(real heldX, real heldY)
    signal dropped
    signal stop
    signal type
    signal settings
    signal quit
    signal carryOn
    // Offered while the task waits for an administrator's window.
    property bool restartable: false
    signal restartElevated
    signal allow
    signal deny

    // The button the pointer rests on, and what it does, shown under the bar.
    property Item hinted: null
    property string hint

    // The right-click menu, in the pill grown taller like a question. A question takes its place.
    property bool menu: false

    // "Held": the task goes on, but only once the user has done something.
    readonly property bool busy: ["Listening", "Thinking", "Acting", "Speaking", "Paused", "Waiting", "Held", "Live"].includes(phase)
    // The one button that stands beside the words: carry on, or restart.
    readonly property bool offered: phase === "Paused" || restartable && phase !== "Waiting"
    readonly property bool working: phase === "Thinking" || phase === "Acting"
    readonly property bool planned: current > 0 && current <= milestones.length

    // Who the drop is now.
    readonly property string look: phase === "Listening" ? "listening"
        : phase === "Speaking" ? "speaking"
        : phase === "Thinking" || phase === "Acting" && pondering ? "thinking"
        : phase === "Acting" ? "acting"
        : phase === "Waiting" || phase === "Held" || phase === "Paused" || phase === "Question" || phase === "Partial" ? "question"
        : phase === "Done" ? "done"
        : phase === "Error" ? "problem"
        : phase === "Live" ? (live === "working" ? "acting" : live === "connecting" ? "thinking" : live === "speaking" ? "speaking"
            : live === "waiting" ? "question" : live === "listening" ? "listening" : "idle")
        : voice && voiceReady ? "listening" : voice ? "thinking" : "idle"
    // What tells apart the states that share a look.
    readonly property string mood: phase === "Paused" ? "rest" : phase === "Held" ? "patient"
        : phase === "Question" ? "ask" : phase === "Partial" ? "unsure"
        : phase === "Idle" && voiceFailed ? "deaf" : ""
    // The pointer carries it by this much; it was put down; it met an edge of the screen.
    function carried(dx, dy) { figure.carried(dx, dy) }
    function putDown() { figure.putDown() }
    function bump() { figure.bump() }
    property color tone: figure.tone
    Behavior on tone { enabled: !pill.reduced; ColorAnimation { duration: 260 } }

    // In pixels of a 100 % desktop: everything is scaled by `unit`. From the window's top: the drop's middle, the
    // pill's top, and its row of words.
    readonly property real dropY: 46
    readonly property real pillTop: 80
    readonly property real row: 34
    readonly property real core: pillTop + row / 2
    readonly property real side: 14
    readonly property real most: Math.min(560, maxWidth / unit - 2 * side)
    // Room for the tools under the words and a hint under those: kept, so that nothing moves to make it.
    readonly property real below: pillTop + row + 34
    readonly property real reserve: below + 32

    // Closing is always the last button, so it is in the same place in every state.
    readonly property var tools: (phase === "Listening" || phase === "Speaking" || phase === "Paused"
            ? (voice ? ["mic"] : [])
        : busy ? (voice || phase === "Live" ? ["mic"] : []).concat(queued ? [] : ["keyboard"])
        : ["mic", "keyboard", "settings"]).concat(["close"])
    // Quiet until you come near. A moment is given to cross from the drop to the pill.
    readonly property bool hovered: dropHover.hovered || pillHover.hovered
    property bool near: false
    onHoveredChanged: {
        if (hovered) {
            leaving.stop()
            if (!near) pin = rowWidth / 2
            near = true
        } else leaving.restart()
    }
    Timer { id: leaving; interval: 300; onTriggered: { pill.near = false; pill.pin = -1 } }
    readonly property bool tooled: (near || typing) && phase !== "Waiting" && phase !== "Speaking" && !menu
    // Nothing to say and nobody near: only the drop.
    readonly property bool shown: phase !== "Idle" || near || typing || menu || note !== "" || voice || voiceFailed
    // Where the right end of the words stays while the pointer is on the bar, from the middle; else -1.
    property real pin: -1

    // What the words say without a note.
    readonly property string own: phase === "Waiting" ? labels.allowTitle ?? ""
        : phase === "Live" ? [labels.live, live === "working" && step ? step : (labels.liveStates ?? {})[live]].join("  ·  ")
        : phase === "Held" ? labels.held ?? ""
        : phase === "Listening" ? labels.listening ?? ""
        : phase === "Speaking" ? (labels.liveStates ?? {}).speaking ?? ""
        : working ? [planned ? milestones[current - 1] : step, queued ? labels.queued : ""].filter(words => words).join("  ·  ")
        : phase === "Paused" ? labels.paused ?? ""
        : phase === "Error" ? labels.error ?? ""
        : phase === "Partial" ? labels.partialResult ?? ""
        : phase === "Done" ? labels.done ?? ""
        : phase === "Question" ? labels.answer ?? ""
        : voice ? (voiceReady ? labels.micOn : labels.micStarting) ?? ""
        : voiceFailed ? labels.micError ?? ""
        : "Highdive"
    readonly property bool noted: note !== "" && ["Idle", "Thinking", "Acting", "Held"].includes(phase)
    // Only its first line, so that a long message with line breaks still fits.
    readonly property string words: noted ? note.replace(/\s+/g, " ").slice(0, 200)
        : own !== "" ? own : musing !== "" ? musing : labels.thinking ?? ""
    readonly property bool mused: own === "" && !noted

    // The row: bars while something runs, the words, then the offered button and Stop.
    readonly property bool barred: busy && phase !== "Waiting"
    readonly property real before: 13 + (barred ? 27 : 0)
    readonly property real after: (offered ? carry.width + 9 : 0) + (busy ? 38 : 13)
    readonly property bool seeing: phase === "Live" && liveScreen
    // The widest the words may be: to the edge of the screen or of this window when the right end is pinned.
    readonly property real wordsMost: Math.max(40, Math.min(working ? 400 : most, pin < 0 ? most : pin + Math.min(leftRoom, most / 2)) - before - after)
    readonly property real wordsWidth: Math.min(wordsMost, Math.ceil(Math.max(measure.implicitWidth, seeing ? sees.implicitWidth : 0)) + 1)
    readonly property real rowWidth: before + wordsWidth + after
    readonly property real toolsWidth: tools.length * 30 + 8
    readonly property real askWidth: Math.min(most, Math.max(260, Math.min(360, Math.ceil(asked.implicitWidth) + 28)))
    // What stands under the row, centred.
    readonly property real under: phase === "Waiting" ? askWidth : menu ? 190 : tooled ? toolsWidth : 0

    // The pill's edges from the window's middle, and its height.
    readonly property real rowRight: pin < 0 ? rowWidth / 2 : pin
    readonly property real wantL: Math.min(rowRight - rowWidth, -under / 2)
    readonly property real wantR: Math.max(rowRight, under / 2)
    readonly property real wantH: phase === "Waiting" ? row + ask.implicitHeight + 16
        : (menu ? row + choices.implicitHeight + 4 : tooled ? row + 27 : row) + (seeing && !menu && !tooled ? 3 : 0)

    // When a button or the words last moved under the pointer: a click right after was aimed at something else.
    // Stop is never held back.
    property double movedAt: 0
    function fresh() { return Date.now() - movedAt < 400 }
    onToolsChanged: movedAt = Date.now()
    function hintFor(button, words) {
        hinted = button
        hinting.words = words
        hinting.restart()
    }
    function unhint(button) {
        if (hinted !== button) return
        hinting.stop()
        hinted = null
        hint = ""
    }
    Timer { id: hinting; property string words; interval: 500; onTriggered: pill.hint = words }

    // While words come and go it keeps the room of the longest: each change of that room makes the agent look
    // at the screen again.
    Column {
        id: musings
        visible: false
        Repeater {
            model: (pill.labels.musings ?? []).concat([pill.labels.thinking ?? ""])
            Text {
                required property string modelData
                text: modelData
                textFormat: Text.PlainText
                font { pixelSize: 13; weight: Font.Medium }
            }
        }
    }
    onWorkingChanged: if (!working) musing = ""
    Timer {
        // A short task ends without any.
        interval: pill.musing === "" ? 2000 : 5000
        repeat: true
        running: pill.working && pill.own === "" && figure.onScreen
        onTriggered: {
            const others = (pill.labels.musings ?? []).filter(words => words !== pill.musing)
            if (others.length > 0) pill.musing = others[Math.floor(Math.random() * others.length)]
        }
    }

    // The widest and tallest it can be. Even, so that the middle is on a pixel.
    width: 2 * Math.ceil((most + 2 * side) * unit / 2)
    height: Math.ceil(400 * unit)

    // What takes clicks now: the drop, down to the pill, and the pill. Rectangles of the window, in its units.
    readonly property real dropHalf: figure.reach
    readonly property real dropTop: dropY - figure.reach - figure.hop
    readonly property real longest: mused && working ? before + Math.min(musings.width, wordsMost) + after : 0
    readonly property real regionL: longest ? Math.min(wantL, pin < 0 ? -longest / 2 : pin - longest) : wantL
    readonly property real regionR: longest && pin < 0 ? Math.max(wantR, longest / 2) : wantR
    readonly property var need: [
        -dropHalf, Math.max(0, dropTop), dropHalf, shown ? pillTop : dropY + dropHalf,
        shown ? regionL - 3 : 0, shown ? pillTop - 2 : 0, shown ? regionR + 3 : 0,
        shown ? Math.max(pillTop + wantH + 3, hint !== "" ? pillTop + wantH + 32 : 0) : 0
    ]
    // It gives space back late while a task runs, so that steps which come and go do not keep changing it.
    property var taken: []
    readonly property var area: {
        const t = taken, x = width / 2, u = unit
        if (t.length === 0) return []
        const rect = (a, b, c, d) => c > a && d > b ? Qt.rect(Math.floor(x + a * u), Math.floor(b * u),
            Math.ceil((c - a) * u) + 1, Math.ceil((d - b) * u) + 1) : null
        return [rect(t[0], t[1], t[2], t[3]), rect(t[4], t[5], t[6], t[7])].filter(r => r)
    }
    // One rectangle around it all.
    readonly property rect room: area.reduce((all, r) => {
        const x = Math.min(all.x, r.x), y = Math.min(all.y, r.y)
        return Qt.rect(x, y, Math.max(all.x + all.width, r.x + r.width) - x, Math.max(all.y + all.height, r.y + r.height) - y)
    }, area[0] ?? Qt.rect(0, 0, 0, 0))
    // Both rectangles of `a` and `b` covered.
    function cover(a, b) {
        const out = []
        for (let i = 0; i < 8; i += 4) {
            const empty = r => !(r[i + 2] > r[i] && r[i + 3] > r[i + 1])
            const from = empty(a) ? b : a, to = empty(b) ? from : b
            out.push(Math.min(from[i], to[i]), Math.min(from[i + 1], to[i + 1]), Math.max(from[i + 2], to[i + 2]), Math.max(from[i + 3], to[i + 3]))
        }
        return out
    }
    function same(a, b) { return a.length === b.length && a.every((v, i) => Math.abs(v - b[i]) < 0.5) }
    function fit() {
        const next = taken.length ? cover(taken, need) : need
        if (!same(next, taken)) taken = next
        if (!same(taken, need)) shrink.restart()
    }
    onNeedChanged: Qt.callLater(fit)
    Timer { id: shrink; interval: pill.working ? 8000 : pill.reduced ? 1 : 500; onTriggered: pill.taken = pill.need }

    // Springs, so an interrupted change carries its speed into the next one.
    property real l: -45
    property real r: 45
    property real h: row
    property var v: [0, 0, 0]
    property bool moving: false
    function settle() { l = wantL; r = wantR; h = wantH; v = [0, 0, 0]; moving = false }
    // Without motion, or out of sight, it takes its new shape at once.
    // One that is leaving keeps its shape while it fades.
    function reshape() { if (!shown) return; if (reduced || !figure.onScreen) settle(); else moving = true }
    // Round things near its ends show once the pill has reached them: a clip has square corners.
    function uncovered(from, to) { return !moving || l + 4 <= from && r - 4 >= to }
    function advance(dt) {
        const to = [wantL, wantR, wantH], at = [l, r, h], speed = v.slice()
        // Small steps, so that a late frame cannot throw a spring past its end.
        for (let left = Math.min(0.05, dt); left > 0; left -= 0.008) {
            const step = Math.min(0.008, left)
            for (let i = 0; i < 3; i++) {
                speed[i] += ((to[i] - at[i]) * 260 - speed[i] * 26) * step
                at[i] += speed[i] * step
            }
        }
        const done = at.every((value, i) => Math.abs(value - to[i]) < 0.3 && Math.abs(speed[i]) < 4)
        v = done ? [0, 0, 0] : speed
        l = done ? to[0] : at[0]
        r = done ? to[1] : at[1]
        h = done ? to[2] : at[2]
        moving = !done
    }
    // A pill that is coming is already as wide as it will be; it grows out of the middle.
    onShownChanged: { figure.stir(); if (shown && body.opacity === 0) settle() }
    onNoteChanged: figure.stir()
    onReducedChanged: reshape()
    onWantLChanged: reshape()
    onWantRChanged: reshape()
    onWantHChanged: reshape()
    FrameAnimation {
        running: pill.moving && !pill.reduced && figure.onScreen
        onTriggered: pill.advance(frameTime)
    }
    onPhaseChanged: { movedAt = Date.now(); unhint(hinted); if (phase === "Waiting") menu = false }
    Component.onCompleted: { settle(); taken = need }

    Loader {
        source: "Tray.qml"
        onLoaded: {
            item.labels = Qt.binding(() => pill.labels)
            item.voice = Qt.binding(() => pill.voice)
            item.show.connect(() => { if (!pill.typing) pill.type() })
            item.microphone.connect(pill.microphone)
            item.settings.connect(pill.settings)
            item.quit.connect(pill.quit)
        }
    }

    // A click on the drop or the words of the idle bar opens the text box.
    function open() { figure.poke(); if (!busy && !fresh()) type() }
    // The bar never has the focus, so it cannot see a click elsewhere: leaving it closes the menu.
    Timer {
        interval: 1500
        running: pill.menu && !pill.near
        onTriggered: pill.menu = false
    }
    // Anywhere on the drop or the pill, its buttons too: once the pointer has moved this far it is not a click.
    component Drag: DragHandler {
        target: null
        grabPermissions: PointerHandler.CanTakeOverFromAnything
        // Told on starting too: a busy bar may see only one move.
        function move() { pill.dragged(centroid.scenePressPosition.x, centroid.scenePressPosition.y) }
        onActiveChanged: active ? move() : pill.dropped()
        onCentroidChanged: if (active && centroid.pressedButtons !== Qt.NoButton) move()
    }

    Drop {
        id: figure
        x: pill.width / 2
        y: pill.dropY * pill.unit
        unit: pill.unit
        look: pill.look
        face: pill.mood
        reading: pill.typing
        level: pill.level
        calm: pill.phase === "Idle"
        reduced: pill.reduced
        contrast: pill.contrast
        onScreen: pill.visible && Window.visibility !== Window.Hidden && Window.visibility !== Window.Minimized
        gaze: dropHover.hovered ? Qt.point(dropHover.point.position.x - dropArea.width / 2,
                                           dropHover.point.position.y - (pill.dropY - pill.dropTop) * pill.unit)
            : pillHover.hovered ? Qt.point(pillHover.point.scenePosition.x - pill.width / 2,
                                           pillHover.point.scenePosition.y - pill.dropY * pill.unit)
            : Qt.point(0, 0)
        onStepped: bars.draw()
    }

    Item {
        id: dropArea
        x: pill.width / 2 - pill.dropHalf * pill.unit
        y: pill.dropTop * pill.unit
        width: 2 * pill.dropHalf * pill.unit
        height: ((pill.shown ? pill.pillTop : pill.dropY + pill.dropHalf) - pill.dropTop) * pill.unit
        Accessible.role: Accessible.Button
        Accessible.name: "Highdive"
        Accessible.ignored: pill.busy
        Accessible.onPressAction: pill.open()
        HoverHandler { id: dropHover }
        Drag {}
        MouseArea {
            anchors.fill: parent
            acceptedButtons: Qt.LeftButton | Qt.RightButton
            cursorShape: pill.busy ? Qt.ArrowCursor : Qt.PointingHandCursor
            onClicked: mouse => {
                if (mouse.button === Qt.RightButton) pill.menu = !pill.menu && pill.phase !== "Waiting"
                else pill.open()
            }
        }
    }

    Item {
        id: canvas
        width: pill.width / pill.unit
        height: pill.height / pill.unit
        scale: pill.unit
        transformOrigin: Item.TopLeft
        readonly property real middle: width / 2

        // Qt's software renderer leaves parts of moving icons behind. This is too faint to see, but each change of it
        // draws the whole place again. With no alpha at all Qt would skip it.
        Rectangle {
            visible: GraphicsInfo.api === GraphicsInfo.Software && (pill.moving || body.opacity > 0 && body.opacity < 1)
            x: canvas.middle + Math.min(pill.l, pill.wantL) - 20
            y: pill.pillTop - 8
            width: Math.max(pill.r, pill.wantR) - Math.min(pill.l, pill.wantL) + 40
            height: Math.max(pill.h, pill.wantH) + 48
            color: Qt.rgba(0.05 * (Math.round((pill.r - pill.l + pill.h) * 4) % 8), 0, 0, 0.005)
        }

        Rectangle {
            id: body
            x: canvas.middle + pill.l
            y: pill.pillTop
            width: pill.r - pill.l
            height: pill.h
            radius: Math.min(height / 2, 20)
            clip: true
            color: pill.contrast ? "#000000" : "#08090c"
            border.color: pill.contrast ? "#ffffff"
                : Qt.rgba(pill.tone.r * 0.55 + 0.067, pill.tone.g * 0.55 + 0.074, pill.tone.b * 0.55 + 0.09, 1)
            border.width: pill.contrast ? 2 : 1
            opacity: pill.shown ? 1 : 0
            scale: pill.shown ? 1 : 0.6
            transformOrigin: Item.Top
            enabled: pill.shown
            Behavior on opacity { enabled: !pill.reduced; NumberAnimation { duration: 200 } }
            Behavior on scale { enabled: !pill.reduced; NumberAnimation { duration: 300; easing.type: Easing.OutBack } }

            HoverHandler { id: pillHover; enabled: pill.shown }
            Drag {}
            MouseArea {
                anchors.fill: parent
                z: 1
                acceptedButtons: Qt.RightButton
                onClicked: pill.menu = !pill.menu && pill.phase !== "Waiting"
            }

            // Everything inside stands where it will be once the pill has its width: it is uncovered, never squeezed.
            Item {
                id: inside
                x: -pill.l
                y: 0
                // Leaving, it is only the black shape: the words of the idle bar must not flash in it.
                visible: pill.shown

                Item {
                    id: line
                    x: pill.rowRight - pill.rowWidth
                    width: pill.rowWidth
                    height: pill.row

                    // The words of the idle bar open the text box.
                    MouseArea {
                        anchors.fill: parent
                        enabled: !pill.busy
                        cursorShape: Qt.PointingHandCursor
                        onClicked: pill.open()
                    }

                    Row {
                        id: bars
                        x: 13
                        y: (pill.row - height) / 2
                        height: 16
                        spacing: 2.5
                        visible: pill.barred
                        opacity: pill.uncovered(line.x + 9, line.x + 30) ? 1 : 0
                        function draw() {
                            const t = figure.clock, heard = pill.look === "listening" || pill.look === "speaking"
                            for (let i = 0; i < 4; i++)
                                waves.itemAt(i).height = pill.reduced ? 4
                                    : heard ? Math.min(16, 4 + figure.loud * 13 * (0.55 + 0.45 * Math.sin(t * 9 + i * 1.7)))
                                    : pill.look === "thinking" || pill.look === "acting" ? 4 + 5 * Math.max(0, Math.sin(t * 5 - i * 0.8)) : 4
                        }
                        Repeater {
                            id: waves
                            model: 4
                            Rectangle {
                                width: 2.5
                                height: 4
                                radius: 1.25
                                anchors.verticalCenter: parent.verticalCenter
                                color: pill.tone
                            }
                        }
                    }

                    // Whatever is on screen is untrusted: plain text, never markup.
                    Text {
                        id: label
                        x: pill.before
                        y: (pill.row - height) / 2 - (sees.visible ? 5 : 0)
                        width: pill.wordsWidth
                        text: pill.words
                        textFormat: Text.PlainText
                        maximumLineCount: 1
                        elide: Text.ElideRight
                        horizontalAlignment: Text.AlignLeft
                        color: pill.contrast || pill.phase !== "Idle" || pill.note !== "" ? "#f2f4f8" : "#b6bdca"
                        font { pixelSize: 13; weight: Font.Medium }
                        Accessible.role: Accessible.StaticText
                        Accessible.name: text
                        onTextChanged: if (!pill.reduced) arriving.restart()
                        NumberAnimation { id: arriving; target: label; property: "opacity"; from: 0.25; to: 1; duration: 160 }
                    }
                    Text {
                        id: measure
                        visible: false
                        text: pill.words
                        textFormat: Text.PlainText
                        maximumLineCount: 1
                        font: label.font
                    }

                    // Under the state, not beside it: a narrow bar would cut it off.
                    Text {
                        id: sees
                        visible: pill.seeing
                        x: label.x
                        y: pill.row - height - (pill.tooled || pill.menu ? 2 : 0)
                        width: label.width
                        text: pill.labels.liveScreen ?? ""
                        textFormat: Text.PlainText
                        elide: Text.ElideRight
                        color: pill.contrast ? "#ffffff" : "#8cc4ff"
                        font.pixelSize: 10
                        Accessible.name: text
                    }

                    BarButton {
                        id: carry
                        x: line.width - (pill.busy ? 38 : 13) - width
                        y: (pill.row - height) / 2
                        height: 26
                        visible: pill.offered
                        label: (pill.restartable ? pill.labels.restartAdmin : pill.labels.carryOn) ?? ""
                        strong: true
                        unit: 0.9
                        reduced: pill.reduced
                        onClicked: if (!pill.fresh()) pill.restartable ? pill.restartElevated() : pill.carryOn()
                    }

                    // Stop is always there while something runs.
                    Rectangle {
                        x: line.width - 29
                        y: (pill.row - height) / 2
                        width: 24
                        height: 24
                        radius: 12
                        visible: pill.busy
                        opacity: pill.uncovered(line.x + x, line.x + x + width) ? 1 : 0
                        color: halt.containsMouse ? "#ff5a5f" : "#262a33"
                        border.color: pill.contrast ? "#ffffff" : "transparent"
                        scale: halt.pressed && !pill.reduced ? 0.88 : 1
                        Accessible.role: Accessible.Button
                        Accessible.name: pill.labels.stop ?? ""
                        Accessible.ignored: !pill.busy
                        Accessible.onPressAction: pill.stop()
                        Rectangle { anchors.centerIn: parent; width: 8; height: 8; radius: 2; color: "#f2f4f8" }
                        MouseArea {
                            id: halt
                            anchors.fill: parent
                            anchors.margins: -3
                            hoverEnabled: true
                            cursorShape: Qt.PointingHandCursor
                            onClicked: pill.stop()
                        }
                    }
                }

                Row {
                    x: -width / 2
                    y: pill.row - 5
                    spacing: 2
                    visible: pill.tooled
                    Repeater {
                        model: pill.tools
                        delegate: BarButton {
                            required property string modelData
                            readonly property string words: modelData === "settings" ? pill.labels.settings ?? ""
                                : modelData === "close" ? qsTr("Close Highdive")
                                : modelData === "keyboard" ? (pill.typing ? qsTr("Close the text box") : qsTr("Type a request"))
                                : (pill.voice ? pill.labels.endMic : pill.labels.startMic) ?? ""
                            glyph: modelData
                            width: 28
                            height: 28
                            unit: 0.9
                            // Filled while what it opens is open.
                            strong: modelData === "mic" && pill.voice || modelData === "keyboard" && pill.typing
                            quiet: true
                            reduced: pill.reduced
                            Accessible.name: words
                            onHoveredChanged: hovered ? pill.hintFor(this, words) : pill.unhint(this)
                            onWordsChanged: if (pill.hinted === this) pill.hintFor(this, words)
                            Component.onDestruction: pill.unhint(this)
                            onClicked: {
                                if (pill.fresh()) return
                                modelData === "settings" ? pill.settings() : modelData === "mic" ? pill.microphone()
                                    : modelData === "close" ? pill.quit() : pill.type()
                            }
                        }
                    }
                }

                Column {
                    id: choices
                    x: -width / 2
                    y: pill.row - 4
                    width: 178
                    spacing: 4
                    visible: pill.menu
                    BarButton {
                        width: parent.width; height: 30
                        label: pill.labels.settings
                        ringed: pill.contrast
                        reduced: pill.reduced
                        onClicked: { pill.menu = false; pill.settings() }
                    }
                    BarButton {
                        width: parent.width; height: 30
                        label: pill.labels.quit
                        ringed: pill.contrast
                        reduced: pill.reduced
                        onClicked: pill.quit()
                    }
                }

                // The question, inside the same pill grown taller: what is about to happen, the way out first.
                Column {
                    id: ask
                    x: -width / 2
                    y: pill.row + 2
                    width: pill.askWidth - 20
                    spacing: 10
                    visible: pill.phase === "Waiting"
                    Text {
                        id: asked
                        width: parent.width
                        // A long question shrinks to fit the window: what is about to be done or kept stays readable.
                        height: Math.min(implicitHeight, 127)
                        text: pill.approval
                        textFormat: Text.PlainText
                        wrapMode: Text.Wrap
                        fontSizeMode: Text.VerticalFit
                        minimumPixelSize: 10
                        elide: Text.ElideRight
                        horizontalAlignment: lineCount > 1 ? Text.AlignLeft : Text.AlignHCenter
                        color: pill.contrast ? "#ffffff" : "#d5dae3"
                        lineHeight: 1.2
                        font.pixelSize: 14
                    }
                    Row {
                        spacing: 8
                        // Their round ends show once the pill has grown around them: a clip has square corners.
                        opacity: !pill.moving || pill.h >= pill.wantH - 8 && pill.uncovered(-ask.width / 2, ask.width / 2) ? 1 : 0
                        BarButton {
                            width: (ask.width - 8) / 2; height: 30
                            label: pill.labels.deny
                            ringed: pill.contrast
                            ready: pill.armed
                            reduced: pill.reduced
                            onClicked: pill.deny()
                        }
                        BarButton {
                            width: (ask.width - 8) / 2; height: 30
                            label: pill.labels.allow
                            strong: true
                            ready: pill.armed
                            reduced: pill.reduced
                            onClicked: pill.allow()
                        }
                    }
                    Text {
                        // A live model never takes a spoken answer.
                        visible: pill.voice && pill.voiceReady && pill.live === ""
                        width: parent.width
                        horizontalAlignment: Text.AlignHCenter
                        text: pill.labels.hint
                        textFormat: Text.PlainText
                        color: "#aab2c0"
                        font.pixelSize: 12
                    }
                }
            }
        }

        Rectangle {
            readonly property real middle: pill.hinted ? pill.hinted.mapToItem(canvas, pill.hinted.width / 2, 0).x : 0
            visible: pill.hint !== "" && pill.tooled
            // Under its button, but never wider out than the pill, so it stays inside what takes clicks.
            x: Math.max(body.x, Math.min(middle - width / 2, body.x + body.width - width))
            y: pill.pillTop + pill.h + 4
            width: tipText.implicitWidth + 20
            height: 24
            radius: 12
            color: pill.contrast ? "#000000" : "#08090c"
            border.color: pill.contrast ? "#ffffff" : "#3a4150"
            border.width: pill.contrast ? 2 : 1
            Accessible.ignored: true
            Text {
                id: tipText
                anchors.centerIn: parent
                text: pill.hint
                textFormat: Text.PlainText
                color: "#f5f8ff"
                font.pixelSize: 12
            }
        }
    }
}
