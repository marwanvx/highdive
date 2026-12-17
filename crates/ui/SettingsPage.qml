import QtQuick
import Highdive

// The settings page: a window of its own (the bar is hidden when idle, and a window under a hidden
// window never shows). Every choice is saved the moment it is made, through the core, which keeps
// the comments in config.toml; API keys go to the system keyring and never into the file.
Window {
    id: page
    title: "Highdive settings"
    width: 640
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
        if (usesKey) prefs.checkKey(config.engine)
        if (visible) listModels()
    }

    // Asked again only when the answer can differ: another engine, endpoint or key.
    function listModels() {
        const asked = config.engine + " " + config.base_url + " " + keySaved
        if (asked === listedFor) return
        listedFor = asked
        models = []
        modelsProblem = ""
        prefs.listModels()
    }

    function apply(changes) {
        problem = prefs.change(JSON.stringify(changes))
        reload()
    }

    function labelled(names) {
        return names.map(function(n) { return { id: n[0], label: n[1] } })
    }

    function show() {
        reload()
        visible = true
        listModels()
        raise()
        requestActivate()
    }

    Component.onCompleted: reload()

    // Closing hides the page; the app must not end with it.
    onClosing: function(close) {
        close.accepted = false
        visible = false
    }

    Shortcut {
        sequence: "Escape"
        onActivated: page.visible = false
    }

    Status {
        Component.onCompleted: subscribe(false)
        onOpened: function(which) {
            if (which === "settings") page.show()
        }
        onDisconnected: Qt.quit()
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
            page.models = ids.split("\n").filter(function(id) { return id !== "" })
            page.modelsProblem = why
        }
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
            spacing: 22

            Text {
                width: body.width
                text: qsTr("Settings")
                color: "#ffffff"
                font.pixelSize: 26
                font.bold: true
                textFormat: Text.PlainText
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

            SettingRow {
                width: body.width
                title: qsTr("Engine")
                hint: qsTr("Who thinks for the agent: your signed-in Codex (your ChatGPT plan), or a provider with your own key.")
                Choice {
                    width: body.width
                    value: page.config.engine
                    options: page.labelled([
                        ["codex", qsTr("ChatGPT plan (Codex)")],
                        ["openai", qsTr("OpenAI key")],
                        ["anthropic", qsTr("Claude key")],
                        ["gemini", qsTr("Gemini key")],
                        ["compatible", qsTr("Other (OpenAI-compatible)")]
                    ])
                    // A model id belongs to one engine.
                    onPicked: function(id) { page.apply({ engine: id, model: "" }) }
                }
                Row {
                    visible: page.usesKey
                    spacing: 8
                    Field {
                        id: keyField
                        width: 300
                        secret: true
                        label: qsTr("API key")
                        placeholder: qsTr("Paste your key")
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
                    visible: page.usesKey
                    width: body.width
                    text: (page.keySaved ? qsTr("A key is saved in your system keyring.") : qsTr("No key saved."))
                          + " " + qsTr("It is never written to config.toml.")
                    color: page.keySaved ? "#63e6be" : "#9aa7bb"
                    font.pixelSize: 13
                    wrapMode: Text.WordWrap
                    textFormat: Text.PlainText
                }
                Field {
                    id: modelField
                    width: 300
                    label: qsTr("Model")
                    placeholder: page.models.length > 0 ? qsTr("Type to filter, or pick below (empty: default)") : qsTr("Model id (empty: the default)")
                    onAccepted: if (text !== page.config.model) page.apply({ model: text })
                }
                ListView {
                    id: modelList
                    // Typing narrows the list; the saved model alone shows everything.
                    readonly property string filter: modelField.text === page.config.model ? "" : modelField.text.toLowerCase()
                    width: 300
                    height: Math.min(contentHeight, 220)
                    visible: count > 0
                    clip: true
                    model: page.models.filter(function(id) { return id.toLowerCase().indexOf(modelList.filter) >= 0 })
                    delegate: Rectangle {
                        id: row
                        required property string modelData
                        readonly property bool current: modelData === page.config.model
                        width: ListView.view.width
                        height: 32
                        radius: 8
                        color: current ? "#2d4a6e" : pick.containsMouse ? "#252d3b" : "transparent"
                        border.color: activeFocus ? "#ffffff" : "transparent"
                        activeFocusOnTab: true
                        Accessible.role: Accessible.RadioButton
                        Accessible.name: modelData
                        Accessible.checkable: true
                        Accessible.checked: current
                        Accessible.onPressAction: page.apply({ model: modelData })
                        Keys.onReturnPressed: page.apply({ model: modelData })
                        Keys.onSpacePressed: page.apply({ model: modelData })
                        Text {
                            x: 12
                            width: parent.width - 24
                            anchors.verticalCenter: parent.verticalCenter
                            text: row.modelData
                            color: row.current ? "#ffffff" : "#c5cfdf"
                            font.pixelSize: 14
                            elide: Text.ElideRight
                            textFormat: Text.PlainText
                        }
                        MouseArea {
                            id: pick
                            anchors.fill: parent
                            hoverEnabled: true
                            onClicked: page.apply({ model: row.modelData })
                        }
                    }
                }
                Text {
                    visible: page.modelsProblem !== ""
                    width: body.width
                    text: qsTr("Could not list the models: ") + page.modelsProblem
                    color: "#ff8a8a"
                    font.pixelSize: 13
                    wrapMode: Text.WordWrap
                    textFormat: Text.PlainText
                }
                Field {
                    id: baseField
                    visible: page.config.engine === "compatible"
                    width: 300
                    label: qsTr("Endpoint address")
                    placeholder: qsTr("https://openrouter.ai/api/v1")
                    onAccepted: if (text !== page.config.base_url) page.apply({ base_url: text })
                }
            }

            SettingRow {
                visible: page.tiers.length > 0
                width: body.width
                title: qsTr("Speed")
                hint: qsTr("Faster answers quicker; smarter thinks longer on every step.")
                Choice {
                    value: page.config.speed
                    options: page.labelled([["faster", qsTr("Faster")], ["smarter", qsTr("Smarter")]])
                        .filter(function(o) { return page.tiers.indexOf(o.id) >= 0 })
                    onPicked: function(id) { page.apply({ speed: id }) }
                }
            }

            SettingRow {
                width: body.width
                title: qsTr("Sharing")
                hint: page.usesKey
                      ? qsTr("Allow highdive to send the focused window and your request to the provider you chose, with your key. Nothing is sent until this is on.")
                      : qsTr("Allow highdive to send the focused window and your request to your Codex. Nothing is sent until this is on, and the bar says when it is sending.")
                Choice {
                    value: String(page.usesKey ? page.config.provider_consent : page.config.codex_consent)
                    options: page.labelled([["false", qsTr("Nothing is shared")], ["true", page.usesKey ? qsTr("Share with this provider") : qsTr("Share with my Codex")]])
                    onPicked: function(id) {
                        const change = {}
                        change[page.usesKey ? "provider_consent" : "codex_consent"] = id
                        page.apply(change)
                    }
                }
            }

            SettingRow {
                width: body.width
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
                width: body.width
                title: qsTr("Talking")
                hint: qsTr("Applies the next time voice starts.")
                Choice {
                    value: page.config.voice_activation
                    options: page.labelled([["push-to-talk", qsTr("Push to talk")], ["hands-free", qsTr("Hands-free")]])
                    onPicked: function(id) { page.apply({ voice_activation: id }) }
                }
                Choice {
                    value: page.config.language
                    options: page.labelled([["auto", qsTr("Any language")], ["en", qsTr("English")], ["ar", qsTr("Arabic")]])
                    onPicked: function(id) { page.apply({ language: id }) }
                }
            }

            SettingRow {
                width: body.width
                title: qsTr("Speech model")
                hint: qsTr("Smaller is quicker, larger hears better. Speech stays on this device.")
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
                width: body.width
                title: qsTr("Teach me")
                hint: qsTr("The agent shows you what to do with drawings and never acts.")
                Choice {
                    value: String(page.config.teach_me)
                    options: page.labelled([["false", qsTr("Off")], ["true", qsTr("On")]])
                    onPicked: function(id) { page.apply({ teach_me: id }) }
                }
            }

            SettingRow {
                width: body.width
                title: qsTr("Approvals")
                hint: qsTr("Full access lets the agent send messages, delete files and pay without asking.")
                Choice {
                    value: page.config.approvals
                    options: page.labelled([
                        ["dangerous", qsTr("Ask before risky actions")],
                        ["never", qsTr("Full access: never ask")]
                    ])
                    onPicked: function(id) { page.apply({ approvals: id }) }
                }
            }

            SettingRow {
                width: body.width
                title: qsTr("Daily spend cap")
                hint: qsTr("US dollars a day for requests that cost money. 0 allows none; a plan costs nothing per request.")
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

            SettingRow {
                width: body.width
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
                    width: body.width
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
                    width: body.width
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
            SettingRow {
                width: body.width
                title: qsTr("Spoken replies")
                hint: qsTr("Use local Piper voices installed with highdive setup voice download tts.")
                Choice {
                    value: String(page.config.spoken_replies)
                    options: page.labelled([["false", qsTr("Off")], ["true", qsTr("On")]])
                    onPicked: function(id) { page.apply({ spoken_replies: id }) }
                }
            }
        }
    }
}
