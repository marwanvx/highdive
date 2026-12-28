pragma ComponentBehavior: Bound
import QtQuick

// The bar's body: black glass, one line of words, and light that says what Highdive is doing. A drop with
// Stop leaves it while something runs, and it grows downward for a question. It only draws; Bar.qml owns the
// state. Its window never moves or changes size: a moved window shows its old picture in the new place for a
// frame or two. Only `room`, the part that takes clicks and is hidden from the agent, follows the body, once
// per change: each change makes the agent take its picture of the screen again.
Item {
    id: pill
    property string phase: "Idle"
    property real unit: 1
    property bool reduced: false
    property bool contrast: false
    property var labels: ({})
    // The current step, one short line, and what kind of work it is: act open read click type scroll.
    property string step
    property string doing: "act"
    property list<string> milestones: []
    property int current: 0
    property bool queued: false
    property string transcript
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
    // The state of a live conversation, and whether it sees the screen.
    property string live
    property bool liveScreen: false
    // Loudness of the voice, 0 to 1.
    property real level: 0
    property real maxWidth: 800
    signal microphone
    // By how much the pointer has moved the bar since the last time.
    signal dragged(real dx, real dy)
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

    // The right-click menu, in the body grown taller like a question. A question takes its place.
    property bool menu: false

    // "Held": the task goes on, but only once the user has done something.
    readonly property bool busy: ["Listening", "Thinking", "Acting", "Speaking", "Paused", "Waiting", "Held", "Live"].includes(phase)
    readonly property bool voiced: phase === "Listening" || phase === "Speaking"
    // The one button that stands in the body beside the state: carry on, or restart.
    readonly property bool offered: phase === "Paused" || restartable && phase !== "Waiting"
    readonly property bool working: phase === "Thinking" || phase === "Acting"
    readonly property bool planned: current > 0 && current <= milestones.length
    property color tone: contrast ? "#ffe34d"
        : phase === "Waiting" || phase === "Held" || phase === "Paused" || phase === "Partial" ? "#ffb04f"
        : phase === "Error" ? "#ff5a5f" : phase === "Done" ? "#74f7c0" : "#78c0ff"
    Behavior on tone { enabled: !pill.reduced; ColorAnimation { duration: 260 } }

    // The body's height, the space around it for its light, and the drop. In pixels of a 100 % desktop:
    // everything inside is scaled by `unit`. Everything that stands in the body follows `tall`.
    readonly property real tall: 44
    readonly property real side: 14
    readonly property real brim: 6
    readonly property real foot: 18
    // The drop's radius (its button is twice that), and how far its middle moves out of the body.
    readonly property real bead: tall / 2 - 3
    readonly property real drop: tall + 5

    // Closing is always the last button, so it is in the same place in every state.
    readonly property var tools: (phase === "Listening" || phase === "Speaking" || phase === "Paused"
            ? (voice ? ["mic"] : [])
        : busy ? (voice ? ["mic"] : []).concat(queued ? [] : ["keyboard"])
        : ["mic", "keyboard", "settings"]).concat(["close"])
    // Quiet until you come near.
    readonly property bool near: hover.hovered || typing
    readonly property bool tooled: near && phase !== "Waiting" && phase !== "Speaking"
    readonly property real most: Math.min(560, maxWidth / unit - 2 * side - drop)
    function wide(tooled) {
        return Math.min(most, phase === "Waiting" ? 420
            : phase === "Speaking" ? tall
            : phase === "Listening" ? Math.max(170, spoken.implicitWidth + tall + 30) + (tooled ? tools.length * 34 : 0)
            : Math.max(busy ? 150 : 140, unnoted.implicitWidth + tall + 30
                + (!tooled && phase === "Acting" && planned ? 9 * milestones.length + 15 : 0)
                + (offered ? carry.implicitWidth + 4 : 0)
                + (tooled ? tools.length * 34 : 0)))
    }
    readonly property real natural: wide(tooled)
    // While a task runs the body keeps the room of its recent words, so that steps which come and go do not
    // keep it moving. The pointer's buttons are not words: their room goes when the pointer does. Only now and
    // then, and only for a clear gain, it lets go of what nothing has used since the last time: each change of
    // room makes the agent take its picture of the screen again.
    readonly property real needs: wide(false)
    property real floor: 0
    property real recent: 0
    onNeedsChanged: if (working) { floor = Math.max(floor, needs); recent = Math.max(recent, needs) }
    onWorkingChanged: floor = recent = working ? needs : 0
    function settleBack() {
        if (floor - recent > 24) floor = recent
        recent = needs
    }
    Timer { interval: 8000; repeat: true; running: pill.working; onTriggered: pill.settleBack() }
    readonly property real wantW: Math.max(natural, Math.min(most, floor), menu ? 200 : 0)
    readonly property real wantH: phase === "Waiting" ? tall + 8 + ask.implicitHeight + 18 : menu ? tall + choices.implicitHeight + 10 : tall

    readonly property real needW: wantW + (busy ? drop : 0) + 2 * side
    // A hint needs room below the body: it must be inside `room`, like everything the bar draws.
    readonly property real needH: brim + wantH + (hint !== "" ? 36 : foot)
    property real roomW: 168
    property real roomH: 68
    function fit() {
        roomW = Math.max(roomW, needW)
        roomH = Math.max(roomH, needH)
        shrink.restart()
    }
    onNeedWChanged: fit()
    onNeedHChanged: fit()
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
    Component.onCompleted: fit()
    Timer { id: shrink; interval: pill.reduced ? 1 : 480; onTriggered: { pill.roomW = pill.needW; pill.roomH = pill.needH } }
    // The widest and tallest it can be. Even, so that the middle is on a pixel.
    width: 2 * Math.ceil((most + drop + 2 * side) * unit / 2)
    height: Math.ceil(300 * unit)
    readonly property rect room: Qt.rect(Math.floor((width - roomW * unit) / 2), 0, Math.ceil(roomW * unit) + 1, Math.ceil(roomH * unit))

    // Springs, so an interrupted change carries its speed into the next one.
    property real clock: 0
    property real w: 140
    property real h: tall
    property real d: 0
    property var v: ({ w: 0, h: 0, d: 0 })
    property real lift: 0
    property real beam: 0
    property real flash: 0
    property vector3d loud: Qt.vector3d(0, 0, 0)
    // Still and settled, it stops drawing: that costs nothing.
    property real rest: 0
    readonly property bool lively: working || voiced || phase === "Waiting"
        || phase === "Live" && live !== "waiting"
    readonly property bool awake: lively || rest < 2.2
    onBusyChanged: if (busy) retry(Date.now())
    onPhaseChanged: { unhint(hinted); rest = 0; if (phase === "Waiting") menu = false; if (phase === "Done" && !reduced) flash = 1 }
    onWantWChanged: rest = 0
    onWantHChanged: rest = 0
    // A computer that cannot keep up gets the same bar without its light, drawn 30 times a second at most. It
    // may only be busy with a game for a while, so a later task tries the light again: after 30 s at first, then
    // each time twice as long, up to 10 minutes, so that a computer that is simply slow rarely sees it change.
    readonly property bool software: GraphicsInfo.api === GraphicsInfo.Software
    property bool slow: false
    readonly property bool plain: contrast || software || slow
    property real pace: 0.016
    property real struggle: 0
    property real fine: 0
    property real patience: 30000
    property real retryAt: 0
    // One frame took `dt` seconds; `now` in milliseconds.
    function paced(dt, now) {
        // A longer gap is a locked, hidden or suspended screen, not a slow frame.
        if (slow || dt > 1) return
        pace += (Math.min(0.2, dt) - pace) * 0.04
        const behind = pace > 0.045
        struggle = behind ? struggle + Math.min(0.1, dt) : 0
        fine = behind ? 0 : fine + dt
        if (fine > 10) patience = 30000
        // A moment of load is not a slow computer.
        if (struggle < 2) return
        slow = true
        retryAt = now + patience
        patience = Math.min(600000, patience * 2)
    }
    function retry(now) {
        if (!slow || now < retryAt) return
        slow = false
        pace = 0.016
        struggle = 0
        fine = 0
    }

    // Work can take minutes: once settled, 30 frames a second are enough for its light. A timer, because a
    // running animation makes Qt draw every frame of the screen.
    property bool calm: false
    FrameAnimation {
        running: pill.awake && pill.visible && !pill.calm
        onTriggered: {
            if (currentFrame > 5) pill.paced(frameTime, Date.now())
            pill.advance(Math.min(0.033, frameTime))
        }
    }
    Timer {
        interval: 33
        repeat: true
        running: pill.awake && pill.visible && pill.calm
        onTriggered: pill.advance(0.033)
    }

    function advance(dt) {
        calm = slow || (working || phase === "Waiting") && Math.abs(w - wantW) + Math.abs(h - wantH) + Math.abs(d - 1) < 0.3
        pill.rest = pill.lively ? 0 : pill.rest + dt
        if (pill.reduced) {
            pill.w = pill.wantW; pill.h = pill.wantH; pill.d = pill.busy ? 1 : 0
            pill.lift = pill.voiced ? 1 : 0; pill.beam = 0; pill.flash = 0
            pill.loud = Qt.vector3d(pill.level, pill.level * 0.6, 0)
            return
        }
        pill.clock += dt
        const spring = (now, to, key, k, c) => {
            pill.v[key] += ((to - now) * k - pill.v[key] * c) * dt
            return now + pill.v[key] * dt
        }
        pill.w = spring(pill.w, pill.wantW, "w", 210, 21)
        pill.h = spring(pill.h, pill.wantH, "h", 230, 23)
        pill.d = spring(pill.d, pill.busy ? 1 : 0, "d", 150, 17)
        const ease = (now, to, rate) => now + (to - now) * (1 - Math.exp(-rate * dt))
        pill.lift = ease(pill.lift, pill.voiced ? 1 : 0, 7)
        pill.beam = ease(pill.beam, pill.working ? 1 : pill.phase === "Waiting" ? 0.75 : 0, 6)
        pill.flash = ease(pill.flash, 0, 2.4)
        // The spoken voice has no known level here, so it moves gently while it speaks.
        const t = pill.clock, to = pill.phase === "Speaking"
            ? 0.3 + 0.5 * Math.abs(Math.sin(t * 6)) * (0.65 + 0.35 * Math.sin(t * 2.6)) : pill.voiced ? pill.level : 0
        // Sounds hit at once and fall away slower, the high ones quickest.
        const hear = (now, to, fall) => ease(now, to, to > now ? 38 : fall)
        pill.loud = Qt.vector3d(hear(pill.loud.x, to, 6), hear(pill.loud.y, to * 0.7, 9), hear(pill.loud.z, to * to * 0.8, 15))
    }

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

    Item {
        id: canvas
        width: pill.width / pill.unit
        height: pill.height / pill.unit
        scale: pill.unit
        transformOrigin: Item.TopLeft
        readonly property real apart: Math.max(0, Math.min(1.1, pill.d))
        readonly property real bx: Math.round((width - pill.w - Math.min(1, apart) * pill.drop) / 2 * 4) / 4
        readonly property real dropX: bx + pill.w - pill.bead - 2 + apart * pill.drop
        readonly property real dropY: pill.brim + pill.tall / 2

        ShaderEffect {
            id: skin
            visible: !pill.plain
            x: Math.round((canvas.width - pill.roomW) / 2)
            width: pill.roomW
            height: pill.roomH
            property real clock: pill.clock
            property real voice: pill.lift
            property real low: pill.loud.x
            property real mid: pill.loud.y
            property real high: pill.loud.z
            property real runner: pill.beam
            property real flash: pill.flash
            property real press: 0
            property real apart: canvas.apart
            property size area: Qt.size(width, height)
            property vector4d body: Qt.vector4d(canvas.bx - x, pill.brim, pill.w, pill.h)
            // The last number is the body's corner radius: half its height.
            property vector4d drop: Qt.vector4d(canvas.dropX - x, canvas.dropY, pill.bead, pill.tall / 2)
            property color tone: pill.tone
            property color under: "#000000"
            fragmentShader: "shaders/skin.frag.qsb"
        }

        // Qt's software renderer leaves parts of moving icons behind. This is too faint to see, but each change of it
        // draws the whole place again. With no alpha at all Qt would skip it.
        Rectangle {
            visible: pill.plain
            anchors.fill: parent
            color: Qt.rgba(0.05 * (Math.round(pill.w * 4) % 8), 0, 0, 0.005)
        }
        Rectangle {
            visible: pill.plain
            x: canvas.bx; y: pill.brim; width: pill.w; height: pill.h
            radius: pill.tall / 2
            color: pill.contrast ? "#000000" : "#08090c"
            border.color: pill.contrast ? "#ffffff" : pill.phase === "Idle" ? "#3a4150" : pill.tone
            border.width: pill.contrast ? 2 : 1
        }
        Rectangle {
            visible: pill.plain && canvas.apart > 0.3
            x: canvas.dropX - pill.bead; y: canvas.dropY - pill.bead; width: 2 * pill.bead; height: width; radius: pill.bead
            color: pill.contrast ? "#000000" : "#08090c"
            border.color: pill.contrast ? "#ffffff" : "#3a4150"
            border.width: pill.contrast ? 2 : 1
        }

        Rectangle {
            id: tip
            readonly property real middle: pill.hinted ? pill.hinted.mapToItem(canvas, pill.hinted.width / 2, 0).x : 0
            visible: pill.hint !== "" && pill.tooled && !pill.menu
            // Under its button, but never wider out than the body, so it stays inside `room`.
            x: Math.max(canvas.bx, Math.min(middle - width / 2, canvas.bx + pill.w - width))
            y: pill.brim + pill.h + 4
            width: tipText.implicitWidth + 20
            height: 26
            radius: 13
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
                font.pixelSize: 13
            }
        }

        // The drop: Stop is always there while something runs.
        Rectangle {
            x: canvas.dropX - 6; y: canvas.dropY - 6; width: 12; height: 12; radius: 3
            color: halt.containsMouse ? "#ff6a6a" : "#f2f4f8"
            opacity: Math.max(0, (pill.d - 0.55) / 0.45)
            scale: halt.pressed ? 0.8 : 1
            Accessible.role: Accessible.Button
            Accessible.name: pill.labels.stop
            Accessible.ignored: !pill.busy
            Accessible.onPressAction: pill.stop()
            Behavior on scale { enabled: !pill.reduced; SpringAnimation { spring: 6; damping: 0.3 } }
            MouseArea {
                id: halt
                anchors.centerIn: parent
                width: 2 * pill.bead; height: width
                hoverEnabled: true
                enabled: pill.busy
                cursorShape: Qt.PointingHandCursor
                onClicked: pill.stop()
            }
        }

        Item {
            id: inside
            x: canvas.bx; y: pill.brim; width: pill.w; height: pill.h
            clip: true
            // Where its right end is going: what stands there is uncovered by the growing body, never squeezed.
            readonly property real span: Math.max(width, pill.wantW)
            HoverHandler { id: hover }
            // Anywhere on the body, its buttons too: once the pointer has moved this far it is not a click.
            DragHandler {
                target: null
                grabPermissions: PointerHandler.CanTakeOverFromAnything
                onActiveChanged: if (!active) pill.dropped()
                onCentroidChanged: if (active && centroid.pressedButtons !== Qt.NoButton)
                    pill.dragged(centroid.scenePosition.x - centroid.scenePressPosition.x, centroid.scenePosition.y - centroid.scenePressPosition.y)
            }
            MouseArea {
                anchors.fill: parent
                z: 1
                acceptedButtons: Qt.RightButton
                onClicked: pill.menu = !pill.menu && pill.phase !== "Waiting"
            }
            // The bar never has the focus, so it cannot see a click elsewhere: leaving it closes the menu.
            Timer {
                interval: 1500
                running: pill.menu && !hover.hovered
                onTriggered: pill.menu = false
            }

            // The words of the idle bar open the text box.
            MouseArea {
                width: parent.width
                height: pill.tall
                enabled: !pill.busy
                cursorShape: Qt.PointingHandCursor
                onClicked: pill.type()
            }

            Mind {
                x: 4; y: 4; width: pill.tall - 8; height: width
                driven: true
                clock: pill.clock
                busy: pill.lively
                reduced: pill.reduced
                low: pill.loud.x
                mid: pill.loud.y
                high: pill.loud.z
                light: pill.tone
                shape: pill.voiced ? "listen"
                    : pill.phase === "Live" ? (pill.live === "working" || pill.live === "connecting" ? "think"
                        : pill.live === "waiting" ? "ask" : "listen")
                    : pill.phase === "Thinking" ? "think"
                    : pill.phase === "Acting" ? pill.doing
                    : pill.phase === "Waiting" || pill.phase === "Held" || pill.phase === "Paused" || pill.phase === "Question" ? "ask"
                    : pill.phase === "Done" || pill.phase === "Partial" ? "done"
                    : pill.phase === "Error" ? "wrong"
                    : pill.voice && pill.voiceReady ? "listen" : "idle"
            }

            // What you say, word by word. It is cut where the words would run over what stands beside them.
            Item {
                x: pill.tall + 4
                width: Math.max(0, spoken.rightEdge - x)
                height: pill.tall
                clip: true
                Bidi { id: bidi }
                Row {
                    id: spoken
                    readonly property bool rtl: bidi.direction(pill.transcript) === "R"
                    readonly property real rightEdge: inside.span - 24 - (pill.tooled ? pill.tools.length * 34 : 0)
                    // Long speech shows its newest words.
                    readonly property var words: pill.transcript === "" ? [] : pill.transcript.split(/\s+/).slice(-60)
                    LayoutMirroring.enabled: rtl
                    x: rtl ? 0 : Math.min(0, parent.width - implicitWidth)
                    height: pill.tall
                    spacing: 4.5
                    opacity: pill.phase === "Listening" ? 1 : 0
                    visible: opacity > 0
                    Accessible.role: Accessible.StaticText
                    Accessible.name: pill.transcript || (pill.labels.listening ?? "")
                    Behavior on opacity { enabled: !pill.reduced; NumberAnimation { duration: 160 } }
                    Repeater {
                        // A fixed number of places, so a new word never redraws the ones before it.
                        model: 60
                        delegate: Text {
                            required property int index
                            readonly property bool said: index < spoken.words.length
                            property real rise: said ? 0 : 10
                            visible: said
                            anchors.verticalCenter: parent.verticalCenter
                            anchors.verticalCenterOffset: rise
                            text: spoken.words[index] ?? ""
                            textFormat: Text.PlainText
                            color: "#ffffff"
                            opacity: said ? 1 : 0
                            font { pixelSize: 15; weight: Font.Medium; letterSpacing: -0.1 }
                            Behavior on rise { enabled: !pill.reduced; SpringAnimation { spring: 4; damping: 0.36 } }
                            Behavior on opacity { enabled: !pill.reduced; NumberAnimation { duration: 220 } }
                        }
                    }
                    Text {
                        visible: spoken.words.length === 0
                        anchors.verticalCenter: parent.verticalCenter
                        text: pill.labels.listening ?? ""
                        color: "#aab2c0"
                        font { pixelSize: 15; weight: Font.Medium }
                    }
                }
            }

            Line {
                id: label
                // The words without what the user said a moment ago, which never changes the bar's size.
                readonly property string own: pill.phase === "Waiting" ? pill.labels.allowTitle
                    : pill.phase === "Live" ? [pill.labels.live, (pill.labels.liveStates ?? {})[pill.live]]
                        .join("  ·  ")
                    : pill.phase === "Held" ? pill.labels.held
                    : pill.phase === "Thinking" ? pill.labels.thinking
                    : pill.phase === "Acting" ? (pill.planned ? pill.milestones[pill.current - 1] : pill.step || pill.labels.working)
                        + (pill.queued ? "  ·  " + pill.labels.queued : "")
                    : pill.phase === "Paused" ? pill.labels.paused
                    : pill.phase === "Error" ? pill.labels.error
                    : pill.phase === "Partial" ? pill.labels.partialResult
                    : pill.phase === "Done" ? pill.labels.done
                    : pill.phase === "Question" ? pill.labels.answer
                    : pill.voice ? (pill.voiceReady ? pill.labels.micOn : pill.labels.micStarting)
                    : pill.voiceFailed ? pill.labels.micError
                    : "Highdive"
                readonly property bool noted: pill.note !== "" && ["Idle", "Thinking", "Acting", "Held"].includes(pill.phase)
                x: pill.tall + 4; y: pill.tall / 2 - height / 2 - (seeing.visible ? 7 : 0)
                width: Math.max(0, inside.span - pill.tall - 4
                    - (pill.offered ? carry.width + 4 + (pill.tooled ? pill.tools.length * 34 + 6 : 0) + 14
                    : pill.tooled ? pill.tools.length * 34 + 14
                    : marks.visible ? marks.implicitWidth + 26 : 16))
                // Only its first line, so that a long message with line breaks still fits.
                text: noted ? pill.note.replace(/\s+/g, " ").slice(0, 200) : own
                color: pill.contrast || pill.phase !== "Idle" || pill.note !== "" ? "#ffffff" : "#b6bdca"
                shimmer: pill.phase === "Thinking" && !noted && !pill.reduced
                reduced: pill.reduced
                clock: pill.clock
                opacity: pill.voiced ? 0 : 1
                Behavior on opacity { enabled: !pill.reduced; NumberAnimation { duration: 160 } }
            }

            // Under the state, not beside it: a narrow bar would cut it off.
            Text {
                id: seeing
                visible: pill.phase === "Live" && pill.liveScreen
                x: label.x; y: pill.tall - height - 4
                width: label.width
                text: pill.labels.liveScreen ?? ""
                textFormat: Text.PlainText
                elide: Text.ElideRight
                color: pill.contrast ? "#ffffff" : "#8cc4ff"
                font.pixelSize: 11
                Accessible.name: text
            }

            Text {
                id: unnoted
                visible: false
                text: label.own
                textFormat: Text.PlainText
                font { pixelSize: label.size; weight: Font.Medium; letterSpacing: -0.1 }
            }

            // How far along it is: short marks of light, not a list.
            Row {
                id: marks
                x: inside.span - 20 - width
                y: pill.tall / 2 - 1.5
                spacing: 4
                visible: pill.phase === "Acting" && pill.planned && !pill.tooled
                Accessible.role: Accessible.StaticText
                Accessible.name: pill.current + " / " + pill.milestones.length
                Repeater {
                    model: pill.milestones.length
                    delegate: Rectangle {
                        required property int index
                        readonly property bool now: index + 1 === pill.current
                        width: now ? 14 : 5; height: 3; radius: 1.5
                        color: index < pill.current ? "#ffffff" : "#4a5263"
                        opacity: now ? 0.65 + 0.35 * Math.sin(pill.clock * 5) : 1
                        Behavior on color { enabled: !pill.reduced; ColorAnimation { duration: 250 } }
                    }
                }
            }

            BarButton {
                id: carry
                x: inside.span - 9 - width - (pill.tooled ? pill.tools.length * 34 + 6 : 0)
                y: (pill.tall - height) / 2
                visible: pill.offered
                label: (pill.restartable ? pill.labels.restartAdmin : pill.labels.carryOn) ?? ""
                strong: true
                reduced: pill.reduced
                onClicked: pill.restartable ? pill.restartElevated() : pill.carryOn()
            }

            Row {
                x: Math.max(pill.wide(true), pill.wantW) - 9 - width
                y: (pill.tall - height) / 2
                spacing: 0
                opacity: pill.tooled ? 1 : 0
                visible: opacity > 0
                Behavior on opacity { enabled: !pill.reduced; NumberAnimation { duration: 180 } }
                Repeater {
                    model: pill.tools
                    delegate: BarButton {
                        required property string modelData
                        readonly property string words: modelData === "settings" ? pill.labels.settings ?? ""
                            : modelData === "close" ? qsTr("Close Highdive")
                            : modelData === "keyboard" ? (pill.typing ? qsTr("Close the text box") : qsTr("Type a request"))
                            : (pill.voice ? pill.labels.endMic : pill.labels.startMic) ?? ""
                        glyph: modelData
                        // Filled while what it opens is open.
                        strong: modelData === "mic" && pill.voice || modelData === "keyboard" && pill.typing
                        quiet: true
                        reduced: pill.reduced
                        Accessible.name: words
                        onHoveredChanged: hovered ? pill.hintFor(this, words) : pill.unhint(this)
                        onWordsChanged: if (pill.hinted === this) pill.hintFor(this, words)
                        Component.onDestruction: pill.unhint(this)
                        onClicked: modelData === "settings" ? pill.settings() : modelData === "mic" ? pill.microphone()
                            : modelData === "close" ? pill.quit() : pill.type()
                    }
                }
            }

            Column {
                id: choices
                x: 10; y: pill.tall
                width: pill.wantW - 20
                spacing: 4
                opacity: Math.max(0, Math.min(1, (pill.h - pill.tall - 28) / 40))
                visible: pill.menu
                BarButton {
                    width: parent.width; height: 38
                    label: pill.labels.settings
                    ringed: pill.contrast
                    reduced: pill.reduced
                    onClicked: { pill.menu = false; pill.settings() }
                }
                BarButton {
                    width: parent.width; height: 38
                    label: pill.labels.quit
                    ringed: pill.contrast
                    reduced: pill.reduced
                    onClicked: pill.quit()
                }
            }

            // The question, inside the same body grown taller: what is about to happen, the way out first.
            Column {
                id: ask
                x: 20; y: pill.tall + 4
                // Narrower where the screen is, so that no button is cut off.
                width: Math.min(380, pill.wantW - 40)
                spacing: 14
                opacity: pill.phase === "Waiting" ? Math.max(0, Math.min(1, (pill.h - pill.tall - 38) / 40)) : 0
                visible: pill.phase === "Waiting"
                // Whatever is on screen is untrusted: plain text, never markup.
                Text {
                    width: parent.width
                    // A long question shrinks to fit the window: what is about to be done or kept stays readable.
                    height: Math.min(implicitHeight, 127)
                    text: pill.approval
                    textFormat: Text.PlainText
                    wrapMode: Text.Wrap
                    fontSizeMode: Text.VerticalFit
                    minimumPixelSize: 10
                    elide: Text.ElideRight
                    color: pill.contrast ? "#ffffff" : "#d5dae3"
                    lineHeight: 1.2
                    font.pixelSize: 15
                }
                Row {
                    spacing: 10
                    BarButton {
                        width: (ask.width - 10) / 2; height: 38
                        label: pill.labels.deny
                        ringed: pill.contrast
                        ready: pill.armed
                        reduced: pill.reduced
                        onClicked: pill.deny()
                    }
                    BarButton {
                        width: (ask.width - 10) / 2; height: 38
                        label: pill.labels.allow
                        strong: true
                        ready: pill.armed
                        reduced: pill.reduced
                        onClicked: pill.allow()
                    }
                }
                Text {
                    // A live conversation never takes a spoken answer.
                    visible: pill.voice && pill.voiceReady && pill.live === ""
                    text: pill.labels.hint
                    textFormat: Text.PlainText
                    color: "#aab2c0"
                    font.pixelSize: 13
                }
            }
        }
    }
}
