import QtQuick

// The user's own words on how to work and answer. Kept in config.toml and saved only on request.
Column {
    id: root
    property var controller

    width: parent ? parent.width : 640
    spacing: 22
    visible: controller.view === "instructions"

    readonly property string saved: controller.config.custom_instructions
    readonly property int length: editor.text.replace(/[\ud800-\udbff][\udc00-\udfff]/g, "x").length
    readonly property int over: length - controller.maxInstructions
    readonly property bool changed: editor.text !== saved
    property bool confirming: false
    // What the editor was last filled with: an unsaved draft is never replaced.
    property string filled: ""

    function fill() {
        if (editor.text === filled) editor.text = saved
        filled = saved
    }
    // A button that disables or hides itself would drop keyboard focus, so it goes back to the editor.
    function save() {
        if (changed && over <= 0 && controller.apply({ custom_instructions: editor.text })) editor.focusText()
    }
    function clear() {
        confirming = false
        if (controller.apply({ custom_instructions: "" })) editor.text = filled = ""
        editor.focusText()
    }

    Connections {
        target: root.controller
        function onReloaded() { root.fill() }
    }
    Component.onCompleted: fill()
    onVisibleChanged: confirming = false

    SettingsSection {
        width: parent.width

        SettingRow {
            stacked: true
            title: qsTr("How should it work and answer?")
            hint: qsTr("Sent to your chosen AI provider with every conversation, from your next request. Changing them starts a new conversation. They never change what needs your approval.")

            TextBox {
                id: editor
                width: parent.width
                lowest: 140
                label: qsTr("Custom instructions")
                placeholder: qsTr("For example: keep answers short, and write dates as day, month, year.")
                invalid: root.over > 0
                onSubmitted: root.save()
            }

            Text {
                width: parent.width
                text: root.over > 0 ? qsTr("%1 characters too long. Shorten it to save.").arg(root.over)
                    : (root.changed ? qsTr("Not saved yet. ") : "")
                        + qsTr("%1 of %2 characters").arg(root.length).arg(root.controller.maxInstructions)
                color: root.over > 0 ? "#ff8f8a" : "#8f96a4"
                font.pixelSize: 12
                wrapMode: Text.Wrap
                textFormat: Text.PlainText
                Accessible.role: root.over > 0 ? Accessible.AlertMessage : Accessible.StaticText
                Accessible.name: text
            }

            Row {
                spacing: 8
                SettingsButton {
                    label: qsTr("Save")
                    Accessible.name: qsTr("Save custom instructions")
                    kind: "primary"
                    enabled: root.changed && root.over <= 0
                    onClicked: root.save()
                }
                SettingsButton {
                    label: qsTr("Clear")
                    Accessible.name: qsTr("Clear custom instructions")
                    kind: "danger"
                    enabled: root.saved !== "" || editor.text !== ""
                    onClicked: root.confirming = true
                }
            }
        }

        ConfirmRow {
            visible: root.confirming
            title: qsTr("Clear your custom instructions?")
            action: qsTr("Clear them")
            onCancelled: {
                root.confirming = false
                editor.focusText()
            }
            onConfirmed: root.clear()
        }
    }
}
