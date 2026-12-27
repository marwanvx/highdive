import QtQuick

// The key held to talk. The voice page and the page of shortcuts show this one setting.
ShortcutRow {
    property var controller
    title: qsTr("Hold to talk")
    value: controller.config.talk_hotkey
    note: controller.config.voice_model === "" ? qsTr("Voice is off. Turn it on under Voice and microphone.") : ""
    onRecorded: keys => controller.apply({ talk_hotkey: keys })
}
