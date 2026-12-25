import QtQuick

// One thing `highdive setup` can fetch, with its size. The button fills while it downloads and then stops it.
// Nothing is fetched before it is pressed.
SettingRow {
    id: row
    property string name
    // Why it is worth it, shown before the size.
    property string why
    property double bytes: 0
    // The arguments after `highdive setup`, and what is known about that download now.
    property var command: []
    property var jobs: ({})
    readonly property var job: jobs[JSON.stringify(command)] || ({})
    readonly property bool running: job.running === true
    readonly property string problem: running || !job.problem ? "" : job.problem.charAt(0).toUpperCase() + job.problem.slice(1)
    readonly property real fraction: job.total > 0 ? Math.min(1, job.done / job.total) : 0
    property string size
    signal start(var command)
    signal cancel(var command)

    title: name
    hint: problem !== "" ? problem : running ? qsTr("%1 % of %2").arg(Math.floor(fraction * 100)).arg(size)
        : why !== "" ? qsTr("%1 · %2").arg(why).arg(size) : size
    hintColor: problem !== "" ? "#ff8f8a" : "#8f96a4"

    SettingsButton {
        width: 104
        label: row.running ? qsTr("Cancel") : row.problem !== "" ? qsTr("Try again") : qsTr("Download")
        fraction: row.running ? row.fraction : 0
        Accessible.name: qsTr("%1 %2").arg(label).arg(row.name)
        onClicked: row.running ? row.cancel(row.command) : row.start(row.command)
    }
}
