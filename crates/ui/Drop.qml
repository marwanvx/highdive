pragma ComponentBehavior: Bound
import QtQuick

// Highdive's character: a drop of water with two eyes, the same in every state. It is painted by hand on a
// Canvas, so that it looks the same with and without a graphics card. It draws only while it moves: at rest
// there is nothing but a rare blink, and asleep not even that.
//
// What it does with the user (carried, shaken, poked, asleep) is decoration: it changes the face and how the
// drop is drawn, never a state, its words, a button or where anything is.
Item {
    id: drop
    // idle listening thinking acting speaking question done problem
    property string look: "idle"
    // A face of its own inside a look: rest, patient, deaf, unsure, ask.
    property string face: ""
    // The text box is open: it reads along.
    property bool reading: false
    property real unit: 1
    property real level: 0
    // Nothing is being done: the microphone is merely open.
    property bool calm: false
    property bool reduced: false
    property bool contrast: false
    // The window is on the screen. Nothing runs while it is not.
    property bool onScreen: true
    // Where the pointer is, from the drop's middle, while it is over the bar; else (0, 0).
    property point gaze: Qt.point(0, 0)

    // Colours at one end, the middle and the other; radius; wobble; spin; how much it moves to a voice; how
    // open its eyes are; the light around it.
    readonly property var looks: ({
        idle:      { c: ["#3d7dff", "#cfe4ff", "#ff9e6b"], r: 21, wob: 0.025, spin: 0.15, hear: 0,   eye: 3.6, tone: "#78c0ff" },
        listening: { c: ["#2f6bff", "#a9d8ff", "#f2f5ff"], r: 27, wob: 0.05,  spin: 0.35, hear: 1,   eye: 5.6, tone: "#78c0ff" },
        thinking:  { c: ["#2152ff", "#f2f5ff", "#ff945c"], r: 25, wob: 0.07,  spin: 1.5,  hear: 0,   eye: 4.8, tone: "#a9b8ff" },
        acting:    { c: ["#ff453d", "#ff945c", "#ffe2c9"], r: 25, wob: 0.045, spin: 0.6,  hear: 0,   eye: 4.8, tone: "#ff945c" },
        speaking:  { c: ["#4cb8ff", "#f2f5ff", "#ff945c"], r: 27, wob: 0.035, spin: 0.3,  hear: 0.7, eye: 4.8, tone: "#8cc4ff" },
        question:  { c: ["#ff9a2e", "#ffd48a", "#fff3dc"], r: 26, wob: 0.02,  spin: 0.1,  hear: 0,   eye: 5.6, tone: "#ffb04f" },
        done:      { c: ["#1fc98b", "#9ff7d2", "#f2fff9"], r: 26, wob: 0.02,  spin: 0.2,  hear: 0,   eye: 4.8, tone: "#74f7c0" },
        problem:   { c: ["#e0313a", "#ff8f8a", "#ffe0de"], r: 23, wob: 0.02,  spin: 0.1,  hear: 0,   eye: 4.8, tone: "#ff5a5f" }
    })
    readonly property var target: looks[look] ?? looks.idle
    readonly property color tone: contrast ? "#ffe34d" : target.tone
    // These move for as long as they last; every other look comes to rest. An open microphone on an idle bar
    // moves it only when there is a sound.
    readonly property bool lasting: look === "listening" && (!calm || level > 0.02) || look === "thinking" || look === "acting" || look === "speaking"
    // How far from its middle anything of it is drawn, with its wobble and light: what takes clicks and what
    // is kept out of the agent's pictures.
    readonly property real reach: look === "listening" || look === "speaking" ? 46 : look === "idle" ? 34 : 40
    readonly property real hop: look === "done" && !reduced ? 12 : 0

    // Seconds drawn, when this look began, and what is drawn now, on its way to the target.
    property real clock: 0
    property real since: 0
    property var now: null
    property real turn: 0
    property real loud: 0
    property real blink: -1
    property real busyUntil: 0.9
    property bool asleep: false
    // Held by the pointer; how far it lags behind; when it was put down or bumped; until when it is dizzy or giggles.
    property bool held: false
    property point swing: Qt.point(0, 0)
    property real landed: -1
    property real bumped: -1
    property real dizzyUntil: 0
    property real giggleUntil: 0
    // How much the way it is carried has turned lately, in radians: enough of it makes it dizzy.
    property real turned: 0
    property point velocity: Qt.point(0, 0)
    property double movedAt: 0
    property var pokes: []
    readonly property bool dizzy: clock < dizzyUntil
    readonly property bool giggling: clock < giggleUntil
    readonly property bool running: onScreen && !reduced && (lasting || held || clock < busyUntil)
    signal stepped

    function wake(seconds) {
        busyUntil = Math.max(busyUntil, clock + seconds)
        if (reduced) advance(1)
    }
    // Something happened: it is awake, and sleepy again only after a long quiet.
    function stir() {
        if (asleep) { asleep = false; wake(0.8) }
        if (doze.running) doze.restart()
    }
    // The pointer has carried it by this much since the last time.
    function carried(dx, dy) {
        const at = Date.now(), first = !held
        const dt = first ? 0.016 : Math.max(0.008, Math.min(0.1, (at - movedAt) / 1000))
        stir()
        held = true
        movedAt = at
        if (first) { turned = 0; velocity = Qt.point(0, 0) }
        const vx = dx / dt, vy = dy / dt, speed = Math.hypot(vx, vy), was = Math.hypot(velocity.x, velocity.y)
        turned = Math.max(0, turned - 3 * dt)
        // A slow or straight carry turns nothing; shaking and circling do.
        if (speed > 500 && was > 500)
            turned += Math.abs(Math.atan2(velocity.x * vy - velocity.y * vx, velocity.x * vx + velocity.y * vy))
        if (speed > 0) velocity = Qt.point(vx, vy)
        wake(0.3)
    }
    function putDown() {
        if (!held) return
        held = false
        velocity = Qt.point(0, 0)
        landed = clock
        if (turned > 9) dizzyUntil = clock + 1.5
        turned = 0
        wake(dizzy ? 1.8 : 0.6)
    }
    function bump() {
        bumped = clock
        wake(0.4)
    }
    // Several clicks in a row tickle it.
    function poke() {
        const at = Date.now()
        stir()
        pokes = pokes.filter(t => at - t < 1500).concat([at])
        if (pokes.length < 4) return
        pokes = []
        giggleUntil = clock + 1.2
        wake(1.4)
    }

    // A real state shows at once, over anything it was doing for fun.
    onLookChanged: { since = clock; dizzyUntil = 0; giggleUntil = 0; stir(); wake(look === "done" || look === "problem" ? 1.1 : 0.9) }
    onFaceChanged: { stir(); wake(0.9) }
    onReadingChanged: { stir(); wake(0.5) }
    onContrastChanged: eyes.requestPaint()
    onUnitChanged: eyes.requestPaint()
    onGazeChanged: { stir(); wake(0.5) }
    onLevelChanged: if (!running) wake(0.3)
    onReducedChanged: wake(0.9)
    onOnScreenChanged: { held = false; asleep = false; if (onScreen) { wake(0.9); eyes.requestPaint() } }

    function rgb(hex) { return [1, 3, 5].map(i => parseInt(hex.slice(i, i + 2), 16)) }

    // The spoken voice has no known level here, so it moves gently while it speaks.
    function voice(t) {
        return Math.max(0, Math.sin(t * 7) * 0.5 + Math.sin(t * 11.3) * 0.35 + Math.sin(t * 3.1) * 0.4)
    }

    function advance(dt) {
        const s = target, snap = reduced || !now
        const ease = rate => snap ? 1 : 1 - Math.exp(-rate * dt)
        if (!reduced) clock += dt
        const n = now ?? { r: s.r, wob: s.wob, spin: s.spin, hear: s.hear, eye: s.eye, smile: 0, gx: 0, gy: 0,
                           c: s.c.map(rgb), tone: rgb(s.tone) }
        const e = ease(7)
        for (const k of ["r", "wob", "spin", "hear"]) n[k] += (s[k] - n[k]) * e
        n.c = n.c.map((from, i) => { const to = rgb(s.c[i]); return from.map((v, j) => v + (to[j] - v) * e) })
        const t = rgb(s.tone)
        n.tone = n.tone.map((v, j) => v + (t[j] - v) * e)
        const heard = reduced ? 0 : look === "speaking" ? voice(clock) * s.hear : look === "listening" ? level : 0
        // It hangs back behind the pointer and catches up when the pointer rests.
        const moving = held && Date.now() - movedAt < 80 && !reduced
        const bound = v => Math.max(-5, Math.min(5, -v * 0.006))
        swing = reduced ? Qt.point(0, 0) : Qt.point(swing.x + ((moving ? bound(velocity.x) : 0) - swing.x) * ease(12),
                                                    swing.y + ((moving ? bound(velocity.y) : 0) - swing.y) * ease(12))
        loud = reduced ? 0 : loud + (heard - loud) * ease(heard > loud ? 24 : 8)
        turn += reduced ? 0 : n.spin * dt
        // Eyes: up to think, around while at work, down for a problem, else after the pointer.
        const far = Math.hypot(gaze.x, gaze.y)
        let gx = far > 0 ? gaze.x / far * 3.4 : 0, gy = far > 0 ? gaze.y / far * 2.6 : 0
        if (look === "thinking") { gx = Math.sin(clock * 1.1) * 3; gy = -4 }
        else if (look === "acting") { gx = Math.sin(clock * 3) * 4; gy = 1.5 }
        else if (look === "problem") { gx = 0; gy = 3 }
        else if (face === "patient") { gx = 3; gy = 0 }
        if (reading && look !== "question" && look !== "problem") { gx = 0; gy = 3 }
        n.gx += (gx - n.gx) * ease(9)
        n.gy += (gy - n.gy) * ease(9)
        n.eye += (s.eye - n.eye) * ease(14)
        const smiling = look === "done" || look === "speaking" && voice(clock) < 0.2
        n.smile += ((smiling ? 1 : 0) - n.smile) * ease(14)
        now = n
        eyes.requestPaint()
        stepped()
    }

    Timer {
        // Painting is the cost without a graphics card: fewer frames there, which a slow wobble does not show.
        interval: drop.GraphicsInfo.api === GraphicsInfo.Software ? 50 : 33
        repeat: true
        running: drop.running
        property double last: 0
        onRunningChanged: last = 0
        onTriggered: {
            const at = Date.now()
            drop.advance(last > 0 ? Math.min(0.07, (at - last) / 1000) : interval / 1000)
            last = at
        }
    }
    // Without motion no clock runs, so a reaction is ended by one shot.
    Timer {
        interval: 1500
        running: drop.reduced && drop.onScreen && (drop.dizzy || drop.giggling)
        onTriggered: { drop.clock = Math.max(drop.dizzyUntil, drop.giggleUntil); drop.advance(1) }
    }
    // At rest it only blinks now and then.
    Timer {
        id: doze
        interval: 120000
        running: drop.look === "idle" && drop.face === "" && !drop.reading && drop.onScreen && !drop.asleep
        onTriggered: { drop.asleep = true; drop.wake(0.8) }
    }
    Timer {
        interval: 4000
        repeat: true
        running: drop.onScreen && !drop.reduced && !drop.running && !drop.asleep
        onTriggered: {
            interval = 3000 + Math.random() * 5000
            drop.blink = drop.clock
            drop.wake(0.2)
        }
    }

    // 96 by 96 of a 100 % desktop, its middle in the middle of this item.
    Canvas {
        id: eyes
        anchors.centerIn: parent
        width: Math.ceil(96 * drop.unit)
        height: width
        onAvailableChanged: if (available) drop.advance(0)
        onPaint: {
            const g = getContext("2d"), n = drop.now
            g.reset()
            if (!n) return
            const still = drop.reduced, t = drop.clock, age = t - drop.since, level = drop.loud
            const css = (c, a) => "rgba(" + Math.round(c[0]) + "," + Math.round(c[1]) + "," + Math.round(c[2]) + "," + a + ")"
            g.translate(width / 2, height / 2)
            g.scale(drop.unit, drop.unit)
            // A hop when it is done, a lean from side to side at work, a shake of the head for a problem.
            let x = 0, y = 0, squash = 1, tilt = 0
            if (!still) {
                if (drop.look === "done" && age < 0.9) {
                    const p = age / 0.9
                    y = -Math.abs(Math.sin(p * Math.PI * 2)) * 11 * (1 - p)
                    squash = 1 + Math.cos(p * Math.PI * 4) * 0.1 * (1 - p)
                } else if (drop.look === "acting") x = Math.sin(t * 3) * 2.4
                else if (drop.look === "problem" && age < 0.5) x = Math.sin(age * 40) * 3 * (1 - age * 2)
                else if (drop.lasting) y = Math.sin(t * 1.7) * 1.1
                // Carried, it stretches along the way and leans; put down or bumped, it squashes and settles.
                if (drop.held) {
                    x = drop.swing.x
                    y = drop.swing.y
                    squash = 1 - 0.06 - Math.abs(drop.swing.y) * 0.012 + Math.abs(drop.swing.x) * 0.012
                    tilt = drop.swing.x * 0.05
                }
                const since = at => at >= 0 && t - at < 0.4 ? Math.sin((t - at) / 0.4 * Math.PI * 2) * (1 - (t - at) / 0.4) : 0
                squash += since(drop.landed) * 0.14 + since(drop.bumped) * 0.12
                if (drop.dizzy) { x += Math.sin(t * 9) * 2.5; tilt = Math.sin(t * 9) * 0.16 }
                if (drop.giggling) { y -= Math.abs(Math.sin(t * 16)) * 2.5; squash += Math.sin(t * 32) * 0.03 }
            }
            if (drop.look === "problem") { y = 2; squash = 1.06 }
            if (drop.face === "ask") tilt = 0.18
            else if (drop.face === "unsure") tilt = -0.14
            else if (drop.face === "rest" || drop.asleep) squash = 1.04
            const R = n.r * (1 + level * 0.07), w = still ? 0 : n.wob + level * 0.075
            g.translate(x, y)
            // A soft shadow, then its light: both end inside what takes clicks.
            const around = (dy, inner, outer, from) => {
                const glow = g.createRadialGradient(0, dy, inner, 0, dy, outer)
                glow.addColorStop(0, from[0])
                glow.addColorStop(1, from[1])
                g.fillStyle = glow
                g.beginPath()
                g.arc(0, dy, outer, 0, 2 * Math.PI)
                g.fill()
            }
            if (!drop.contrast) {
                around(3, R * 0.85, R + 6, ["rgba(0,0,0,0.3)", "rgba(0,0,0,0)"])
                around(0, R * 0.85, R + 7, [css(n.tone, 0.4 + level * 0.3), css(n.tone, 0)])
            }
            g.rotate(tilt)
            g.scale(squash, 2 - squash)
            // A circle with three slow waves, which a voice makes higher.
            g.beginPath()
            for (let i = 0; i < 72; i++) {
                const a = i / 72 * 2 * Math.PI, turn = drop.turn
                const q = R * (1 + w * (Math.sin(3 * a + turn * 2) + 0.7 * Math.sin(5 * a - turn * 3 + 1) + 0.45 * Math.sin(2 * a + turn + 2)))
                if (i === 0) g.moveTo(q, 0)
                else g.lineTo(Math.cos(a) * q, Math.sin(a) * q)
            }
            g.closePath()
            if (drop.contrast) g.fillStyle = "#ffe34d"
            else {
                const tilt = -0.6 + Math.sin(drop.turn * 0.7) * 0.35, lx = Math.cos(tilt) * R, ly = Math.sin(tilt) * R
                const body = g.createLinearGradient(lx, ly, -lx, -ly)
                body.addColorStop(0, css(n.c[2], 1))
                body.addColorStop(0.45, css(n.c[1], 1))
                body.addColorStop(1, css(n.c[0], 1))
                g.fillStyle = body
            }
            g.fill()
            if (!drop.contrast) {
                // Filled again along the same outline, so no clip is needed.
                const low = g.createRadialGradient(-R * 0.25, -R * 0.4, R * 0.2, 0, 0, R * 1.25)
                low.addColorStop(0, "rgba(255,255,255,0.55)")
                low.addColorStop(0.4, "rgba(255,255,255,0)")
                low.addColorStop(1, "rgba(7,8,40,0.28)")
                g.fillStyle = low
                g.fill()
            }
            g.lineWidth = drop.contrast ? 2 : 1.3
            g.strokeStyle = drop.contrast ? "#ffffff" : "rgba(255,255,255,0.85)"
            g.stroke()
            // The face: two eyes and, now and then, a mouth.
            const shut = drop.blink >= 0 && t - drop.blink < 0.16 ? Math.abs(1 - (t - drop.blink) / 0.08) : 1
            const shape = drop.dizzy ? "swirl" : drop.held ? "wide" : drop.giggling ? "happy"
                : drop.asleep || drop.face === "rest" ? "closed" : drop.look === "problem" ? "sad"
                : n.smile > 0.5 ? "happy" : drop.face === "unsure" ? "unsure" : "open"
            const talking = drop.look === "speaking" && shape === "open" && !still
            const mouth = shape === "wide" || talking ? "round" : shape === "swirl" || shape === "unsure" || drop.face === "deaf" ? "wavy"
                : drop.giggling ? "smile" : shape === "sad" ? "pout" : drop.face === "patient" ? "small" : ""
            const line = (width, ...points) => {
                g.lineWidth = width
                g.beginPath()
                g.moveTo(points[0], points[1])
                if (points.length === 6) g.quadraticCurveTo(points[2], points[3], points[4], points[5])
                else g.lineTo(points[2], points[3])
                g.stroke()
            }
            const dot = (cx, cy, rx, ry, color) => {
                g.fillStyle = color ?? "#07080b"
                g.beginPath()
                g.ellipse(cx - rx, cy - ry, 2 * rx, 2 * ry)
                g.fill()
            }
            g.strokeStyle = "#07080b"
            g.lineCap = "round"
            g.lineJoin = "round"
            const my = n.gy * 0.6 + 8.5
            for (const side of [-1, 1]) {
                const ex = n.gx + side * 6.6, ey = n.gy - 1
                // Rosy cheeks whenever it is pleased, sleepy, sorry or giddy.
                if (shape !== "open" && shape !== "wide" && !drop.contrast) dot(ex + side * 3.5, ey + 5.5, 3, 1.8, "rgba(255,90,140,0.4)")
                if (shape === "swirl") {
                    g.lineWidth = 1.5
                    g.beginPath()
                    for (let i = 0; i <= 28; i++) {
                        const a = side * (i / 28 * 3.6 * Math.PI + t * 7), r = 0.5 + i / 28 * 3.6
                        if (i === 0) g.moveTo(ex + Math.cos(a) * r, ey + Math.sin(a) * r)
                        else g.lineTo(ex + Math.cos(a) * r, ey + Math.sin(a) * r)
                    }
                    g.stroke()
                } else if (shape === "happy") line(3, ex - 3.4, ey + 1.6, ex, ey - 4.2, ex + 3.4, ey + 1.6)
                else if (shape === "closed") line(2.4, ex - 3.2, ey, ex, ey + 3.2, ex + 3.2, ey)
                else {
                    // Round and shining. Surprised they are wide, sorry they are a puppy's; unsure, one is small.
                    const open = shape === "wide" || shape === "sad" ? 1 : Math.min(1, shut + 0.08)
                    const wide = shape === "wide" ? 3.8 : shape === "sad" ? 3.3 : shape === "unsure" && side > 0 ? 1.8 : 2.5
                    const tall = (shape === "wide" ? 4.6 : shape === "sad" ? 3.6 : shape === "unsure" && side > 0 ? 2
                        : drop.face === "patient" ? 3 : drop.look === "idle" ? 3.4 : n.eye * 0.82) * open
                    dot(ex, ey, wide, Math.max(1, tall))
                    if (tall > 2.2) dot(ex - wide * 0.3, ey - tall * 0.4, 1.1, 1.1, "#ffffff")
                    // Raised in the middle: sorry, never cross.
                    if (shape === "sad") line(1.6, ex - side * 3.6, ey - 7.2, ex + side * 2.6, ey - 5)
                }
            }
            if (mouth === "round") dot(n.gx * 0.6, my, 2.2, talking ? 0.8 + 3 * drop.voice(t) : 2.6)
            else if (mouth === "smile") line(2.2, -4, my - 1, 0, my + 4, 4, my - 1)
            else if (mouth === "small") line(1.8, -2.4, my - 0.5, 0, my + 1.6, 2.4, my - 0.5)
            else if (mouth === "pout") line(2, -2.8, my + 1.5, 0, my - 1.8, 2.8, my + 1.5)
            else if (mouth === "wavy") {
                line(1.8, -4.4, my + 0.6, -2.2, my - 1.8, 0, my)
                line(1.8, 0, my, 2.2, my + 1.8, 4.4, my - 0.6)
            }
        }
    }
}
