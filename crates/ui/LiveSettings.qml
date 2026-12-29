pragma ComponentBehavior: Bound
import QtQuick
import Highdive

// Live conversation: its section on the voice page, and the page ("live") with the models, where one is turned
// on. A model is saved only for as long as `highdive setup live-check` takes, unless the check passes: it reads
// the saved one.
Column {
    id: root
    property var controller
    readonly property var cfg: controller.config
    readonly property var models: controller.liveModels
    readonly property var current: models.find(m => m.id === cfg.live_model)
    // Picked in the list, not turned on yet; or the one on, while its connection is checked again.
    property string picked: ""
    readonly property var choice: models.find(m => m.id === picked)
    readonly property bool again: picked !== "" && picked === (checking !== "" ? previous : cfg.live_model)
    // What the screen switch of the pick shows. For a model not on yet, "on" is saved once the check passes.
    property bool screenWanted: false
    // The user switched it off. Kept while this window lives, also through "Off".
    property bool screenRefused: false
    // On: the user sees the switch before anything is sent. A change from a model that can see to another
    // keeps what is in use.
    readonly property bool screenDefault: current && current.screen ? cfg.live_screen : !screenRefused
    // The key pasted here is being saved, and the model is turned on when it is.
    property bool savingFirst: false
    readonly property string does: !current ? qsTr("Talk and be answered aloud, with your screen in view if you like.")
        : current.screen && cfg.live_screen ? qsTr("Answers when you press the microphone, and sees your screen.")
        : qsTr("Answers when you press the microphone.")
    function ability(model, sees) {
        return !model.screen ? qsTr("It hears you. It cannot see your screen.")
            : sees ? qsTr("It hears you and sees your screen.")
            : qsTr("It hears you. It can see your screen, which is off.")
    }
    // What a model gets while the screen switch is off.
    function unseen(model) {
        return model.provider === "openai" ? qsTr("your voice goes to %1, and no picture.").arg(model.maker)
            : qsTr("your voice goes to %1, and a picture only when it needs to look.").arg(model.maker)
    }
    // Cisco's licence asks for these words where the use of its library is switched.
    function codec(model) {
        return model.provider === "openai" ? "\nOpenH264 Video Codec provided by Cisco Systems, Inc." : ""
    }
    // The model being checked, and what to put back if that fails.
    property string checking: ""
    property string previous: ""
    // The model that passed just now, and why the last check did not.
    property string ready: ""
    property string problem: ""
    readonly property bool listed: controller.visible && controller.view === "live"

    component KeyState: QtObject {
        property string activeKeyRequest: ""
        property string keyOp: ""
        property string keyStateKind: "idle"
        property string keyProblem: ""
    }
    KeyState { id: geminiKey }
    KeyState { id: openaiKey }
    function keyOf(provider) { return provider === "gemini" ? geminiKey : openaiKey }
    // Whose request this answer is, if it is one of these.
    function keyFor(request) { return [geminiKey, openaiKey].find(k => k.activeKeyRequest === request) }
    function keyRequest(provider, operation, value) {
        const key = keyOf(provider)
        if (key.activeKeyRequest === "") controller.requestKey(key, provider, operation, value)
    }

    onListedChanged: {
        if (listed) {
            keyRequest("gemini", "check", "")
            keyRequest("openai", "check", "")
        } else {
            picked = ""
            savingFirst = false
            problem = ""
            ready = ""
            keyRow.clear()
        }
    }

    function pick(id) {
        if (checking !== "") return
        problem = ""
        ready = ""
        savingFirst = false
        keyRow.clear()
        picked = id === cfg.live_model ? "" : id
        screenWanted = screenDefault
        if (id === "" && cfg.live_model !== "") controller.apply({ live_model: "" })
    }
    // Off counts at once: the user may leave before any check. On does too for a model that is on.
    function setScreen(on, inUse) {
        if ((!on || inUse) && !controller.apply({ live_screen: on ? "true" : "false" })) return
        screenWanted = on
        screenRefused = !on
    }
    function turnOn() {
        problem = ""
        if (keyRow.visible && keyRow.text.trim() !== "") {
            savingFirst = true
            keyRequest(choice.provider, "save", keyRow.text)
            keyRow.clear()
            return
        }
        previous = cfg.live_model
        const id = picked
        if (!controller.apply({ live_model: id })) return
        checking = id
        check.download("live-check", '["live-check"]')
    }
    function keyAnswered() {
        const key = choice && keyOf(choice.provider)
        if (!savingFirst || !key || key.activeKeyRequest !== "") return
        savingFirst = false
        if (key.keyStateKind === "saved") turnOn()
    }
    function checkAgain() {
        picked = cfg.live_model
        screenWanted = cfg.live_screen
        turnOn()
    }
    function cancel() {
        // Forgotten first: a cancelled child reports as one that went well.
        checking = ""
        check.cancelDownload("live-check")
        controller.apply({ live_model: previous })
    }

    Preferences {
        id: check
        onDownloadFinished: function(id, why) {
            if (root.checking === "") return
            const model = root.checking
            root.checking = ""
            if (why === "") {
                if (root.models.some(m => m.id === model && m.screen))
                    root.controller.apply({ live_screen: root.screenWanted ? "true" : "false" })
                root.ready = model
                root.picked = ""
            } else {
                root.controller.apply({ live_model: root.previous })
                root.problem = why
            }
        }
    }

    visible: controller.view === "live" || controller.view === "voice"
    width: parent ? parent.width : 640
    spacing: 22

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
        visible: root.controller.view === "voice"
        width: parent.width
        title: qsTr("Live conversation")
        tag: qsTr("New")

        NavRow {
            title: qsTr("Talk with")
            value: root.current ? root.current.name : qsTr("Off")
            hint: root.does
            onOpened: root.controller.go("live")
        }
    }

    Note {
        visible: root.controller.view === "live"
        text: qsTr("Talk and be answered aloud. A model that can see can watch your screen while you talk.")
    }

    SettingsSection {
        visible: root.controller.view === "live"
        width: parent.width

        OptionRow {
            badged: true
            glyph: "close"
            title: qsTr("Off")
            subtitle: qsTr("The microphone button works as before.")
            selected: root.picked === "" && !root.current
            onPicked: root.pick("")
        }
        Repeater {
            model: root.models
            delegate: OptionRow {
                required property var modelData
                badged: true
                mark: root.controller.markOf(modelData.provider)
                title: modelData.name
                subtitle: modelData.maker + ". "
                    + (modelData.screen ? qsTr("Hears you and can see your screen.") : qsTr("Hears you. Cannot see your screen."))
                    + " " + modelData.price
                    + (root.keyOf(modelData.provider).keyStateKind !== "missing" ? ""
                        : "\n" + qsTr("Needs your %1 key").arg(root.controller.providerName(modelData.provider)))
                selected: root.picked !== "" ? root.picked === modelData.id : root.cfg.live_model === modelData.id
                onPicked: root.pick(modelData.id)
            }
        }
    }

    // Everything needed to turn the pick on.
    SettingsSection {
        id: turnOnSection
        onHeightChanged: Qt.callLater(root.controller.reveal, turnOnSection)
        visible: root.controller.view === "live" && !!root.choice
        width: parent.width
        title: !root.choice ? "" : root.again ? root.choice.name : qsTr("Turn on %1").arg(root.choice.name)

        SwitchRow {
            visible: !!root.choice && root.choice.screen
            title: qsTr("Let it see your screen")
            hint: qsTr("A picture of the window in front, about once a second, while Live is on.")
                + (root.choice ? root.codec(root.choice) : "")
            checked: root.screenWanted
            onToggled: root.setScreen(!root.screenWanted, root.again)
        }
        KeyRow {
            id: keyRow
            readonly property var key: root.keyOf(root.choice ? root.choice.provider : "gemini")
            // A refused key can be replaced here.
            visible: !!root.choice && (["missing", "unavailable"].includes(key.keyStateKind)
                || key.keyOp === "save" || /\bkey\b/i.test(root.problem))
            title: root.choice ? qsTr("%1 API key").arg(root.controller.providerName(root.choice.provider)) : ""
            helpPage: (root.controller.providers.find(p => !!root.choice && p.id === root.choice.provider) || {}).key_page || ""
            connects: false
            busy: key.activeKeyRequest !== ""
            problem: key.keyProblem
            onSave: root.turnOn()
        }
        SettingRow {
            visible: root.problem !== ""
            title: root.again ? qsTr("It did not connect") : qsTr("It was not turned on")
            hint: root.problem
            hintColor: "#ff8f8a"
        }
        SettingRow {
            stacked: true
            title: !root.choice ? "" : root.checking !== "" ? qsTr("Checking the connection…")
                : root.ability(root.choice, root.screenWanted)
            hint: !root.choice ? "" : (root.choice.screen && root.screenWanted
                    ? qsTr("While Live is on, your voice and pictures of your screen go to %1.").arg(root.choice.maker)
                    : root.choice.screen
                    ? qsTr("While Live is on, %1").arg(root.unseen(root.choice))
                    : qsTr("While Live is on, your voice goes to %1.").arg(root.choice.maker))
                + " " + qsTr("Longer work goes to your AI model, with pictures of the window.")
                + (root.choice.provider === "gemini" ? " " + qsTr("On its free plan, Google allows only a few talks a day and may use what you send to improve its products.") : "")
                + " " + qsTr("It costs money for every minute, and counts toward your daily spending limit.")

            SettingsButton {
                kind: root.checking !== "" ? "" : "primary"
                enabled: root.checking !== "" || !keyRow.busy
                label: root.checking !== "" ? qsTr("Cancel") : root.problem !== "" ? qsTr("Try again")
                    : root.again ? qsTr("Check again") : qsTr("Turn on")
                onClicked: root.checking !== "" ? root.cancel() : root.turnOn()
            }
        }
    }

    SettingsSection {
        id: onSection
        // Shown in place of the pick once it is on.
        onHeightChanged: if (root.ready !== "") Qt.callLater(root.controller.reveal, onSection)
        visible: root.controller.view === "live" && !!root.current && !root.choice && root.checking === ""
        width: parent.width

        SettingRow {
            title: root.ready !== "" && root.ready === root.cfg.live_model ? qsTr("Ready") : qsTr("Live conversation is on")
            hint: !root.current ? "" : qsTr("Press the microphone button on the bar to talk. Press it again, or Stop, to end.")
                + " " + qsTr("While you talk, your voice goes to %1.").arg(root.current.maker)

            SettingsButton {
                label: qsTr("Check connection")
                onClicked: root.checkAgain()
            }
        }
        SwitchRow {
            visible: !!root.current && root.current.screen
            title: qsTr("Let it see your screen")
            hint: !root.current ? ""
                : (root.cfg.live_screen
                    ? qsTr("While you talk, a picture of the window in front is sent to %1 about once a second.").arg(root.current.maker)
                    : qsTr("Off: %1").arg(root.unseen(root.current))) + root.codec(root.current)
            checked: root.cfg.live_screen
            onToggled: root.setScreen(!root.cfg.live_screen, true)
        }
        SettingRow {
            visible: !!root.current && !root.current.screen
            title: root.current ? root.ability(root.current, false) : ""
        }
    }
}
