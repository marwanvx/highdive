pragma ComponentBehavior: Bound
import QtQuick
import Highdive

// The bar: one small body above every window that never takes focus. It stands at the top centre of the work area,
// a little below the desktop's own panel, until the user drags it elsewhere. This file owns the state; Pill.qml draws it, Reply.qml shows what
// Highdive says and Overlay.qml what it draws on the screen.
Window {
    id: bar
    title: "Highdive"
    // On Windows a tool window stays out of the taskbar and Alt+Tab.
    readonly property bool windows: Qt.platform.os === "windows"
    flags: Qt.FramelessWindowHint | Qt.X11BypassWindowManagerHint
         | Qt.WindowStaysOnTopHint | Qt.WindowDoesNotAcceptFocus | (windows ? Qt.Tool : 0)
    color: "transparent"

    // The gear opens this window directly. CLI requests arrive via its subscription.
    SettingsPage {
        id: preferencesWindow
        reduced: !bar.animations
        textScale: bar.textScale
        talking: bar.live !== ""
        transientParent: null
        clearOfBar: bar.windows && bar.spot === "" ? bar.home.y - bar.core - bar.full.y + Math.ceil(pill.below * bar.textScale) + bar.gap
            + daemon.titleBar(bar.monitor ? bar.monitor.devicePixelRatio : Screen.devicePixelRatio) : 0
        // Settings shows it too, so a busy bar need not.
        onUpdateReady: version => { if (bar.phase === "Idle" && !bar.inFlight) said.say(bar.words.updateReady.arg(version)) }
        onFirstStart: welcome.play()
        onTried: task => daemon.submit(task, 0)
        // Later: Qt says shown before Windows has shown the window.
        onBrought: if (bar.windows) Qt.callLater(daemon.takeKeyboard, title)
    }
    // Not inside Settings: Qt 6.4 shows no window whose surrounding window is hidden.
    Welcome {
        id: welcome
        transientParent: null
        reduced: !bar.animations
        onEnded: preferencesWindow.openSettings()
    }

    // How the desktop wants things drawn, from the daemon's status stream.
    property real textScale: 1
    property bool highContrast: false
    property bool animations: true

    // Where: the monitor the agent last acted on (the first one until it acts), below that monitor's panel.
    property int monitorIndex: 0
    readonly property var monitors: Qt.application.screens
    readonly property var monitor: monitors.length > monitorIndex ? monitors[monitorIndex] : null
    readonly property rect full: monitor ? Qt.rect(monitor.virtualX, monitor.virtualY, monitor.width, monitor.height)
                                         : Qt.rect(0, 0, Screen.width, Screen.height)
    // What the desktop published (panel and dock excluded), cut to this monitor.
    property rect published: Qt.rect(0, 0, 0, 0)
    readonly property rect work: {
        if (published.width <= 0) return full
        // X11 speaks in the screen's own pixels: Qt keeps the monitor's corner there and scales from it.
        const f = windows || !monitor ? 1 : monitor.devicePixelRatio
        const x0 = Math.max(0, (published.x - full.x) / f), y0 = Math.max(0, (published.y - full.y) / f)
        const x1 = Math.min(full.width, (published.x + published.width - full.x) / f)
        const y1 = Math.min(full.height, (published.y + published.height - full.y) / f)
        return x1 > x0 && y1 > y0 ? Qt.rect(full.x + x0, full.y + y0, x1 - x0, y1 - y0) : full
    }
    // Some sessions report no work area: then assume the usual GNOME panel rather than sit on it.
    // Windows always says, and has no top panel by default.
    readonly property real panelGuess: windows ? 0 : Math.round(34 * textScale)
    // Windows is asked for the work area; X11 publishes it on the status stream.
    function locate() {
        if (windows) daemon.locate(full.x, full.y, monitor ? monitor.devicePixelRatio : Screen.devicePixelRatio)
    }
    // Later: asked from inside the binding that changed, the answer would loop back into it.
    onFullChanged: Qt.callLater(locate)
    Screen.onDevicePixelRatioChanged: { again.start(); locate() }
    readonly property real gap: Math.round(9 * textScale)
    // The middle of its row of words, from the top of the window: the place that is kept.
    readonly property real core: pill.core * textScale
    readonly property point home: Qt.point(work.x + work.width / 2, work.y + (work.y > full.y ? 0 : panelGuess) + core)
    // Where the user put it, as "x y" in thousandths of the work area; empty: at home.
    property string spot: preferencesWindow.config.bar_place ?? ""
    property bool dragged: false
    property point grip
    readonly property point middle: {
        if (dragged) return grip
        const at = spot.split(" ").map(Number)
        return spot !== "" && at.length === 2 ? Qt.point(work.x + work.width * at[0] / 1000, work.y + work.height * at[1] / 1000) : home
    }
    // At an edge it moves in as it grows, but never while the pointer is on it. The space for its tools and a hint is
    // always kept, or the bar would jump under the pointer.
    readonly property real wantHalf: (Math.max(pill.rowWidth, pill.toolsWidth, pill.phase === "Waiting" ? pill.askWidth : 0) / 2 + 3) * textScale
    property real half: wantHalf
    function reclamp() { if (!pill.near || dragged) half = wantHalf }
    onWantHalfChanged: reclamp()
    x: Math.round(Math.max(work.x + half, Math.min(work.x + work.width - half, middle.x)) - pill.width / 2)
    y: Math.round(Math.max(work.y, Math.min(work.y + work.height - Math.max(pill.room.y + pill.room.height, pill.reserve * textScale), middle.y - core)))
    // Where in the window it was taken hold of. Not x plus the way moved: the window may not be there yet.
    function drag(heldX, heldY) {
        // It swings by how far the place it is held at moved. A copy: a point read from a property follows it.
        const was = dragged ? Qt.point(grip.x, grip.y) : Qt.point(x + pill.width / 2, y + core)
        const at = daemon.pointer()
        grip = Qt.point(at.x - heldX + pill.width / 2, at.y - heldY + core)
        dragged = true
        follow(grip.x, grip.y)
        pill.carried(grip.x - was.x, grip.y - was.y)
        // Pushed on past an edge of the screen: one small bump for it.
        const off = Math.abs(grip.x - x - pill.width / 2) > 8 || Math.abs(grip.y - y - core) > 8
        if (off && !against) pill.bump()
        against = off
    }
    property bool against: false
    function drop() {
        against = false
        pill.putDown()
        let cx = x + pill.width / 2
        const cy = y + core
        if (Math.abs(cx - home.x) < 30) cx = home.x
        const part = v => Math.max(0, Math.min(1000, Math.round(v * 1000)))
        spot = Math.hypot(cx - home.x, cy - home.y) < 50 ? "" : part((cx - work.x) / work.width) + " " + part((cy - work.y) / work.height)
        dragged = false
        keep({ bar_place: spot })
    }
    // Until its first frame is drawn a window is a black box: one pixel is not seen.
    property bool drawn: false
    onFrameSwapped: if (!drawn) { settle(); drawn = true }
    // GNOME cuts the part in use to the size it knows the window by, and keeps it so: said before it has heard of a
    // new size, no click ever arrives. When it hears, nobody tells, so it is said again for a second.
    onWidthChanged: again.start()
    onHeightChanged: again.start()
    Timer {
        id: again
        property int left: 0
        interval: 200
        repeat: true
        onRunningChanged: left = 5
        onTriggered: { bar.settle(); if (--left <= 0) stop() }
    }
    Timer {
        interval: 2000
        repeat: true
        running: bar.windows && bar.visible
        onTriggered: daemon.keepOnTop()
    }
    readonly property var area: pill.area
    // Later, once: its parts change one after the other.
    onAreaChanged: Qt.callLater(settle)
    function settle() {
        const s = Screen.devicePixelRatio
        daemon.settle(title, area.map(r => [r.x * s, r.y * s, r.width * s, r.height * s].map(Math.round).join(" ")).join(" "))
    }
    width: drawn ? pill.width : 1
    height: drawn ? pill.height : 1
    visible: true
    onVisibilityChanged: now => daemon.shown(now === Window.Hidden ? "hidden" : now === Window.Minimized ? "minimized" : "shown")

    property bool typing: false
    // Before the box goes, while the keyboard is still ours to hand back.
    function closeBox() {
        daemon.giveBack()
        typing = false
    }
    property bool inFlight: false
    property bool queued: false
    property list<string> milestones: []
    // The mic button: on, the device open, or given up.
    property bool voice: false
    property bool voiceReady: false
    property bool voiceFailed: false
    property int current: 0
    property string phase: "Idle"
    property string step
    property int peak: 0
    property string note
    // The state of a live model's session, else empty; and whether it sees the screen.
    property string live
    property bool liveScreen: false
    // The task waits for a window that runs as administrator, and restarting with those rights would help.
    property bool restartable: false
    // Ended by a click, so its last words are not news.
    property bool liveDismissed: false
    // A prompt waiting for the user outranks what the agent was doing, and a live model the rest.
    readonly property string shown: approvalId !== 0 ? "Waiting" : live !== "" ? "Live" : phase

    // The open prompt, or 0: Allow and Deny answer only this one.
    property real approvalId: 0
    property string approvalText
    property bool armed: false
    // From config.toml, kept up to date by the daemon's status lines.
    property color subtitleColor: "#ffffff"
    property color subtitleBackground: "#000000"
    property int subtitleSize: 24

    readonly property var words: ({
        answer: qsTr("Reply to Highdive…"),
        startMic: qsTr("Start listening"), endMic: qsTr("Turn off microphone"), micStarting: qsTr("Starting mic…"), micOn: qsTr("Mic on"), micError: qsTr("Check voice setup"),
        queued: qsTr("1 waiting"), send: qsTr("Send"),
        listening: qsTr("Listening"), thinking: qsTr("Thinking…"), paused: qsTr("Paused"),
        error: qsTr("That did not work"), done: qsTr("Done"), partialResult: qsTr("Partly done"),
        held: qsTr("Waiting for you"), gotIt: qsTr("Got it"),
        // For the moments with no step to tell.
        musings: [qsTr("Diving in…"), qsTr("Boogieing…"), qsTr("Making waves…"), qsTr("Holding my breath…"),
            qsTr("Asking the fish…"), qsTr("Dodging sharks…"), qsTr("Doggy-paddling…"), qsTr("Cannonballing…"),
            qsTr("Bubbling…"), qsTr("Going deeper…"), qsTr("Chasing bubbles…"), qsTr("Surfing…"),
            qsTr("Bribing a crab…"), qsTr("Moonwalking…"), qsTr("Belly-flopping…"), qsTr("Treasure hunt…"),
            qsTr("Snorkelling…"), qsTr("Wiggling…"), qsTr("Splashing…"), qsTr("Racing a turtle…")],
        allowTitle: qsTr("Allow this?"), allow: qsTr("Allow"), deny: qsTr("Don't allow"),
        carryOn: qsTr("Carry on"), hint: qsTr("Or say “no”"), stop: qsTr("Stop"),
        restartAdmin: qsTr("Restart as administrator"),
        type: qsTr("Type"), settings: qsTr("Settings"), quit: qsTr("Quit Highdive"), placeholder: qsTr("Type a request…"),
        retry: qsTr("Please repeat that"),
        live: (preferencesWindow.live || {}).name || qsTr("Live"), liveScreen: qsTr("Sees screen"),
        liveStates: { connecting: qsTr("Connecting…"), listening: qsTr("Listening"), speaking: qsTr("Speaking"),
                      working: qsTr("Working…"), ready: qsTr("Ready"), waiting: qsTr("Waiting for you") },
        liveLost: qsTr("The talk stopped unexpectedly. Press the microphone to start again."),
        talkTimedOut: qsTr("Time limit reached. Release and press again to retry."),
        updateReady: qsTr("Highdive %1 is ready. Open Settings to install it.")
    })
    // Tools that only look: the drop thinks, and does not look like it acts.
    readonly property var looking: ["screenshot", "zoom", "elements", "read_text", "clipboard_read", "wait_for_change"]
    property bool pondering: false
    // Only what is news to the user: a click or a look at the screen is not.
    readonly property var steps: ({
        open_app: qsTr("Opening %1"),
        open_url: qsTr("Opening a page"),
        open_file: qsTr("Opening a file"),
        open_folder: qsTr("Opening a folder"),
        volume: qsTr("Changing the volume"),
        media: qsTr("Controlling the player"),
        annotate: qsTr("Showing you"),
        memory: qsTr("Updating memory")
    })

    // `call` is a tool and its arguments, `open_app {"name":"Discord"}`; empty when that is no news.
    // The line never shows typed text or an address.
    function stepLine(call) {
        const space = call.indexOf(" ")
        const name = space < 0 ? call : call.slice(0, space)
        let args = {}
        try { args = JSON.parse(space < 0 ? "{}" : call.slice(space + 1)) } catch (e) { args = {} }
        if (name === "plan" && Array.isArray(args?.steps) && args.steps.length >= 2
                && args.steps.length <= 6 && args.steps.every(s => typeof s === "string")
                && Number.isInteger(args.current) && args.current >= 1 && args.current <= args.steps.length) {
            milestones = args.steps
            current = args.current
            return ""
        }
        const text = bar.steps[name]
        pondering = looking.includes(name)
        if (typeof text !== "string") return ""
        if (text.indexOf("%1") < 0) return text
        // The name of an app on screen is untrusted and may be in another script: isolate it.
        return typeof args.name === "string" && args.name.length > 0
            ? text.replace("%1", String.fromCharCode(0x2068) + args.name + String.fromCharCode(0x2069))
            : ""
    }

    function begin() {
        milestones = []
        current = 0
        said.hush()
        step = ""
        pondering = false
        note = ""
    }

    function answer(yes) {
        daemon.answer(approvalId, yes)
        approvalId = 0
        approvalText = ""
    }

    // A few words in the bar itself, for a moment.
    function tell(words) {
        note = words
        noteTimer.restart()
    }

    // The monitor that holds this point, if the agent drew there.
    function follow(x, y) {
        for (let i = 0; i < monitors.length; i++) {
            const m = monitors[i]
            if (x >= m.virtualX && x < m.virtualX + m.width && y >= m.virtualY && y < m.virtualY + m.height) {
                monitorIndex = i
                return
            }
        }
    }

    function reset(next) {
        silence.stop()
        doneTimer.stop()
        errorTimer.stop()
        pauseTimer.stop()
        phase = next
    }

    function quit() {
        // Qt gives up quitting when a window refuses to close, as Settings otherwise does.
        preferencesWindow.shuttingDown = true
        Qt.quit()
    }

    Pill {
        id: pill
        phase: bar.shown
        unit: bar.textScale
        reduced: !bar.animations
        contrast: bar.highContrast
        labels: bar.words
        step: bar.step
        milestones: bar.milestones
        current: bar.current
        queued: bar.queued
        pondering: bar.pondering
        note: bar.note
        approval: bar.approvalId !== 0 ? bar.approvalText || bar.words.allowTitle : ""
        armed: bar.armed
        typing: bar.typing
        voiceReady: bar.voiceReady
        voice: bar.voice
        voiceFailed: bar.voiceFailed
        live: bar.live
        liveScreen: bar.liveScreen
        level: bar.phase === "Listening" || bar.live !== "" ? bar.peak / 100 : 0
        maxWidth: bar.work.width - 32
        leftRoom: (bar.x + width / 2 - bar.work.x) / bar.textScale
        onMicrophone: {
            const start = !bar.voice
            // A voice model chosen outside Settings since then counts too.
            if (start) preferencesWindow.reload()
            const config = preferencesWindow.config
            if (start && !config.voice_model && !config.live_model) {
                preferencesWindow.openSettings("voice")
                return
            }
            bar.microphone(start)
        }
        onDragged: (x, y) => bar.drag(x, y)
        onDropped: bar.drop()
        // The second half of a double-click is not a wish to close it.
        onType: if (!bar.typing) bar.typing = true
                else if (Date.now() - box.opened > 500) bar.closeBox()
        onNearChanged: bar.reclamp()
        onSettings: preferencesWindow.openSettings()
        onQuit: {
            // So that a log tells this from a bar that vanished.
            console.info("highdive: closed by the user")
            daemon.shown("closed")
            bar.quit()
        }
        onStop: {
            if (bar.live !== "") bar.microphone(false)
            // "close" would send what was said, so Stop ends the listener and it starts over, mic off.
            if (!bar.inFlight && ["Listening", "Thinking"].includes(bar.phase)) {
                bar.voice = false
                bar.restartListener()
                bar.reset("Idle")
            }
            daemon.stop()
        }
        // "Carry on" is the word a spoken one would be: the daemon routes it as any request.
        onCarryOn: daemon.submit("continue", 0)
        restartable: bar.restartable
        onRestartElevated: daemon.restartAsAdministrator()
        onAllow: bar.answer(true)
        onDeny: bar.answer(false)
    }

    BarInput {
        id: box
        visible: bar.typing
        longest: preferencesWindow.maxRequest
        property double startedPrompt: 0
        property bool sent: false
        property double opened: 0
        onVisibleChanged: {
            if (visible) {
                opened = Date.now()
                startedPrompt = bar.approvalId
                sent = false
                // Later: Qt says visible before Windows shows the window.
                if (bar.windows) Qt.callLater(daemon.takeKeyboard, title)
                keyboard.left = active ? 0 : 5
                daemon.composing(true)
            } else if (!sent) {
                // Sent text ends the hold in the daemon instead, once it has arrived.
                daemon.composing(false)
            }
        }
        // Windows may refuse at first. Once the box has had the keyboard, leaving it is the user's choice.
        onActiveChanged: if (active) keyboard.left = 0
        Timer {
            id: keyboard
            property int left: 0
            interval: 120
            repeat: true
            running: bar.windows && box.visible && left > 0
            onTriggered: { left--; if (!box.active) daemon.takeKeyboard(box.title) }
        }
        placeholder: bar.phase === "Question" ? bar.words.answer : bar.words.placeholder
        sendLabel: bar.words.send
        reduced: !bar.animations
        unit: bar.textScale
        contrast: bar.highContrast
        width: Math.round(Math.min(bar.work.width - 32, 440 * bar.textScale))
        x: Math.round(Math.max(bar.work.x + 16, Math.min(bar.work.x + bar.work.width - 16 - width, bar.middle.x - width / 2)))
        readonly property real below: bar.y + Math.round((pill.pillTop + Math.max(pill.wantH + 4, pill.below - pill.pillTop)) * bar.textScale)
        // By its tallest, so that it does not change sides while the user types.
        readonly property bool above: below + tallest > bar.work.y + bar.work.height
        y: above ? bar.y + Math.round(pill.dropTop * bar.textScale) - height : below
        onSubmitted: function(text) {
            sent = true
            bar.closeBox()
            daemon.submit(text, startedPrompt)
        }
        onDismissed: bar.closeBox()
        onComposing: function(open) { daemon.composing(open) }
    }

    Reply {
        id: said
        pointer: () => daemon.pointer()
        onReady: daemon.settle(title, "")
        transientParent: null
        unit: bar.textScale
        reduced: !bar.animations
        contrast: bar.highContrast
        ink: bar.subtitleColor
        base: bar.subtitleBackground
        size: bar.subtitleSize
        work: bar.work
        drawing: marks.shapes.length > 0 ? marks.area : Qt.rect(0, 0, 0, 0)
        // Close under the words; it makes room while the tools or the text box are there.
        under: Qt.point(bar.x + bar.width / 2, bar.typing && !box.above ? box.below + box.height + Math.round(6 * bar.textScale)
                                                                        : bar.y + Math.round((pill.pillTop + pill.wantH) * bar.textScale))
        over: bar.y + Math.round(pill.dropTop * bar.textScale) - (bar.typing && box.above ? box.height + Math.round(6 * bar.textScale) : 0)
        talking: bar.phase === "Speaking" || bar.live === "speaking"
        // Saved in config.toml, so they are still there after a restart.
        onMoved: spot => bar.keep({ reply_place: spot })
        onResized: size => { bar.subtitleSize = size; keepSize.restart() }
    }

    Overlay {
        id: marks
        reduced: !bar.animations
    }

    Preferences { id: kept }
    Timer { id: keepSize; interval: 600; onTriggered: bar.keep({ subtitle_size: String(bar.subtitleSize) }) }
    function keep(changes) {
        const why = kept.change(JSON.stringify(changes))
        if (why !== "") console.warn("highdive:", why)
    }

    // The text-box shortcut is held as long as the bar runs, and again when the setting changes.
    readonly property string typeHotkey: preferencesWindow.config.type_hotkey
    onTypeHotkeyChanged: Qt.callLater(daemon.typeKey)

    Status {
        id: daemon
        Component.onCompleted: {
            subscribe()
            bar.locate()
            Qt.callLater(bar.changeListener)
        }
        onDisconnected: bar.quit()
        onForLive: function(text) {
            if (bar.listensWith !== bar.listenSettings || !daemon.voiceRunning()) bar.restartListener()
            bar.liveDismissed = false
            if (!daemon.tell(text)) said.say(bar.words.liveLost, true)
        }
        onLiveState: function(state, text, hears, screen) {
            if (state === "connecting") bar.liveDismissed = false
            if (state === "ended") {
                bar.live = ""
                bar.liveScreen = false
                bar.voice = false
                bar.voiceReady = false
                if (!bar.liveDismissed && text !== "") said.say(text)
                bar.liveDismissed = false
                return
            }
            // Words still on their way after the click that ended it.
            if (bar.liveDismissed) return
            // The model's words, not a state.
            if (state === "said") { said.say(text); return }
            // It is shown the window in front, which is not to be Settings.
            if (screen && !bar.liveScreen && preferencesWindow.visible) preferencesWindow.showMinimized()
            // Such as why it cannot see the screen after all; the talk goes on.
            if (text !== "") said.say(text)
            bar.live = state
            bar.liveScreen = screen
            // The talk key starts it too, and the button has to end it then. One for typed requests
            // leaves the button to open the microphone.
            bar.voice = hears
            bar.voiceReady = hears
        }
        // The type shortcut (or `highdive type`) opens the box from idle: the bar comes up with it.
        onOpened: function(page) {
            if (page === "text") bar.typing = true
            else preferencesWindow.openSettings()
        }
        onListening: function(active) {
            if (!active) bar.voiceReady = false
            if (!active && bar.phase === "Listening") bar.phase = "Idle"
        }
        onStyle: function(color, background, size, place) {
            bar.subtitleColor = color
            bar.subtitleBackground = background
            bar.subtitleSize = size
            said.spot = place
        }
        onWorkArea: function(x, y, width, height) {
            bar.published = Qt.rect(x, y, width, height)        }
        onAppearance: function(scale, contrast, animations) {
            bar.textScale = scale
            bar.highContrast = contrast
            bar.animations = animations
            // The same Windows notice says the taskbar moved.
            bar.locate()
        }
        onAnnotate: function(json, seconds) {
            const shapes = JSON.parse(json)
            if (shapes.length > 0) {
                const at = marks.toScreen(shapes[0].x, shapes[0].y)
                bar.follow(at.x, at.y)
            }
            marks.show(json, seconds)
        }
        onApproval: function(id, text) {
            bar.approvalId = id
            bar.approvalText = text
            bar.armed = false
            if (id !== 0) arm.restart()
            else arm.stop()
        }
        onPush: function(down) {
            if (bar.inFlight) return
            bar.reset(down ? "Listening" : "Thinking")
            if (down) bar.begin()
            bar.peak = 0
            if (!down) silence.restart()
        }
        // The listener sends a level once its device is open, and then with what it hears.
        onLevel: function(percent) {
            bar.peak = percent
            bar.voiceReady = bar.voice
        }
        onSpeaking: function(active) {
            if (active && said.open && bar.phase !== "Question" && !bar.inFlight) bar.phase = "Speaking"
            else if (!active && bar.phase === "Speaking") {
                bar.phase = "Idle"
            }
        }
        onStatus: function(text, state) {
            if (state === "busy") {
                said.say(text)
                return
            }
            if (state === "queued" || state === "unqueued") {
                bar.queued = state === "queued"
                return
            }
            if (state === "question" && text.indexOf("Allow? ") === 0) return
            // The agent's words while its task goes on: shown like a reply, the bar keeps showing the task.
            if (state === "answer") {
                if (text.trim() !== "") said.say(text, false, false, true)
                return
            }
            if (state === "waiting" && text === "") {
                bar.restartable = false
                if (bar.phase !== "Held") return
                bar.reset("Acting")
                bar.step = ""
                said.hush()
                return
            }
            // An accepted correction: the task goes on, and the user knows what they said.
            if (state === "steer") {
                bar.tell(bar.words.gotIt)
                return
            }
            // What came of a live model's step is for the model, which says how it goes in its own words.
            if (bar.live !== "" && ["done", "failed", "partial"].includes(state)) {
                bar.inFlight = false
                bar.reset("Idle")
                bar.step = ""
                return
            }
            bar.restartable = state === "administrator"
            bar.inFlight = ["working", "checking", "recovering", "model", "capturing", "waiting", "administrator"].includes(state)
            if (!bar.inFlight && state !== "paused") {
                bar.milestones = []
                bar.current = 0
            }
            silence.stop()
            // An answer stays until it has been read, or something else is said.
            if (bar.inFlight && !said.answer && bar.live === "") said.hush()
            if (["checking", "recovering", "model", "capturing"].includes(state)) {
                bar.reset("Acting")
                bar.pondering = true
            } else if (state === "working") {
                bar.reset("Acting")
                bar.step = bar.stepLine(text)
            } else if (state === "waiting" || state === "administrator") {
                bar.reset("Held")
                bar.step = ""
                // What only the user can do, readable until the wait is over.
                said.say(text, false, true)
            } else if (state === "paused") {
                bar.reset("Paused")
                // It may say what only the user can do, such as saying continue.
                said.say(text, false, true)
                pauseTimer.restart()
            } else if (state === "stopped") {
                bar.reset("Idle")
                bar.step = ""
                said.hush()
            } else if (state === "failed") {
                bar.reset("Error")
                bar.step = ""
                if (text !== "") said.say(text, true)
                errorTimer.restart()
            } else {
                bar.reset(state === "partial" ? "Partial" : state === "done" ? "Done" : state === "question" ? "Question" : "Idle")
                bar.step = ""
                // A task that ends without a last word leaves its answer to be read.
                if (text !== "" || !said.answer) said.say(text, false, state === "question")
                if (state === "done" || state === "partial") doneTimer.restart()
            }
        }
        onHeard: function(text, done) {
            if (done && bar.inFlight) return
            bar.inFlight = !done
            bar.queued = false
            bar.reset(done ? "Idle" : "Thinking")
            bar.begin()
            if (done) bar.tell(text)
            // Only an unanswered microphone release times out. A real request keeps Stop.
        }
        onRetry: function(text) {
            if (bar.inFlight) return
            bar.reset("Idle")
            bar.begin()
            said.say(text.trim() === "" ? bar.words.retry : "“" + text.trim() + "”\n" + bar.words.retry)
        }
        onTalkTimedOut: {
            if (bar.inFlight) return
            bar.reset("Idle")
            bar.begin()
            said.say(bar.words.talkTimedOut)
        }
    }

    // The listener runs whenever a voice model is chosen, its microphone closed, so that the talk key
    // works without the button. It reads these once: a change restarts it, between utterances.
    readonly property string listenSettings: {
        const c = preferencesWindow.config
        return JSON.stringify([c.voice_model, c.voice_language, c.whisper_model, c.gguf_model, c.talk_hotkey,
                               c.live_model, c.live_screen])
    }
    property string listensWith: ""
    // A listener should be running. After a second crash it stays down until a click or a new setting.
    property bool listening: false
    property int crashes: 0
    readonly property bool listenerStale: listensWith !== listenSettings
        && !inFlight && phase !== "Listening" && phase !== "Thinking"
    // Later, so that the change that made it stale is complete.
    onListenerStaleChanged: if (listenerStale) Qt.callLater(changeListener)

    function changeListener() {
        if (!listenerStale) return
        crashes = 0
        voiceFailed = false
        restartListener()
    }

    // Also turns the mic back on if it was on.
    function restartListener() {
        listensWith = listenSettings
        voiceReady = false
        const c = preferencesWindow.config
        const wanted = c.voice_model !== "" || !!c.live_model
        // Restarting ends a conversation, and a new one never starts by itself: it costs money.
        const reopen = voice && live === "" && !c.live_model
        live = ""
        liveScreen = false
        listening = daemon.listen(wanted) && wanted
        voice = reopen && listening && daemon.microphone(true)
        if (wanted && !listening) voiceFailed = true
    }

    function microphone(on) {
        voiceReady = false
        voiceFailed = false
        if (on) {
            crashes = 0
            liveDismissed = false
            if (listensWith !== listenSettings || !daemon.voiceRunning()) {
                voice = false
                restartListener()
            }
        }
        else if (live !== "") {
            liveDismissed = true
            live = ""
            liveScreen = false
        }
        const sent = daemon.microphone(on)
        voice = on && sent
        voiceFailed = on && !sent
    }

    Timer {
        interval: 600
        repeat: true
        running: bar.listening
        onTriggered: if (!daemon.voiceRunning()) {
            bar.voiceReady = false
            if (bar.phase === "Listening") bar.reset("Idle")
            if (bar.live !== "") {
                bar.live = ""
                bar.liveScreen = false
                bar.voice = false
                said.say(bar.words.liveLost, true)
            }
            if (bar.crashes++ < 1) {
                bar.restartListener()
                return
            }
            bar.listening = false
            bar.voice = false
            bar.voiceFailed = true
        }
    }

    Timer { id: noteTimer; interval: 3000; onTriggered: bar.note = "" }
    Timer { id: arm; interval: 400; onTriggered: bar.armed = true }
    Timer {
        id: silence
        interval: preferencesWindow.config.voice_model === "deepgram-flux" ? 30000 : 5000
        onTriggered: if (bar.phase === "Thinking") bar.phase = "Idle"
    }
    // The tick stays two seconds; a task that was paused or went wrong leaves after a while too.
    Timer { id: doneTimer; interval: 2000; onTriggered: if (bar.phase === "Done" || bar.phase === "Partial") bar.phase = "Idle" }
    Timer { id: errorTimer; interval: 5000; onTriggered: if (bar.phase === "Error") bar.phase = "Idle" }
    Timer { id: pauseTimer; interval: 60000; onTriggered: if (bar.phase === "Paused") bar.phase = "Idle" }
}
