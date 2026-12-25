import QtQuick

// The question before something that cannot be undone. Focus starts on the way out.
SettingRow {
    id: row
    property string action
    signal confirmed
    signal cancelled

    stacked: true
    onVisibleChanged: if (visible) keep.forceActiveFocus()

    Row {
        spacing: 8
        SettingsButton {
            id: keep
            label: qsTr("Cancel")
            onClicked: row.cancelled()
        }
        SettingsButton {
            label: row.action
            kind: "danger"
            onClicked: row.confirmed()
        }
    }
}
