import QtQuick

// The part of the bar that takes clicks. The bar itself lets every click through to the app below,
// so the buttons are a small window of their own, shown only when there is something to press.
Window {
    id: controls
    property bool working: false
    signal stop

    flags: Qt.FramelessWindowHint | Qt.X11BypassWindowManagerHint
         | Qt.WindowStaysOnTopHint | Qt.WindowDoesNotAcceptFocus
    color: "transparent"
    // One pixel around the row so the buttons' borders are not cut off.
    width: row.implicitWidth + 2
    height: row.implicitHeight + 2
    visible: working

    Row {
        id: row
        x: 1
        y: 1
        spacing: 8

        BarButton {
            label: qsTr("Stop")
            onClicked: controls.stop()
        }
    }
}
