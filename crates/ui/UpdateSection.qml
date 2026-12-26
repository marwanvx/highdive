import QtQuick
import Highdive

// Which version this is, and a newer one: looked for once a day, fetched in the background and installed when
// the user says so, because installing ends what Highdive is doing.
SettingsSection {
    id: section
    required property var controller
    readonly property bool automatic: controller.config.update_automatically
    property var found: ({})
    property bool asked: false
    property bool checking: false
    property string problem
    // "" or what runs now: "download" · "install".
    property string running
    property real fraction: 0
    readonly property bool newer: found.newer === true
    // Said once by the bar, when an update waits for the user.
    signal ready(string version)

    function check(byHand) {
        if (checking || running !== "") return
        asked = byHand
        checking = true
        problem = ""
        prefs.checkUpdate()
    }
    function run(what) {
        if (running !== "") return
        running = what
        fraction = 0
        problem = ""
        prefs.download("update", JSON.stringify(["update", what]))
    }

    Preferences {
        id: prefs
        onUpdateChecked: function(report, why) {
            section.checking = false
            // A computer that is offline once a day is no news.
            if (why !== "") section.problem = section.asked ? why.replace(/^highdive: /, "") : ""
            else section.found = JSON.parse(report)
            if (why !== "" || !section.newer || !section.automatic) return
            if (section.found.downloaded) section.ready(section.found.latest)
            else section.run("download")
        }
        onDownloadProgress: (id, done, total) => section.fraction = total > 0 ? Math.min(1, done / total) : 0
        onDownloadFinished: function(id, why) {
            const what = section.running
            section.running = ""
            section.problem = why
            if (why !== "") return
            if (what === "download") {
                section.found = Object.assign({}, section.found, { downloaded: true })
                section.ready(section.found.latest)
            } else if (Qt.platform.os !== "windows") {
                // On Windows the installer ends this copy and starts the new one.
                prefs.relaunch()
                section.controller.leave()
            }
        }
    }

    // The first look waits until the start is over.
    Timer {
        interval: 60 * 1000
        running: section.automatic && section.found.packaged !== false
        repeat: true
        onTriggered: { interval = 24 * 3600 * 1000; section.check(false) }
    }

    SettingRow {
        title: section.newer ? qsTr("Highdive %1 is available").arg(section.found.latest) : qsTr("Updates")
        hintColor: section.problem !== "" ? "#ff8f8a" : "#8f96a4"
        hint: section.problem !== "" ? section.problem.charAt(0).toUpperCase() + section.problem.slice(1)
            : section.running === "download" ? qsTr("Downloading, %1 %").arg(Math.floor(section.fraction * 100))
            : section.running === "install" ? qsTr("Installing. Highdive then starts again.")
            : section.checking ? qsTr("Checking…")
            : section.found.packaged === false ? qsTr("Version %1, built from source: update it with git").arg(section.found.current)
            : section.newer ? qsTr("You have %1").arg(section.found.current)
            : section.found.current ? qsTr("Version %1 is the newest").arg(section.found.current) : ""

        SettingsButton {
            label: section.newer ? qsTr("Install") : qsTr("Check for updates")
            kind: section.newer ? "primary" : "secondary"
            enabled: !section.checking && section.running === ""
            Accessible.name: section.newer ? qsTr("Install Highdive %1").arg(section.found.latest) : label
            onClicked: section.newer ? section.run("install") : section.check(true)
        }
    }
    SwitchRow {
        visible: section.found.packaged !== false
        title: qsTr("Update automatically")
        hint: qsTr("Looks once a day and downloads. You choose when to install.")
        checked: section.automatic
        onToggled: section.controller.apply({ update_automatically: section.automatic ? "false" : "true" })
    }
}
