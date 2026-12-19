import QtQuick

// Voice: activation, language, the local recognition model, spoken replies and the push-to-talk key.
Column {
    id: root
    property var controller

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
        title: qsTr("Microphone")
        hint: qsTr("Speech recognition and spoken replies run on this computer. Audio is not sent to your model provider. Changes apply the next time you start the microphone.")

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

    SettingsSection {
        width: parent.width
        title: qsTr("Recognition")
        hint: qsTr("What the local recognizer listens for and which model it uses.")

        SettingRow {
            width: parent.width
            title: qsTr("Language")
            hint: qsTr("Auto accepts English and Arabic. Pick one to improve recognition when you only speak that language.")

            Choice {
                width: parent.width
                value: root.cfg.language
                options: [
                    { id: "auto", label: qsTr("Auto (English / Arabic)") },
                    { id: "en", label: qsTr("English") },
                    { id: "ar", label: qsTr("Arabic") }
                ]
                onPicked: function(id) { root.controller.apply({ language: id }) }
            }
        }

        SettingRow {
            width: parent.width
            title: qsTr("Speech recognition model")
            hint: qsTr("Tiny and Small respond faster; Medium can hear harder speech more reliably. Whisper is optional and needs local CLI setup.")

            Choice {
                width: parent.width
                value: root.cfg.voice_model
                options: [
                    { id: "tiny", label: qsTr("Tiny") },
                    { id: "small", label: qsTr("Small") },
                    { id: "medium", label: qsTr("Medium") },
                    { id: "whisper", label: qsTr("Whisper") }
                ]
                onPicked: function(id) { root.controller.apply({ voice_model: id }) }
            }

            Text {
                width: parent.width
                text: root.voiceModelNote
                color: "#8fbfe8"
                font.pixelSize: 13
                lineHeight: 1.15
                wrapMode: Text.WordWrap
                textFormat: Text.PlainText
            }
        }
    }
}
