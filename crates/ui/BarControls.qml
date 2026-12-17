import QtQuick

// The part of the bar that takes clicks. The bar itself lets every click through to the app below,
// so the buttons are a small window of their own, shown only when there is something to press.
Window {
    id: controls
    title: "Highdive controls"
    // The bar is up: the text box button is there whenever it is.
    property bool shown: false
    property bool working: false
    // The prompt waiting for the user; 0 when there is none.
    property real approvalId: 0
    signal type
    signal settings
    signal stop
    signal allow
    signal deny

    flags: Qt.FramelessWindowHint | Qt.X11BypassWindowManagerHint
         | Qt.WindowStaysOnTopHint | Qt.WindowDoesNotAcceptFocus
    color: "transparent"
    // One pixel around the row so the buttons' borders are not cut off.
    width: row.implicitWidth + 2
    height: row.implicitHeight + 2
    visible: shown

    Row {
        id: row
        x: 1
        y: 1
        spacing: 8

        BarButton {
            visible: controls.approvalId !== 0
            label: qsTr("Allow")
            tone: "#63e6be"
            onClicked: controls.allow()
        }

        BarButton {
            visible: controls.approvalId !== 0
            label: qsTr("Deny")
            onClicked: controls.deny()
        }

        BarButton {
            label: qsTr("Type")
            tone: "#7ebfff"
            onClicked: controls.type()
        }

        BarButton {
            label: qsTr("Settings")
            tone: "#c9a7ff"
            onClicked: controls.settings()
        }

        BarButton {
            visible: controls.working || controls.approvalId !== 0
            label: qsTr("Stop")
            onClicked: controls.stop()
        }
    }
}
