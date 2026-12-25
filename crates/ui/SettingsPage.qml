pragma ComponentBehavior: Bound
import QtQuick
import Highdive

// Settings is a separate window. Every choice is saved through the core, which keeps the comments
// in config.toml; API keys go to the system keyring and never into the file. This window is the
// controller. Its home page lists what there is and what is set now; each row opens one small page, in a QML file of
// its own.
Window {
    id: page
    title: "Highdive settings"
    width: Math.min(Screen.width - 80, Math.round(480 * textScale))
    // Windows: how far down the screen the window's own area starts, at least, so that its title bar clears the
    // Highdive bar. It gets no higher than what is left below that.
    property int clearOfBar: 0
    readonly property int tallest: Qt.platform.os === "windows" ? Screen.desktopAvailableHeight - Math.max(100, clearOfBar + 12) : Screen.height - 100
    height: Math.min(tallest, Math.round(640 * textScale))
    minimumWidth: 400
    // Windows keeps a window at least this high even when the screen is lower.
    minimumHeight: Qt.platform.os === "windows" ? Math.min(420, tallest) : 420
    color: "#07080b"
    visible: false
    // The desktop asked for less motion.
    property bool reduced: false
    property real textScale: 1

    // The page shown: "" is the home page.
    property string view: ""
    readonly property var titles: ({
        ai: qsTr("AI"), providers: qsTr("Who answers"), voice: qsTr("Voice"), languages: qsTr("Language"),
        model: qsTr("Model"), speech: qsTr("Speech model"), replies: qsTr("Replies"), controls: qsTr("Pointer and shortcuts"),
        instructions: qsTr("Custom instructions"), memory: qsTr("Memory")
    })

    // Focus is outlined only for someone who moves it with the keyboard.
    property bool byKeys: false
    property double pressed: 0

    function go(to) {
        problem = ""
        // Leaving a field saves it; if that is refused, stay and show why.
        start.forceActiveFocus()
        if (problem !== "") return
        const from = view, deeper = to !== "" && above(from) !== to
        view = to
        scroller.contentY = 0
        const row = ({ ai: aiRow, providers: aiRow, voice: voiceRow, replies: repliesRow, controls: controlsRow,
            instructions: instructionsRow, memory: memoryRow })[from]
        const target = to === "" ? row : above(from) === to ? ({ model: aiPage.modelItem, speech: voicePage.modelItem, languages: voicePage.languageItem })[from] || backButton
            : backButton
        if (target) target.forceActiveFocus()
        if (!reduced && from !== to) { slide.from = deeper ? 28 : -28; arrive.restart() }
    }
    function above(of) {
        return ({ languages: "voice", speech: "voice", model: "ai", providers: chosen ? "ai" : "" })[of] || ""
    }
    function back() {
        if (view === "") visible = false
        else go(above(view))
    }
    // How high a list may be to fit the page without a second scroll bar.
    readonly property real room: scroller.height - 24

    function sizeText(bytes) {
        return bytes >= 1e9 ? qsTr("%1 GB").arg((bytes / 1e9).toFixed(1)) : qsTr("%1 MB").arg(Math.max(1, Math.round(bytes / 1e6)))
    }

    // The settings as the core reads them, the engine's speed tiers.
    // Placeholders until the first read, which are the config.toml defaults.
    property var config: ({
        engine: "", speed: "faster", model: "", base_url: "", codex_path: "", pointer_speed: "instant",
        voice_activation: "hands-free", voice_model: "", voice_language: "", whisper_model: "base",
        talk_hotkey: "Super+Alt+Space", type_hotkey: "Ctrl+Alt+Return",
        teach_me: false, approvals: "dangerous", spoken_replies: true, double_escape_ms: 600,
        daily_spend_cap_cents: 500, subtitle_color: "#f5f8ff", custom_instructions: "", memory: false,
        subtitle_background: "#161c26", subtitle_size: 24
    })
    property var tiers: []
    property int maxInstructions: 4000
    // Why the last change was refused, or a field validation message.
    property string problem: ""

    // Keyring state for the active key-based provider.
    property int keySeq: 0
    property string activeKeyRequest: ""
    property string keyOp: ""
    // idle · checking · saved · missing · unavailable
    property string keyStateKind: "idle"
    property string keyCheckedFor: ""
    property string keyProblem: ""
    readonly property bool keyBusy: keyOp === "save" || keyOp === "remove"

    // Model listing state for the active destination.
    property int modelSeq: 0
    property string activeModelRequest: ""
    // blocked · idle · loading · ready · empty · error
    property string modelState: "blocked"
    property var models: []
    property string modelsProblem: ""
    property string listedFor: ""

    // Choosing a provider is what allows requests to go to it.
    readonly property bool chosen: config.engine !== ""
    readonly property bool usesKey: chosen && config.engine !== "codex"
    // A server on this computer bills nothing, so the spend cap does not apply to it.
    readonly property bool localEndpoint: config.engine === "compatible"
        && /^https?:\/\/(localhost|127(\.\d{1,3}){3}|\[::1\])(:\d*)?([\/?#]|$)/.test(String(config.base_url).trim())
    readonly property bool capped: usesKey && !localEndpoint
    readonly property bool modelsLoading: modelState === "loading"
    readonly property string providerTitle: providerName(config.engine)
    property string envKey: ""
    // The bar can be started separately from the daemon that sends requests.
    property bool environmentKeyInBar: false
    readonly property bool keyringKeySaved: keyStateKind === "saved"

    // The engine literal tokens are checked by a source test: every real engine appears once,
    // and the invented "claude" name never does.
    property var providers: [
        ["codex", qsTr("ChatGPT plan"), qsTr("Through the Codex you signed in to on this computer.")],
        ["openai", "OpenAI", qsTr("With an API key. You pay for what you use.")],
        ["anthropic", "Anthropic", qsTr("Claude, with an API key. You pay for what you use.")],
        ["gemini", "Google Gemini", qsTr("With an API key. You pay for what you use.")],
        ["compatible", qsTr("Another server"), qsTr("OpenRouter, DeepSeek, a model on this computer: anything that speaks the OpenAI API.")]
    ]

    // What is true right now, before reading the rest of the page.
    readonly property bool setupComplete: {
        if (!chosen) return false
        if (config.engine === "compatible" && config.base_url.trim() === "") return false
        if (usesKey && config.engine !== "compatible" && !keyringKeySaved) return false
        if (config.engine === "compatible" && config.model.trim() === "") return false
        if (capped && config.daily_spend_cap_cents === 0) return false
        return usesKey || modelState === "ready"
    }
    readonly property string nextStep: {
        if (!chosen)
            return qsTr("Choose a provider to get started. Nothing is sent until you do.")
        if (config.engine === "compatible" && config.base_url.trim() === "")
            return qsTr("Enter the address of your server.")
        if (usesKey && config.engine !== "compatible" && !keyringKeySaved && !environmentKeyInBar) {
            if (keyStateKind === "checking" || keyStateKind === "idle")
                return qsTr("Checking for a saved key…")
            if (keyStateKind === "unavailable")
                return Qt.platform.os === "windows" ? qsTr("Your saved keys could not be opened. Try again.")
                    : qsTr("Your saved keys could not be opened. Unlock the keyring and try again.")
            if (keyStateKind === "missing")
                return qsTr("Paste your key to connect.")
        }
        if (config.engine === "compatible" && config.model.trim() === "")
            return qsTr("Choose a model that can see images.")
        if (capped && config.daily_spend_cap_cents === 0)
            return qsTr("Set a daily spend cap above $0. Requests are blocked while it is $0.")
        if (!usesKey) {
            if (modelState === "error")
                return qsTr("%1 could not list models. Check the error and retry.").arg(providerTitle)
            if (modelState === "empty")
                return qsTr("%1 listed no model that reads images. Check its setup and retry.").arg(providerTitle)
            if (modelState !== "ready")
                return qsTr("Checking which models %1 offers…").arg(providerTitle)
            return qsTr("%1 listed a model. Try a request to check that it works.").arg(providerTitle)
        }
        if (config.engine !== "compatible" && !keyringKeySaved && environmentKeyInBar)
            return qsTr("%1 is set for Settings. Make sure the Highdive background process also has it before trying a request.").arg(envKey)
        return qsTr("Settings are in place. Try a request to check that the selected model works.")
    }
    // The same in a word or two, beside the model on the home page.
    readonly property string modelText: {
        if (!chosen) return qsTr("Choose one")
        if (setupComplete) return config.model !== "" ? config.model : qsTr("Default model")
        if (working) return qsTr("Checking…")
        if (config.engine === "compatible" && config.base_url.trim() === "") return qsTr("Needs an address")
        if (usesKey && config.engine !== "compatible" && !keyringKeySaved && !environmentKeyInBar) return qsTr("Needs a key")
        if (config.engine === "compatible" && config.model.trim() === "") return qsTr("Choose a model")
        if (capped && config.daily_spend_cap_cents === 0) return qsTr("Daily limit is $0")
        if (usesKey) return config.model !== "" ? config.model : qsTr("Default model")
        return qsTr("Not connected")
    }

    // What the dots in the corner show, and the word beside them: the last save, work in
    // progress, else rest.
    property bool justSaved: false
    Timer { id: savedFor; interval: 1500; onTriggered: page.justSaved = false }
    function celebrate() { justSaved = true; savedFor.restart() }
    property string lastKeyState: ""
    onKeyStateKindChanged: {
        if (lastKeyState === "missing" && keyStateKind === "saved") celebrate()
        lastKeyState = keyStateKind
    }
    readonly property bool working: modelsLoading || keyBusy || keyStateKind === "checking"
    readonly property string mood: problem !== "" ? "wrong"
        : justSaved ? "done"
        : working ? "think"
        : "idle"
    readonly property string moodText: problem !== "" ? qsTr("Not saved")
        : justSaved ? qsTr("Saved")
        : modelsLoading ? qsTr("Checking models")
        : working ? qsTr("Checking the key")
        : !setupComplete ? qsTr("Needs setup")
        : voicePage.missing !== "" ? qsTr("Voice is not ready yet") : qsTr("Ready")
    readonly property color moodColor: problem !== "" ? "#ff8f8a"
        : justSaved ? "#7fe0b0"
        : !working && (!setupComplete || voicePage.missing !== "") ? "#ffbe6b" : "#8f96a4"

    signal reloaded()
    signal keySettled()

    // Who serves the model: the plan, a vendor, or the host of the endpoint address.
    function providerName(engine) {
        if (engine === "") return qsTr("No provider")
        if (engine === "compatible") {
            let host = String(config.base_url).trim()
                .replace(/^[a-z][a-z0-9+.-]*:\/\//i, "")
                .split(/[/?#]/)[0]
            const at = host.lastIndexOf("@")
            if (at >= 0) host = host.slice(at + 1)
            if (host === "") return qsTr("Your endpoint")
            return host.length > 28 ? host.slice(0, 27) + "…" : host
        }
        return {
            codex: qsTr("ChatGPT plan"),
            openai: "OpenAI",
            anthropic: "Anthropic",
            gemini: "Google Gemini"
        }[engine] || engine
    }

    // Mirrors the compatible-endpoint rule in the engine: https:// anywhere, or plain http for
    // localhost, 127.0.0.1 and [::1], with no whitespace.
    function validEndpoint(value) {
        const base = String(value).trim().replace(/\/+$/, "")
        const local = ["http://localhost", "http://127.0.0.1", "http://[::1]"].some(function(h) {
            return base === h || base.startsWith(h + ":") || base.startsWith(h + "/")
        })
        return (base.startsWith("https://") || local) && !/\s/.test(base)
    }

    function showProblem(text) { problem = text }
    function showKeyProblem(text) { keyProblem = text }
    function clearProblem() { problem = "" }

    // Keyboard focus can move to a control below the fold; bring it into the scrolling viewport.
    function insideBody(item) {
        for (let p = item; p; p = p.parent)
            if (p === body) return true
        return false
    }
    function revealFocus() {
        const item = page.activeFocusItem
        if (!item || !insideBody(item)) return
        const top = item.mapToItem(scroller, 0, 0).y
        const bottom = top + Math.max(item.height, 24)
        const padding = 16
        if (top < padding)
            scroller.contentY = Math.max(0, scroller.contentY + top - padding)
        else if (bottom > scroller.height - padding)
            scroller.contentY = Math.min(
                Math.max(0, scroller.contentHeight - scroller.height),
                scroller.contentY + bottom - scroller.height + padding)
    }
    onActiveFocusItemChanged: {
        byKeys = Date.now() - pressed > 400
        revealFocus()
    }

    function openSettings(section) {
        // Asked for again while it is open, it stays where the user is.
        if (!visible || section) { view = section || ""; start.forceActiveFocus(); scroller.contentY = 0 }
        // Windows leaves a new window in a corner; X11's window managers place it.
        if (!visible && Qt.platform.os === "windows") {
            x = Screen.virtualX + Math.round((Screen.width - width) / 2)
            y = Screen.virtualY + Math.max(Math.round((Screen.desktopAvailableHeight - height) / 2), clearOfBar)
        }
        problem = ""
        keyProblem = ""
        keyCheckedFor = ""
        listedFor = ""
        visible = true
        reload()
        raise()
        requestActivate()
    }

    function reload() {
        const snapshot = JSON.parse(prefs.snapshot())
        if (snapshot.error !== undefined) {
            problem = snapshot.error
            return false
        }
        config = snapshot.config
        envKey = snapshot.environment_key_name
        environmentKeyInBar = snapshot.environment_key_available
        tiers = snapshot.tiers
        maxInstructions = snapshot.max_instructions
        // Hidden, it asks neither the keyring nor the provider for anything.
        if (visible) {
            syncKeyState()
            syncModels()
        }
        reloaded()
        return true
    }

    // Commit a setting through the core. All named keys are written together or not at all.
    function apply(changes) {
        const why = prefs.change(JSON.stringify(changes))
        if (why !== "") {
            problem = why
            return false
        }
        problem = ""
        celebrate()
        return reload()
    }

    // Each destination owns its result, both use the same request lifecycle.
    function requestKey(target, provider, operation, value) {
        const request = "key-" + (++keySeq)
        target.activeKeyRequest = request
        target.keyOp = operation
        target.keyProblem = ""
        if (operation === "check") target.keyStateKind = "checking"
        if (operation === "save") prefs.saveKey(provider, String(value), request)
        else if (operation === "remove") prefs.forgetKey(provider, request)
        else prefs.checkKey(provider, request)
    }

    function syncKeyState() {
        if (!usesKey) {
            if (keyCheckedFor !== "" || keyStateKind !== "idle" || keyOp !== "") {
                ++keySeq
                activeKeyRequest = ""
                keyOp = ""
                keyStateKind = "idle"
                keyCheckedFor = ""
                keyProblem = ""
            }
            return
        }
        if (keyCheckedFor !== config.engine) {
            keyCheckedFor = config.engine
            requestKey(page, config.engine, "check", "")
        }
    }

    function currentModelKey() {
        return usesKey
            ? JSON.stringify([config.engine, String(config.base_url).trim(), keyStateKind])
            : JSON.stringify([config.engine, config.codex_path])
    }

    function invalidateModels() {
        if (activeModelRequest !== "") {
            ++modelSeq
            activeModelRequest = ""
        }
    }

    function syncModels() {
        if (!chosen) {
            invalidateModels()
            listedFor = ""
            models = []
            modelsProblem = ""
            modelState = "blocked"
            return
        }
        if (usesKey && keyStateKind === "checking") {
            invalidateModels()
            listedFor = ""
            models = []
            modelsProblem = ""
            modelState = "idle"
            return
        }
        const key = currentModelKey()
        if (key === listedFor) return
        refreshModels(key)
    }

    function refreshModels(key) {
        listedFor = key
        ++modelSeq
        activeModelRequest = "models-" + modelSeq
        modelState = "loading"
        modelsProblem = ""
        models = []
        prefs.listModels(activeModelRequest)
    }

    function checkModels() {
        if (!chosen || modelsLoading) return
        if (usesKey && keyStateKind === "checking") return
        refreshModels(currentModelKey())
    }

    function chooseEngine(engine) {
        if (engine === config.engine) return
        // The saved model belongs to one destination.
        apply({ engine: engine, model: "" })
    }

    function saveKey(text) {
        if (!usesKey) return
        if (String(text).trim() === "") {
            showKeyProblem(qsTr("Paste an API key first."))
            return
        }
        requestKey(page, config.engine, "save", text)
    }

    function forgetKey() {
        if (!usesKey) return
        requestKey(page, config.engine, "remove", "")
    }

    // A user close hides just this page. A daemon disconnect must let Qt exit.
    property bool shuttingDown: false
    onClosing: function(close) {
        close.accepted = shuttingDown
        visible = false
    }

    Component.onCompleted: {
        // This window is always dark, so its title bar is too, also while Windows is in light mode. Qt leaves
        // the title bar to the system under high contrast. Set before the window exists, so it never flashes.
        if (Qt.platform.os === "windows") Qt.styleHints.colorScheme = Qt.ColorScheme.Dark
        if (Qt.application.arguments.includes("--setup")) openSettings()
        else reload()
    }

    Shortcut {
        sequence: "Escape"
        onActivated: page.back()
    }

    Status {
        Component.onCompleted: subscribe(false)
        onOpened: function(which) {
            if (which === "settings") page.openSettings()
        }
        onDisconnected: {
            page.shuttingDown = true
            page.visible = false
            Qt.quit()
        }
    }

    Preferences {
        id: prefs
        onKeyState: function(request, provider, saved, why) {
            const target = provider === "deepgram" ? voicePage : page
            if (request !== target.activeKeyRequest || (target === page && provider !== page.config.engine)) return
            const changed = target.keyOp === "save" || target.keyOp === "remove"
            target.activeKeyRequest = ""
            target.keyOp = ""
            target.keyStateKind = why !== "" ? "unavailable" : saved ? "saved" : "missing"
            target.keyProblem = why
            if (target !== page) return
            if (why === "" && changed) {
                page.invalidateModels()
                page.listedFor = ""
            }
            page.keySettled()
            if (page.visible) page.syncModels()
        }
        onModelsListed: function(request, ids, why) {
            if (request !== page.activeModelRequest) return
            page.activeModelRequest = ""
            const list = String(ids).split("\n")
                .map(function(id) { return id.trim() })
                .filter(function(id) { return id !== "" })
            if (why !== "") {
                page.models = []
                page.modelsProblem = why
                page.modelState = "error"
                return
            }
            page.models = list
            page.modelsProblem = ""
            page.modelState = list.length === 0 ? "empty" : "ready"
        }
    }

    // ---------------------------------------------------------------------------------------------
    // Shell: the dots and one word about how things are, or the way back; below it the page.

    Item {
        // The desktop's text size makes all of it bigger, not only the words.
        width: page.width / page.textScale
        height: page.height / page.textScale
        scale: page.textScale
        transformOrigin: Item.TopLeft

        Item {
            id: start
            focus: true
        }

        // Sees every press and takes none.
        Item {
            anchors.fill: parent
            z: 9
            PointHandler { onActiveChanged: { page.pressed = Date.now(); if (active) page.byKeys = false } }
        }

        Item {
            id: header
            x: 20
            y: 16
            width: parent.width - 40
            height: 48

            Row {
                visible: page.view === ""
                anchors.verticalCenter: parent.verticalCenter
                spacing: 12

                Mind {
                    width: 48
                    height: 48
                    shape: page.mood
                    busy: page.working
                    reduced: page.reduced
                    light: page.mood === "done" || page.mood === "wrong" ? page.moodColor : "#a9d2ff"
                }
                Column {
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: 2
                    Text {
                        text: "Highdive"
                        color: "#f2f4f8"
                        font.pixelSize: 17
                        font.weight: Font.DemiBold
                        textFormat: Text.PlainText
                    }
                    Text {
                        text: page.moodText
                        color: page.moodColor
                        font.pixelSize: 13
                        textFormat: Text.PlainText
                        Accessible.role: Accessible.StaticText
                        Accessible.name: text
                    }
                }
            }

            SettingsButton {
                id: backButton
                visible: page.view !== ""
                x: -2
                width: 36
                anchors.verticalCenter: parent.verticalCenter
                glyph: "back"
                kind: "ghost"
                Accessible.name: qsTr("Back")
                onClicked: page.back()
            }
            Text {
                visible: page.view !== ""
                x: 44
                anchors.verticalCenter: parent.verticalCenter
                text: page.titles[page.view] || ""
                color: "#f2f4f8"
                font.pixelSize: 17
                font.weight: Font.DemiBold
                textFormat: Text.PlainText
                Accessible.role: Accessible.Heading
                Accessible.name: text
            }
            Text {
                visible: page.view !== "" && (page.justSaved || page.working || page.problem !== "")
                x: parent.width - width - 16
                anchors.verticalCenter: parent.verticalCenter
                text: page.moodText
                color: page.moodColor
                font.pixelSize: 13
                textFormat: Text.PlainText
            }
        }

        Notice {
            id: refusal
            visible: page.problem !== ""
            x: 20
            y: header.y + header.height + 12
            width: parent.width - 40
            tone: "danger"
            title: qsTr("Not saved")
            text: page.problem
        }

        Flickable {
            id: scroller
            x: 20
            y: refusal.visible ? refusal.y + refusal.height + 12 : header.y + header.height + 12
            width: parent.width - 40
            height: parent.height - y
            contentWidth: width
            contentHeight: body.implicitHeight + 24
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            flickableDirection: Flickable.VerticalFlick

            Column {
                id: body
                width: scroller.width

                Column {
                    visible: page.view === ""
                    width: parent.width
                    spacing: 22

                    SettingsSection {
                        width: parent.width

                        NavRow {
                            id: aiRow
                            glyph: "spark"
                            title: qsTr("AI")
                            hint: page.chosen ? page.providerTitle : ""
                            value: page.modelText
                            wanting: !page.setupComplete && !page.working
                            onOpened: page.go(page.chosen ? "ai" : "providers")
                        }
                        NavRow {
                            id: voiceRow
                            glyph: "mic"
                            title: qsTr("Voice")
                            value: voicePage.summary
                            wanting: voicePage.missing !== ""
                            onOpened: page.go("voice")
                        }
                        NavRow {
                            id: repliesRow
                            glyph: "bubble"
                            title: qsTr("Replies")
                            value: page.config.spoken_replies && voicePage.canSpeak ? qsTr("On screen and spoken") : qsTr("On screen")
                            onOpened: page.go("replies")
                        }
                        NavRow {
                            id: controlsRow
                            glyph: "keyboard"
                            title: qsTr("Pointer and shortcuts")
                            onOpened: page.go("controls")
                        }
                    }

                    SettingsSection {
                        width: parent.width

                        NavRow {
                            id: instructionsRow
                            glyph: "pencil"
                            title: qsTr("Custom instructions")
                            value: page.config.custom_instructions.trim() !== "" ? qsTr("Set") : qsTr("None")
                            onOpened: page.go("instructions")
                        }
                        NavRow {
                            id: memoryRow
                            glyph: "bookmark"
                            title: qsTr("Memory")
                            value: page.config.memory ? qsTr("On") : qsTr("Off")
                            onOpened: page.go("memory")
                        }
                    }

                    SettingsSection {
                        width: parent.width

                        SwitchRow {
                            readonly property bool asks: page.config.approvals === "dangerous"
                            title: qsTr("Ask before risky actions")
                            hint: asks ? qsTr("Sending, deleting and buying wait for your yes.")
                                : qsTr("Off: it sends, deletes and buys without asking. Passwords and payment fields are still left to you.")
                            hintColor: asks ? "#8f96a4" : "#ffbe6b"
                            checked: asks
                            onToggled: page.apply({ approvals: asks ? "never" : "dangerous" })
                        }
                        SwitchRow {
                            title: qsTr("Teach me")
                            hint: qsTr("It shows you where to click instead of clicking.")
                            checked: page.config.teach_me
                            onToggled: page.apply({ teach_me: page.config.teach_me ? "false" : "true" })
                        }
                    }

                    // Windows has no terminal or session to end it from: the bar leaving ends the daemon too.
                    SettingsButton {
                        visible: Qt.platform.os === "windows"
                        anchors.horizontalCenter: parent.horizontalCenter
                        kind: "danger"
                        label: qsTr("Quit Highdive")
                        // Qt gives up quitting when a window refuses to close, as this one otherwise does.
                        onClicked: {
                            page.shuttingDown = true
                            Qt.quit()
                        }
                    }
                }

                ProviderSettings {
                    id: aiPage
                    width: parent.width
                    controller: page
                }
                VoiceSettings {
                    id: voicePage
                    width: parent.width
                    controller: page
                }
                AppearanceSettings {
                    width: parent.width
                    controller: page
                    voice: voicePage
                }
                ControlsSettings {
                    width: parent.width
                    controller: page
                }
                InstructionsSettings {
                    width: parent.width
                    controller: page
                }
                MemorySettings {
                    width: parent.width
                    controller: page
                }
            }

            // A page comes from the side it lies on.
            ParallelAnimation {
                id: arrive
                NumberAnimation { id: slide; target: body; property: "x"; to: 0; duration: 200; easing.type: Easing.OutCubic }
                NumberAnimation { target: body; property: "opacity"; from: 0; to: 1; duration: 160 }
            }
        }

        // What scrolls away fades out instead of being cut.
        Rectangle {
            x: scroller.x
            y: scroller.y
            width: scroller.width
            height: 18
            opacity: Math.min(1, scroller.contentY / 18)
            gradient: Gradient {
                GradientStop { position: 0; color: "#07080b" }
                GradientStop { position: 1; color: "#0007080b" }
            }
        }

        SettingsScrollBar {
            x: parent.width - width - 5
            y: scroller.y
            height: scroller.height - 12
            target: scroller
        }
    }
}
