import QtQuick

// A yes or no. The whole row can be clicked; the switch itself is the tab stop.
SettingRow {
    id: row
    property bool checked
    signal toggled

    Toggle {
        checked: row.checked
        label: row.title
        description: row.hint
        onToggled: row.toggled()
    }

    // Beside the switch, which handles its own clicks.
    MouseArea {
        parent: row
        width: row.width - 70
        height: row.height
        cursorShape: Qt.PointingHandCursor
        onClicked: row.toggled()
    }
}
