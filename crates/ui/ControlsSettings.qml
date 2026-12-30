import QtQuick
import Highdive

// Three pages: the keys ("keyboard"), the pointer ("pointer") and what Linux needs ("permissions"): on GNOME Wayland
// the extension and screen access, and everywhere the controls of apps. The guide's "permissions" step is that page.
Column {
    id: root
    property var controller

    width: parent ? parent.width : 640
    spacing: 22
    visible: ["keyboard", "pointer", "permissions"].includes(controller.view)

    readonly property var speeds: [
        { id: "instant", label: qsTr("Instant") },
        { id: "fast", label: qsTr("Fast") },
        { id: "normal", label: qsTr("Normal") },
        { id: "slow", label: qsTr("Slow") }
    ]
    readonly property string speedName: (speeds.find(s => s.id === cfg.pointer_speed) || speeds[0]).label

    // What the home page says about access: ready, what is off, or that it is still looking.
    readonly property string summary: {
        if (gnomeWayland) {
            if (bridgeChecking || bridgeReport === "") return qsTr("Checking…")
            if (!ready)
                return extensionStep === qsTr("Turn on") ? qsTr("Extension is off")
                    : extensionStep !== "" ? qsTr("Log out needed")
                    : bridgeReport.includes("Screen and input access is not allowed") ? qsTr("Screen access is off")
                    : qsTr("Not ready")
        }
        if (controlsListed === "off") return qsTr("Buttons and text are off")
        if (controlsListed === "" && !gnomeWayland) return controlsAsked ? qsTr("Could not check") : qsTr("Checking…")
        return qsTr("Ready")
    }
    readonly property bool lacking: summary !== qsTr("Ready") && summary !== qsTr("Checking…")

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
            if (root.controller.view === "permissions") root.check()
        }
        // The home page says how access stands, so it is looked at when the window opens.
        function onVisibleChanged() {
            if (root.controller.visible) root.check()
        }
    }

    Component.onCompleted: syncFields()

    Preferences {
        id: desktopCheck
        onGnomeBridgeChecked: function(report) {
            root.bridgeReport = report
            root.bridgeChecking = false
        }
        onControlsChecked: state => {
            root.controlsListed = state
            root.controlsAsked = true
            root.switching = ""
        }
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
    property bool controlsAsked: false
    function check() {
        root.checkBridge()
        if (root.linux) desktopCheck.checkControls()
    }
    property string controlsProblem: ""
    // "on" or "off" while the switch is being turned that way.
    property string switching: ""
    function switchControls(to) {
        if (switching !== "") return
        switching = to
        controlsProblem = ""
        desktopCheck.download("controls", JSON.stringify(["controls", to]))
    }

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
    // The report is about two things, and each row says its own.
    readonly property string extensionReport: bridgeReport.replace(/^[A-Z]+ +.*creen and input access.*(\n +.*)*\n?/gm, "").trim()
    readonly property bool screenAllowed: /^PASS +Screen and input access/m.test(bridgeReport)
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
        visible: root.controller.view === "pointer"
        width: parent.width

        SettingRow {
            stacked: true
            title: qsTr("Speed")
            hint: qsTr("How fast Highdive's arrow travels. The work is no slower.")

            Choice {
                width: parent.width
                label: qsTr("Pointer speed")
                value: root.cfg.pointer_speed
                options: root.speeds
                onPicked: id => root.controller.apply({ pointer_speed: id })
            }
        }
    }

    SettingsSection {
        visible: root.controller.view === "keyboard"
        width: parent.width

        HoldToTalk {
            controller: root.controller
        }

        ShortcutRow {
            title: qsTr("Open the text box")
            value: root.cfg.type_hotkey
            taken: root.cfg.talk_hotkey
            onRecorded: keys => root.controller.apply({ type_hotkey: keys })
        }

        SwitchRow {
            title: qsTr("Stop with Escape")
            hint: root.doubleEscapeOn ? qsTr("Press it twice quickly, in any app.") : qsTr("Off: stop Highdive with the Stop button on the bar.")
            checked: root.doubleEscapeOn
            onToggled: root.toggleDoubleEscape()
        }
    }

    SettingsSection {
        visible: root.gnomeWayland && root.controller.view === "permissions"
        width: parent.width

        SettingRow {
            visible: root.gnomeWayland
            title: qsTr("See your windows")
            hint: root.extensionProblem !== "" ? root.extensionProblem : root.bridgeChecking ? qsTr("Checking…") : root.bridgeReport === "" ? qsTr("Highdive needs its GNOME extension to see windows.")
                : root.extensionReport.replace(/\n +/g, " ")
                    // The button is right here.
                    .replace(/Press Log out under Permissions in Settings, or .*/g, qsTr("Log out and in once. Save your work first. Highdive opens again by itself."))
                    .replace(/ Press (Turn on|Allow) under Permissions in Settings, or .*/g, "")
                   .replace(/^(PASS|INFO|SKIP) +/gm, "").replace(/^FAIL +/gm, qsTr("Not ready: "))
            hintColor: root.bridgeChecking || root.bridgeReport === "" || !/^(FAIL|Could not)/m.test(root.extensionReport) ? "#8f96a4" : "#ffbe6b"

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
                : root.screenAllowed ? qsTr("Allowed.")
                : root.bridgeReport.includes("Cannot check the saved") ? qsTr("Could not check it. Press Check to try again.")
                : qsTr("Your desktop asks you. Allow screen, pointer and keyboard, and let it be remembered.")
            hintColor: !root.allowing && root.allowProblem !== "" ? "#ff8f8a" : "#8f96a4"

            SettingsButton {
                label: root.allowing ? qsTr("Cancel") : root.screenAllowed ? qsTr("Allow again…") : qsTr("Allow…")
                // The next thing to press, once the extension is on.
                kind: !root.allowing && !root.screenAllowed && root.bridgeReport !== "" && root.extensionStep === "" ? "primary" : "secondary"
                Accessible.name: root.allowing ? qsTr("Cancel screen access") : qsTr("Allow screen and input access")
                onClicked: root.allowScreen()
            }
        }
    }

    SettingsSection {
        visible: root.linux && root.controller.view === "permissions"
        width: parent.width

        SwitchRow {
            title: qsTr("See buttons and text in apps")
            hint: root.switching === "on" ? qsTr("Turning on…") : root.switching === "off" ? qsTr("Turning off…")
                : root.controlsProblem !== "" ? root.controlsProblem
                : root.controlsListed === "" ? root.controlsAsked ? qsTr("Could not check whether this is on.") : qsTr("Checking…")
                : qsTr("Apps such as Firefox then tell Highdive what their buttons and links are called. Turns on your desktop's accessibility support. Restart open apps after it.")
            hintColor: root.controlsProblem !== "" ? "#ff8f8a" : "#8f96a4"
            checked: root.controlsListed === "on"
            onToggled: if (root.controlsListed !== "" || root.controlsAsked) root.switchControls(checked ? "off" : "on")
        }
    }
}
