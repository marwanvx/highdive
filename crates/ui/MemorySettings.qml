pragma ComponentBehavior: Bound
import QtQuick
import Highdive

// What Highdive remembers about the user: whether it may, and every memory, to change or delete.
Column {
    id: root
    property var controller

    width: parent ? parent.width : 640
    spacing: 22
    visible: controller.view === "memory"

    property var memories: []
    property string problem: ""
    property string file: ""
    property int maxChars: 300
    // The memory being edited, 0 for none, and its draft: a reload keeps both.
    property int editing: 0
    property string draft: ""
    property bool confirming: false
    readonly property bool on: controller.config.memory

    function load() {
        const all = JSON.parse(prefs.memories())
        problem = all.problem
        file = all.file
        maxChars = all.max_chars
        memories = all.memories
        if (!memories.some(m => m.id === editing)) editing = 0
    }
    // Every change answers with why it was refused, or nothing.
    function done(why) {
        if (why !== "") {
            controller.showProblem(why)
            return false
        }
        controller.clearProblem()
        controller.celebrate()
        load()
        return true
    }
    // The control that was used is gone or hidden: keyboard focus goes to the row now in its place.
    function stay(index) {
        Qt.callLater(() => {
            const row = list.itemAt(Math.min(index, list.count - 1))
            if (row) row.focusEdit()
            else root.forceActiveFocus()
        })
    }
    function save(index) {
        if (draft === "" || !done(prefs.editMemory(editing, draft))) return
        editing = 0
        stay(index)
    }

    onVisibleChanged: {
        confirming = false
        if (visible) load()
    }
    Connections {
        target: root.controller
        function onReloaded() { if (root.visible) root.load() }
        // A task may have saved one while this window was behind.
        function onActiveChanged() { if (root.visible && root.controller.active) root.load() }
    }

    Preferences { id: prefs }

    SettingsSection {
        width: parent.width

        SwitchRow {
            title: qsTr("Memory")
            hint: root.on ? qsTr("It may remember facts you tell it, and asks you each time.")
                : qsTr("Off: nothing is saved or sent. What is listed below stays until you delete it.")
            checked: root.on
            onToggled: root.controller.apply({ memory: root.on ? "false" : "true" })
        }
        SettingRow {
            stacked: true
            title: qsTr("What is kept, and where")
            hint: qsTr("Short facts and preferences you approve, in a file on this computer that only your user account can read. It is not encrypted. While memory is on, they are sent to your chosen AI provider with each conversation. Delete one or all here.\n%1").arg(root.file)
        }
    }

    Notice {
        visible: root.problem !== ""
        width: parent.width
        tone: "danger"
        title: qsTr("Memories could not be read")
        text: root.problem
    }

    SettingsSection {
        visible: root.problem === ""
        width: parent.width
        title: qsTr("Remembered")

        SettingRow {
            visible: root.memories.length === 0
            title: qsTr("Nothing yet")
            hint: root.on ? qsTr("Tell it something to remember about you.") : ""
        }

        Repeater {
            id: list
            model: root.memories

            SettingRow {
                id: memory
                required property var modelData
                required property int index
                readonly property bool open: root.editing === modelData.id
                function focusEdit() { change.forceActiveFocus() }

                stacked: true
                title: open ? qsTr("Edit memory") : modelData.text
                hint: open ? "" : qsTr("Saved %1").arg(new Date(modelData.saved * 1000).toLocaleDateString(Qt.locale("en_GB"), "d MMM yyyy"))

                TextBox {
                    id: editor
                    visible: memory.open
                    width: parent.width
                    label: qsTr("Memory text")
                    invalid: text.replace(/[\ud800-\udbff][\udc00-\udfff]/g, "x").length > root.maxChars
                    onVisibleChanged: if (visible) { text = root.draft; focusText() }
                    Component.onCompleted: if (visible) text = root.draft
                    onTextChanged: if (visible) root.draft = text
                    onSubmitted: root.save(memory.index)
                }
                Text {
                    visible: memory.open && editor.invalid
                    width: parent.width
                    text: qsTr("At most %1 characters.").arg(root.maxChars)
                    color: "#ff8f8a"
                    font.pixelSize: 12
                    textFormat: Text.PlainText
                    Accessible.role: Accessible.AlertMessage
                    Accessible.name: text
                }

                Row {
                    spacing: 8
                    SettingsButton {
                        visible: memory.open
                        label: qsTr("Save")
                        kind: "primary"
                        enabled: root.draft.trim() !== "" && !editor.invalid
                        onClicked: root.save(memory.index)
                    }
                    SettingsButton {
                        visible: memory.open
                        label: qsTr("Cancel")
                        onClicked: {
                            root.editing = 0
                            root.controller.clearProblem()
                            root.stay(memory.index)
                        }
                    }
                    SettingsButton {
                        id: change
                        visible: !memory.open
                        label: qsTr("Edit")
                        Accessible.name: qsTr("Edit memory: %1").arg(memory.modelData.text)
                        onClicked: {
                            root.draft = memory.modelData.text
                            root.editing = memory.modelData.id
                        }
                    }
                    SettingsButton {
                        visible: !memory.open
                        label: qsTr("Delete")
                        Accessible.name: qsTr("Delete memory: %1").arg(memory.modelData.text)
                        kind: "danger"
                        onClicked: {
                            const at = memory.index
                            if (root.done(prefs.deleteMemory(memory.modelData.id))) root.stay(at)
                        }
                    }
                }
            }
        }
    }

    SettingsButton {
        id: wipe
        visible: !root.confirming && (root.memories.length > 0 || root.problem !== "")
        anchors.horizontalCenter: parent.horizontalCenter
        label: qsTr("Delete all")
        Accessible.name: qsTr("Delete all memories")
        kind: "danger"
        onClicked: root.confirming = true
    }

    SettingsSection {
        visible: root.confirming
        width: parent.width

        ConfirmRow {
            visible: root.confirming
            title: qsTr("Delete all memories?")
            hint: qsTr("This cannot be undone.")
            action: qsTr("Delete them all")
            onCancelled: {
                root.confirming = false
                wipe.forceActiveFocus()
            }
            onConfirmed: {
                root.confirming = false
                if (root.done(prefs.clearMemories())) root.stay(0)
            }
        }
    }
}
