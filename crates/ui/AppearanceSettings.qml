pragma ComponentBehavior: Bound
import QtQuick

// How replies look, shown on a real one, and whether they are spoken. A few pairs that are always readable; any
// other can be asked for in words ("yellow text on navy") and then shows here as the user's own.
Column {
    id: root
    property var controller
    // The VoiceSettings page, which knows what a spoken reply still needs.
    property var voice
    readonly property var cfg: controller.config
    readonly property var pairs: [
        { name: qsTr("Night"), color: "#f5f8ff", background: "#161c26" },
        { name: qsTr("Black"), color: "#ffffff", background: "#000000" },
        { name: qsTr("Sun"), color: "#ffe14d", background: "#0b1f4d" },
        { name: qsTr("Paper"), color: "#161c26", background: "#ffffff" }
    ]
    function chosen(pair) {
        return pair.color === String(cfg.subtitle_color).toLowerCase() && pair.background === String(cfg.subtitle_background).toLowerCase()
    }
    readonly property var shown: pairs.some(chosen) ? pairs
        : pairs.concat([{ name: qsTr("Yours"), color: String(cfg.subtitle_color).toLowerCase(), background: String(cfg.subtitle_background).toLowerCase() }])

    function resize(by) {
        const next = Math.max(14, Math.min(48, cfg.subtitle_size + by))
        if (next !== cfg.subtitle_size) controller.apply({ subtitle_size: String(next) })
    }

    visible: controller.view === "replies"
    width: parent ? parent.width : 640
    spacing: 22

    // As big as it will be on the screen.
    Rectangle {
        width: parent.width
        height: 132
        radius: 18
        clip: true
        gradient: Gradient {
            GradientStop { position: 0; color: "#33486f" }
            GradientStop { position: 1; color: "#1b2136" }
        }
        Accessible.role: Accessible.StaticText
        Accessible.name: qsTr("What a reply looks like")

        Rectangle {
            anchors.centerIn: parent
            width: sample.width + 2 * root.cfg.subtitle_size
            height: sample.height + root.cfg.subtitle_size
            radius: Math.min(height / 2, 22)
            color: root.cfg.subtitle_background
            Behavior on color { enabled: !root.controller.reduced; ColorAnimation { duration: 160 } }
            Text {
                id: sample
                anchors.centerIn: parent
                width: Math.min(implicitWidth, root.width - 32 - 2 * root.cfg.subtitle_size)
                text: qsTr("Done, it is saved.")
                color: root.cfg.subtitle_color
                font.pixelSize: root.cfg.subtitle_size
                elide: Text.ElideRight
                textFormat: Text.PlainText
            }
        }
    }

    SettingsSection {
        width: parent.width

        SettingRow {
            stacked: true
            title: qsTr("Colours")

            Row {
                id: swatches
                width: parent.width
                spacing: 8

                Repeater {
                    model: root.shown
                    delegate: Item {
                        id: tile
                        required property var modelData
                        readonly property bool current: root.chosen(modelData)
                        readonly property bool ring: activeFocus && Window.window !== null && Window.window.byKeys === true
                        function pick() { if (!current) root.controller.apply({ subtitle_color: modelData.color, subtitle_background: modelData.background }) }
                        width: (swatches.width - 8 * (root.shown.length - 1)) / root.shown.length
                        height: 70
                        activeFocusOnTab: true
                        Accessible.role: Accessible.RadioButton
                        Accessible.name: modelData.name
                        Accessible.checkable: true
                        Accessible.checked: current
                        Accessible.onPressAction: pick()
                        Keys.onReturnPressed: pick()
                        Keys.onSpacePressed: pick()

                        Rectangle {
                            width: parent.width
                            height: 46
                            radius: 13
                            color: tile.modelData.background
                            border.width: tile.current || tile.ring ? 2 : 1
                            border.color: tile.ring ? "#8cc4ff" : tile.current ? "#f2f4f8" : over.containsMouse ? "#6b7280" : "#343945"
                            Text {
                                anchors.centerIn: parent
                                text: "Aa"
                                color: tile.modelData.color
                                font { pixelSize: 17; weight: Font.DemiBold }
                            }
                        }
                        Text {
                            y: 52
                            width: parent.width
                            horizontalAlignment: Text.AlignHCenter
                            text: tile.modelData.name
                            color: tile.current ? "#f2f4f8" : "#8f96a4"
                            font.pixelSize: 12
                            textFormat: Text.PlainText
                        }
                        MouseArea {
                            id: over
                            anchors.fill: parent
                            hoverEnabled: true
                            cursorShape: Qt.PointingHandCursor
                            onClicked: { tile.forceActiveFocus(); tile.pick() }
                        }
                    }
                }
            }
        }

        SettingRow {
            title: qsTr("Text size")

            Stepper {
                label: qsTr("Text size")
                value: root.cfg.subtitle_size
                from: 14
                to: 48
                onStepped: by => root.resize(by * 2)
            }
        }
    }

    SettingsSection {
        width: parent.width

        SwitchRow {
            visible: !fetch.visible
            title: qsTr("Spoken replies")
            hint: root.voice.speakingNeeds !== "" ? root.voice.speakingNeeds : qsTr("Highdive also reads its replies aloud.")
            enabled: root.voice.canSpeak
            checked: root.cfg.spoken_replies && root.voice.canSpeak
            onToggled: root.controller.apply({ spoken_replies: root.cfg.spoken_replies ? "false" : "true" })
        }

        // Windows has voices of its own, added in its settings.
        SettingRow {
            visible: Qt.platform.os === "windows"
            title: qsTr("Windows voices")
            hint: qsTr("Add one under Settings > Time & language > Speech.")

            SettingsButton {
                label: qsTr("Open")
                Accessible.name: qsTr("Open Windows speech settings")
                onClicked: Qt.openUrlExternally("ms-settings:speech")
            }
        }

        // Only the voice is missing: fetching it is how they are turned on.
        DownloadRow {
            id: fetch
            visible: root.voice.voiceless && root.voice.speakingNeeds === ""
            name: qsTr("Spoken replies")
            why: qsTr("Needs a voice")
            bytes: root.voice.languageRow ? root.voice.languageRow.voice.bytes : 0
            size: root.controller.sizeText(bytes)
            command: ["voice", "download", "tts", root.voice.languageInfo.language]
            jobs: root.voice.jobs
            onStart: command => {
                if (!root.cfg.spoken_replies) root.controller.apply({ spoken_replies: "true" })
                root.voice.startDownload(command)
            }
            onCancel: command => root.voice.cancelDownload(command)
        }
    }

    Text {
        x: 16
        width: parent.width - 32
        text: qsTr("On the screen, drag a reply to move it, and roll the wheel over it to change its size.")
        color: "#7d8593"
        font.pixelSize: 12
        lineHeight: 1.2
        wrapMode: Text.Wrap
        textFormat: Text.PlainText
    }
}
