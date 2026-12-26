import QtQuick
import Highdive

// The pointer, the keys, and what GNOME Wayland needs: the extension and screen access. The guide's "permissions"
// step is that last part alone.
Column {
    id: root
    property var controller

    width: parent ? parent.width : 640
    spacing: 22
    visible: ["controls", "permissions"].includes(controller.view)

    readonly property var cfg: controller.config
    readonly property bool doubleEscapeOn: cfg.double_escape_ms > 0
    property int savedEscapeMs: 600

    function syncFields() {
        const ms = controller.config.double_escape_ms
        if (ms > 0) savedEscapeMs = ms
    }

    function toggleDoubleEscape() {
        if (doubleEscapeOn) {
            controller.apply({ double_escape_ms: "0" })
        } else {
            controller.apply({ double_escape_ms: String(savedEscapeMs) })
        }
    }

    Connections {
        target: root.controller
        function onReloaded() { root.syncFields() }
        function onViewChanged() {
            if (root.controller.view === "permissions") root.checkBridge()
            if (root.linux && ["permissions", "controls"].includes(root.controller.view)) desktopCheck.checkControls()
        }
    }

    Component.onCompleted: syncFields()

    Preferences {
        id: desktopCheck
        onGnomeBridgeChecked: function(report) {
            root.bridgeReport = report
            root.bridgeChecking = false
        }
        onControlsChecked: state => root.controlsListed = state
        onDownloadFinished: function(id, why) {
            if (id === "controls") {
                root.controlsProblem = why
                desktopCheck.checkControls()
                return
            }
            if (id === "extension") {
                root.turningOn = false
                root.extensionProblem = why
                root.checkBridge()
                return
            }
            root.allowing = false
            root.allowProblem = why
            root.checkBridge()
        }
    }

    // What the report tells the user to press for the extension: turn it on, or log out so that GNOME loads it.
    readonly property string extensionStep: bridgeReport.includes("Press Turn on") ? qsTr("Turn on")
        : bridgeReport.includes("Press Log out") ? qsTr("Log out…") : ""
    property bool turningOn: false
    property string extensionProblem: ""
    function turnOnExtension() {
        root.turningOn = true
        root.extensionProblem = ""
        desktopCheck.download("extension", JSON.stringify(["extension"]))
    }

    readonly property bool linux: Qt.platform.os === "linux"
    // "on", "off", or empty while unknown.
    property string controlsListed: ""
    property string controlsProblem: ""

    // A new install starts with it on; after that it is the user's choice.
    function listControls() {
        if (root.linux) desktopCheck.download("controls", JSON.stringify(["controls", "on"]))
    }

    // `highdive setup screen`: the desktop shows its own dialog, and only the user answers it.
    property bool allowing: false
    property string allowProblem: ""
    function allowScreen() {
        if (root.allowing) { desktopCheck.cancelDownload("screen"); return }
        root.allowing = true
        root.allowProblem = ""
        desktopCheck.download("screen", JSON.stringify(["screen"]))
    }
    // The check ran and nothing in it failed.
    readonly property bool ready: bridgeReport !== "" && !/^(FAIL|Could not)/m.test(bridgeReport)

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
        visible: root.controller.view === "controls"
        width: parent.width

        SettingRow {
            stacked: true
            title: qsTr("Pointer speed")
            hint: qsTr("Slower lets you follow what it does.")

            Choice {
                width: parent.width
                label: qsTr("Pointer speed")
                value: root.cfg.pointer_speed
                options: [
                    { id: "instant", label: qsTr("Instant") },
                    { id: "fast", label: qsTr("Fast") },
                    { id: "normal", label: qsTr("Normal") },
                    { id: "slow", label: qsTr("Slow") }
                ]
                onPicked: id => root.controller.apply({ pointer_speed: id })
            }
        }
    }

    SettingsSection {
        visible: root.controller.view === "controls"
        width: parent.width

        ShortcutRow {
            title: qsTr("Open the text box")
            value: root.cfg.type_hotkey
            onRecorded: keys => root.controller.apply({ type_hotkey: keys })
        }

        SwitchRow {
            title: qsTr("Stop with Escape")
            hint: qsTr("Press it twice quickly, in any app.")
            checked: root.doubleEscapeOn
            onToggled: root.toggleDoubleEscape()
        }
    }

    SettingsSection {
        visible: root.gnomeWayland
        width: parent.width

        SettingRow {
            visible: root.gnomeWayland
            title: qsTr("GNOME Wayland setup")
            hint: root.extensionProblem !== "" ? root.extensionProblem : root.bridgeChecking ? qsTr("Checking…") : root.bridgeReport === "" ? qsTr("Highdive needs its GNOME extension to see windows.")
                : root.bridgeReport.replace(/\n +/g, " ")
                    // The button is right here.
                    .replace(/Press Log out in Settings, or .*/g, qsTr("Log out and in once. Save your work first."))
                    .replace(/ Press (Turn on|Allow) in Settings, or .*/g, "")
                   .replace(/^(PASS|INFO|SKIP) +/gm, "").replace(/^FAIL +/gm, qsTr("Not ready: "))
            hintColor: root.bridgeChecking || root.bridgeReport === "" || root.ready ? "#8f96a4" : "#ffbe6b"

            SettingsButton {
                label: root.extensionStep !== "" ? root.extensionStep : qsTr("Check")
                kind: root.extensionStep !== "" ? "primary" : "secondary"
                Accessible.name: root.extensionStep !== "" ? root.extensionStep : qsTr("Check the GNOME extension")
                enabled: !root.bridgeChecking && !root.turningOn
                onClicked: {
                    if (root.extensionStep !== "") return root.turnOnExtension()
                    root.extensionProblem = ""
                    root.checkBridge()
                }
            }
        }

        SettingRow {
            title: qsTr("Screen and input access")
            hint: root.allowing ? qsTr("Answer the dialog your desktop shows.") : root.allowProblem !== "" ? root.allowProblem
                : qsTr("Your desktop asks you. Allow screen, pointer and keyboard, and let it be remembered.")
            hintColor: !root.allowing && root.allowProblem !== "" ? "#ff8f8a" : "#8f96a4"

            SettingsButton {
                label: root.allowing ? qsTr("Cancel") : qsTr("Allow…")
                Accessible.name: root.allowing ? qsTr("Cancel screen access") : qsTr("Allow screen and input access")
                onClicked: root.allowScreen()
            }
        }
    }

    SettingsSection {
        visible: root.linux
        width: parent.width

        SwitchRow {
            title: qsTr("See buttons and text in apps")
            hint: root.controlsProblem !== "" ? root.controlsProblem
                : qsTr("Apps such as Firefox then tell Highdive what their buttons and links are called. Turns on your desktop's accessibility support. Restart open apps after it.")
            hintColor: root.controlsProblem !== "" ? "#ff8f8a" : "#8f96a4"
            checked: root.controlsListed === "on"
            onToggled: desktopCheck.download("controls", JSON.stringify(["controls", checked ? "off" : "on"]))
        }
    }
}
