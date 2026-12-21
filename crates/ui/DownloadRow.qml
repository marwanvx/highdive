import QtQuick

// One thing `highdive setup` can fetch: installed, or its size with a Download button, progress,
// Cancel and why it failed. Nothing is fetched before the button is pressed.
Column {
    id: row
    property string name
    property bool installed: false
    property double bytes: 0
    // The arguments after `highdive setup`, and what is known about that download now.
    property var command: []
    property var jobs: ({})
    readonly property var job: jobs[JSON.stringify(command)] || ({})
    readonly property bool running: job.running === true
    readonly property string problem: job.problem || ""
    readonly property real fraction: job.total > 0 ? Math.min(1, job.done / job.total) : 0
    signal start(var command)
    signal cancel(var command)

    width: parent ? parent.width : 320
    spacing: 6

    Flow {
        width: parent.width
        spacing: 10

        Text {
            height: 36
            verticalAlignment: Text.AlignVCenter
            text: row.running ? qsTr("%1 · %2 %").arg(row.name).arg(Math.floor(row.fraction * 100))
                  : row.installed ? qsTr("%1 · Installed").arg(row.name)
                  : qsTr("%1 · %2 MB").arg(row.name).arg(Math.max(1, Math.round(row.bytes / 1000000)))
            color: row.installed ? "#8ef0d2" : "#c9d5e5"
            font.pixelSize: 13
            textFormat: Text.PlainText
        }

        SettingsButton {
            visible: row.running || !row.installed
            label: row.running ? qsTr("Cancel") : qsTr("Download")
            Accessible.name: qsTr("%1 %2").arg(label).arg(row.name)
            onClicked: row.running ? row.cancel(row.command) : row.start(row.command)
        }
    }

    Rectangle {
        visible: row.running
        width: parent.width
        height: 4
        radius: 2
        color: "#243850"
        Accessible.role: Accessible.ProgressBar
        Accessible.name: qsTr("Downloading %1").arg(row.name)

        Rectangle {
            width: parent.width * row.fraction
            height: parent.height
            radius: 2
            color: "#63e6be"
        }
    }

    Text {
        visible: row.problem !== "" && !row.running
        width: parent.width
        text: row.problem
        color: "#ff9a9a"
        font.pixelSize: 13
        wrapMode: Text.Wrap
        textFormat: Text.PlainText
    }
}
