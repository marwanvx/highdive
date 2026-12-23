pragma ComponentBehavior: Bound
import QtQuick
import Highdive

// Settings is a separate window. Every choice is saved through the core, which keeps the comments
// in config.toml; API keys go to the system keyring and never into the file. This window is the
// controller and shell for the five destinations; each destination lives in its own QML file.
Window {
    id: page
    title: "Highdive settings"
    width: Math.min(Screen.width - 80, 1120)
    height: Math.min(Screen.height - 100, 860)
    minimumWidth: 560
    minimumHeight: 520
    color: "#0b121b"
    visible: false

    property string destination: "provider"

    // The settings as the core reads them, the engine's speed tiers and the subtitle colours.
    // Placeholders until the first read, which are the config.toml defaults.
    property var config: ({
        engine: "", speed: "faster", model: "", base_url: "", codex_path: "", pointer_speed: "instant",
        voice_activation: "hands-free", voice_model: "", voice_language: "", whisper_model: "base",
        talk_hotkey: "Super+Alt+Space", type_hotkey: "Ctrl+Alt+Return",
        teach_me: false, approvals: "dangerous", spoken_replies: true, double_escape_ms: 600,
        daily_spend_cap_cents: 500, subtitle_color: "#f5f8ff",
        subtitle_background: "#161c26", subtitle_size: 17
    })
    property var tiers: []
    property var palette: []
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
    readonly property bool compact: width < 780
    readonly property string providerTitle: providerName(config.engine)
    property string envKey: ""
    // The bar can be started separately from the daemon that sends requests.
    property bool environmentKeyInBar: false
    readonly property bool keyringKeySaved: keyStateKind === "saved"

    // The engine literal tokens are checked by a source test: every real engine appears once,
    // and the invented "claude" name never does.
    property var providers: [
        ["codex", qsTr("ChatGPT plan (Codex)"), qsTr("The Codex already signed in on this computer.")],
        ["openai", "OpenAI", qsTr("Your OpenAI API key, paid per token.")],
        ["anthropic", "Anthropic", qsTr("Your Claude API key, paid per token.")],
        ["gemini", "Google Gemini", qsTr("Your Gemini API key, paid per token.")],
        ["compatible", qsTr("OpenAI-compatible endpoint"), qsTr("OpenRouter, a local model or another server.")]
    ]

    property var destinations: [
        { id: "provider", label: qsTr("Provider"), glyph: "provider", title: qsTr("Provider"), description: qsTr("Choose who answers, sign in and pick the model.") },
        { id: "voice", label: qsTr("Voice"), glyph: "mic", title: qsTr("Voice"), description: qsTr("Control how Highdive listens, recognizes speech and reads replies aloud.") },
        { id: "controls", label: qsTr("Controls"), glyph: "controls", title: qsTr("Controls"), description: qsTr("Set approval policy, guidance mode, pointer travel and stop shortcuts.") },
        { id: "appearance", label: qsTr("Appearance"), glyph: "appearance", title: qsTr("Appearance"), description: qsTr("Style on-screen subtitles with a live preview and contrast checks.") },
        { id: "advanced", label: qsTr("Advanced"), glyph: "advanced", title: qsTr("Advanced"), description: qsTr("Where settings and keys are stored.") }
    ]

    readonly property var currentDest: {
        for (let i = 0; i < destinations.length; ++i)
            if (destinations[i].id === destination) return destinations[i]
        return destinations[0]
    }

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
            return qsTr("Enter your endpoint address under Connection.")
        if (usesKey && config.engine !== "compatible" && !keyringKeySaved && !environmentKeyInBar) {
            if (keyStateKind === "checking" || keyStateKind === "idle")
                return qsTr("Checking the system keyring for an API key…")
            if (keyStateKind === "unavailable")
                return qsTr("The keyring could not be read. Set %1 for Highdive or fix the keyring.").arg(envKey)
            if (keyStateKind === "missing")
                return qsTr("Save an API key in the keyring, or set %1 for Highdive.").arg(envKey)
        }
        if (config.engine === "compatible" && config.model.trim() === "")
            return qsTr("Choose or enter a model ID that accepts images and tool calls.")
        if (capped && config.daily_spend_cap_cents === 0)
            return qsTr("Set a daily spend cap above $0. Requests are blocked while it is $0.")
        if (!usesKey) {
            if (modelState === "error")
                return qsTr("%1 could not list models. Check the error under Model and retry.").arg(providerTitle)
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
    readonly property string stepTone: setupComplete ? "success" : "warning"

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
            codex: qsTr("ChatGPT plan (Codex)"),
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
    onActiveFocusItemChanged: revealFocus()

    function selectDestination(id) {
        if (destination === id) return
        destination = id
        problem = ""
        scroller.contentY = 0
    }

    function openSettings() {
        if (!visible) destination = "provider"
        problem = ""
        keyProblem = ""
        keyCheckedFor = ""
        listedFor = ""
        reload()
        scroller.contentY = 0
        visible = true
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
        palette = snapshot.palette
        syncKeyState()
        syncModels()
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
        if (Qt.application.arguments.includes("--setup")) openSettings()
        else reload()
    }

    Shortcut {
        sequence: "Escape"
        onActivated: page.visible = false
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
    // Shell: destination sidebar on a wide window, wrapped destination chips on a narrow one.

    Rectangle {
        anchors.fill: parent
        color: "#0b121b"
    }

    Rectangle {
        id: sidebar
        visible: !page.compact
        width: 246
        anchors.left: parent.left
        anchors.top: parent.top
        anchors.bottom: parent.bottom
        color: "#101a27"

        Rectangle {
            width: 1
            anchors.right: parent.right
            anchors.top: parent.top
            anchors.bottom: parent.bottom
            color: "#203044"
        }

        Column {
            x: 18
            y: 22
            width: parent.width - 36
            spacing: 26

            Row {
                spacing: 11

                Rectangle {
                    width: 38
                    height: 38
                    radius: 11
                    color: "#173449"
                    border.color: "#2b5a76"

                    Glyph {
                        anchors.centerIn: parent
                        kind: "dive"
                        size: 23
                        color: "#63e6be"
                    }
                }

                Column {
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: 1

                    Text {
                        text: "Highdive"
                        color: "#ffffff"
                        font.pixelSize: 18
                        font.weight: Font.DemiBold
                        textFormat: Text.PlainText
                    }

                    Text {
                        text: qsTr("Settings")
                        color: "#8fa2b9"
                        font.pixelSize: 12
                        textFormat: Text.PlainText
                    }
                }
            }

            Column {
                width: parent.width
                spacing: 10

                Text {
                    x: 12
                    text: qsTr("SETTINGS")
                    color: "#6f849c"
                    font.pixelSize: 11
                    font.weight: Font.DemiBold
                    font.letterSpacing: 1.1
                    textFormat: Text.PlainText
                    Accessible.role: Accessible.Heading
                    Accessible.name: qsTr("Settings sections")
                }

                Column {
                    width: parent.width
                    spacing: 4

                    Repeater {
                        model: page.destinations

                        delegate: NavItem {
                            required property var modelData
                            width: parent ? parent.width : 210
                            label: modelData.label
                            glyph: modelData.glyph
                            selected: page.destination === modelData.id
                            onPicked: page.selectDestination(modelData.id)
                        }
                    }
                }
            }
        }

        Rectangle {
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.bottom: parent.bottom
            anchors.leftMargin: 16
            anchors.rightMargin: 16
            anchors.bottomMargin: 18
            height: privacyText.implicitHeight + 24
            radius: 10
            color: "#0c1622"
            border.color: "#1f3247"

            Column {
                id: privacyText
                x: 12
                y: 12
                width: parent.width - 24
                spacing: 5

                Row {
                    spacing: 7

                    Glyph {
                        anchors.verticalCenter: parent.verticalCenter
                        kind: "privacy"
                        size: 15
                        color: "#63e6be"
                    }

                    Text {
                        anchors.verticalCenter: parent.verticalCenter
                        text: qsTr("Private by default")
                        color: "#d8e5f3"
                        font.pixelSize: 12
                        font.weight: Font.DemiBold
                        textFormat: Text.PlainText
                    }
                }

                Text {
                    width: parent.width
                    text: qsTr("Screen content and transcripts are not kept on disk.")
                    color: "#8296ad"
                    font.pixelSize: 11
                    lineHeight: 1.16
                    wrapMode: Text.WordWrap
                    textFormat: Text.PlainText
                }
            }
        }
    }

    Rectangle {
        id: compactHeader
        visible: page.compact
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.top: parent.top
        height: compactColumn.implicitHeight + 28
        color: "#101a27"

        Rectangle {
            height: 1
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.bottom: parent.bottom
            color: "#203044"
        }

        Column {
            id: compactColumn
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.top: parent.top
            anchors.leftMargin: 20
            anchors.rightMargin: 20
            anchors.topMargin: 14
            spacing: 12

            Row {
                spacing: 9

                Rectangle {
                    width: 30
                    height: 30
                    radius: 9
                    color: "#173449"
                    border.color: "#2b5a76"

                    Glyph {
                        anchors.centerIn: parent
                        kind: "dive"
                        size: 19
                        color: "#63e6be"
                    }
                }

                Text {
                    anchors.verticalCenter: parent.verticalCenter
                    text: qsTr("Highdive Settings")
                    color: "#ffffff"
                    font.pixelSize: 16
                    font.weight: Font.DemiBold
                    textFormat: Text.PlainText
                }
            }

            Flow {
                width: parent.width
                spacing: 6

                Repeater {
                    model: page.destinations

                    delegate: NavItem {
                        required property var modelData
                        compact: true
                        label: modelData.label
                        glyph: modelData.glyph
                        selected: page.destination === modelData.id
                        onPicked: page.selectDestination(modelData.id)
                    }
                }
            }
        }
    }

    Item {
        id: mainArea
        anchors.left: page.compact ? parent.left : sidebar.right
        anchors.right: parent.right
        anchors.top: page.compact ? compactHeader.bottom : parent.top
        anchors.bottom: parent.bottom
        anchors.leftMargin: page.compact ? 20 : 34
        anchors.rightMargin: page.compact ? 20 : 34
        anchors.topMargin: page.compact ? 18 : 24

        Item {
            id: column
            width: Math.min(mainArea.width, 920)
            anchors.horizontalCenter: parent.horizontalCenter
            anchors.top: parent.top
            anchors.bottom: parent.bottom

            Column {
                id: mainHeader
                width: parent.width
                spacing: 8

                Row {
                    width: parent.width
                    spacing: 12

                    Column {
                        width: parent.width
                        spacing: 4

                        Text {
                            width: parent.width
                            text: page.currentDest.title
                            color: "#ffffff"
                            font.pixelSize: 25
                            font.weight: Font.DemiBold
                            wrapMode: Text.Wrap
                            textFormat: Text.PlainText
                            Accessible.role: Accessible.Heading
                            Accessible.name: text
                        }

                        Text {
                            width: parent.width
                            text: page.currentDest.description
                            color: "#93a6bd"
                            font.pixelSize: 13
                            lineHeight: 1.16
                            wrapMode: Text.WordWrap
                            textFormat: Text.PlainText
                        }
                    }
                }

                Notice {
                    visible: page.problem !== ""
                    width: parent.width
                    tone: "danger"
                    title: qsTr("Setting not saved")
                    text: page.problem
                }
            }

            Flickable {
                id: scroller
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.top: mainHeader.bottom
                anchors.bottom: parent.bottom
                anchors.topMargin: 18
                anchors.rightMargin: 22
                contentWidth: width
                contentHeight: body.implicitHeight + 40
                clip: true
                boundsBehavior: Flickable.StopAtBounds
                flickableDirection: Flickable.VerticalFlick

                Column {
                    id: body
                    width: scroller.width
                    spacing: 26

                    ProviderSettings {
                        visible: page.destination === "provider"
                        width: parent.width
                        controller: page
                    }

                    VoiceSettings {
                        id: voicePage
                        visible: page.destination === "voice"
                        width: parent.width
                        controller: page
                    }

                    ControlsSettings {
                        visible: page.destination === "controls"
                        width: parent.width
                        controller: page
                    }

                    AppearanceSettings {
                        visible: page.destination === "appearance"
                        width: parent.width
                        controller: page
                    }

                    AdvancedSettings {
                        visible: page.destination === "advanced"
                        width: parent.width
                        controller: page
                    }
                }
            }

            SettingsScrollBar {
                x: scroller.width + 8
                y: scroller.y
                height: scroller.height
                target: scroller
            }
        }
    }
}
