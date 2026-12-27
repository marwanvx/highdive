import QtQuick
import Highdive

// How Highdive hears and speaks ("voice"), with a page each for the local model ("speech") and the language
// ("languages").
Column {
    id: root
    property var controller
    readonly property bool flux: cfg.voice_model === "deepgram-flux"
    // The recording goes to the model that does the task, so that model has to hear.
    readonly property bool astra: cfg.voice_model === "astra"
    readonly property bool aiHears: controller.hears(cfg.engine, cfg.model)
    // The plan's list is still on its way, so nothing is known against the choice.
    readonly property bool aiUnknown: cfg.engine === "codex" && ["", "checking"].includes(controller.planAudioState)
    property string activeKeyRequest: ""
    property string keyOp: ""
    property string keyStateKind: "idle"
    readonly property bool saved: keyStateKind === "saved"
    property string keyProblem: ""

    function chooseAudioModel() { controller.go(controller.chosen ? "model" : "providers") }

    function selectModel(model) {
        if (model !== cfg.voice_model) controller.apply({ voice_model: model })
    }

    // What the system has for each language: `highdive setup voice languages --json`.
    property var languageInfo: ({ languages: [], language: "en", auto: true, unserved: null })
    property int languageRequest: 0
    property string languageProblem: ""

    // The settings the report is about. Others change nothing in it, and it takes a process to make.
    readonly property string languagesOf: [cfg.voice_language, cfg.voice_model, cfg.whisper_model].join("\n")
    property string languagesListedOf: ""

    function refreshLanguages() {
        if (!controller.visible) return
        languagesListedOf = languagesOf
        languageRequest += 1
        voiceInfo.listVoiceLanguages(String(languageRequest))
    }

    function languageName(code) {
        const row = languageInfo.languages.find(l => l.code === code)
        return row ? row.name : code
    }

    readonly property string languageTitle: cfg.voice_language !== "" ? languageName(cfg.voice_language)
        // Until the list is read there is only a code, which is no language's name.
        : languageRow ? qsTr("%1 (automatic)").arg(languageRow.name) : qsTr("Automatic")

    function languageOptions() {
        const options = [{ id: "", label: qsTr("Automatic"), detail: qsTr("your system language") }]
        for (const row of languageInfo.languages)
            options.push({ id: row.code, label: row.native, detail: row.native === row.name ? "" : row.name })
        if (languageInfo.languages.length === 0 && cfg.voice_language !== "")
            options.push({ id: cfg.voice_language, label: cfg.voice_language })
        return options
    }

    readonly property var languageRow: languageInfo.languages.find(l => l.code === languageInfo.language)
    readonly property var whisper: languageInfo.whisper || ({ model: "", sizes: [], program: {}, error: null })
    readonly property var sizeNames: ({ "tiny": qsTr("Small and fast"), "base": qsTr("Fast"), "small": qsTr("Balanced"),
                                        "medium": qsTr("Bigger, more accurate"), "large-v3-turbo": qsTr("Biggest, most accurate") })
    // Moonshine Medium (English only) leads its publisher's accuracy figures.
    function sizeName(size) { return moonshine && size === "medium" ? qsTr("Most accurate") : sizeNames[size] || "" }
    readonly property var moonshineSizes: languageRow ? languageRow.sizes.map(s => s.size) : ["tiny", "medium"]
    // The sizes run from the smallest to the most accurate, and a first choice gets the latter.
    readonly property string bestMoonshine: {
        return moonshineSizes[moonshineSizes.length - 1] || ""
    }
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

    // The sizes of the chosen engine: {size, installed, bytes}, the last two only when known.
    readonly property var sizes: moonshine ? languageRow ? languageRow.sizes : moonshineSizes.map(size => ({ size: size }))
        : ["tiny", "base", "small", "medium", "large-v3-turbo"].map(size => whisper.sizes.find(s => s.size === size) || { size: size })
    readonly property string size: moonshine ? usedSize ? usedSize.size : cfg.voice_model : ownFile ? "own" : cfg.whisper_model
    // The chosen size, when it is known to be missing.
    readonly property var wanted: [moonshine ? usedSize : ownFile ? undefined : whisperSize].find(s => s && !s.installed)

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
        if (cfg.voice_language === "" && info.unserved)
            notes.push(qsTr("There is no local speech model for your system language (%1), so English is used.").arg(languageName(info.unserved)))
        if (!row) return notes
        if (moonshine && row.sizes.length === 0)
            notes.push(qsTr("Moonshine does not know %1. Use Whisper.").arg(row.name))
        // Windows has voices of its own: the page about replies says when one is missing.
        if (!row.voice.published && Qt.platform.os !== "windows")
            notes.push(qsTr("There is no voice for %1 yet, so replies stay on screen.").arg(row.name))
        if (!row.ocr.installed && !row.ocr.pinned)
            notes.push(qsTr("To read %1 text on screen, install its Tesseract data with your system packages.").arg(row.name))
        if (!row.reflexes)
            notes.push(qsTr("While it works, say stop, cancel, yes and no in English."))
        return notes
    }

    function keyRequest(action) {
        if (activeKeyRequest !== "") return
        controller.requestKey(root, "deepgram", action, action === "save" ? keyRow.text : "")
        if (action === "save") keyRow.clear()
    }

    // The home page says it too when the key is missing.
    readonly property bool keyMatters: controller.visible && flux
    onKeyMattersChanged: if (keyMatters) keyRequest("check")
    onVisibleChanged: if (!visible) keyRow.clear()

    visible: ["voice", "languages", "speech"].includes(controller.view)
    width: parent ? parent.width : 640
    spacing: 22

    readonly property var cfg: controller.config
    function syncFields() {
        whisperPath.text = cfg.whisper_model.startsWith("/") ? cfg.whisper_model : ""
    }

    Connections {
        target: root.controller
        function onReloaded() {
            root.syncFields()
            if (root.languagesListedOf !== root.languagesOf) root.refreshLanguages()
        }
        // Something may be installed while the window is closed.
        function onVisibleChanged() { root.languagesListedOf = "" }
    }

    Component.onCompleted: syncFields()

    Preferences {
        id: voiceInfo
        onVoiceLanguagesListed: function(request, report, why) {
            if (request !== String(root.languageRequest)) return
            root.languageProblem = report === "" ? why || qsTr("No answer") : ""
            if (report !== "") root.languageInfo = JSON.parse(report)
            else root.languagesListedOf = ""
        }
        onDownloadProgress: function(id, done, total) {
            root.setJob(id, { running: true, done: done, total: total })
        }
        onDownloadFinished: function(id, why) {
            root.setJob(id, { running: false, problem: why })
            root.refreshLanguages()
        }
    }

    // Why the chosen voice cannot hear yet; empty when it can, or when nothing is known against it.
    readonly property string missing: {
        if (flux) return keyStateKind === "missing" ? qsTr("Needs a key") : keyStateKind === "unavailable" ? qsTr("Key could not be read") : ""
        if (astra) return aiHears || aiUnknown ? "" : qsTr("Needs an Audio model")
        if (!local) return ""
        if (!moonshine && whisper.program.error) return qsTr("Needs the Whisper program")
        return wanted ? qsTr("Needs a download") : !moonshine && ownFile && whisper.error ? qsTr("Needs a model file") : ""
    }
    // What is on, for the home page.
    readonly property string does: {
        const speaks = cfg.spoken_replies && canSpeak
        if (cfg.voice_model !== "") return speaks ? qsTr("It listens, and reads its replies aloud") : qsTr("It listens")
        return speaks ? qsTr("It reads its replies aloud") : qsTr("Off")
    }

    // What spoken replies still need, apart from a download.
    readonly property string speaker: languageInfo.speaker_missing || ""
    readonly property bool voiceless: !!languageRow && !languageRow.voice.installed
    readonly property bool canSpeak: !voiceless && speaker === ""
    readonly property string speakingNeeds: {
        if (Qt.platform.os === "windows")
            return voiceless ? qsTr("Windows has no %1 voice yet.").arg(languageRow.name) : ""
        if (languageRow && !languageRow.voice.published) return qsTr("There is no voice for %1 yet.").arg(languageRow.name)
        if (speaker !== "") return qsTr("Install the package %2 first: it has the “%1” program.")
            .arg(speaker).arg(speaker === "piper" ? "piper-tts" : "alsa-utils")
        return ""
    }

    readonly property bool local: moonshine || cfg.voice_model === "whisper"
    // What the chosen model still needs, on both pages it matters on.
    component Fetch: DownloadRow {
        visible: !!root.wanted
        name: qsTr("Not on this computer yet")
        bytes: root.wanted ? root.wanted.bytes : 0
        size: root.controller.sizeText(bytes)
        command: !root.wanted ? [] : root.moonshine ? ["voice", "download", root.wanted.size, root.languageInfo.language] : ["whisper", "download", root.wanted.size]
        jobs: root.jobs
        onStart: command => root.startDownload(command)
        onCancel: command => root.cancelDownload(command)
    }

    component Note: Text {
        x: 16
        width: parent ? parent.width - 32 : 300
        color: "#8f96a4"
        font.pixelSize: 12
        lineHeight: 1.2
        wrapMode: Text.Wrap
        textFormat: Text.PlainText
    }

    SettingsSection {
        visible: root.controller.view === "languages"
        width: parent.width

        PickList {
            room: root.controller.room
            label: qsTr("Languages")
            searchLabel: qsTr("Search")
            options: root.languageOptions()
            value: root.cfg.voice_language
            onPicked: id => { root.controller.apply({ voice_language: id }); root.controller.back() }
        }
    }

    SettingsSection {
        visible: root.controller.view === "voice"
        width: parent.width
        title: qsTr("You speak")

        OptionRow {
            title: qsTr("Off")
            subtitle: qsTr("You type. The microphone stays off.")
            selected: root.cfg.voice_model === ""
            onPicked: root.selectModel("")
        }
        OptionRow {
            title: qsTr("On this computer")
            subtitle: qsTr("Free. Needs a download; your voice stays on this computer.")
            selected: root.local
            onPicked: if (!root.local) root.selectModel(root.bestMoonshine || "whisper")
        }
        OptionRow {
            title: "Deepgram"
            subtitle: qsTr("Needs your Deepgram key; your voice goes to Deepgram.")
            selected: root.flux
            onPicked: root.selectModel("deepgram-flux")
        }
        OptionRow {
            title: qsTr("GPT-6.3 Astra hears you directly")
            audio: true
            subtitle: root.aiHears ? qsTr("Your recording is the request: your AI model hears it, with no text step.")
                : qsTr("Choose a model marked Audio under Model first.")
            selected: root.astra
            onPicked: root.aiHears ? root.selectModel("astra") : root.chooseAudioModel()
        }

        KeyRow {
            id: keyRow
            visible: root.flux
            saved: root.saved
            wanted: root.keyStateKind !== "checking" && !root.saved
            busy: root.activeKeyRequest !== ""
            problem: root.keyProblem
            onSave: root.keyRequest("save")
            onRemove: root.keyRequest("remove")
        }

        NavRow {
            visible: root.local
            title: qsTr("How well it hears you")
            value: qsTr("%1 (%2)").arg(root.size === "own" ? qsTr("My own file") : root.sizeName(root.size))
                .arg(root.moonshine ? "Moonshine" : "Whisper")
            onOpened: root.controller.go("speech")
        }
        Fetch { visible: root.local && !!root.wanted }

        HoldToTalk {
            visible: root.cfg.voice_model !== ""
            controller: root.controller
        }
    }

    SettingsSection {
        visible: root.controller.view === "voice"
        width: parent.width
        title: qsTr("Highdive speaks")

        SwitchRow {
            visible: !fetchVoice.visible
            title: qsTr("Read replies aloud")
            hint: root.speakingNeeds !== "" ? root.speakingNeeds : qsTr("They are on the screen either way.")
            enabled: root.canSpeak
            checked: root.cfg.spoken_replies && root.canSpeak
            onToggled: root.controller.apply({ spoken_replies: root.cfg.spoken_replies ? "false" : "true" })
        }

        // Only the voice is missing: fetching it is how they are turned on.
        DownloadRow {
            id: fetchVoice
            visible: root.voiceless && root.speakingNeeds === ""
            name: qsTr("Read replies aloud")
            why: qsTr("Needs a voice")
            bytes: root.languageRow ? root.languageRow.voice.bytes : 0
            size: root.controller.sizeText(bytes)
            command: ["voice", "download", "tts", root.languageInfo.language]
            jobs: root.jobs
            onStart: command => {
                if (!root.cfg.spoken_replies) root.controller.apply({ spoken_replies: "true" })
                root.startDownload(command)
            }
            onCancel: command => root.cancelDownload(command)
        }

        // Windows has voices of its own, added in its settings.
        SettingRow {
            visible: Qt.platform.os === "windows"
            title: qsTr("Windows voices")
            hint: qsTr("Add one under Settings > Time & language > Speech.")

            SettingsButton {
                label: qsTr("Open")
                Accessible.name: qsTr("Open Windows speech settings")
                onClicked: Qt.openUrlExternally("ms-settings:speech")
            }
        }
    }

    SettingsSection {
        visible: root.controller.view === "speech"
        width: parent.width

        SettingRow {
            visible: root.moonshineSizes.length > 0
            title: root.moonshine ? "Moonshine" : "Whisper"
            hint: root.moonshine ? qsTr("Quick to answer.") : qsTr("Slower. Any language.")

            Choice {
                label: qsTr("Speech engine")
                value: root.moonshine ? "moonshine" : "whisper"
                options: [{ id: "moonshine", label: "Moonshine" }, { id: "whisper", label: "Whisper" }]
                onPicked: id => root.selectModel(id === "whisper" ? id : root.bestMoonshine)
            }
        }

        Repeater {
            model: root.sizes
            delegate: OptionRow {
                required property var modelData
                title: root.moonshine && modelData.size === "medium" ? qsTr("Most accurate, recommended")
                    : root.sizeName(modelData.size)
                detail: modelData.installed ? qsTr("Installed") : modelData.bytes > 0 ? root.controller.sizeText(modelData.bytes) : ""
                selected: modelData.size === root.size
                onPicked: root.moonshine ? root.selectModel(modelData.size) : root.pickWhisper(modelData.size)
            }
        }

        OptionRow {
            visible: !root.moonshine
            title: qsTr("My own file")
            selected: root.size === "own"
            onPicked: root.pickWhisper("own")
        }

        SettingRow {
            readonly property bool checked: root.cfg.whisper_model.startsWith("/") && root.whisper.model === root.cfg.whisper_model
            visible: !root.moonshine && root.ownFile
            stacked: true
            title: qsTr("Path of the model file")
            hint: !checked ? "" : root.whisper.error || qsTr("This file can be used.")
            hintColor: root.whisper.error ? "#ff8f8a" : "#7fe0b0"

            Field {
                id: whisperPath
                width: parent.width
                label: qsTr("Path of your Whisper model file")
                placeholder: "/home/you/models/ggml-model.bin"
                onAccepted: root.commitWhisperPath()
            }
        }

        Fetch {}

        DownloadRow {
            visible: !root.moonshine && root.ownFile && root.whisper.program.bytes > 0
            name: qsTr("Whisper program")
            why: qsTr("Runs your file")
            bytes: root.whisper.program.bytes || 0
            size: root.controller.sizeText(bytes)
            command: ["whisper", "download", "program"]
            jobs: root.jobs
            onStart: command => root.startDownload(command)
            onCancel: command => root.cancelDownload(command)
        }

        SettingRow {
            visible: !root.moonshine && !!root.whisper.program.error && !(root.whisper.program.bytes > 0)
            title: qsTr("Whisper program")
            hint: root.whisper.program.error || ""
            hintColor: "#ffbe6b"
        }
    }

    SettingsSection {
        visible: root.controller.view === "voice"
        width: parent.width
        title: qsTr("Both")

        NavRow {
            title: qsTr("Spoken language")
            hint: qsTr("What you speak, and what it reads aloud.")
            value: root.languageTitle
            onOpened: root.controller.go("languages")
        }

        DownloadRow {
            visible: !!root.languageRow && root.languageRow.ocr.pinned && !root.languageRow.ocr.installed
            name: qsTr("Reading %1 on screen").arg(root.languageRow ? root.languageRow.name : "")
            why: qsTr("For apps that only show pictures of text")
            bytes: root.languageRow ? root.languageRow.ocr.bytes : 0
            size: root.controller.sizeText(bytes)
            command: ["ocr", "download", root.languageInfo.language]
            jobs: root.jobs
            onStart: command => root.startDownload(command)
            onCancel: command => root.cancelDownload(command)
        }
    }

    Notice {
        visible: root.languageProblem !== ""
        tone: "warning"
        title: qsTr("Could not load the languages")
        text: root.languageProblem
    }

    Column {
        visible: root.controller.view === "voice"
        width: parent.width
        spacing: 6
        Repeater {
            model: root.languageNotes()
            delegate: Note { required property string modelData; text: modelData }
        }
        Note { visible: root.astra; text: qsTr("Stop is Escape twice or the Stop button: spoken stop, yes and no do not work here.") }
        Note { visible: root.astra; text: qsTr("When you speak to it, the recording goes to your AI provider.") }
        Note { visible: root.flux; text: qsTr("When you speak to it, your voice goes to Deepgram.") }
        Note { visible: root.local; text: qsTr("Your voice does not leave this computer.") }
    }
}
