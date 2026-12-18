import QtQuick
import Highdive

// Settings has a separate window. Every choice is saved through the core, which keeps
// the comments in config.toml; API keys go to the system keyring and never into the file.
Window {
    id: page
    title: "Highdive settings"
    width: 720
    height: Math.min(Screen.height - 80, 800)
    color: "#161c26"
    visible: false

    // The settings as the core reads them, the engine's speed tiers and the subtitle colours.
    // Placeholders until the first read, which is the config.toml defaults.
    property var config: ({
        engine: "codex", speed: "faster", codex_consent: false, provider_consent: false, model: "", base_url: "", pointer_speed: "instant",
        voice_activation: "hands-free", language: "auto", voice_model: "medium", teach_me: false, approvals: "dangerous", spoken_replies: true,
        daily_spend_cap_usd: 0, subtitle_color: "#f5f8ff", subtitle_background: "#161c26", subtitle_size: 17
    })
    property var tiers: []
    property var palette: []
    // Why the last change was refused, or the keyring's complaint.
    property string problem
    // Whether the keyring holds a key for the engine that is chosen.
    property bool keySaved: false
    // What the chosen engine offers, as it lists them, and what it was asked for.
    property var models: []
    property string modelsProblem
    property string listedFor

    readonly property bool sharing: usesKey ? config.provider_consent : config.codex_consent
    readonly property string nextStep: {
        if (config.engine === "compatible" && !config.base_url)
            return qsTr("Enter the endpoint address under Connection.")
        if (usesKey && config.engine !== "compatible" && !keySaved)
            return qsTr("Save your API key or set the provider’s environment key.")
        if (!sharing)
            return qsTr("Choose an engine, then enable Sharing if you agree to send your request and focused window.")
        if (config.engine === "compatible" && !config.model)
            return qsTr("Choose a model with vision and tool support.")
        if (usesKey && config.daily_spend_cap_usd === 0)
            return qsTr("Set a daily spend cap above $0 to allow requests, including local endpoints.")
        return usesKey ? qsTr("Close Settings and try “What’s in the focused window?”")
                       : qsTr("Sign in to Codex if needed. Close Settings and try “What’s in the focused window?”")
    }
    readonly property bool usesKey: config.engine !== "codex"
    readonly property var swatches: palette.map(function(p) { return { id: p[1], label: p[0], swatch: p[1] } })

    function reload() {
        const snapshot = JSON.parse(prefs.snapshot())
        if (snapshot.error !== undefined) {
            problem = snapshot.error
            return
        }
        config = snapshot.config
        tiers = snapshot.tiers
        palette = snapshot.palette
        capField.text = (config.daily_spend_cap_usd / 100).toFixed(2)
        modelField.text = config.model
        baseField.text = config.base_url
        fillModels()
        if (usesKey) prefs.checkKey(config.engine)
        if (visible) listModels()
    }

    // Asked again only when the answer can differ: another engine, endpoint or key.
    function listModels() {
        const asked = sharing + " " + config.engine + " " + config.base_url + " " + keySaved
        if (asked === listedFor) return
        listedFor = asked
        models = []
        modelsProblem = ""
        fillModels()
        if (sharing) prefs.listModels()
    }

    function apply(changes) {
        problem = prefs.change(JSON.stringify(changes))
        reload()
    }

    // Who serves the model: the plan, a vendor, or the host of the endpoint address.
    function providerName(engine) {
        if (engine === "compatible") {
            const host = config.base_url.replace(/^https?:\/\//, "").split("/")[0]
            return host !== "" ? host : qsTr("Your endpoint")
        }
        return { codex: qsTr("ChatGPT plan (Codex)"), openai: "OpenAI", anthropic: "Anthropic", gemini: "Google Gemini" }[engine]
    }

    // The models the provider itself offers, under the provider's name; typing filters, the saved
    // model alone shows them all.
    function fillModels() {
        const typed = modelField.text === config.model ? "" : modelField.text.toLowerCase()
        const provider = providerName(config.engine)
        modelRows.clear()
        let chosen = -1
        models.filter(function(id) { return typed === "" || id.toLowerCase().indexOf(typed) >= 0 })
            .sort(function(a, b) { return a.localeCompare(b) })
            .forEach(function(id) {
                if (id === config.model) chosen = modelRows.count
                modelRows.append({ modelId: id, group: provider, name: id })
            })
        if (chosen >= 0) Qt.callLater(function() { modelList.positionViewAtIndex(chosen, ListView.Center) })
    }

    function labelled(names) {
        return names.map(function(n) { return { id: n[0], label: n[1] } })
    }

    function openSettings() {
        reload()
        visible = true
        listModels()
        raise()
        requestActivate()
    }

    Component.onCompleted: {
        if (Qt.application.arguments.includes("--setup")) openSettings()
        else reload()
    }

    // A user close hides just this page. A daemon disconnect must let Qt exit.
    property bool shuttingDown: false
    onClosing: function(close) {
        close.accepted = shuttingDown
        visible = false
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
        onKeyState: function(provider, saved, why) {
            if (provider !== page.config.engine) return
            page.keySaved = saved
            keyField.text = ""
            if (why !== "") page.problem = why
            if (page.visible) page.listModels()
        }
        onModelsListed: function(ids, why) {
            if (!page.sharing) return
            page.models = ids.split("\n").filter(function(id) { return id !== "" })
            page.modelsProblem = why
            page.fillModels()
        }
    }

    ListModel {
        id: modelRows
    }

    Flickable {
        anchors.fill: parent
        contentWidth: width
        contentHeight: body.implicitHeight + 48
        clip: true
        boundsBehavior: Flickable.StopAtBounds

        Column {
            id: body
            x: 28
            y: 24
            width: parent.width - 56
            spacing: 28

            Text {
                width: body.width
                text: qsTr("Settings")
                color: "#ffffff"
                font.pixelSize: 26
                font.bold: true
                textFormat: Text.PlainText
            }

            // What answers right now, so nobody has to read the whole page to know.
            Rectangle {
                width: body.width
                height: summary.implicitHeight + 28
                radius: 14
                color: "#22324a"
                border.color: "#3b5878"
                Column {
                    id: summary
                    x: 20
                    y: 14
                    width: parent.width - 40
                    spacing: 4
                    Text {
                        width: parent.width
                        text: qsTr("Now using %1 · %2").arg(page.providerName(page.config.engine))
                              .arg(page.config.model !== "" ? page.config.model : qsTr("its default model"))
                        color: "#ffffff"
                        font.pixelSize: 16
                        font.bold: true
                        elide: Text.ElideRight
                        textFormat: Text.PlainText
                    }
                    Text {
                        readonly property bool shared: page.sharing
                        width: parent.width
                        text: (shared ? qsTr("Sharing on · ") : qsTr("Sharing off · ")) + page.nextStep
                        color: shared ? "#9fd7b8" : "#ffb38a"
                        font.pixelSize: 13
                        wrapMode: Text.WordWrap
                        textFormat: Text.PlainText
                    }
                }
            }

            Text {
                visible: page.problem !== ""
                width: body.width
                text: page.problem
                color: "#ff8a8a"
                font.pixelSize: 15
                wrapMode: Text.WordWrap
                textFormat: Text.PlainText
                Accessible.role: Accessible.AlertMessage
                Accessible.name: page.problem
            }

            Group {
                width: body.width
                title: qsTr("AI")

                SettingRow {
                    width: parent.width
                    title: qsTr("Provider")
                    hint: qsTr("Who thinks for the agent: your ChatGPT plan through Codex, or a provider you pay with your own key.")
                    Choice {
                        width: parent.width
                        value: page.config.engine
                        options: page.labelled([
                            ["codex", qsTr("ChatGPT plan (Codex)")],
                            ["openai", "OpenAI"],
                            ["anthropic", "Anthropic"],
                            ["gemini", "Google Gemini"],
                            ["compatible", qsTr("Other endpoint")]
                        ])
                        // A model id belongs to one provider.
                        onPicked: function(id) { if (id !== page.config.engine) page.apply({ engine: id, model: "", provider_consent: "false", codex_consent: "false" }) }
                    }
                }

                SettingRow {
                    visible: page.usesKey
                    width: parent.width
                    title: qsTr("Connection")
                    hint: page.config.engine === "compatible"
                          ? qsTr("Any OpenAI-compatible address: OpenRouter, OpenCode Go, NVIDIA, a model on this computer. The key is optional for a local one.")
                          : qsTr("Your API key from %1.").arg(page.providerName(page.config.engine))
                    Field {
                        id: baseField
                        visible: page.config.engine === "compatible"
                        width: 380
                        label: qsTr("Endpoint address")
                        placeholder: qsTr("https://openrouter.ai/api/v1")
                        onAccepted: if (text.trim() !== page.config.base_url) page.apply({ base_url: text.trim(), provider_consent: "false", model: "" })
                    }
                    Row {
                        spacing: 8
                        Field {
                            id: keyField
                            width: 300
                            secret: true
                            label: qsTr("API key")
                            placeholder: page.keySaved ? qsTr("Saved. Paste a new one to replace it") : qsTr("Paste your key")
                        }
                        BarButton {
                            label: qsTr("Save key")
                            tone: "#63e6be"
                            onClicked: prefs.saveKey(page.config.engine, keyField.text)
                        }
                        BarButton {
                            visible: page.keySaved
                            label: qsTr("Remove")
                            onClicked: prefs.forgetKey(page.config.engine)
                        }
                    }
                    Text {
                        width: parent.width
                        text: (page.keySaved ? qsTr("A key is saved in your system keyring.") : qsTr("No key saved."))
                              + " " + qsTr("It is never written to config.toml.")
                        color: page.keySaved ? "#63e6be" : "#9aa7bb"
                        font.pixelSize: 13
                        wrapMode: Text.WordWrap
                        textFormat: Text.PlainText
                    }
                }

                SettingRow {
                    width: parent.width
                    title: qsTr("Sharing")
                    hint: qsTr("Nothing leaves this computer until this is on; the bar shows when it is sending.")
                    Choice {
                        value: String(page.usesKey ? page.config.provider_consent : page.config.codex_consent)
                        options: page.labelled([["false", qsTr("Nothing is shared")], ["true", qsTr("Share with %1").arg(page.providerName(page.config.engine))]])
                        onPicked: function(id) {
                            const change = {}
                            change[page.usesKey ? "provider_consent" : "codex_consent"] = id
                            page.apply(change)
                        }
                    }
                }

                SettingRow {
                    width: parent.width
                    title: qsTr("Model")
                    hint: page.models.length > 0
                          ? qsTr("%1 models from %2. Choose one that supports images and tools.").arg(page.models.length).arg(page.providerName(page.config.engine))
                          : qsTr("Models load after sharing is enabled for %1.").arg(page.providerName(page.config.engine))
                    Field {
                        id: modelField
                        width: parent.width
                        label: qsTr("Model")
                        placeholder: qsTr("Search, or type a model id (empty: the default)")
                        onTextChanged: page.fillModels()
                        onAccepted: if (text.trim() !== page.config.model) page.apply({ model: text.trim() })
                    }
                    ListView {
                        id: modelList
                        width: parent.width
                        height: Math.min(contentHeight, 300)
                        visible: count > 0
                        clip: true
                        boundsBehavior: Flickable.StopAtBounds
                        model: modelRows
                        section.property: "group"
                        section.delegate: Text {
                            required property string section
                            width: ListView.view.width
                            topPadding: 10
                            bottomPadding: 4
                            leftPadding: 4
                            text: section
                            color: "#7ebfff"
                            font.pixelSize: 13
                            font.bold: true
                            textFormat: Text.PlainText
                            Accessible.role: Accessible.Heading
                            Accessible.name: section
                        }
                        delegate: Rectangle {
                            id: row
                            required property string modelId
                            required property string name
                            readonly property bool current: modelId === page.config.model
                            width: ListView.view.width
                            height: 32
                            radius: 8
                            color: current ? "#2d4a6e" : pick.containsMouse ? "#252d3b" : "transparent"
                            border.color: activeFocus ? "#ffffff" : "transparent"
                            activeFocusOnTab: true
                            Accessible.role: Accessible.RadioButton
                            Accessible.name: modelId
                            Accessible.checkable: true
                            Accessible.checked: current
                            Accessible.onPressAction: page.apply({ model: modelId })
                            Keys.onReturnPressed: page.apply({ model: modelId })
                            Keys.onSpacePressed: page.apply({ model: modelId })
                            Text {
                                x: 16
                                width: parent.width - 32
                                anchors.verticalCenter: parent.verticalCenter
                                text: row.name
                                color: row.current ? "#ffffff" : "#c5cfdf"
                                font.pixelSize: 14
                                elide: Text.ElideRight
                                textFormat: Text.PlainText
                            }
                            MouseArea {
                                id: pick
                                anchors.fill: parent
                                hoverEnabled: true
                                onClicked: page.apply({ model: row.modelId })
                            }
                        }
                    }
                    Text {
                        visible: page.modelsProblem !== ""
                        width: parent.width
                        text: qsTr("Could not list the models: ") + page.modelsProblem
                        color: "#ff8a8a"
                        font.pixelSize: 13
                        wrapMode: Text.WordWrap
                        textFormat: Text.PlainText
                    }
                }

                SettingRow {
                    visible: page.tiers.length > 0
                    width: parent.width
                    title: qsTr("Speed")
                    hint: qsTr("Faster answers quicker; smarter thinks longer on every step.")
                    Choice {
                        value: page.config.speed
                        options: page.labelled([["faster", qsTr("Faster")], ["smarter", qsTr("Smarter")]])
                            .filter(function(o) { return page.tiers.indexOf(o.id) >= 0 })
                        onPicked: function(id) { page.apply({ speed: id }) }
                    }
                }
            }

            Group {
                width: body.width
                title: qsTr("Voice")

                SettingRow {
                    width: parent.width
                    title: qsTr("Talking")
                    hint: qsTr("Click the mic to start or stop. Push to talk also requires holding your shortcut. Changes apply next time you start the mic.")
                    Choice {
                        value: page.config.voice_activation
                        options: page.labelled([["push-to-talk", qsTr("Push to talk")], ["hands-free", qsTr("Hands-free")]])
                        onPicked: function(id) { page.apply({ voice_activation: id }) }
                    }
                    Choice {
                        value: page.config.language
                        options: page.labelled([["auto", qsTr("Auto (English / Arabic)")], ["en", qsTr("English")], ["ar", qsTr("Arabic")]])
                        onPicked: function(id) { page.apply({ language: id }) }
                    }
                }

                SettingRow {
                    width: parent.width
                    title: qsTr("Speech recognition")
                    hint: qsTr("Smaller is quicker, larger hears better. Speech stays on this computer.")
                    Choice {
                        value: page.config.voice_model
                        options: page.labelled([
                            ["tiny", qsTr("Tiny")],
                            ["small", qsTr("Small")],
                            ["medium", qsTr("Medium")],
                            ["whisper", qsTr("Whisper")]
                        ])
                        onPicked: function(id) { page.apply({ voice_model: id }) }
                    }
                }

                SettingRow {
                    width: parent.width
                    title: qsTr("Spoken replies")
                    hint: qsTr("The agent answers out loud with voices that run on this computer.")
                    Choice {
                        value: String(page.config.spoken_replies)
                        options: page.labelled([["false", qsTr("Off")], ["true", qsTr("On")]])
                        onPicked: function(id) { page.apply({ spoken_replies: id }) }
                    }
                }
            }

            Group {
                width: body.width
                title: qsTr("Control")

                SettingRow {
                    width: parent.width
                    title: qsTr("Approvals")
                    hint: qsTr("Full access skips approval prompts for risky actions.")
                    Choice {
                        value: page.config.approvals
                        options: page.labelled([
                            ["dangerous", qsTr("Ask before risky actions")],
                            ["never", qsTr("Full access")]
                        ])
                        onPicked: function(id) { page.apply({ approvals: id }) }
                    }
                }

                SettingRow {
                    width: parent.width
                    title: qsTr("Teach me")
                    hint: qsTr("The agent shows you what to do with drawings and never acts.")
                    Choice {
                        value: String(page.config.teach_me)
                        options: page.labelled([["false", qsTr("Off")], ["true", qsTr("On")]])
                        onPicked: function(id) { page.apply({ teach_me: id }) }
                    }
                }

                SettingRow {
                    width: parent.width
                    title: qsTr("Pointer speed")
                    hint: qsTr("How the pointer travels to a target, so you can watch it go.")
                    Choice {
                        value: page.config.pointer_speed
                        options: page.labelled([
                            ["instant", qsTr("Instant")],
                            ["fast", qsTr("Fast")],
                            ["normal", qsTr("Normal")],
                            ["slow", qsTr("Slow to watch")]
                        ])
                        onPicked: function(id) { page.apply({ pointer_speed: id }) }
                    }
                }

                SettingRow {
                    width: parent.width
                    title: qsTr("Daily spend cap")
                    hint: qsTr("US dollars a day for requests that cost money. 0 allows none; a plan or subscription costs nothing per request.")
                    Field {
                        id: capField
                        width: 140
                        label: qsTr("Daily spend cap in US dollars")
                        onAccepted: {
                            const cents = Math.round(parseFloat(text) * 100)
                            if (isNaN(cents) || cents < 0) {
                                page.problem = qsTr("The cap must be a number of dollars, 0 or more.")
                                return
                            }
                            // Leaving the field without a change writes nothing.
                            if (cents !== page.config.daily_spend_cap_usd) page.apply({ daily_spend_cap_usd: String(cents) })
                        }
                    }
                }
            }

            Group {
                width: body.width
                title: qsTr("Appearance")

                SettingRow {
                    width: parent.width
                    title: qsTr("Subtitles")
                    hint: qsTr("Text colour, background and size of the bar. Pairs that are hard to read are refused.")
                    Rectangle {
                        width: sample.implicitWidth + 40
                        height: sample.implicitHeight + 20
                        radius: height / 2
                        color: page.config.subtitle_background
                        border.color: "#465263"
                        Text {
                            id: sample
                            anchors.centerIn: parent
                            text: qsTr("Opening your settings")
                            color: page.config.subtitle_color
                            font.pixelSize: page.config.subtitle_size
                            textFormat: Text.PlainText
                        }
                    }
                    Text {
                        text: qsTr("Text")
                        color: "#9aa7bb"
                        font.pixelSize: 13
                        textFormat: Text.PlainText
                    }
                    Choice {
                        width: parent.width
                        value: page.config.subtitle_color
                        options: page.swatches
                        onPicked: function(id) { page.apply({ subtitle_color: id }) }
                    }
                    Text {
                        text: qsTr("Background")
                        color: "#9aa7bb"
                        font.pixelSize: 13
                        textFormat: Text.PlainText
                    }
                    Choice {
                        width: parent.width
                        value: page.config.subtitle_background
                        options: page.swatches
                        onPicked: function(id) { page.apply({ subtitle_background: id }) }
                    }
                    Row {
                        spacing: 8
                        BarButton {
                            label: qsTr("Smaller")
                            tone: "#7ebfff"
                            onClicked: page.apply({ subtitle_size: String(page.config.subtitle_size - 2) })
                        }
                        BarButton {
                            label: qsTr("Bigger")
                            tone: "#7ebfff"
                            onClicked: page.apply({ subtitle_size: String(page.config.subtitle_size + 2) })
                        }
                        Text {
                            anchors.verticalCenter: parent.verticalCenter
                            text: qsTr("%1 px").arg(page.config.subtitle_size)
                            color: "#c5cfdf"
                            font.pixelSize: 15
                            textFormat: Text.PlainText
                        }
                    }
                }
            }
        }
    }
}
