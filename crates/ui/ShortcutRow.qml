import QtQuick

// A keyboard shortcut: click it, then press the keys. Nobody has to know how one is spelled.
SettingRow {
    id: row
    property string value
    // The keys of the other shortcut, which cannot do both.
    property string taken
    property bool recording: false
    // What is held down while the keys are being pressed.
    property var held: []
    property string refusal
    // Said under the title while no keys are being pressed.
    property string note
    signal recorded(string shortcut)

    // What a Windows keyboard prints where the names in config.toml differ.
    readonly property var printed: Qt.platform.os === "windows" ? ({ "Super": "Win", "Return": "Enter", "BackSpace": "Backspace",
        "Escape": "Esc", "Prior": "Page Up", "Page_Up": "Page Up", "Next": "Page Down", "Page_Down": "Page Down",
        "Left": "←", "Up": "↑", "Right": "→", "Down": "↓" }) : ({})
    function cap(name) { return printed[name.trim()] ?? name.trim() }

    hint: recording ? refusal !== "" ? refusal : qsTr("Press the new keys, or Escape to keep the old ones.") : note
    hintColor: refusal !== "" ? "#ffbe6b" : "#8f96a4"

    function start() { held = []; refusal = ""; recording = true }

    function modifiers(event) {
        const out = []
        // Pressing a modifier does not yet count it as held.
        for (const [bit, key, name] of [[Qt.MetaModifier, Qt.Key_Meta, "Super"], [Qt.ControlModifier, Qt.Key_Control, "Ctrl"],
                                        [Qt.AltModifier, Qt.Key_Alt, "Alt"], [Qt.ShiftModifier, Qt.Key_Shift, "Shift"]])
            if (event.modifiers & bit || event.key === key || (name === "Super" && (event.key === Qt.Key_Super_L || event.key === Qt.Key_Super_R)))
                out.push(name)
        return out
    }

    // The name the desktop knows a key by; "" for one that cannot be used.
    function keyName(key) {
        if ((key >= Qt.Key_A && key <= Qt.Key_Z) || (key >= Qt.Key_0 && key <= Qt.Key_9)) return String.fromCharCode(key)
        if (key >= Qt.Key_F1 && key <= Qt.Key_F12) return "F" + (key - Qt.Key_F1 + 1)
        return ({ [Qt.Key_Space]: "Space", [Qt.Key_Return]: "Return", [Qt.Key_Home]: "Home", [Qt.Key_End]: "End",
                  [Qt.Key_Insert]: "Insert", [Qt.Key_Delete]: "Delete" })[key] || ""
    }

    function take(event) {
        const modifier = [Qt.Key_Meta, Qt.Key_Super_L, Qt.Key_Super_R, Qt.Key_Control, Qt.Key_Alt, Qt.Key_AltGr, Qt.Key_Shift]
        held = modifiers(event)
        if (event.isAutoRepeat || modifier.includes(event.key)) return
        if (event.key === Qt.Key_Escape) { recording = false; return }
        const name = keyName(event.key)
        if (name === "") { refusal = qsTr("That key cannot be used. Try a letter, a number, Space or F1 to F12."); return }
        // On its own such a key would be taken from every app.
        if (!/^F\d/.test(name) && !held.some(m => m !== "Shift")) { refusal = Qt.platform.os === "windows" ? qsTr("Hold Ctrl, Alt or the Windows key as well.") : qsTr("Hold Ctrl, Alt or Super as well."); return }
        const keys = held.concat([name]).join("+")
        if (keys.toLowerCase() === taken.toLowerCase()) { refusal = qsTr("Those keys are already the other shortcut."); return }
        recording = false
        recorded(keys)
    }

    Rectangle {
        id: box
        readonly property bool ring: activeFocus && Window.window !== null && Window.window.byKeys === true
        implicitWidth: Math.max(keys.implicitWidth + 16, row.recording ? 120 : 0)
        implicitHeight: 36
        radius: 12
        color: row.recording ? "#08090c" : press.containsMouse ? "#262a33" : "#1a1d25"
        border.width: row.recording || ring ? 2 : 0
        border.color: "#8cc4ff"
        activeFocusOnTab: true
        Accessible.role: Accessible.Button
        Accessible.name: row.title
        Accessible.description: row.value.split("+").map(row.cap).join("+")
        Accessible.onPressAction: { forceActiveFocus(); row.start() }
        onActiveFocusChanged: if (!activeFocus) row.recording = false
        // While it listens, no key means anything else, not even Escape or Tab.
        Keys.onShortcutOverride: event => event.accepted = row.recording
        Keys.onPressed: event => {
            if (row.recording) row.take(event)
            else if (event.key === Qt.Key_Return || event.key === Qt.Key_Space) row.start()
            else return
            event.accepted = true
        }
        Keys.onReleased: event => {
            if (!row.recording) return
            row.held = []
            event.accepted = true
        }

        Row {
            id: keys
            anchors.centerIn: parent
            spacing: 4
            Repeater {
                model: row.recording ? row.held : row.value.split("+")
                delegate: Rectangle {
                    required property string modelData
                    width: Math.max(26, face.implicitWidth + 14)
                    height: 24
                    radius: 7
                    color: "#333844"
                    Text {
                        id: face
                        anchors.centerIn: parent
                        text: row.cap(parent.modelData)
                        color: "#f2f4f8"
                        font.pixelSize: 12
                        font.weight: Font.Medium
                        textFormat: Text.PlainText
                    }
                }
            }
        }
        Text {
            anchors.centerIn: parent
            visible: row.recording && row.held.length === 0
            text: qsTr("Press keys…")
            color: "#8f96a4"
            font.pixelSize: 13
        }

        MouseArea {
            id: press
            anchors.fill: parent
            hoverEnabled: true
            cursorShape: Qt.PointingHandCursor
            onClicked: { box.forceActiveFocus(); row.start() }
        }
    }
}
