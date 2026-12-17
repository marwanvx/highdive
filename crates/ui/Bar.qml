import QtQuick
import Highdive

Window {
    id: bar
    title: "Highdive"
    flags: Qt.FramelessWindowHint | Qt.X11BypassWindowManagerHint
         | Qt.WindowStaysOnTopHint | Qt.WindowDoesNotAcceptFocus | Qt.WindowTransparentForInput
    color: "transparent"
    width: Math.min(Screen.width - 32, Math.max(180, Math.ceil(label.implicitWidth) + 70))
    height: Math.max(52, Math.ceil(label.implicitHeight) + 24)
    x: (Screen.width - width) / 2
    y: Screen.height - height - 90
    visible: activeSession || hold.running || statusState !== "" || typing
    // The text box is open: the bar stays up beside it.
    property bool typing: false
    property bool activeSession: false
    property string transcript
    property bool completed
    property bool retry
    // What the agent is doing: working, done, failed or question. Empty when it is quiet.
    property string statusState
    property string statusText
    // The prompt waiting for the user: Allow and Deny answer this one action, and only while it is open.
    property real approvalId: 0
    // The subtitle look from config.toml, kept up to date by the daemon's status lines.
    property color subtitleColor: "#f5f8ff"
    property color subtitleBackground: "#161c26"
    property int subtitleSize: 17

    BarControls {
        id: controls
        shown: bar.visible
        working: bar.statusState === "working"
        approvalId: bar.approvalId
        // Beside the bar, never over it: separate windows with no window manager stack in map order.
        x: bar.x + bar.width + 8
        y: bar.y + (bar.height - height) / 2
        onType: bar.typing = true
        onSettings: daemon.openPage("settings")
        onStop: daemon.stop()
        onAllow: bar.answer(true)
        onDeny: bar.answer(false)
    }

    BarInput {
        visible: bar.typing
        textColor: bar.subtitleColor
        background: bar.subtitleBackground
        x: bar.x + (bar.width - width) / 2
        y: bar.y - height - 12
        onSubmitted: function(text) {
            bar.typing = false
            daemon.submit(text)
        }
        onDismissed: bar.typing = false
    }

    Status {
        id: daemon
        Component.onCompleted: subscribe()
        onDisconnected: Qt.quit()
        // The type shortcut (or `highdive type`) opens the box from idle: the bar comes up with it.
        onOpened: function(page) {
            if (page === "text") bar.typing = true
        }
        onListening: function(active) {
            bar.activeSession = active
            if (active) hold.stop()
        }
        onStyle: function(color, background, size) {
            bar.subtitleColor = color
            bar.subtitleBackground = background
            bar.subtitleSize = size
        }
        onApproval: function(id, text) {
            bar.approvalId = id
        }
        onStatus: function(text, state) {
            bar.statusText = text
            bar.statusState = state
            if (state === "working") settle.stop()
            else settle.restart()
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

    function answer(yes) {
        daemon.answer(approvalId, yes)
        approvalId = 0
    }

    Timer {
        id: settle
        interval: 8000
        onTriggered: bar.statusState = ""
    }

    Timer {
        id: hold
        interval: 3000
        onTriggered: bar.transcript = ""
    }

    Rectangle {
        anchors.fill: parent
        radius: height / 2
        color: bar.subtitleBackground
        border.color: "#465263"
        Rectangle {
            x: 20
            anchors.verticalCenter: parent.verticalCenter
            width: 10
            height: 10
            radius: 5
            color: bar.statusState === "working" ? "#ffd485"
                 : bar.statusState === "done" ? "#63e6be"
                 : bar.statusState === "failed" ? "#ff8a8a"
                 : bar.statusState === "question" ? "#c9a7ff"
                 : !hold.running ? "#7ebfff" : bar.retry ? "#ff9d7a" : bar.completed ? "#63e6be" : "#ffd485"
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
            font.pixelSize: bar.subtitleSize
            color: bar.subtitleColor
            textFormat: Text.PlainText
            elide: Text.ElideRight
            text: bar.statusState !== "" ? bar.statusText :
                  bar.typing && !hold.running && !bar.activeSession ? "Type your request" :
                  !hold.running ? "Listening…" :
                  bar.retry ? (bar.transcript === "" ? "Please repeat that" : "Heard: " + bar.transcript + " — say it again") :
                  (bar.completed ? "Done ✓" : "Didn't catch that") + "   " + bar.transcript
        }
    }
}
