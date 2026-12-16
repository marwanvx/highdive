import QtQuick
import Highdive

Window {
    id: bar
    title: "Highdive"
    flags: Qt.FramelessWindowHint | Qt.X11BypassWindowManagerHint
         | Qt.WindowStaysOnTopHint | Qt.WindowDoesNotAcceptFocus | Qt.WindowTransparentForInput
    color: "transparent"
    width: Math.min(Screen.width - 32, Math.max(180, Math.ceil(label.implicitWidth) + 70))
    height: 52
    x: (Screen.width - width) / 2
    y: Screen.height - height - 90
    visible: activeSession || hold.running
    property bool activeSession: false
    property string transcript
    property bool completed
    property bool retry

    Status {
        Component.onCompleted: subscribe()
        onDisconnected: Qt.quit()
        onListening: function(active) {
            bar.activeSession = active
            if (active) hold.stop()
        }
        onHeard: function(text, done) {
            bar.transcript = text
            bar.completed = done
            bar.retry = false
            hold.restart()
        }
        onRetry: function(text) {
            bar.transcript = text
            bar.completed = false
            bar.retry = true
            hold.restart()
        }
    }

    Timer {
        id: hold
        interval: 3000
        onTriggered: bar.transcript = ""
    }

    Rectangle {
        anchors.fill: parent
        radius: height / 2
        color: "#161c26"
        border.color: "#465263"
        Rectangle {
            x: 20
            anchors.verticalCenter: parent.verticalCenter
            width: 10
            height: 10
            radius: 5
            color: !hold.running ? "#7ebfff" : bar.retry ? "#ff9d7a" : bar.completed ? "#63e6be" : "#ffd485"
        }
        Text {
            id: label
            anchors {
                left: parent.left
                leftMargin: 42
                right: parent.right
                rightMargin: 22
                verticalCenter: parent.verticalCenter
            }
            font.pixelSize: 17
            color: "#f5f8ff"
            textFormat: Text.PlainText
            elide: Text.ElideRight
            text: !hold.running ? "Listening…" :
                  bar.retry ? (bar.transcript === "" ? "Please repeat that" : "Heard: " + bar.transcript + " — say it again") :
                  (bar.completed ? "Done ✓" : "Didn't catch that") + "   " + bar.transcript
        }
    }
}
