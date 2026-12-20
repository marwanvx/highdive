import QtQuick
import Highdive

// Controls: approvals, teach-me, pointer travel, double Escape and the keyboard shortcut fields.
Column {
    id: root
    property var controller

    width: parent ? parent.width : 640
    spacing: 26

    readonly property var cfg: controller.config
    readonly property bool doubleEscapeOn: cfg.double_escape_ms > 0
    property int savedEscapeMs: 600
    property bool escapeInvalid: false
    property bool typeInvalid: false
    property bool stopInvalid: false

    function syncFields() {
        const ms = controller.config.double_escape_ms
        if (ms > 0) savedEscapeMs = ms
        escapeField.text = ms > 0 ? String(ms) : ""
        typeField.text = controller.config.type_hotkey
        stopField.text = controller.config.stop_hotkey
        escapeInvalid = false
        typeInvalid = false
        stopInvalid = false
    }

    function toggleDoubleEscape() {
        if (doubleEscapeOn) {
            controller.apply({ double_escape_ms: "0" })
        } else {
            controller.apply({ double_escape_ms: String(savedEscapeMs) })
        }
    }

    function commitEscape() {
        if (!doubleEscapeOn) return
        const raw = escapeField.text.trim()
        if (!/^\d+$/.test(raw)) {
            escapeInvalid = true
            controller.showProblem(qsTr("Double Escape must be a whole number of milliseconds from 1 to 5000."))
            return
        }
        const ms = Number(raw)
        if (!isFinite(ms) || ms < 1 || ms > 5000) {
            escapeInvalid = true
            controller.showProblem(qsTr("Double Escape must be from 1 to 5000 milliseconds. Turn the switch off to disable it."))
            return
        }
        if (ms === controller.config.double_escape_ms) {
            escapeField.text = String(ms)
            escapeInvalid = false
            return
        }
        controller.apply({ double_escape_ms: String(ms) })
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

    function commitStopHotkey() {
        const hotkey = stopField.text.trim()
        if (hotkey === "") {
            stopInvalid = true
            controller.showProblem(qsTr("The stop shortcut setting cannot be empty. Enter a key combination for your desktop binding."))
            return
        }
        if (hotkey === controller.config.stop_hotkey) {
            stopField.text = hotkey
            stopInvalid = false
            return
        }
        controller.apply({ stop_hotkey: hotkey })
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
        hint: qsTr("Decide whether risky actions pause for you and whether Highdive acts or shows you what to do.")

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
        hint: qsTr("How the pointer travels to a target, so you can follow it or have it arrive immediately.")

        SettingRow {
            width: parent.width
            title: qsTr("Pointer speed")
            hint: qsTr("Slower travel lets you watch the pointer move. Instant jumps straight to the target. A drag still jumps to its destination.")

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
        hint: qsTr("Double Escape and the text-box shortcut are handled by the local voice process. The external stop shortcut is stored here for your desktop to bind to “highdive stop”.")

        SwitchRow {
            width: parent.width
            title: root.doubleEscapeOn ? qsTr("Double Escape: saved as on") : qsTr("Double Escape: saved as off")
            hint: qsTr("Press Escape twice quickly to stop the agent. Restart Highdive to apply changes. On GNOME Wayland, reconnecting the desktop session also applies them.")
            checked: root.doubleEscapeOn
            onToggled: root.toggleDoubleEscape()
        }

        SettingRow {
            width: parent.width
            title: qsTr("Double Escape interval")
            hint: qsTr("Time between presses, from 1 to 5000 milliseconds. The new interval applies after restarting Highdive or reconnecting the GNOME desktop session.")

            Row {
                spacing: 10

                Field {
                    id: escapeField
                    width: 190
                    enabled: root.doubleEscapeOn
                    opacity: enabled ? 1 : 0.55
                    label: qsTr("Double Escape interval in milliseconds")
                    placeholder: qsTr("Off")
                    invalid: root.escapeInvalid
                    onAccepted: root.commitEscape()
                }

                Text {
                    anchors.verticalCenter: parent.verticalCenter
                    text: qsTr("milliseconds")
                    color: "#96a7bc"
                    font.pixelSize: 13
                    textFormat: Text.PlainText
                }
            }
        }

        SettingRow {
            width: parent.width
            title: qsTr("Text-box shortcut")
            hint: qsTr("Opens the text box from idle. Bound by the local voice process while listening is available; “highdive type” uses the same setting.")

            Field {
                id: typeField
                width: Math.min(parent.width, 420)
                label: qsTr("Text-box shortcut")
                placeholder: qsTr("Ctrl+Alt+Return")
                invalid: root.typeInvalid
                onAccepted: root.commitTypeHotkey()
            }
        }

        SettingRow {
            width: parent.width
            title: qsTr("External stop shortcut")
            hint: qsTr("Saved for desktop shortcut tooling that binds “highdive stop”. Highdive does not register this global shortcut itself yet; bind it in your desktop’s keyboard settings.")

            Field {
                id: stopField
                width: Math.min(parent.width, 420)
                label: qsTr("External stop shortcut")
                placeholder: qsTr("Ctrl+Alt+Esc")
                invalid: root.stopInvalid
                onAccepted: root.commitStopHotkey()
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
