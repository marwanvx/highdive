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
            controller.apply({ voice_model: model, voice_activation: "push-to-talk" })
        else
            controller.apply({ voice_model: model })
    }

    // What the system has for each language: `highdive setup voice languages --json`.
    property var languageInfo: ({ languages: [], language: "en", auto: true, unserved: null })
    property int languageRequest: 0
    property string languageProblem: ""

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

    readonly property var languageRow: languageInfo.languages.find(l => l.code === languageInfo.language)
    readonly property var whisper: languageInfo.whisper || ({ model: "", sizes: [], program: {}, error: null })
    readonly property var sizeNames: ({ "tiny": qsTr("Tiny"), "base": qsTr("Base"), "small": qsTr("Small"),
                                        "medium": qsTr("Medium"), "large-v3-turbo": qsTr("Large v3 Turbo") })
    readonly property var moonshineSizes: languageRow ? languageRow.sizes.map(s => s.size) : ["tiny", "medium"]
    readonly property bool moonshine: ["tiny", "small", "medium"].includes(cfg.voice_model)
    // The size that runs: the chosen one, else the nearest smaller published one.
    readonly property var usedSize: {
        if (!languageRow || !moonshine) return undefined
        const rank = ["tiny", "small", "medium"]
        const smaller = languageRow.sizes.filter(s => rank.indexOf(s.size) <= rank.indexOf(cfg.voice_model))
        return smaller.length > 0 ? smaller[smaller.length - 1] : languageRow.sizes[0]
    }
    property bool ownWanted: false
    readonly property bool ownFile: ownWanted || cfg.whisper_model.startsWith("/")
    readonly property var whisperSize: whisper.sizes.find(s => s.size === cfg.whisper_model)

    function modelOptions() {
        const options = [{ id: "", label: qsTr("Off") }]
        for (const size of moonshineSizes)
            options.push({ id: size, label: qsTr("Moonshine %1").arg(sizeNames[size]) })
        options.push({ id: "whisper", label: qsTr("Whisper") })
        options.push({ id: "deepgram-flux", label: qsTr("Deepgram Flux · Cloud") })
        return options
    }

    function whisperOptions() {
        const options = ["tiny", "base", "small", "medium", "large-v3-turbo"]
            .map(size => ({ id: size, label: sizeNames[size] }))
        options.push({ id: "own", label: qsTr("Use my own file") })
        return options
    }

    function pickWhisper(id) {
        ownWanted = id === "own"
        if (!ownWanted && id !== cfg.whisper_model) controller.apply({ whisper_model: id })
    }

    function commitWhisperPath() {
        const path = whisperPath.text.trim()
        if (path === "") return
        if (!path.startsWith("/")) {
            controller.showProblem(qsTr("Enter the full path to the model file, starting with /."))
            return
        }
        if (path === cfg.whisper_model) refreshLanguages()
        else controller.apply({ whisper_model: path })
    }

    // Downloads by their command: running, done, total and why one failed.
    property var jobs: ({})

    function setJob(command, state) {
        const next = Object.assign({}, jobs)
        next[command] = state
        jobs = next
    }

    function startDownload(command) {
        const id = JSON.stringify(command)
        setJob(id, { running: true, done: 0, total: 0 })
        voiceInfo.download(id, id)
    }

    function cancelDownload(command) {
        voiceInfo.cancelDownload(JSON.stringify(command))
    }

    function languageNotes() {
        const info = languageInfo
        const row = languageRow
        const notes = []
        if (cfg.voice_language === "") {
            notes.push(info.unserved
                       ? qsTr("Automatic: your system language (%1) has no local speech model, so English is used.").arg(languageName(info.unserved))
                       : qsTr("Automatic: %1, from your system language.").arg(languageName(info.language)))
        }
        if (!row) return notes
        if (cfg.voice_model === "deepgram-flux" && !row.flux)
            notes.push(qsTr("Deepgram Flux hears English only. Choose a local model for this language."))
        else if (row.sizes.length === 0)
            notes.push(qsTr("Moonshine has no model for %1. Use Whisper.").arg(row.name))
        else if (usedSize && usedSize.size !== cfg.voice_model)
            notes.push(qsTr("Moonshine %1 is not published for %2, so %3 is used.")
                       .arg(sizeNames[cfg.voice_model]).arg(row.name).arg(sizeNames[usedSize.size]))
        if (!row.voice.published)
            notes.push(qsTr("No local voice exists for %1, so replies stay on screen.").arg(row.name))
        if (!row.ocr.installed && !row.ocr.pinned)
            notes.push(qsTr("To read %1 text on screen, install its Tesseract data with your system packages.").arg(row.name))
        if (!row.reflexes)
            notes.push(qsTr("Spoken stop, cancel, yes and no work in English only for this language."))
        return notes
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
    function syncFields() {
        talkField.text = controller.config.talk_hotkey
        whisperPath.text = cfg.whisper_model.startsWith("/") ? cfg.whisper_model : ""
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
            if (request !== String(root.languageRequest)) return
            root.languageProblem = report === "" ? why || qsTr("No answer") : ""
            if (report !== "") root.languageInfo = JSON.parse(report)
        }
        onDownloadProgress: function(id, done, total) {
            root.setJob(id, { running: true, done: done, total: total })
        }
        onDownloadFinished: function(id, why) {
            root.setJob(id, { running: false, problem: why })
            root.refreshLanguages()
        }
    }

    SettingsSection {
        width: parent.width
        title: qsTr("Recognition")

        SettingRow {
            width: parent.width
            title: qsTr("Language")
            hint: qsTr("For speech, reading text on screen, spoken controls and the reply voice.")

            Choice {
                width: parent.width
                value: root.cfg.voice_language
                options: root.languageOptions()
                onPicked: function(id) {
                    if (id !== root.cfg.voice_language) root.controller.apply({ voice_language: id })
                }
            }

            Notice {
                visible: root.languageProblem !== ""
                tone: "warning"
                title: qsTr("Could not load the languages")
                text: root.languageProblem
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

            DownloadRow {
                visible: !!root.languageRow && (root.languageRow.ocr.installed || root.languageRow.ocr.pinned)
                name: qsTr("Screen text data")
                installed: !!root.languageRow && root.languageRow.ocr.installed
                bytes: root.languageRow ? root.languageRow.ocr.bytes : 0
                command: ["ocr", "download", root.languageInfo.language]
                jobs: root.jobs
                onStart: command => root.startDownload(command)
                onCancel: command => root.cancelDownload(command)
            }
        }

        SettingRow {
            width: parent.width
            title: qsTr("Speech recognition model")
            hint: qsTr("Moonshine and Whisper run on this computer. With Deepgram, your push-to-talk speech goes to Deepgram, which bills you for it.")

            Choice {
                width: parent.width
                value: root.cfg.voice_model
                options: root.modelOptions()
                onPicked: function(id) { root.selectModel(id) }
            }

            DownloadRow {
                visible: !!root.usedSize
                name: root.usedSize ? qsTr("Moonshine %1").arg(root.sizeNames[root.usedSize.size]) : ""
                installed: !!root.usedSize && root.usedSize.installed
                bytes: root.usedSize ? root.usedSize.bytes : 0
                command: ["voice", "download", root.usedSize ? root.usedSize.size : "", root.languageInfo.language]
                jobs: root.jobs
                onStart: command => root.startDownload(command)
                onCancel: command => root.cancelDownload(command)
            }
        }

        SettingRow {
            width: parent.width
            visible: root.cfg.voice_model === "whisper"
            title: qsTr("Whisper model")
            hint: qsTr("Larger models hear better and take longer.")

            Choice {
                width: parent.width
                value: root.ownFile ? "own" : root.cfg.whisper_model
                options: root.whisperOptions()
                onPicked: function(id) { root.pickWhisper(id) }
            }

            DownloadRow {
                visible: !root.ownFile && !!root.whisperSize
                name: qsTr("Whisper %1").arg(root.sizeNames[root.cfg.whisper_model] || "")
                installed: !!root.whisperSize && root.whisperSize.installed
                bytes: root.whisperSize ? root.whisperSize.bytes : 0
                command: ["whisper", "download", root.cfg.whisper_model]
                jobs: root.jobs
                onStart: command => root.startDownload(command)
                onCancel: command => root.cancelDownload(command)
            }

            Field {
                id: whisperPath
                visible: root.ownFile
                width: parent.width
                label: qsTr("Path of your Whisper model file")
                placeholder: qsTr("/home/you/models/ggml-model.bin")
                onAccepted: root.commitWhisperPath()
            }

            Text {
                visible: root.ownFile && root.cfg.whisper_model.startsWith("/") && root.whisper.model === root.cfg.whisper_model
                width: parent.width
                text: root.whisper.error || qsTr("This file can be used.")
                color: root.whisper.error ? "#ff9a9a" : "#8ef0d2"
                font.pixelSize: 13
                wrapMode: Text.Wrap
                textFormat: Text.PlainText
            }

            DownloadRow {
                visible: root.ownFile && root.whisper.program.bytes > 0
                name: qsTr("whisper.cpp program")
                bytes: root.whisper.program.bytes || 0
                command: ["whisper", "download", "program"]
                jobs: root.jobs
                onStart: command => root.startDownload(command)
                onCancel: command => root.cancelDownload(command)
            }

            Text {
                visible: !!root.whisper.program.error && !(root.whisper.program.bytes > 0)
                width: parent.width
                text: root.whisper.program.error || ""
                color: "#ffc17a"
                font.pixelSize: 13
                wrapMode: Text.Wrap
                textFormat: Text.PlainText
            }
        }
        SettingRow {
            width: parent.width
            visible: root.flux
            title: qsTr("Deepgram API key")
            hint: root.keyProblem || (root.activeKeyRequest !== "" ? qsTr("Accessing the system keyring…")
                  : root.saved ? qsTr("Saved in your system keyring.")
                  : qsTr("Save a key before starting the microphone."))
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

        SettingRow {
            width: parent.width
            title: qsTr("Activation")
            hint: root.pushToTalk
                  ? qsTr("Hold the shortcut while you speak.")
                  : qsTr("Listens while the microphone button is on.")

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
            hint: qsTr("Used for push-to-talk.")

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
            hint: qsTr("Read replies aloud with a local voice.")
            checked: root.cfg.spoken_replies
            onToggled: root.controller.apply({ spoken_replies: root.cfg.spoken_replies ? "false" : "true" })
        }

        DownloadRow {
            visible: !!root.languageRow && root.languageRow.voice.published
            name: qsTr("Reply voice")
            installed: !!root.languageRow && root.languageRow.voice.installed
            bytes: root.languageRow ? root.languageRow.voice.bytes : 0
            command: ["voice", "download", "tts", root.languageInfo.language]
            jobs: root.jobs
            onStart: command => root.startDownload(command)
            onCancel: command => root.cancelDownload(command)
        }
    }

}
