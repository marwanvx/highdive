pragma ComponentBehavior: Bound
import QtQuick
import Highdive

Window {
    id: bar
    title: "Highdive"
    flags: Qt.FramelessWindowHint | Qt.X11BypassWindowManagerHint
         | Qt.WindowStaysOnTopHint | Qt.WindowDoesNotAcceptFocus | Qt.WindowTransparentForInput
    color: "transparent"
    width: Math.min(Screen.width - controls.width - 32, expanded ? 580 : 205)
    height: panel.implicitHeight + 20
    x: Math.round((Screen.width - width - controls.width - 8) / 2)
    y: Screen.height - height - 12
    visible: activeSession || expanded || typing
    property bool typing: false
    property bool activeSession: false
    property string phase: "Idle"
    property int peak: 0
    property string transcript
    property string reply
    property string progress
    property list<string> history: []
    readonly property bool expanded: phase !== "Idle" || settle.running || approvalId !== 0

    function begin() {
        if (reply && transcript) {
            // Isolate each side so mixed Arabic and English keep their punctuation.
            const start = String.fromCharCode(0x2068)
            const end = String.fromCharCode(0x2069)
            const turn = start + transcript + end + "   ·   " + start + reply + end
            history = history.length ? [history[history.length - 1], turn] : [turn]
        }
        reply = ""
        progress = ""
        transcript = ""
        settle.stop()
    }

    // The prompt waiting for the user: Allow and Deny answer this one action, and only while it is open.
    property real approvalId: 0
    // The subtitle look from config.toml, kept up to date by the daemon's status lines.
    property color subtitleColor: "#f5f8ff"
    property color subtitleBackground: "#161c26"
    property int subtitleSize: 17

    BarControls {
        id: controls
        shown: bar.visible
        working: bar.phase !== "Idle" && bar.phase !== "Listening"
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
            if (!active && bar.phase === "Listening") bar.phase = "Idle"
        }
        onStyle: function(color, background, size) {
            bar.subtitleColor = color
            bar.subtitleBackground = background
            bar.subtitleSize = size
        }
        onApproval: function(id, text) {
            bar.approvalId = id
        }
        onPush: function(down) {
            silence.stop()
            if (down) bar.begin()
            bar.peak = 0
            bar.phase = down ? "Listening" : "Thinking"
            if (!down) silence.restart()
        }
        onLevel: function(percent) { bar.peak = percent }
        onPartial: function(text) { bar.transcript = text }
        onSpeaking: function(active) {
            if (active && bar.reply) bar.phase = "Speaking"
            else if (!active && bar.phase === "Speaking") {
                bar.phase = "Idle"
                settle.restart()
            }
        }
        onStatus: function(text, state) {
            silence.stop()
            if (state === "working") {
                bar.phase = "Acting"
                bar.progress = text.split(" ")[0]
            } else {
                bar.phase = "Idle"
                bar.progress = ""
                bar.reply = text
                settle.restart()
            }
        }
        onHeard: function(text, done) {
            silence.stop()
            bar.begin()
            bar.transcript = text
            bar.phase = done ? "Idle" : "Thinking"
            if (done) settle.restart()
        }
        onRetry: function(text) {
            silence.stop()
            bar.begin()
            bar.transcript = text
            bar.reply = qsTr("Please repeat that")
            bar.phase = "Idle"
            settle.restart()
        }
    }

    function answer(yes) {
        daemon.answer(approvalId, yes)
        approvalId = 0
    }

    Timer { id: settle; interval: 8000 }
    Timer {
        id: silence
        interval: 5000
        onTriggered: if (bar.phase === "Thinking") bar.phase = "Idle"
    }

    Rectangle {
        anchors.fill: parent
        radius: 16
        color: bar.subtitleBackground
        border.color: "#465263"
        Column {
            id: panel
            x: 16
            y: 10
            width: parent.width - 32
            spacing: 3
            Row {
                spacing: 10
                Rectangle {
                    anchors.verticalCenter: parent.verticalCenter
                    width: 12
                    height: 12
                    radius: 6
                    color: bar.phase === "Listening" ? "#63e6be"
                         : bar.phase === "Thinking" ? "#ffd485"
                         : bar.phase === "Acting" ? "#ff9d7a"
                         : bar.phase === "Speaking" ? "#c9a7ff" : "#7ebfff"
                }
                Text {
                    text: bar.phase + (bar.progress ? "  ·  " + bar.progress : "")
                    textFormat: Text.PlainText
                    font.pixelSize: 15
                    font.bold: true
                    color: bar.subtitleColor
                }
                Rectangle {
                    visible: bar.phase === "Listening"
                    anchors.verticalCenter: parent.verticalCenter
                    width: 90
                    height: 6
                    radius: 3
                    color: "#465263"
                    Rectangle {
                        width: parent.width * bar.peak / 100
                        height: parent.height
                        radius: 3
                        color: "#63e6be"
                    }
                }
            }
            Repeater {
                model: bar.expanded ? bar.history : []
                delegate: Text {
                    required property string modelData
                    text: modelData
                    width: panel.width
                    color: bar.subtitleColor
                    opacity: 0.72
                    font.pixelSize: 14
                    textFormat: Text.PlainText
                    elide: Text.ElideRight
                    maximumLineCount: 1
                }
            }
            Text {
                visible: bar.expanded && text.length > 0
                width: panel.width
                text: bar.transcript
                textFormat: Text.PlainText
                color: bar.subtitleColor
                opacity: 0.86
                font.pixelSize: bar.subtitleSize
                elide: Text.ElideLeft
                maximumLineCount: 1
            }
            Text {
                visible: bar.expanded && text.length > 0
                width: panel.width
                text: bar.reply
                textFormat: Text.PlainText
                color: bar.subtitleColor
                font.pixelSize: bar.subtitleSize
                wrapMode: Text.Wrap
                maximumLineCount: 3
                elide: Text.ElideRight
            }
        }
    }
}
