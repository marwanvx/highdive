import QtQuick
import Qt.labs.platform as Platform

// The icon beside the desktop's other small icons. Where there is no tray it stays hidden, and Qt's own module
// being absent only leaves it out (Pill loads this file through a Loader).
Item {
    id: tray
    property var labels: ({})
    property bool voice: false
    signal show
    signal microphone
    signal settings
    signal quit

    Platform.SystemTrayIcon {
        visible: available
        tooltip: "Highdive"
        icon.source: "qrc:/qt/qml/Highdive/tray.png"
        // A left click where the desktop sends one (KDE, Windows); GNOME opens the menu.
        onActivated: reason => { if (reason === Platform.SystemTrayIcon.Trigger) tray.show() }
        menu: Platform.Menu {
            Platform.MenuItem { text: tray.labels.type ?? ""; onTriggered: tray.show() }
            Platform.MenuItem { text: tray.voice ? tray.labels.endMic ?? "" : tray.labels.startMic ?? ""; onTriggered: tray.microphone() }
            Platform.MenuItem { text: tray.labels.settings ?? ""; onTriggered: tray.settings() }
            Platform.MenuSeparator {}
            Platform.MenuItem { text: tray.labels.quit ?? ""; onTriggered: tray.quit() }
        }
    }
}
