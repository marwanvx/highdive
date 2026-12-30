import QtQuick
import Highdive

// How Highdive hears and speaks ("voice"), with a page each for the local model ("speech") and the language
// ("languages"). A local model is saved only after `highdive setup voice try` could run it.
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

    // Only OpenAI's models hear this way, by key or on the ChatGPT plan.
    readonly property bool canChooseAudio: ["openai", "codex"].includes(cfg.engine)
    function chooseAudioModel() { controller.go(canChooseAudio ? "model" : "providers") }

    function selectModel(model) {
        if (model !== cfg.voice_model) controller.apply({ voice_model: model })
    }

    // What the system has for each language: `highdive setup voice languages --json`.
    property var languageInfo: ({ languages: [], language: "en", auto: true, unserved: null })
    property int languageRequest: 0
    property string languageProblem: ""

    // The settings the report is about. Others change nothing in it, and it takes a process to make.
    readonly property string languagesOf: [cfg.voice_language, cfg.voice_model, cfg.whisper_model, cfg.gguf_model].join("\n")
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
    readonly property var suggested: (languageInfo.local || {}).suggested
    readonly property var gguf: (languageInfo.local || {}).gguf || ({})
    readonly property bool retired: ["tiny", "small", "medium"].includes(cfg.voice_model)
    readonly property bool local: cfg.voice_model === "whisper" || cfg.voice_model === "gguf"

    function isPath(text) { return /^(\/|[A-Za-z]:[\\\/]|\\\\)/.test(text) }
    function fileName(path) { return path.split(/[\\\/]/).pop() }

    property bool ownWanted: false
    readonly property bool ownFile: isPath(cfg.whisper_model)
    readonly property var whisperSize: whisper.sizes.find(s => s.size === cfg.whisper_model)

    // The model in the settings, in words.
    readonly property string modelName: cfg.voice_model === "gguf"
        ? suggested && suggested.id === "parakeet" && cfg.gguf_model === suggested.path ? "Parakeet"
            : gguf.name || gguf.file || qsTr("None")
        : ownFile ? fileName(cfg.whisper_model) : qsTr("Whisper %1").arg(cfg.whisper_model.replace(/-/g, " "))
    // Why the model in the settings cannot run, apart from a download.
    readonly property string broken: cfg.voice_model === "gguf" ? cfg.gguf_model === "" ? qsTr("No model is chosen.") : gguf.error || ""
        : cfg.voice_model === "whisper" && ownFile && whisper.model === cfg.whisper_model ? whisper.error || "" : ""
    // What it still needs to fetch, with the command that does.
    readonly property var wanted: {
        if (broken !== "") return undefined
        if (cfg.voice_model === "gguf" && gguf.engine_bytes > 0)
            return { bytes: gguf.engine_bytes, command: ["voice", "download", "engine"] }
        if (cfg.voice_model === "whisper" && !ownFile && whisperSize && !whisperSize.installed)
            return { bytes: whisperSize.bytes, command: ["whisper", "download", whisperSize.size] }
        return undefined
    }

    // The speech models already on this computer. The folders are looked at only while a page that
    // shows them is open.
    property var found: []
    property bool foundListed: false
    property int foundRequest: 0
    readonly property bool looking: controller.visible && (controller.view === "voice" || controller.view === "speech")
    onLookingChanged: if (looking) findModels()
    function findModels() {
        foundListed = false
        foundRequest += 1
        voiceInfo.listFound(String(foundRequest))
    }

    // A way to get a local model: the setting that names it, and what to fetch first, if anything.
    function foundChoice(model) {
        // Highdive's own downloads keep their short names.
        const own = model.app === "Highdive" && /ggml-(tiny|base|small|medium|large-v3-turbo)\.bin$/.exec(model.path)
        return { kind: model.gguf ? "gguf" : "whisper", model: own ? own[1] : model.path, name: model.name, app: model.app,
                 bytes: model.engine_bytes,
                 download: model.engine_bytes > 0 ? model.gguf ? ["voice", "download", "engine"] : ["whisper", "download", "program"] : null }
    }
    function whisperChoice(size) {
        const row = whisper.sizes.find(s => s.size === size) || { installed: false, bytes: 0 }
        return { kind: "whisper", model: size, name: qsTr("Whisper %1").arg(size.replace(/-/g, " ")), app: "",
                 bytes: row.installed ? 0 : row.bytes, download: row.installed ? null : ["whisper", "download", size] }
    }
    readonly property var suggestedChoice: !suggested ? undefined : suggested.id !== "parakeet" ? whisperChoice(suggested.id)
        : { kind: "gguf", model: suggested.path, name: suggested.name, app: "", bytes: suggested.bytes,
            download: suggested.installed ? null : ["voice", "download", "parakeet"] }
    readonly property var usable: found.find(m => m.knows)
    // What the page offers someone without a working local model.
    readonly property var offer: usable ? foundChoice(usable) : suggestedChoice
    // "On this computer" was picked while something else is on.
    property bool wantsLocal: false
    readonly property bool offering: !pending && !wanted && (cfg.voice_model === "" || retired || broken !== "" || wantsLocal)

    // The choice being fetched or tried. The settings change only when the try went well.
    property var pending: null
    property bool trying: false
    property string tryProblem: ""
    property bool slow: false
    readonly property var tryCommand: pending ? ["voice", "try", pending.kind, pending.model] : []

    function pick(choice, own) {
        cancelPick()
        ownWanted = own === true
        const current = choice.kind === cfg.voice_model && choice.model === (choice.kind === "gguf" ? cfg.gguf_model : cfg.whisper_model)
        if (current && !choice.download) return
        pending = choice
        if (choice.download) startDownload(choice.download)
        else tryPending()
    }
    function tryPending() {
        trying = true
        startDownload(tryCommand)
    }
    function cancelPick() {
        const running = pending ? trying ? tryCommand : pending.download : null
        // Forgotten first: a cancelled child reports as one that went well.
        pending = null
        trying = false
        slow = false
        tryProblem = ""
        if (running) cancelDownload(running)
    }
    function usePending() {
        const choice = pending
        cancelPick()
        wantsLocal = false
        const changes = { voice_model: choice.kind }
        changes[choice.kind === "gguf" ? "gguf_model" : "whisper_model"] = choice.model
        controller.apply(changes)
    }
    function picked(id, why) {
        if (!pending) return
        if (!trying) {
            if (why === "" && pending.download && id === JSON.stringify(pending.download)) tryPending()
            return
        }
        if (id !== JSON.stringify(tryCommand)) return
        trying = false
        if (why === "") usePending()
        else if (why.startsWith("This model is slow")) { slow = true; tryProblem = why }
        else tryProblem = why.charAt(0).toUpperCase() + why.slice(1)
    }
    // A smaller model than one that was slow.
    readonly property var smaller: !pending || !slow || pending.model === "tiny" ? undefined
        : whisperChoice(pending.model === "base" ? "tiny" : "base")

    function commitPath() {
        const path = ownPath.text.trim()
        if (path === "") return
        if (!isPath(path)) {
            controller.showProblem(qsTr("Enter the full path to the model file."))
            return
        }
        const gguf = path.toLowerCase().endsWith(".gguf")
        const program = !gguf && whisper.program.bytes > 0
        pick({ kind: gguf ? "gguf" : "whisper", model: path, name: fileName(path), app: "", bytes: 0,
               download: gguf && root.gguf.engine_bytes > 0 ? ["voice", "download", "engine"] : program ? ["whisper", "download", "program"] : null }, true)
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
            notes.push(qsTr("Highdive does not know your system language (%1), so English is used.").arg(info.unserved))
        if (!row) return notes
        // Windows has voices of its own: the page about replies says when one is missing.
        if (!row.voice.published && Qt.platform.os !== "windows")
            notes.push(qsTr("There is no voice for %1 yet, so replies stay on screen.").arg(row.name))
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
        ownPath.text = cfg.voice_model === "gguf" ? cfg.gguf_model : ownFile ? cfg.whisper_model : ""
    }

    Connections {
        target: root.controller
        function onReloaded() {
            root.syncFields()
            if (root.languagesListedOf !== root.languagesOf) root.refreshLanguages()
        }
        // Something may be installed while the window is closed.
        function onVisibleChanged() { root.languagesListedOf = ""; root.wantsLocal = false }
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
        onModelsFound: function(request, report, why) {
            if (request !== String(root.foundRequest)) return
            root.found = report === "" ? [] : JSON.parse(report).found
            root.foundListed = true
        }
        onDownloadProgress: function(id, done, total) {
            root.setJob(id, { running: true, done: done, total: total })
        }
        onDownloadFinished: function(id, why) {
            root.setJob(id, { running: false, problem: why })
            root.picked(id, why)
            root.refreshLanguages()
        }
    }

    // Why the chosen voice cannot hear yet; empty when it can, or when nothing is known against it.
    readonly property string missing: {
        if (controller.live) return ""
        if (flux) return keyStateKind === "missing" ? qsTr("Needs a key") : keyStateKind === "unavailable" ? qsTr("Key could not be read") : ""
        if (astra) return aiHears || aiUnknown ? "" : qsTr("Needs an Audio model")
        if (retired) return qsTr("Choose a speech model again")
        if (!local) return ""
        if (cfg.voice_model === "whisper" && whisper.program.error) return qsTr("Needs the Whisper program")
        return wanted ? qsTr("Needs a download") : broken !== "" ? qsTr("Needs a model file") : ""
    }
    // What is on, for the home page.
    readonly property string does: {
        if (controller.live) return cfg.spoken_replies ? qsTr("The model hears you and answers aloud") : qsTr("The model hears you")
        const speaks = cfg.spoken_replies && canSpeak
        if (cfg.voice_model !== "") return speaks ? qsTr("It listens, and reads its replies aloud") : qsTr("It listens")
        return speaks ? qsTr("It reads its replies aloud") : qsTr("Off")
    }

    // What spoken replies still need, apart from a download.
    readonly property string speaker: languageInfo.speaker_missing || ""
    readonly property bool voiceless: !!languageRow && !languageRow.voice.installed
    readonly property bool canSpeak: !voiceless && speaker === ""
    // A live model brings its own voice.
    readonly property bool talks: canSpeak || !!controller.live
    readonly property string speakingNeeds: {
        if (Qt.platform.os === "windows")
            return voiceless ? qsTr("Windows has no %1 voice yet.").arg(languageRow.name) : ""
        if (languageRow && !languageRow.voice.published) return qsTr("There is no voice for %1 yet.").arg(languageRow.name)
        if (speaker !== "") return qsTr("Install the package %2 first: it has the “%1” program.")
            .arg(speaker).arg(speaker === "piper" ? "piper-tts" : "alsa-utils")
        return ""
    }

    // What the chosen model still needs, on both pages it matters on.
    component Fetch: DownloadRow {
        visible: !!root.wanted && !root.pending
        name: qsTr("Not on this computer yet")
        bytes: root.wanted ? root.wanted.bytes : 0
        size: root.controller.sizeText(bytes)
        command: root.wanted ? root.wanted.command : []
        jobs: root.jobs
        onStart: command => root.startDownload(command)
        onCancel: command => root.cancelDownload(command)
    }

    // The offer, and then the choice on its way: its download, the try, and why it did not work. One row
    // with one main button all along, so that keyboard focus stays on it.
    component Offer: SettingRow {
        id: row
        readonly property var choice: root.pending || root.offer || ({})
        readonly property var job: root.pending && root.pending.download ? root.jobs[JSON.stringify(root.pending.download)] || ({}) : ({})
        readonly property bool fetching: !!root.pending && !root.trying && root.tryProblem === ""
        readonly property real fraction: job.total > 0 ? Math.min(1, job.done / job.total) : 0
        readonly property string failed: fetching && !job.running && job.problem ? job.problem : ""
        readonly property bool here: !!root.usable
        readonly property string size: root.controller.sizeText(choice.bytes || 0)

        visible: !!root.pending || root.offering && root.foundListed && !!root.offer
        // A model further down may have been picked.
        onVisibleChanged: if (visible && root.pending) Qt.callLater(root.controller.reveal, row)
        stacked: root.tryProblem !== ""
        title: root.tryProblem !== "" ? root.slow ? qsTr("This model is slow on this computer") : qsTr("This model did not work")
            : root.pending ? root.pending.name
            : here ? qsTr("Use the speech model you already have") : choice.download ? qsTr("Needs one download") : qsTr("Ready to use")
        hint: root.tryProblem !== "" ? root.slow ? root.smaller ? qsTr("%1 is smaller, so it answers sooner.").arg(root.smaller.name) : ""
                                                 : qsTr("%1. Nothing was changed.").arg(root.tryProblem.replace(/\.$/, ""))
            : root.trying ? qsTr("Trying it on this computer…")
            : failed !== "" ? failed.charAt(0).toUpperCase() + failed.slice(1)
            : fetching ? qsTr("%1 % of %2").arg(Math.floor(fraction * 100)).arg(size)
            : here ? choice.download ? qsTr("Found in %1. Needs a %2 download.").arg(choice.app).arg(size)
                                     : qsTr("Found in %1. Nothing to download.").arg(choice.app)
            : choice.download ? qsTr("%1, %2. After that you can talk to Highdive.").arg(choice.name).arg(size)
                              : qsTr("%1 is already on this computer.").arg(choice.name)
        hintColor: root.tryProblem !== "" ? root.slow ? "#ffbe6b" : "#ff8f8a" : failed !== "" ? "#ff8f8a" : "#8f96a4"

        Flow {
            width: row.under ? parent.width : implicitWidth
            spacing: 8
            SettingsButton {
                kind: root.pending || root.tryProblem !== "" ? "secondary" : "primary"
                label: root.tryProblem !== "" ? root.slow ? qsTr("Don't use it") : qsTr("Close")
                    : row.failed !== "" ? qsTr("Try again")
                    : root.pending ? qsTr("Cancel")
                    : row.here || !row.choice.download ? qsTr("Use it") : qsTr("Download")
                fraction: row.fetching && row.failed === "" ? row.fraction : 0
                Accessible.name: qsTr("%1: %2").arg(label).arg(row.title)
                onClicked: row.failed !== "" ? root.startDownload(root.pending.download)
                    : root.pending ? root.cancelPick() : root.pick(root.offer)
            }
            SettingsButton {
                visible: root.tryProblem !== "" && !!root.smaller
                kind: "primary"
                label: !root.smaller ? "" : root.smaller.download
                    ? qsTr("Get the smaller one (%1)").arg(root.controller.sizeText(root.smaller.bytes))
                    : qsTr("Use the smaller one")
                onClicked: root.pick(root.smaller)
            }
            SettingsButton {
                visible: root.slow
                label: qsTr("Use it anyway")
                onClicked: root.usePending()
            }
        }
    }

    component Gone: SettingRow {
        visible: (root.retired || root.broken !== "") && !root.pending
        title: root.retired ? qsTr("Choose a speech model again")
            : root.gguf.gone ? qsTr("The speech model file is gone") : qsTr("This model cannot be used")
        hint: root.retired ? qsTr("Highdive no longer uses Moonshine, so the microphone does not start.")
            : root.gguf.gone ? qsTr("It was at %1. Choose a model again.").arg(root.cfg.gguf_model) : root.broken
        hintColor: "#ffbe6b"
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
            onPicked: id => { if (root.controller.apply({ voice_language: id })) root.controller.back() }
        }
    }

    SettingsSection {
        visible: root.controller.view === "voice" && !!root.controller.live
        width: parent.width
        title: qsTr("You speak")

        NavRow {
            title: root.controller.live ? qsTr("%1 hears you itself").arg(root.controller.live.name) : ""
            hint: qsTr("Press the microphone on the bar to talk. Press it again, or Stop, to end.")
            value: qsTr("Model")
            onOpened: root.controller.go("model")
        }
    }

    SettingsSection {
        visible: root.controller.view === "voice" && !root.controller.live
        width: parent.width
        title: qsTr("You speak")

        OptionRow {
            badged: true
            glyph: "keyboard"
            title: qsTr("Off")
            subtitle: qsTr("You type. The microphone stays off.")
            selected: root.cfg.voice_model === ""
            onPicked: root.selectModel("")
        }
        OptionRow {
            badged: true
            glyph: "mic"
            title: qsTr("On this computer")
            subtitle: qsTr("Free. Your voice stays on this computer.")
            selected: root.local || root.retired
            onPicked: {
                if (root.local || root.pending) return
                // Something that needs no download is used at once; else the offer below says what does.
                if (root.offer && !root.offer.download) root.pick(root.offer)
                else root.wantsLocal = true
            }
        }
        Gone {}
        SettingRow {
            visible: root.offering && (!root.foundListed || !root.offer)
            title: qsTr("Looking for speech models on this computer…")
        }
        Offer {}
        NavRow {
            visible: root.local || root.offering || !!root.pending
            title: root.local ? qsTr("Speech model") : qsTr("Other models")
            value: root.local ? root.modelName : ""
            onOpened: root.controller.go("speech")
        }
        Fetch {}
        OptionRow {
            badged: true
            mark: root.controller.deepgramMark
            title: "Deepgram"
            subtitle: qsTr("Needs a Deepgram key; new accounts start with $200 free. Your voice goes to Deepgram.")
            selected: root.flux
            onPicked: root.selectModel("deepgram-flux")
        }
        OptionRow {
            badged: true
            mark: root.controller.markOf("openai")
            title: qsTr("GPT-6.3 Astra hears you directly")
            audio: true
            subtitle: root.aiHears ? qsTr("Your recording is the request: your AI model hears it, with no text step.")
                : !root.canChooseAudio ? qsTr("Needs OpenAI or the ChatGPT plan as your AI provider.")
                : root.cfg.engine === "codex" && root.controller.planAudioState === "failed"
                    ? qsTr("Could not ask Codex which models hear: %1").arg(root.controller.planAudioProblem)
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
            helpPage: "https://console.deepgram.com/signup"
            onSave: root.keyRequest("save")
            onRemove: root.keyRequest("remove")
        }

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
            hint: !root.talks && root.speakingNeeds !== "" ? root.speakingNeeds : qsTr("They are on the screen either way.")
            enabled: root.talks
            checked: root.cfg.spoken_replies && root.talks
            onToggled: root.controller.apply({ spoken_replies: root.cfg.spoken_replies ? "false" : "true" })
        }

        // Only the voice is missing: fetching it is how they are turned on.
        DownloadRow {
            id: fetchVoice
            visible: !root.talks && root.speakingNeeds === ""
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
            visible: Qt.platform.os === "windows" && !root.controller.live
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
        visible: root.controller.view === "speech" && (root.retired || root.broken !== "" || !!root.pending || !!root.wanted)
        width: parent.width

        Gone {}
        // Only what was picked here: the offer itself is on the page before this one.
        Offer { visible: !!root.pending }
        Fetch {}
    }

    SettingsSection {
        visible: root.controller.view === "speech"
        width: parent.width
        title: qsTr("On this computer")

        SettingRow {
            visible: !root.foundListed || root.found.length === 0
            title: root.foundListed ? qsTr("No speech model found") : qsTr("Looking for speech models on this computer…")
        }
        Repeater {
            model: root.found
            delegate: OptionRow {
                required property var modelData
                readonly property var choice: root.foundChoice(modelData)
                title: modelData.name
                subtitle: modelData.knows ? qsTr("Found in %1").arg(modelData.app)
                    : qsTr("Found in %1. It does not know %2.").arg(modelData.app).arg(root.languageRow ? root.languageRow.name : "")
                detail: choice.bytes > 0 ? qsTr("Needs %1").arg(root.controller.sizeText(choice.bytes)) : ""
                selected: choice.kind === root.cfg.voice_model
                    && choice.model === (choice.kind === "gguf" ? root.cfg.gguf_model : root.cfg.whisper_model)
                onPicked: root.pick(choice)
            }
        }
    }

    SettingsSection {
        visible: root.controller.view === "speech"
        width: parent.width
        title: qsTr("Download")

        OptionRow {
            visible: !!root.suggested && root.suggested.id === "parakeet"
            title: "Parakeet"
            detail: !root.suggested ? "" : root.suggested.installed ? qsTr("Installed") : root.controller.sizeText(root.suggested.bytes)
            selected: !root.ownWanted && !!root.suggested && root.cfg.voice_model === "gguf" && root.cfg.gguf_model === root.suggested.path
            onPicked: root.pick(root.suggestedChoice)
        }
        Repeater {
            model: ["tiny", "base", "small", "medium", "large-v3-turbo"]
            delegate: OptionRow {
                required property string modelData
                readonly property var choice: root.whisperChoice(modelData)
                title: choice.name
                detail: !choice.download ? qsTr("Installed") : choice.bytes > 0 ? root.controller.sizeText(choice.bytes) : ""
                selected: !root.ownWanted && root.cfg.voice_model === "whisper" && root.cfg.whisper_model === modelData
                onPicked: root.pick(choice)
            }
        }
        OptionRow {
            title: qsTr("My own file")
            selected: root.ownWanted || root.cfg.voice_model === "whisper" && root.ownFile
            onPicked: { root.ownWanted = true; Qt.callLater(ownPath.edit) }
        }
        SettingRow {
            visible: root.ownWanted || root.cfg.voice_model === "whisper" && root.ownFile
            stacked: true
            title: qsTr("Path of the model file")
            hint: qsTr("A Whisper .bin file or a .gguf speech model. Use only a file you trust.")

            Field {
                id: ownPath
                width: parent.width
                label: qsTr("Path of your speech model file")
                placeholder: Qt.platform.os === "windows" ? "C:\\Models\\model.gguf" : "/home/you/models/model.gguf"
                onAccepted: root.commitPath()
            }
        }
        SettingRow {
            visible: root.cfg.voice_model === "whisper" && !!root.whisper.program.error && !(root.whisper.program.bytes > 0)
            title: qsTr("Whisper program")
            hint: root.whisper.program.error || ""
            hintColor: "#ffbe6b"
        }
    }

    Note {
        visible: root.controller.view === "speech"
        text: qsTr("Parakeet TDT 0.6B v3 is by NVIDIA, under CC BY 4.0, converted to GGUF by handy-computer.")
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
        Note {
            visible: root.astra
            text: root.cfg.double_escape_ms > 0 ? qsTr("Stop is Escape twice or the Stop button: spoken stop, yes and no do not work here.")
                : qsTr("Stop is the Stop button: spoken stop, yes and no do not work here.")
        }
        Note { visible: root.astra; text: qsTr("When you speak to it, the recording goes to your AI provider.") }
        Note { visible: root.flux; text: qsTr("When you speak to it, your voice goes to Deepgram.") }
        Note { visible: root.local; text: qsTr("Your voice does not leave this computer.") }
    }
}
