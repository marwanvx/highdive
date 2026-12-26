pragma ComponentBehavior: Bound
import QtQuick
import Highdive

// Two pages: who answers ("providers"), and that one's connection, model and limits ("ai"). Nothing here claims a
// connection that was not observed: models appear only after the provider really answered.
Column {
    id: root
    property var controller
    property string lastEngine: ""

    visible: ["ai", "providers", "model"].includes(controller.view)
    readonly property Item modelItem: modelRow
    spacing: 22

    readonly property var cfg: controller.config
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
        && (!usesKey || keySaved || controller.environmentKeyInBar || (custom && cfg.base_url !== ""))
    // Codex says it works only by listing its models.
    readonly property bool usable: connected && (usesKey ? !loading : controller.modelState === "ready")
    readonly property bool codexMissing: (controller.modelsProblem || "").indexOf("codex not found") >= 0
    readonly property bool codexSignedOut: (controller.modelsProblem || "").indexOf("sign in to Codex") >= 0
    // `highdive setup codex`: Codex's own sign-in, which the user finishes in the browser.
    property bool signingIn: false
    property string signInProblem: ""
    function signIn() {
        if (signingIn) { codexLogin.cancelDownload("codex"); return }
        signingIn = true
        signInProblem = ""
        codexLogin.download("codex", JSON.stringify(["codex"]))
    }
    Preferences {
        id: codexLogin
        onDownloadFinished: function(id, why) {
            root.signingIn = false
            root.signInProblem = why
            root.controller.checkModels()
        }
    }
    readonly property string modelsErrorTitle: {
        const why = (controller.modelsProblem || "").toLowerCase()
        if (codexMissing) return qsTr("Codex is not on this computer")
        if (codexSignedOut) return qsTr("Codex is not signed in")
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
    readonly property bool free: cfg.engine !== "codex"
    readonly property bool loading: connected && controller.modelsLoading
    // "" is the provider's own choice.
    readonly property var entries: (controller.needsModel ? [] : [{ id: "", label: qsTr("Default"), detail: controller.provider.model || qsTr("the provider chooses") }])
        .concat((cfg.model !== "" && !controller.models.includes(cfg.model) ? [cfg.model] : []).concat(controller.models)
            .map(id => ({ id: id, label: id, audio: controller.hears(cfg.engine, id) })))

    function syncFields() {
        const engine = controller.config.engine
        if (lastEngine !== engine) {
            keyRow.clear()
            modelList.clear()
            lastEngine = engine
        }
        codexField.text = controller.config.codex_path
        baseField.text = controller.config.base_url
        capField.text = (Math.max(0, controller.config.daily_spend_cap_cents) / 100).toFixed(2)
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

    function commitCap() {
        const raw = capField.text.trim()
        if (!/^\d+(\.\d{1,2})?$/.test(raw)) {
            controller.showProblem(qsTr("The daily spend cap must be dollars and cents, such as 25 or 12.50."))
            return
        }
        const cents = Math.round(Number(raw) * 100)
        if (!isFinite(cents) || cents < 0 || cents > 9007199254740991) {
            controller.showProblem(qsTr("The daily spend cap is too large."))
            return
        }
        if (cents === controller.config.daily_spend_cap_cents) {
            capField.text = (cents / 100).toFixed(2)
            return
        }
        controller.apply({ daily_spend_cap_cents: String(cents) })
    }

    Connections {
        target: root.controller
        function onReloaded() { root.syncFields() }
        function onKeySettled() {
            if (root.controller.keyProblem === "") keyRow.clear()
        }
        function onVisibleChanged() {
            if (root.controller.visible) return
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
                title: modelData.name
                subtitle: modelData.about
                badged: true
                mark: modelData.mark
                selected: root.cfg.engine === modelData.id
                onPicked: {
                    root.controller.chooseEngine(modelData.id)
                    root.controller.go("ai")
                }
            }
        }
    }

    SettingsSection {
        visible: root.controller.view === "ai"
        width: parent.width

        NavRow {
            id: providerRow
            title: root.providerTitle
            hint: root.loading || root.controller.keyStateKind === "checking" ? qsTr("Connecting…")
                : root.connected && root.controller.modelState === "ready" ? qsTr("Connected") : qsTr("Not connected")
            value: qsTr("Change")
            onOpened: root.controller.go("providers")
        }

        SettingRow {
            visible: root.custom
            stacked: true
            title: qsTr("Server address")

            Field {
                id: baseField
                width: parent.width
                label: qsTr("Server address")
                placeholder: root.cfg.engine === "compatible-anthropic" ? "https://api.example.com" : "http://localhost:11434/v1"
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
            placeholder: root.custom ? qsTr("Only if the server needs one") : qsTr("Paste your key")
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
        visible: root.controller.view === "ai" && root.connected && root.controller.modelState === "error"
        width: parent.width
        tone: "danger"
        title: root.modelsErrorTitle
        text: root.codexMissing ? qsTr("Install it and sign in once with ChatGPT.")
            : root.codexSignedOut ? root.signingIn ? qsTr("Finish signing in in your browser.")
                : root.signInProblem !== "" ? root.signInProblem : qsTr("Sign in once with ChatGPT, in your browser.")
            : root.controller.modelsProblem

        SettingsButton {
            visible: root.codexMissing
            label: qsTr("Get Codex")
            kind: "primary"
            onClicked: Qt.openUrlExternally(root.controller.provider.key_page)
        }

        SettingsButton {
            visible: root.codexSignedOut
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

    Text {
        visible: root.controller.view === "ai" && !root.loading && root.controller.chosen && !root.controller.setupComplete
            && root.controller.modelState !== "error"
        x: 16
        width: parent.width - 32
        text: root.controller.nextStep
        color: "#ffbe6b"
        font.pixelSize: 13
        wrapMode: Text.Wrap
        textFormat: Text.PlainText
    }

    Text {
        visible: root.controller.view === "model" && root.controller.modelsNote !== ""
        x: 16
        width: parent.width - 32
        text: root.controller.modelsNote
        color: "#8f96a4"
        font.pixelSize: 12
        wrapMode: Text.Wrap
        textFormat: Text.PlainText
    }

    SettingsSection {
        visible: root.controller.view === "model"
        width: parent.width

        PickList {
            id: modelList
            room: root.controller.room
            label: qsTr("Available models")
            searchLabel: root.free ? qsTr("Search, or type a model ID") : qsTr("Search")
            // Codex takes only what it listed.
            free: root.free
            searching: root.controller.models.length > 6 || root.controller.modelState !== "ready"
            options: root.entries
            value: root.cfg.model
            onPicked: id => { if (root.controller.apply({ model: id })) root.controller.back() }
        }
    }

    SettingsSection {
        visible: root.controller.view === "ai" && root.usable
        width: parent.width

        NavRow {
            id: modelRow
            title: qsTr("Model")
            value: root.cfg.model === "" ? root.controller.needsModel ? qsTr("Choose one") : qsTr("Default")
                : root.cfg.model + (root.controller.hears(root.cfg.engine, root.cfg.model) ? qsTr(" · Audio") : "")
            wanting: root.controller.needsModel && root.cfg.model === ""
            onOpened: root.controller.go("model")
        }

        SettingRow {
            visible: root.controller.tiers.length > 0
            title: qsTr("Thinking")
            hint: root.cfg.speed === "smarter" ? qsTr("Takes longer over each step.") : qsTr("Answers as soon as it can.")

            Choice {
                label: qsTr("Thinking")
                value: root.cfg.speed
                options: root.controller.tiers.map(id => ({ id: id, label: ({ faster: qsTr("Faster"), smarter: qsTr("Smarter") })[id] || id }))
                onPicked: id => root.controller.apply({ speed: id })
            }
        }

        SwitchRow {
            visible: root.controller.capped
            title: qsTr("Limit daily spending")
            hint: checked ? "" : qsTr("Off: Highdive never stops you. Your provider bills what you use.")
            checked: root.cfg.daily_spend_cap_cents >= 0
            onToggled: root.controller.apply({ daily_spend_cap_cents: checked ? "-1" : "500" })
        }

        SettingRow {
            visible: root.controller.capped && root.cfg.daily_spend_cap_cents >= 0
            title: qsTr("Daily limit")
            hint: root.cfg.daily_spend_cap_cents === 0 ? qsTr("$0 blocks every request.")
                : root.controller.provider.counted ? qsTr("Highdive stops for the day at this amount.")
                : qsTr("Counts only requests whose cost %1 reports.").arg(root.providerTitle)
            hintColor: root.cfg.daily_spend_cap_cents === 0 ? "#ffbe6b" : "#8f96a4"

            Field {
                id: capField
                implicitWidth: 104
                prefix: "$"
                label: qsTr("Daily limit in US dollars")
                placeholder: "5.00"
                invalid: root.cfg.daily_spend_cap_cents === 0
                onAccepted: root.commitCap()
            }
        }
    }

    Text {
        visible: root.controller.view === "ai" && root.controller.chosen
        x: 16
        width: parent.width - 32
        text: qsTr("Your requests, screenshots and what Highdive reads for you go to %1. None of it is kept on this computer’s disk.")
            .arg(root.cfg.engine === "codex" ? "OpenAI" : root.providerTitle)
        color: "#7d8593"
        font.pixelSize: 12
        lineHeight: 1.2
        wrapMode: Text.Wrap
        textFormat: Text.PlainText
    }
}
