pragma ComponentBehavior: Bound
import QtQuick
import Highdive

// Live conversation: its section on the voice page, and the page ("live") with the models. A model is saved
// only for as long as `highdive setup live-check` takes, unless the check passes: it reads the saved one.
Column {
    id: root
    property var controller
    readonly property var cfg: controller.config
    readonly property var models: controller.liveModels
    readonly property var current: models.find(m => m.id === cfg.live_model)
    // Picked in the list, not turned on yet.
    property string picked: ""
    readonly property var choice: models.find(m => m.id === picked)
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
            problem = ""
            ready = ""
            keyRow.clear()
        }
    }

    function pick(id) {
        if (checking !== "") return
        problem = ""
        ready = ""
        keyRow.clear()
        picked = id === cfg.live_model ? "" : id
        if (id === "" && cfg.live_model !== "") controller.apply({ live_model: "" })
    }
    function turnOn() {
        problem = ""
        previous = cfg.live_model
        const id = picked
        if (!controller.apply({ live_model: id })) return
        checking = id
        check.download("live-check", '["live-check"]')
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
                root.ready = model
                root.picked = ""
            } else {
                root.controller.apply({ live_model: root.previous })
                root.problem = why
            }
        }
    }

    visible: controller.view === "live" || controller.view === "voice" && controller.guide === ""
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
            hint: qsTr("Talk and be answered aloud, as on a phone call.")
            onOpened: root.controller.go("live")
        }
    }

    Note {
        visible: root.controller.view === "live"
        text: qsTr("Talk and be answered aloud, as on a phone call.")
    }

    SettingsSection {
        visible: root.controller.view === "live"
        width: parent.width

        OptionRow {
            title: qsTr("Off")
            subtitle: qsTr("The microphone button works as before.")
            selected: root.picked === "" && !root.current
            onPicked: root.pick("")
        }
        Repeater {
            model: root.models
            delegate: OptionRow {
                required property var modelData
                title: modelData.name
                subtitle: modelData.maker + ". " + modelData.price
                    + (root.keyOf(modelData.provider).keyStateKind !== "missing" ? ""
                        : "\n" + qsTr("Needs your %1 key").arg(root.controller.providerName(modelData.provider)))
                selected: root.picked !== "" ? root.picked === modelData.id : root.cfg.live_model === modelData.id
                onPicked: root.pick(modelData.id)
            }
        }
    }

    SettingsSection {
        visible: root.controller.view === "live" && !!root.choice
        width: parent.width
        title: qsTr("Before you turn it on")

        SettingRow {
            title: root.choice ? qsTr("Your voice goes to %1 for the whole conversation.").arg(root.choice.maker) : ""
            hint: (root.choice && root.choice.provider === "gemini" ? qsTr("On its free plan, Google may use it to improve its products.") + " " : "")
                + qsTr("It costs money for every minute, and counts toward your daily spending limit.")
        }
        KeyRow {
            id: keyRow
            readonly property var key: root.keyOf(root.choice ? root.choice.provider : "gemini")
            visible: !!root.choice && ["missing", "unavailable"].includes(key.keyStateKind)
                || key.keyOp === "save"
            helpPage: (root.controller.providers.find(p => !!root.choice && p.id === root.choice.provider) || {}).key_page || ""
            busy: key.activeKeyRequest !== ""
            problem: key.keyProblem
            onSave: text => { root.keyRequest(root.choice.provider, "save", text); clear() }
        }
        SettingRow {
            title: root.checking !== "" ? qsTr("Checking the connection…") : root.problem !== "" ? qsTr("It was not turned on") : qsTr("Check the connection and turn it on")
            hint: root.problem
            hintColor: "#ff8f8a"

            SettingsButton {
                kind: root.checking !== "" ? "" : "primary"
                label: root.checking !== "" ? qsTr("Cancel") : root.problem !== "" ? qsTr("Try again") : qsTr("Turn on")
                onClicked: root.checking !== "" ? root.cancel() : root.turnOn()
            }
        }
    }

    SettingsSection {
        visible: root.controller.view === "live" && !!root.current && !root.choice && root.checking === ""
        width: parent.width

        SettingRow {
            title: root.ready !== "" && root.ready === root.cfg.live_model ? qsTr("Ready") : qsTr("Live conversation is on")
            hint: qsTr("Press the microphone button on the bar to talk. Press it again, or Stop, to end.")
        }
        SwitchRow {
            visible: !!root.current && root.current.screen
            title: qsTr("Let it see your screen")
            hint: root.current ? qsTr("While you talk, a picture of the window in front is sent to %1 about once a second.").arg(root.current.maker) : ""
            checked: root.cfg.live_screen
            onToggled: root.controller.apply({ live_screen: root.cfg.live_screen ? "false" : "true" })
        }
    }
}
