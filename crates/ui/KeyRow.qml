import QtQuick

// An API key: paste it and connect, or, once it is saved, only the way to remove it. The key is never shown again.
SettingRow {
    id: row
    property bool saved: false
    // Offered beside a saved key too, when that one was refused.
    property bool wanted: !saved
    property bool busy: false
    property string problem
    property string placeholder: qsTr("Paste your key")
    // Where the provider says how to get one.
    property string helpPage
    // False where another button on the page saves the key.
    property bool connects: true
    readonly property alias text: field.text
    signal save(string key)
    signal remove

    function clear() { field.text = "" }
    function send() { if (!busy && field.text.trim() !== "") save(field.text) }

    title: qsTr("API key")
    hint: problem !== "" ? problem : saved ? Qt.platform.os === "windows" ? qsTr("Saved in Windows Credential Manager") : qsTr("Saved in your system keyring") : ""
    hintColor: problem !== "" ? "#ff8f8a" : "#8f96a4"
    stacked: true

    Item {
        visible: row.wanted
        width: parent.width
        implicitHeight: 40

        Field {
            id: field
            width: parent.width - (connect.visible ? connect.width + 8 : 0)
            secret: true
            label: qsTr("API key")
            placeholder: row.placeholder
            onAccepted: row.send()
        }
        SettingsButton {
            id: connect
            visible: row.connects
            x: parent.width - width
            height: 40
            label: row.busy ? qsTr("Connecting…") : qsTr("Connect")
            kind: "primary"
            enabled: !row.busy && field.text.trim() !== ""
            onClicked: row.send()
        }
    }

    SettingsButton {
        parent: row
        visible: !row.saved && row.helpPage !== ""
        x: row.width - width - 16
        // Above the field, which is shown with it.
        y: 6
        height: 30
        label: qsTr("Get a key")
        onClicked: Qt.openUrlExternally(row.helpPage)
    }

    // Level with the title.
    SettingsButton {
        parent: row
        visible: row.saved
        x: row.width - width - 6
        y: 9
        label: qsTr("Remove")
        kind: "danger"
        enabled: !row.busy
        onClicked: row.remove()
    }
}
