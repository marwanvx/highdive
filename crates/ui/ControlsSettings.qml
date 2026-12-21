import QtQuick
import Highdive

// Controls: approvals, teach-me, pointer travel, double Escape and the text-box shortcut.
Column {
    id: root
    property var controller

    width: parent ? parent.width : 640
    spacing: 26

    readonly property var cfg: controller.config
    readonly property bool doubleEscapeOn: cfg.double_escape_ms > 0
    property int savedEscapeMs: 600
    property bool typeInvalid: false

    function syncFields() {
        const ms = controller.config.double_escape_ms
        if (ms > 0) savedEscapeMs = ms
        typeField.text = controller.config.type_hotkey
        typeInvalid = false
    }

    function toggleDoubleEscape() {
        if (doubleEscapeOn) {
            controller.apply({ double_escape_ms: "0" })
        } else {
            controller.apply({ double_escape_ms: String(savedEscapeMs) })
        }
    }

    function commitTypeHotkey() {
        const hotkey = typeField.text.trim()
        if (hotkey === "") {
            typeInvalid = true
            controller.showProblem(qsTr("The text-box shortcut cannot be empty. Enter a combination such as Ctrl+Alt+Return."))
            return
        }
        if (hotkey === controller.config.type_hotkey) {
            typeField.text = hotkey
            typeInvalid = false
            return
        }
        controller.apply({ type_hotkey: hotkey })
    }

    Connections {
        target: root.controller
        function onReloaded() { root.syncFields() }
    }

    Component.onCompleted: syncFields()

    Preferences {
        id: desktopCheck
        onGnomeBridgeChecked: function(report) {
            root.bridgeReport = report
            root.bridgeChecking = false
        }
    }

    readonly property bool gnomeWayland: desktopCheck.isGnomeWayland()
    property bool bridgeChecking: false
    property string bridgeReport: ""

    function checkBridge() {
        if (!root.gnomeWayland || root.bridgeChecking) return
        root.bridgeChecking = true
        root.bridgeReport = ""
        desktopCheck.checkGnomeBridge()
    }


    SettingsSection {
        width: parent.width
        title: qsTr("Approvals and guidance")

        SettingRow {
            width: parent.width
            title: qsTr("Risky actions")
            hint: qsTr("Applies to the next task. Sending, deleting, purchasing and changing security settings are risky actions.")

            Flow {
                width: parent.width
                spacing: 10

                ChoiceCard {
                    width: parent.width >= 480 ? Math.floor((parent.width - 10) / 2) : parent.width
                    title: qsTr("Ask before risky actions")
                    subtitle: qsTr("Recommended. Prompts you on the bar before a risky action runs.")
                    selected: root.cfg.approvals === "dangerous"
                    onPicked: if (root.cfg.approvals !== "dangerous") root.controller.apply({ approvals: "dangerous" })
                }

                ChoiceCard {
                    width: parent.width >= 480 ? Math.floor((parent.width - 10) / 2) : parent.width
                    title: qsTr("Full access")
                    subtitle: qsTr("Skips approval prompts. The bar announces each risky attempt for one second; Stop still cancels it.")
                    selected: root.cfg.approvals === "never"
                    caution: true
                    onPicked: if (root.cfg.approvals !== "never") root.controller.apply({ approvals: "never" })
                }
            }

            Notice {
                visible: root.cfg.approvals === "never"
                width: parent.width
                tone: "warning"
                title: qsTr("Approval prompts are off")
                text: qsTr("Sending, deleting, buying and security changes will run after a one-second announcement unless you press Stop. Credential and payment fields are still handed back to you.")
            }
        }

        SwitchRow {
            width: parent.width
            title: qsTr("Teach me")
            hint: qsTr("Highdive narrates and draws where it would act, but never clicks, types, launches or writes. Reading the screen and annotations still work.")
            checked: root.cfg.teach_me
            onToggled: root.controller.apply({ teach_me: root.cfg.teach_me ? "false" : "true" })
        }
    }

    SettingsSection {
        width: parent.width
        title: qsTr("Pointer")

        SettingRow {
            width: parent.width
            title: qsTr("Pointer speed")
            hint: qsTr("Slower lets you watch it move.")

            Choice {
                width: parent.width
                value: root.cfg.pointer_speed
                options: [
                    { id: "instant", label: qsTr("Instant") },
                    { id: "fast", label: qsTr("Fast · 0.2 s") },
                    { id: "normal", label: qsTr("Normal · 0.6 s") },
                    { id: "slow", label: qsTr("Slow · 1.5 s") }
                ]
                onPicked: function(id) { root.controller.apply({ pointer_speed: id }) }
            }
        }
    }

    SettingsSection {
        width: parent.width
        title: qsTr("Keyboard shortcuts")

        SwitchRow {
            width: parent.width
            title: qsTr("Double Escape stops the agent")
            hint: qsTr("Press Escape twice quickly.")
            checked: root.doubleEscapeOn
            onToggled: root.toggleDoubleEscape()
        }

        SettingRow {
            width: parent.width
            title: qsTr("Text-box shortcut")
            hint: qsTr("Opens the text box while the microphone is on. “highdive type” always works.")

            Field {
                id: typeField
                width: Math.min(parent.width, 420)
                label: qsTr("Text-box shortcut")
                placeholder: qsTr("Ctrl+Alt+Return")
                invalid: root.typeInvalid
                onAccepted: root.commitTypeHotkey()
            }
        }

    }

    SettingsSection {
        width: parent.width
        visible: root.gnomeWayland
        title: qsTr("GNOME Wayland setup")
        hint: qsTr("Check the Highdive Shell extension without opening your screen, keyboard or a model connection.")

        Notice {
            width: parent.width
            visible: root.bridgeChecking || root.bridgeReport !== ""
            title: qsTr("GNOME extension check")
            text: root.bridgeChecking ? qsTr("Checking the local GNOME session…") : root.bridgeReport
        }

        SettingsButton {
            width: implicitWidth
            height: implicitHeight
            label: qsTr("Check GNOME extension")
            enabled: !root.bridgeChecking
            onClicked: root.checkBridge()
        }
    }
}
