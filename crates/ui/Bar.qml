pragma ComponentBehavior: Bound
import QtQuick
import Highdive

// The bar: one pill at the top centre of the work area, a little below the desktop's own panel and above
// every window, that never takes focus. This file owns the state; Pill.qml draws it.
Window {
    id: bar
    title: "Highdive"
    flags: Qt.FramelessWindowHint | Qt.X11BypassWindowManagerHint
         | Qt.WindowStaysOnTopHint | Qt.WindowDoesNotAcceptFocus
    color: "transparent"

    // The gear opens this window directly. CLI requests arrive via its subscription.
    SettingsPage {
        id: preferencesWindow
        transientParent: null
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
        const x0 = Math.max(full.x, published.x), y0 = Math.max(full.y, published.y)
        const x1 = Math.min(full.x + full.width, published.x + published.width)
        const y1 = Math.min(full.y + full.height, published.y + published.height)
        return x1 > x0 && y1 > y0 ? Qt.rect(x0, y0, x1 - x0, y1 - y0) : full
    }
    // Some sessions report no work area: then assume the usual GNOME panel rather than sit on it.
    readonly property real panelGuess: Math.round(34 * textScale)
    readonly property real gap: Math.round(9 * textScale)
    x: work.x + Math.round((work.width - width) / 2)
    y: work.y + (work.y > full.y ? 0 : panelGuess) + gap
    width: pill.width
    height: pill.height
    // Always on screen, like the assistant it is: idle it shows it is ready to listen.
    visible: true

    property bool typing: false
    property bool inFlight: false
    property bool queued: false
    property list<string> milestones: []
    property bool voice: false
    property bool voiceReady: false
    property bool voiceFailed: false
    property int current: 0
    property string phase: "Idle"
    property string step
    property int peak: 0
    property var samples: new Array(22).fill(0)
    property string transcript
    property string reply
    property list<string> history: []
    readonly property bool expanded: phase !== "Idle" || settle.running || approvalId !== 0
    // What the pill shows: a prompt waiting for the user outranks what the agent was doing.
    readonly property string shown: approvalId !== 0 ? "Waiting" : phase

    // The prompt waiting for the user: Allow and Deny answer this one action, and only while it is open.
    property real approvalId: 0
    property string approvalText
    property bool armed: false
    // The subtitle look from config.toml, kept up to date by the daemon's status lines.
    property color subtitleColor: "#f5f8ff"
    property color subtitleBackground: "#161c26"
    property int subtitleSize: 17

    readonly property var words: ({
        planDetails: qsTr("Show or hide the plan"), answer: qsTr("Reply to Highdive…"),
        startMic: qsTr("Start listening"), endMic: qsTr("Turn off microphone"), micStarting: qsTr("Starting mic…"), micOn: qsTr("Mic on"), micError: qsTr("Check voice setup"),
        model: qsTr("Waiting for model…"), capturing: qsTr("Reading screen…"),
        slowModel: qsTr("Still waiting for model"),
        checking: qsTr("Checking the result…"), recovering: qsTr("Reviewing a problem…"),
        planning: qsTr("Planning"), queued: qsTr("1 waiting"), send: qsTr("Send"),
        ask: qsTr("Ask Highdive…"), listening: qsTr("Listening"), thinking: qsTr("Thinking…"),
        working: qsTr("Working"), speaking: qsTr("Speaking"), paused: qsTr("Paused"),
        error: qsTr("That did not work"), done: qsTr("Done"), partialResult: qsTr("Partially complete"), waiting: qsTr("Waiting for you"),
        allowTitle: qsTr("Allow this?"), allow: qsTr("Allow"), deny: qsTr("Don't allow"),
        carryOn: qsTr("Carry on"), hint: qsTr("Or say “no”"), stop: qsTr("Stop"),
        type: qsTr("Type"), settings: qsTr("Settings"), placeholder: qsTr("Type a request…"),
        retry: qsTr("Please repeat that"),
        talkTimedOut: qsTr("Time limit reached. Release and press again to retry.")
    })
    // One short line for a tool call, never the typed text or an address: "open_app {"name":"Discord"}".
    readonly property var steps: ({
        note: qsTr("Taking a note"),
        screenshot: qsTr("Looking at the screen"),
        zoom: qsTr("Looking closer"),
        move: qsTr("Moving the pointer"),
        click: qsTr("Clicking"),
        drag: qsTr("Dragging"),
        type_text: qsTr("Typing"),
        set_value: qsTr("Setting a value"),
        press_keys: qsTr("Pressing keys"),
        scroll: qsTr("Scrolling"),
        open_app: qsTr("Opening %1"),
        open_url: qsTr("Opening a page"),
        open_file: qsTr("Opening a file"),
        open_folder: qsTr("Opening a folder"),
        list_windows: qsTr("Finding a window"),
        elements: qsTr("Finding controls"),
        switch_window: qsTr("Switching windows"),
        focus_window: qsTr("Switching windows"),
        volume: qsTr("Changing the volume"),
        media: qsTr("Controlling the player"),
        annotate: qsTr("Showing you"),
        wait_for_change: qsTr("Waiting for the screen"),
        read_text: qsTr("Reading"),
        clipboard_read: qsTr("Reading the clipboard"),
        clipboard_write: qsTr("Using the clipboard"),
        script: qsTr("Running a script")
    })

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
            return words.planning
        }
        const text = bar.steps[name]
        if (typeof text !== "string") return bar.words.working
        if (text.indexOf("%1") < 0) return text
        // The name of an app on screen is untrusted and may be in another script: isolate it.
        return typeof args.name === "string" && args.name.length > 0
            ? text.replace("%1", String.fromCharCode(0x2068) + args.name + String.fromCharCode(0x2069))
            : bar.words.working
    }

    function begin() {
        if (reply && transcript) {
            // Isolate each side so user text keeps its own direction and punctuation.
            const start = String.fromCharCode(0x2068)
            const end = String.fromCharCode(0x2069)
            const turn = start + transcript + end + "   ·   " + start + reply + end
            history = history.length ? [history[history.length - 1], turn] : [turn]
        }
        milestones = []
        current = 0
        reply = ""
        step = ""
        transcript = ""
        settle.stop()
    }

    function answer(yes) {
        daemon.answer(approvalId, yes)
        approvalId = 0
        approvalText = ""
    }

    function level(percent) {
        peak = percent
        push(percent / 100)
    }

    function push(value) {
        samples = samples.slice(1).concat([value])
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

    Timer {
        id: slowResponse
        interval: 8000
        onTriggered: if (bar.phase === "Acting" && bar.step === bar.words.model) bar.step = bar.words.slowModel
    }

    function reset(next) {
        slowResponse.stop()
        silence.stop()
        doneTimer.stop()
        errorTimer.stop()
        pauseTimer.stop()
        phase = next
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
        transcript: bar.transcript
        reply: bar.reply
        history: bar.history
        approval: bar.approvalId !== 0 ? bar.approvalText || bar.words.allowTitle : ""
        armed: bar.armed
        typing: bar.typing
        voiceReady: bar.voiceReady
        voice: bar.voice
        voiceFailed: bar.voiceFailed
        onMicrophone: {
            const start = !bar.voice
            const config = preferencesWindow.config
            if (start && !config.voice_model) {
                preferencesWindow.openSettings()
                preferencesWindow.destination = "voice"
                return
            }
            bar.microphone(start)
        }
        open: (!bar.typing || bar.inFlight || bar.phase === "Question" || bar.approvalId !== 0) && bar.expanded && (bar.approvalId !== 0 || bar.transcript !== "" || bar.reply !== "")
        samples: bar.samples
        level: bar.phase === "Listening" ? bar.peak / 100 : bar.phase === "Speaking" ? bar.samples[bar.samples.length - 1] : 0
        maxWidth: bar.work.width - 32
        textColor: bar.highContrast ? "#ffffff" : bar.subtitleColor
        surfaceColor: bar.highContrast ? "#000000" : bar.subtitleBackground
        subtitleSize: bar.subtitleSize
        onType: bar.typing = !bar.typing
        onSettings: preferencesWindow.openSettings()
        onStop: {
            if (bar.voice && !bar.inFlight && ["Listening", "Thinking"].includes(bar.phase)) {
                bar.voice = daemon.microphone(false)
                bar.reset("Idle")
            }
            daemon.stop()
        }
        // "Carry on" is the word a spoken one would be: the daemon routes it as any request.
        onCarryOn: daemon.submit("continue", 0)
        onAllow: bar.answer(true)
        onDeny: bar.answer(false)
    }

    BarInput {
        visible: bar.typing
        property double startedPrompt: 0
        property bool sent: false
        onVisibleChanged: {
            if (visible) {
                startedPrompt = bar.approvalId
                sent = false
                daemon.composing(true)
            } else if (!sent) {
                // Sent text ends the hold in the daemon instead, once it has arrived.
                daemon.composing(false)
            }
        }
        textColor: pill.textColor
        background: pill.surfaceColor
        accent: pill.accent
        placeholder: bar.phase === "Question" ? bar.words.answer : bar.words.placeholder
        sendLabel: bar.words.send
        reduced: !bar.animations
        unit: bar.textScale
        contrast: bar.highContrast
        width: pill.width
        x: bar.x
        y: bar.y + bar.height + Math.round(8 * bar.textScale)
        onSubmitted: function(text) {
            sent = true
            bar.typing = false
            daemon.submit(text, startedPrompt)
        }
        onDismissed: bar.typing = false
        onComposing: function(open) { daemon.composing(open) }
    }

    Status {
        id: daemon
        Component.onCompleted: subscribe(true)
        onDisconnected: Qt.quit()
        // The type shortcut (or `highdive type`) opens the box from idle: the bar comes up with it.
        onOpened: function(page) {
            if (page === "text") bar.typing = true
        }
        onListening: function(active) {
            bar.voiceReady = active && bar.voice
            if (!active && bar.phase === "Listening") bar.phase = "Idle"
        }
        onStyle: function(color, background, size) {
            bar.subtitleColor = color
            bar.subtitleBackground = background
            bar.subtitleSize = size
        }
        onWorkArea: function(x, y, width, height) {
            bar.published = Qt.rect(x, y, width, height)
        }
        onAppearance: function(scale, contrast, animations) {
            bar.textScale = scale
            bar.highContrast = contrast
            bar.animations = animations
        }
        onAnnotate: function(json, seconds) {
            try {
                const shapes = JSON.parse(json)
                if (shapes.length > 0) bar.follow(shapes[0].x, shapes[0].y)
            } catch (e) {
                // A drawing the bar cannot read changes nothing here.
            }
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
            if (down) {
                bar.begin()
                bar.samples = new Array(22).fill(0)
            }
            bar.peak = 0
            if (!down) silence.restart()
        }
        onLevel: function(percent) { bar.level(percent) }
        onPartial: function(text) { if (!bar.inFlight) bar.transcript = text }
        onSpeaking: function(active) {
            if (active && bar.reply && bar.phase !== "Question" && !bar.inFlight) bar.phase = "Speaking"
            else if (!active && bar.phase === "Speaking") {
                bar.phase = "Idle"
                settle.restart()
            }
        }
        onStatus: function(text, state) {
            if (state === "busy") {
                bar.reply = text
                settle.restart()
                return
            }
            if (state === "queued" || state === "unqueued") {
                bar.queued = state === "queued"
                return
            }
            if (state === "question" && text.indexOf("Allow? ") === 0) return
            // An accepted correction: the task goes on, so only the subtitle changes.
            if (state === "steer") {
                bar.transcript = text
                return
            }
            bar.inFlight = ["working", "checking", "recovering", "model", "capturing"].includes(state)
            if (!bar.inFlight && state !== "paused") {
                bar.milestones = []
                bar.current = 0
            }
            silence.stop()
            if (["checking", "recovering", "model", "capturing"].includes(state)) {
                bar.reset("Acting")
                bar.step = bar.words[state]
                if (state === "model") slowResponse.restart()
            } else if (state === "working") {
                bar.reset("Acting")
                bar.step = bar.stepLine(text)
            } else if (state === "paused") {
                bar.reset("Paused")
                pauseTimer.restart()
            } else if (state === "stopped") {
                bar.reset("Idle")
                bar.step = ""
            } else if (state === "failed") {
                bar.reset("Error")
                bar.step = ""
                bar.reply = text
                errorTimer.restart()
                settle.restart()
            } else {
                bar.reset(state === "partial" ? "Partial" : state === "done" ? "Done" : state === "question" ? "Question" : "Idle")
                bar.step = ""
                bar.reply = text
                if (state === "done" || state === "partial") doneTimer.restart()
                settle.restart()
            }
        }
        onHeard: function(text, done) {
            if (done && bar.inFlight) return
            bar.inFlight = !done
            bar.queued = false
            bar.reset(done ? "Idle" : "Thinking")
            bar.begin()
            bar.transcript = text
            if (done) settle.restart()
            // Only an unanswered microphone release times out. A real request keeps Stop.
        }
        onRetry: function(text) {
            if (bar.inFlight) return
            bar.reset("Idle")
            bar.begin()
            bar.transcript = text
            bar.reply = bar.words.retry
            settle.restart()
        }
        onTalkTimedOut: {
            if (bar.inFlight) return
            bar.reset("Idle")
            bar.begin()
            bar.reply = bar.words.talkTimedOut
            settle.restart()
        }
    }

    // What the listener reads once, at its start. A change restarts it, between utterances.
    readonly property string listenSettings: {
        const c = preferencesWindow.config
        return JSON.stringify([c.voice_model, c.voice_language, c.whisper_model, c.voice_activation, c.talk_hotkey, c.type_hotkey])
    }
    property string listensWith: ""
    readonly property bool listenerStale: voice && listensWith !== listenSettings
        && !inFlight && phase !== "Listening" && phase !== "Thinking"
    // Later, so that the change that made it stale is complete.
    onListenerStaleChanged: if (listenerStale) Qt.callLater(restartListener)

    function microphone(on) {
        voiceReady = false
        listensWith = listenSettings
        voice = daemon.microphone(on)
        voiceFailed = on && !voice
    }

    function restartListener() {
        if (!listenerStale) return
        daemon.microphone(false)
        microphone(preferencesWindow.config.voice_model !== "")
    }

    Timer {
        interval: 600
        repeat: true
        running: bar.voice
        onTriggered: if (!daemon.voiceRunning()) {
            bar.voice = false
            bar.voiceFailed = true
            if (bar.phase === "Listening") bar.reset("Idle")
        }
    }

    Timer { id: settle; interval: 8000 }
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
    // The bar knows no level of the spoken voice, so it moves gently while it speaks.
    Timer {
        property int tick
        interval: 90
        repeat: true
        running: bar.phase === "Speaking" && bar.visible
        onTriggered: bar.push(0.3 + 0.5 * Math.abs(Math.sin(tick++ * 0.9)) * (0.65 + 0.35 * Math.sin(tick * 0.37)))
    }
}
