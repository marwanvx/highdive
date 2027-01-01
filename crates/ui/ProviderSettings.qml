pragma ComponentBehavior: Bound
import QtQuick
import Highdive

// Three pages: the companies ("providers"), the chosen one's connection ("ai") and its models ("model"). Nothing here
// claims a connection that was not observed: models appear only after the provider really answered.
Column {
    id: root
    property var controller
    property string lastEngine: ""

    visible: ["ai", "providers", "model"].includes(controller.view)
    spacing: 22

    // The table starts with the six most people have; the others wait behind "More providers" until they are used.
    readonly property int common: 6
    readonly property var used: Object.assign({}, cfg.saved_models, cfg.saved_addresses)
    property bool allShown: false
    readonly property var cfg: controller.config
    readonly property var levels: controller.thinkingLevels
    readonly property bool usesKey: controller.usesKey
    readonly property bool custom: controller.custom
    readonly property string providerTitle: controller.providerName(cfg.engine)
    readonly property bool codexPathShown: cfg.engine === "codex"
        && (cfg.codex_path !== "" || controller.modelsProblem.indexOf("codex not found") >= 0)
    readonly property bool keySaved: controller.keyStateKind === "saved"
    // A key that was refused can be replaced where it was entered.
    readonly property bool keyWanted: usesKey && controller.keyStateKind !== "checking"
        && (!keySaved || controller.modelState === "error")
    readonly property bool connected: controller.chosen
        && (!usesKey || keySaved || controller.environmentKeyInBar || (!controller.needsKey && cfg.base_url !== ""))
    // The user's own program that answers on their plan: "Codex", "Claude Code", "Antigravity" or none.
    readonly property string program: controller.provider.program || ""
    readonly property string programAccount: program === "Codex" ? "ChatGPT" : program === "Antigravity" ? "Google" : qsTr("your Claude plan")
    // It says it works only by listing its models, and takes no other.
    readonly property bool listShown: connected && (free || controller.modelState === "ready")
    readonly property bool programMissing: program !== "" && (controller.modelsProblem || "").indexOf("not found; install") >= 0
    readonly property bool programSignedOut: program !== "" && (controller.modelsProblem || "").indexOf("sign in to " + program) >= 0
    // `highdive setup codex`, `claude` or `antigravity`: the program's own sign-in, which the user finishes in the browser.
    property bool signingIn: false
    property string signInProblem: ""
    function signIn() {
        if (signingIn) { programLogin.cancelDownload("login"); return }
        signingIn = true
        signInProblem = ""
        programLogin.download("login", JSON.stringify([({ "Codex": "codex", "Claude Code": "claude" })[program] ?? "antigravity"]))
    }
    Preferences {
        id: programLogin
        onDownloadFinished: function(id, why) {
            root.signingIn = false
            root.signInProblem = why
            root.controller.checkModels()
        }
    }
    readonly property string modelsErrorTitle: {
        const why = (controller.modelsProblem || "").toLowerCase()
        if (programMissing) return qsTr("%1 is not on this computer").arg(program)
        if (programSignedOut) return qsTr("%1 is not signed in").arg(program)
        if (why.indexOf("base_url") >= 0 || why.indexOf("https://") >= 0 || why.indexOf("endpoint") >= 0)
            return qsTr("Endpoint address is not valid")
        if (why.indexOf("401") >= 0 || why.indexOf("403") >= 0 || why.indexOf("unauthor") >= 0
            || why.indexOf("api key") >= 0 || why.indexOf("authentication") >= 0
            || why.indexOf("credential") >= 0 || why.indexOf("save a key") >= 0)
            return qsTr("Authentication failed")
        if (why.indexOf("429") >= 0 || why.indexOf("rate limit") >= 0)
            return qsTr("The provider rate-limited the request")
        return qsTr("Could not load models")
    }
    readonly property bool free: program === ""
    readonly property bool loading: connected && controller.modelsLoading
    // "" is the provider's own choice.
    readonly property var entries: (controller.needsModel ? [] : [{ id: "", label: qsTr("Recommended"), detail: controller.provider.model || qsTr("the provider chooses") }])
        .concat(controller.liveModels.filter(m => m.provider === cfg.engine)
            .map(m => ({ id: m.id, label: m.name, detail: qsTr("Live, for talking") })))
        .concat((cfg.model !== "" && !controller.models.includes(cfg.model) ? [cfg.model] : []).concat(controller.models)
            .filter(id => !controller.liveModels.some(m => m.id === id))
            .map(id => ({ id: id, label: id, audio: controller.hears(cfg.engine, id) })))

    function choose(engine) {
        // Refused, it stays here, where the reason is shown.
        if (!controller.chooseEngine(engine)) return
        controller.go("ai")
        allShown = false
    }

    function syncFields() {
        const engine = controller.config.engine
        if (lastEngine !== engine) {
            keyRow.clear()
            modelList.clear()
            lastEngine = engine
        }
        codexField.text = controller.config.codex_path
        baseField.text = controller.config.base_url
    }

    function commitCodexPath() {
        const path = codexField.text.trim()
        if (path === controller.config.codex_path) {
            codexField.text = path
            return
        }
        controller.apply({ codex_path: path })
    }

    function commitBaseUrl() {
        const url = baseField.text.trim()
        if (url === controller.config.base_url) {
            baseField.text = url
            return
        }
        if (!controller.validEndpoint(url)) {
            controller.showProblem(qsTr("Enter an https:// address. Plain http is allowed only for localhost, 127.0.0.1 or [::1]."))
            return
        }
        // A model belongs to one destination: changing the address clears it.
        controller.apply({ base_url: url, model: "" })
    }

    Connections {
        target: root.controller
        function onReloaded() { root.syncFields() }
        function onKeySettled() {
            if (root.controller.keyProblem === "") keyRow.clear()
        }
        function onVisibleChanged() {
            if (root.controller.visible) return
            root.allShown = false
            all.clear()
            keyRow.clear()
            modelList.clear()
        }
    }

    Component.onCompleted: syncFields()

    SettingsSection {
        visible: root.controller.view === "providers"
        width: parent.width

        Repeater {
            model: root.controller.providers
            delegate: OptionRow {
                required property var modelData
                required property int index
                visible: !root.allShown && (index < root.common || selected || modelData.id in root.used)
                title: modelData.name
                subtitle: modelData.about
                badged: true
                mark: modelData.mark
                selected: root.cfg.engine === modelData.id
                onPicked: root.choose(modelData.id)
            }
        }
        NavRow {
            visible: !root.allShown
            title: qsTr("More providers")
            onOpened: {
                root.allShown = true
                all.find()
            }
        }
        PickList {
            id: all
            visible: root.allShown
            room: root.controller.room
            label: qsTr("Providers")
            searchLabel: qsTr("Search providers")
            options: root.controller.providers.map(p => ({ id: p.id, label: p.name, detail: p.about, mark: p.mark, badged: true }))
            value: root.cfg.engine
            onPicked: id => root.choose(id)
        }
    }

    SettingsSection {
        visible: root.controller.view === "ai"
        width: parent.width

        NavRow {
            id: providerRow
            mark: root.controller.provider.mark || null
            title: root.providerTitle
            hint: root.loading || root.controller.keyStateKind === "checking" ? qsTr("Connecting…")
                : root.connected && root.controller.modelState === "ready" ? qsTr("Connected") : qsTr("Not connected")
            value: qsTr("Change provider")
            onOpened: root.controller.go("providers")
        }

        SettingRow {
            visible: root.custom
            stacked: true
            title: root.controller.needsKey ? qsTr("Workspace address") : qsTr("Server address")
            hint: root.controller.needsKey ? qsTr("Copy it from your browser while your workspace is open.") : ""

            Field {
                id: baseField
                width: parent.width
                label: root.controller.needsKey ? qsTr("Workspace address") : qsTr("Server address")
                placeholder: root.controller.needsKey ? "https://example.cloud.databricks.com" : root.cfg.engine === "compatible-anthropic" ? "https://api.example.com" : "http://localhost:11434/v1"
                invalid: root.controller.problem !== "" && root.controller.problem.indexOf("address") >= 0
                onAccepted: root.commitBaseUrl()
            }
        }

        KeyRow {
            id: keyRow
            visible: root.usesKey
            saved: root.keySaved
            wanted: root.keyWanted
            busy: root.controller.keyBusy
            problem: root.controller.keyProblem
            placeholder: !root.controller.needsKey ? qsTr("Only if the server needs one") : qsTr("Paste your key")
            helpPage: root.controller.provider.key_page || ""
            onSave: key => root.controller.saveKey(key)
            onRemove: root.controller.forgetKey()
        }

        SettingRow {
            visible: root.codexPathShown
            stacked: true
            title: qsTr("Codex program")

            Field {
                id: codexField
                width: parent.width
                label: qsTr("Path of the codex program")
                placeholder: "/usr/local/bin/codex"
                onAccepted: root.commitCodexPath()
            }
        }
    }

    // What is still missing, or why the provider did not answer: one of them at a time.
    Notice {
        visible: ["ai", "model"].includes(root.controller.view) && root.connected && root.controller.modelState === "error"
        width: parent.width
        tone: "danger"
        title: root.modelsErrorTitle
        text: root.programMissing ? qsTr("Install it and sign in once with %1.").arg(root.programAccount)
            : root.programSignedOut ? root.signingIn ? qsTr("Finish signing in in your browser.")
                : root.signInProblem !== "" ? root.signInProblem : qsTr("Sign in once with %1, in your browser.").arg(root.programAccount)
            : root.controller.modelsProblem

        SettingsButton {
            visible: root.programMissing
            label: qsTr("Get %1").arg(root.program)
            kind: "primary"
            onClicked: if (!root.controller.openAsUser(root.controller.provider.key_page))
                Qt.openUrlExternally(root.controller.provider.key_page)
        }

        SettingsButton {
            visible: root.programSignedOut
            label: root.signingIn ? qsTr("Cancel") : qsTr("Sign in")
            kind: root.signingIn ? "secondary" : "primary"
            onClicked: root.signIn()
        }

        SettingsButton {
            visible: !root.signingIn
            label: qsTr("Try again")
            glyph: "refresh"
            onClicked: root.controller.checkModels()
        }
    }

    Note {
        visible: ["ai", "model"].includes(root.controller.view) && !root.loading && root.controller.chosen && !root.controller.setupComplete
            && root.controller.modelState !== "error"
        text: root.controller.nextStep
        color: "#ffbe6b"
        font.pixelSize: 13
    }

    Note {
        visible: root.controller.view === "model" && root.loading
        text: qsTr("Checking which models %1 offers…").arg(root.providerTitle)
    }

    Note {
        visible: root.controller.view === "model" && root.controller.modelsNote !== ""
        text: root.controller.modelsNote
    }

    // A live model: what goes to its maker, and what it costs.
    SettingsSection {
        id: live
        readonly property var model: root.controller.live || ({})
        visible: root.controller.view === "model" && !!root.controller.live
        width: parent.width
        title: model.name || ""

        SettingRow {
            stacked: true
            title: qsTr("Press the microphone on the bar and talk, or type.")
            hint: (live.model.reads ? qsTr("What you say or type goes to %1.").arg(live.model.maker)
                    : live.model.delegates ? qsTr("What you say goes to %1. Its usual model does the work, with the same key.").arg(live.model.maker)
                    : qsTr("What you say goes to %1. What you type goes to its usual model, with the same key.").arg(live.model.maker))
                + " " + (live.model.price || "")
                + (root.cfg.engine === "gemini" ? " " + qsTr("On its free plan, Google allows only a few talks a day and may use what you send to improve its products.") : "")
        }
        SwitchRow {
            title: qsTr("Let it see your screen")
            hint: (root.cfg.live_screen ? qsTr("While you talk, a picture of the window in front goes to %1 about once a second.").arg(live.model.maker)
                    : live.model.delegates ? qsTr("Off: no picture goes with the talk.")
                    : qsTr("Off: it gets a picture only when it needs to look."))
                // Cisco's licence asks for these words where the use of its library is switched.
                + (live.model.delegates ? "\nOpenH264 Video Codec provided by Cisco Systems, Inc." : "")
            checked: root.cfg.live_screen
            onToggled: root.controller.apply({ live_screen: root.cfg.live_screen ? "false" : "true" })
        }
    }

    SettingsSection {
        id: thinking
        visible: root.controller.view === "model" && root.levels.length > 0
        width: parent.width

        SettingRow {
            title: qsTr("Thinking")
            hint: qsTr("Low is recommended. More is slower, but can help with hard tasks.")

            Choice {
                width: Math.min(implicitWidth, thinking.width - 32)
                label: qsTr("Thinking")
                // As the request does: the next level up, or the highest.
                readonly property var order: ["low", "medium", "high"]
                value: root.levels.find(id => order.indexOf(id) >= order.indexOf(root.cfg.thinking)) ?? root.levels[root.levels.length - 1] ?? ""
                options: root.levels.map(id => ({ id: id, label: ({ low: qsTr("Low"), medium: qsTr("Medium"), high: qsTr("High") })[id] }))
                onPicked: id => root.controller.apply({ thinking: id })
            }
        }
    }

    SettingsSection {
        visible: root.controller.view === "model" && root.listShown
        width: parent.width

        PickList {
            id: modelList
            // The way to another company stays in sight under a long list.
            room: Math.max(160, root.controller.room - (thinking.visible ? thinking.height + root.spacing : 0)
                - (live.visible ? live.height + root.spacing : 0)
                - other.height - root.spacing)
            label: qsTr("Available models")
            searchLabel: root.free ? qsTr("Search, or type a model ID") : qsTr("Search")
            // A plan's program takes only what it listed.
            free: root.free
            searching: root.controller.models.length > 6 || root.controller.modelState !== "ready"
            options: root.entries
            value: root.cfg.live_model || root.cfg.model
            // A live one stays, to show what it sends.
            onPicked: id => { if (root.controller.apply({ model: id }) && !root.controller.live) root.controller.back() }
        }
    }

    // A model page that cannot list anything still leads somewhere.
    SettingsSection {
        visible: root.controller.view === "model" && !root.loading && root.controller.keyStateKind !== "checking"
            && (!root.listShown || root.controller.modelState === "error")
        width: parent.width

        NavRow {
            title: qsTr("AI provider and key")
            value: root.providerTitle
            onOpened: root.controller.go("ai")
        }
    }

    SettingsSection {
        id: other
        visible: root.controller.view === "model"
        width: parent.width

        NavRow {
            title: qsTr("Looking for another company's model?")
            value: qsTr("Change provider")
            onOpened: root.controller.go("providers")
        }
    }

    SettingsSection {
        visible: root.controller.view === "ai" && root.controller.chosen
        width: parent.width

        NavRow {
            title: qsTr("Model")
            value: root.controller.live ? root.controller.live.name
                : root.cfg.model === "" ? root.controller.needsModel ? qsTr("Choose one") : qsTr("Recommended")
                : root.cfg.model + (root.controller.hears(root.cfg.engine, root.cfg.model) ? qsTr(" · Audio") : "")
            wanting: root.controller.needsModel && root.cfg.model === ""
            onOpened: root.controller.go("model")
        }
    }

    Text {
        visible: root.controller.view === "ai" && root.controller.chosen
        x: 16
        width: parent.width - 32
        text: qsTr("Your requests, screenshots and what Highdive reads for you go to %1.")
                .arg(({ "Codex": "OpenAI", "Claude Code": "Anthropic", "Antigravity": "Google" })[root.program] ?? root.providerTitle)
            + " " + (root.program === "Antigravity" && Qt.platform.os === "windows"
                ? qsTr("Antigravity keeps a copy on this computer’s disk until the conversation ends.")
                : qsTr("None of it is kept on this computer’s disk."))
        color: "#7d8593"
        font.pixelSize: 12
        lineHeight: 1.2
        wrapMode: Text.Wrap
        textFormat: Text.PlainText
    }

    component Note: Text {
        x: 16
        width: parent ? parent.width - 32 : 300
        color: "#8f96a4"
        font.pixelSize: 12
        wrapMode: Text.Wrap
        textFormat: Text.PlainText
    }
}
