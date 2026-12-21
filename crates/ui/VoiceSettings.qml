import QtQuick

// Voice: activation, speech providers, spoken replies and the push-to-talk key.
Column {
    id: root
    property var controller
    required property QtObject preferences
    readonly property bool flux: cfg.voice_model === "deepgram-flux"
    property int sequence: 0
    property string pending: ""
    property bool saved: false
    property string keyProblem: ""

    function selectModel(model) {
        if (model === cfg.voice_model) return
        if (model === "deepgram-flux")
            controller.apply({ voice_model: model, deepgram_consent: "false", voice_activation: "push-to-talk" })
        else
            controller.apply({ voice_model: model, deepgram_consent: "false" })
    }

    function keyRequest(action) {
        if (pending !== "") return
        keyProblem = ""
        pending = "speech-" + (++sequence)
        if (action === "save") {
            preferences.saveKey("deepgram", apiKey.text, pending)
            apiKey.text = ""
        } else if (action === "remove") {
            preferences.forgetKey("deepgram", pending)
        } else {
            preferences.checkKey("deepgram", pending)
        }
    }

    Connections {
        target: root.preferences
        function onKeyState(request, provider, present, why) {
            if (provider !== "deepgram" || request !== root.pending) return
            root.pending = ""
            root.keyProblem = why
            root.saved = present
        }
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
        case "small": return qsTr("Small English model, between Tiny and Medium.")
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
        function onReloaded() { root.syncFields() }
    }

    Component.onCompleted: syncFields()

    SettingsSection {
        width: parent.width
        title: qsTr("Recognition")
        hint: qsTr("Choose how to recognize English speech. You can always type without a speech model.")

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
            hint: root.keyProblem || (root.pending !== "" ? qsTr("Accessing the system keyring…")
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
                    enabled: root.pending === "" && apiKey.text.trim() !== ""
                    onClicked: root.keyRequest("save")
                }
                SettingsButton {
                    visible: root.saved
                    enabled: root.pending === ""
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
