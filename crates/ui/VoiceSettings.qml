import QtQuick
import Highdive

// Voice: activation, speech providers, spoken replies and the push-to-talk key.
Column {
    id: root
    property var controller
    readonly property bool flux: cfg.voice_model === "deepgram-flux"
    property string activeKeyRequest: ""
    property string keyOp: ""
    property string keyStateKind: "idle"
    readonly property bool saved: keyStateKind === "saved"
    property string keyProblem: ""

    function selectModel(model) {
        if (model === cfg.voice_model) return
        if (model === "deepgram-flux")
            controller.apply({ voice_model: model, deepgram_consent: "false", voice_activation: "push-to-talk" })
        else
            controller.apply({ voice_model: model, deepgram_consent: "false" })
    }

    // What the system has for each language: `highdive setup voice languages --json`.
    property var languageInfo: ({ languages: [], language: "en", auto: true, unserved: null })
    property int languageRequest: 0

    function refreshLanguages() {
        languageRequest += 1
        voiceInfo.listVoiceLanguages(String(languageRequest))
    }

    function languageName(code) {
        const row = languageInfo.languages.find(l => l.code === code)
        return row ? row.name : code
    }

    function languageOptions() {
        const options = [{ id: "", label: qsTr("Automatic") }]
        for (const row of languageInfo.languages)
            options.push({ id: row.code, label: row.native })
        if (languageInfo.languages.length === 0 && cfg.voice_language !== "")
            options.push({ id: cfg.voice_language, label: cfg.voice_language })
        return options
    }

    // One short sentence per thing the language drives; commands are the setup steps that fetch files.
    function describeLanguage(row, model) {
        const lines = []
        if (model === "deepgram-flux") {
            lines.push(row.flux ? qsTr("Speech: Deepgram Flux hears English.") : qsTr("Speech: Deepgram Flux hears English only. Choose a local model for this language."))
        } else if (row.sizes.length === 0) {
            lines.push(qsTr("Speech: Moonshine publishes no model for %1. Whisper, with a multilingual model you supply, can recognize it.").arg(row.name))
        } else {
            const have = row.sizes.filter(s => s.installed).map(s => s.size)
            const missing = row.sizes.filter(s => !s.installed).map(s => s.size)
            lines.push(have.length > 0
                       ? qsTr("Speech: Moonshine %1 installed.").arg(have.join(", "))
                       : qsTr("Speech: Moonshine models are not downloaded yet."))
            if (missing.length > 0)
                lines.push(qsTr("Download with: highdive setup voice download %1 %2").arg(missing[0]).arg(row.code))
        }
        if (row.voice.installed) lines.push(qsTr("Spoken replies: a voice is installed."))
        else if (row.voice.published) lines.push(qsTr("Spoken replies: download a voice with highdive setup voice download tts %1").arg(row.code))
        else lines.push(qsTr("Spoken replies: no local voice exists for %1, so replies stay on screen.").arg(row.name))
        if (row.ocr.installed) lines.push(qsTr("Reading text on screen: installed."))
        else if (row.ocr.pinned) lines.push(qsTr("Reading text on screen: download data with highdive setup ocr download %1").arg(row.code))
        else lines.push(qsTr("Reading text on screen: no Tesseract data is pinned for %1; install it with your system packages.").arg(row.name))
        lines.push(row.reflexes
                   ? qsTr("Spoken stop, cancel, yes and no work in %1 and in English.").arg(row.name)
                   : qsTr("Spoken stop, cancel, yes and no work in English only for this language."))
        return lines
    }

    function languageNotes() {
        const info = languageInfo
        const row = info.languages.find(l => l.code === info.language)
        const notes = []
        if (cfg.voice_language === "") {
            notes.push(info.unserved
                       ? qsTr("Automatic: your system language (%1) has no local speech model, so English is used.").arg(languageName(info.unserved))
                       : qsTr("Automatic: %1, from your system language.").arg(languageName(info.language)))
        }
        return row ? notes.concat(describeLanguage(row, cfg.voice_model)) : notes
    }

    function keyRequest(action) {
        if (activeKeyRequest !== "") return
        controller.requestKey(root, "deepgram", action, action === "save" ? apiKey.text : "")
        if (action === "save") apiKey.text = ""
    }

    readonly property bool editingKey: visible && controller.visible && flux
    onEditingKeyChanged: {
        if (editingKey) keyRequest("check")
        else apiKey.text = ""
    }

    width: parent ? parent.width : 640
    spacing: 26

    readonly property var cfg: controller.config
    readonly property bool pushToTalk: cfg.voice_activation === "push-to-talk"
    readonly property string voiceModelNote: {
        switch (cfg.voice_model) {
        case "tiny": return qsTr("Smallest and fastest local model. A good fit for quieter rooms.")
        case "small": return qsTr("Small model, between Tiny and Medium.")
        case "medium": return qsTr("Larger local model: hears harder speech, but takes longer.")
        case "whisper": return qsTr("Optional local whisper.cpp CLI. Requires its own model and CLI setup.")
        default: return ""
        }
    }

    function syncFields() {
        talkField.text = controller.config.talk_hotkey
    }

    function commitTalk() {
        const hotkey = talkField.text.trim()
        if (hotkey === "") {
            talkField.text = controller.config.talk_hotkey
            controller.showProblem(qsTr("A push-to-talk shortcut cannot be empty. Enter a shortcut such as Super+Alt+Space."))
            return
        }
        if (hotkey === controller.config.talk_hotkey) {
            talkField.text = hotkey
            return
        }
        controller.apply({ talk_hotkey: hotkey })
    }

    Connections {
        target: root.controller
        function onReloaded() {
            root.syncFields()
            root.refreshLanguages()
        }
    }

    Component.onCompleted: {
        syncFields()
        refreshLanguages()
    }

    Preferences {
        id: voiceInfo
        onVoiceLanguagesListed: function(request, report, why) {
            if (request !== String(root.languageRequest) || report === "") return
            root.languageInfo = JSON.parse(report)
        }
    }

    SettingsSection {
        width: parent.width
        title: qsTr("Recognition")
        hint: qsTr("Choose the language you speak and how to recognize it. You can always type without a speech model.")

        SettingRow {
            width: parent.width
            title: qsTr("Language")
            hint: qsTr("Drives speech recognition, reading text on screen, spoken controls and the reply voice. Restart the microphone after changing it.")

            Choice {
                width: parent.width
                value: root.cfg.voice_language
                options: root.languageOptions()
                onPicked: function(id) {
                    if (id !== root.cfg.voice_language) root.controller.apply({ voice_language: id })
                }
            }

            Repeater {
                model: root.languageNotes()
                delegate: Text {
                    required property string modelData
                    width: parent.width
                    text: modelData
                    color: "#8fbfe8"
                    font.pixelSize: 13
                    lineHeight: 1.15
                    wrapMode: Text.WordWrap
                    textFormat: Text.PlainText
                }
            }
        }

        SettingRow {
            width: parent.width
            title: qsTr("Speech recognition model")
            hint: qsTr("Moonshine and Whisper run locally. Deepgram Flux requires push-to-talk, an API key and permission to send audio.")

            Choice {
                width: parent.width
                value: root.cfg.voice_model
                options: [
                    { id: "", label: qsTr("Off") },
                    { id: "tiny", label: qsTr("Moonshine Tiny") },
                    { id: "small", label: qsTr("Moonshine Small") },
                    { id: "medium", label: qsTr("Moonshine Medium") },
                    { id: "whisper", label: qsTr("Whisper") },
                    { id: "deepgram-flux", label: qsTr("Deepgram Flux 1.5 · Cloud") }
                ]
                onPicked: function(id) { root.selectModel(id) }
            }

            Text {
                width: parent.width
                visible: text !== ""
                text: root.voiceModelNote
                color: "#8fbfe8"
                font.pixelSize: 13
                lineHeight: 1.15
                wrapMode: Text.WordWrap
                textFormat: Text.PlainText
            }
        }
        SwitchRow {
            width: parent.width
            visible: root.flux
            title: qsTr("Allow speech sharing with Deepgram")
            hint: qsTr("During push-to-talk, Deepgram receives speech including spoken controls and nearby voices. Charges are separate from the agent spending cap. Turn off the microphone to end an active stream.")
            checked: root.cfg.deepgram_consent
            onToggled: root.controller.apply({ deepgram_consent: checked ? "false" : "true" })
        }
        SettingRow {
            width: parent.width
            visible: root.flux
            title: qsTr("Deepgram API key")
            hint: root.keyProblem || (root.activeKeyRequest !== "" ? qsTr("Accessing the system keyring…")
                  : root.saved ? qsTr("Key saved in the system keyring. Choose Off to disable cloud speech.")
                  : qsTr("Save a key in the system keyring before starting the microphone."))
            Field {
                id: apiKey
                width: Math.min(parent.width, 460)
                label: qsTr("Deepgram API key")
                placeholder: root.saved ? qsTr("Paste a replacement key") : qsTr("Paste your key")
                secret: true
                onAccepted: if (text.trim() !== "") root.keyRequest("save")
            }
            Flow {
                width: parent.width
                spacing: 8
                SettingsButton {
                    label: qsTr("Save key")
                    kind: "primary"
                    enabled: root.activeKeyRequest === "" && apiKey.text.trim() !== ""
                    onClicked: root.keyRequest("save")
                }
                SettingsButton {
                    visible: root.saved
                    enabled: root.activeKeyRequest === ""
                    label: qsTr("Remove key")
                    kind: "danger"
                    onClicked: root.keyRequest("remove")
                }
            }
        }
    }

    SettingsSection {
        width: parent.width
        title: qsTr("Microphone")
        hint: qsTr("Restart the microphone after changing voice settings. Spoken replies run locally.")

        SettingRow {
            width: parent.width
            title: qsTr("Activation")
            hint: root.pushToTalk
                  ? qsTr("Hold the shortcut below while you speak. Release it to send the utterance.")
                  : qsTr("Click the microphone button once to start and again to stop. Keep speaking naturally while it is on.")

            Flow {
                width: parent.width
                spacing: 10

                ChoiceCard {
                    width: parent.width >= 480 ? Math.floor((parent.width - 10) / 2) : parent.width
                    visible: !root.flux
                    title: qsTr("Hands-free")
                    subtitle: qsTr("Turns on at the microphone button and keeps listening until you turn it off.")
                    selected: root.cfg.voice_activation === "hands-free"
                    onPicked: if (root.cfg.voice_activation !== "hands-free") root.controller.apply({ voice_activation: "hands-free" })
                }

                ChoiceCard {
                    width: parent.width >= 480 ? Math.floor((parent.width - 10) / 2) : parent.width
                    title: qsTr("Push to talk")
                    subtitle: qsTr("Listens only while you hold your shortcut, then sends when you release it.")
                    selected: root.pushToTalk
                    onPicked: if (!root.pushToTalk) root.controller.apply({ voice_activation: "push-to-talk" })
                }
            }
        }

        SettingRow {
            width: parent.width
            title: qsTr("Push-to-talk shortcut")
            hint: qsTr("A key combination such as Super+Alt+Space. It is stored for push-to-talk and does nothing while Hands-free is selected.")

            Field {
                id: talkField
                width: Math.min(parent.width, 420)
                label: qsTr("Push-to-talk shortcut")
                placeholder: qsTr("Super+Alt+Space")
                onAccepted: root.commitTalk()
            }
        }

        SwitchRow {
            width: parent.width
            title: qsTr("Spoken replies")
            hint: qsTr("Read replies aloud with a local voice. Turn this off to keep replies on screen only.")
            checked: root.cfg.spoken_replies
            onToggled: root.controller.apply({ spoken_replies: root.cfg.spoken_replies ? "false" : "true" })
        }
    }

}
