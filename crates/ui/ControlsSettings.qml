import QtQuick
import Highdive

// The pointer, the keys, and the check of the GNOME extension.
Column {
    id: root
    property var controller

    width: parent ? parent.width : 640
    spacing: 22
    visible: controller.view === "controls"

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
            hint: root.bridgeChecking ? qsTr("Checking…") : root.bridgeReport !== "" ? root.bridgeReport
                : qsTr("Highdive needs its GNOME extension to see windows.")

            SettingsButton {
                label: qsTr("Check")
                Accessible.name: qsTr("Check the GNOME extension")
                enabled: !root.bridgeChecking
                onClicked: root.checkBridge()
            }
        }
    }
}
