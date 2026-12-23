pragma ComponentBehavior: Bound
import QtQuick

// The bar: a round pill that grows downward into a sheet with the same radius for replies, recent turns and
// approvals. It only draws; Bar.qml owns the state and puts the pill in a window as big as the pill is.
Item {
    id: pill
    property string phase: "Idle"
    property real unit: 1
    property bool reduced: false
    property bool contrast: false
    property var labels: ({})
    // The current step, one short line.
    property list<string> milestones: []
    property int current: 0
    property bool queued: false
    property bool fullPlan: false
    onPlannedChanged: if (!planned) fullPlan = false
    readonly property bool planned: current > 0 && current <= milestones.length && approval === ""
    property string step
    property string transcript
    property string reply
    property list<string> history: []
    // What the agent wants to do, in words; empty when nothing waits for the user.
    property string approval
    // Buttons answer only a moment after the prompt appeared, so a click meant for the app below is not an answer.
    property bool armed: false
    property bool typing: false
    property bool voice: false
    property bool voiceReady: false
    property bool voiceFailed: false
    signal microphone
    property bool open: false
    property var samples: []
    property real level: 0
    property real maxWidth: 400
    property color textColor: "#f5f8ff"
    property color surfaceColor: "#161c26"
    property int subtitleSize: 17
    readonly property bool hovered: hover.hovered
    signal stop
    signal type
    signal settings
    signal carryOn
    signal allow
    signal deny

    readonly property color accent: contrast ? "#ffe34d" : "#46d4c4"
    readonly property color tone: phase === "Paused" ? "#ffc247"
        : phase === "Error" ? "#ff7a70"
        : phase === "Done" ? "#6bdc8f" : accent
    readonly property color ink: contrast ? "#000000" : "#0b1116"
    readonly property color faint: Qt.rgba(textColor.r, textColor.g, textColor.b, 0.72)
    readonly property real margin: 7 * unit
    readonly property real headHeight: Math.round(50 * unit)
    readonly property real sheetWidth: Math.min(maxWidth, Math.round(388 * unit))
    readonly property bool busy: phase === "Listening" || phase === "Thinking" || phase === "Acting"
        || phase === "Speaking" || phase === "Paused" || phase === "Waiting"
    readonly property bool floating: open && (phase === "Acting" || phase === "Thinking")
    readonly property real separation: floating ? 6 * unit : 0

    // The width the header needs: mark, words, buttons.
    readonly property real headWidth: 2 * margin + orb.width + 10 * unit + words.implicitWidth
        + 10 * unit + trailing.implicitWidth
    readonly property real wanted: Math.min(maxWidth, Math.max(Math.round(320 * unit), headWidth,
                                            open || typing ? sheetWidth : 0))
    width: wanted
    height: headHeight + separation + (open ? Math.round(body.implicitHeight + 22 * unit) : 0)

    Behavior on width {
        enabled: !pill.reduced
        NumberAnimation { duration: 320; easing.type: Easing.OutCubic }
    }
    Behavior on height {
        enabled: !pill.reduced
        NumberAnimation { duration: 320; easing.type: Easing.OutCubic }
    }

    HoverHandler { id: hover }

    Rectangle {
        id: surface
        width: parent.width
        height: pill.floating ? pill.headHeight : parent.height
        // A pill while it is one line, the same radius family once it is a sheet.
        radius: Math.min(height / 2, 25 * pill.unit)
        color: pill.surfaceColor
        border.color: pill.contrast ? "#ffffff" : pill.busy || pill.hovered || pill.typing ? "#76b4ed" : "#557aa3"
        border.width: pill.contrast ? Math.max(2, Math.round(2 * pill.unit)) : Math.max(1, Math.round(1.6 * pill.unit))

        // No blur is on offer to a Qt client, so the glass is a flat colour with a faint sheen and a light edge.
        Rectangle {
            anchors.fill: parent
            anchors.margins: 1
            radius: parent.radius - 1
            visible: !pill.contrast
            gradient: Gradient {
                GradientStop { position: 0; color: Qt.rgba(0.51, 0.66, 1, 0.30) }
                GradientStop { position: 0.60; color: Qt.rgba(0.51, 0.48, 1, pill.open && !pill.floating ? 0 : 0.09) }
            }
        }
    }

    Item {
        id: head
        width: parent.width
        height: pill.headHeight

        Orb {
            id: orb
            anchors.left: parent.left
            anchors.leftMargin: 11 * pill.unit
            anchors.verticalCenter: parent.verticalCenter
            phase: pill.phase
            tone: pill.tone
            ink: pill.ink
            level: pill.level
            unit: pill.unit
            reduced: pill.reduced
        }

        // Words and the voice: the pill grows to fit them.
        MouseArea {
            anchors.left: parent.left
            anchors.right: trailing.left
            height: parent.height
            cursorShape: Qt.PointingHandCursor
            enabled: !pill.busy
            onClicked: pill.type()
        }

        Row {
            id: words
            anchors.left: orb.right
            anchors.leftMargin: 10 * pill.unit
            anchors.verticalCenter: parent.verticalCenter
            spacing: 10 * pill.unit

            Text {
                id: label
                anchors.verticalCenter: parent.verticalCenter
                width: Math.min(implicitWidth, Math.max(0, pill.width - trailing.width - orb.width - 2 * pill.margin - 24 * pill.unit))
                text: pill.phase === "Listening" ? pill.labels.listening
                    : pill.phase === "Thinking" ? pill.labels.thinking
                    : pill.phase === "Acting" ? (pill.step || pill.labels.working)
                    : pill.phase === "Speaking" ? pill.labels.speaking
                    : pill.phase === "Paused" ? pill.labels.paused
                    : pill.phase === "Error" ? pill.labels.error
                    : pill.phase === "Partial" ? pill.labels.partialResult
                    : pill.phase === "Done" ? pill.labels.done
                    : pill.phase === "Question" ? pill.labels.answer
                    : pill.phase === "Waiting" ? pill.labels.waiting
                    : pill.voice ? (pill.voiceReady ? pill.labels.micOn : pill.labels.micStarting)
                    : pill.voiceFailed ? pill.labels.micError
                    : pill.labels.ask
                textFormat: Text.PlainText
                elide: Text.ElideRight
                color: pill.phase === "Idle" ? pill.faint : pill.textColor
                font.pixelSize: Math.round(14 * pill.unit)
                font.weight: Font.Medium
                Accessible.role: Accessible.StaticText
                Accessible.name: text

                SequentialAnimation on opacity {
                    running: pill.phase === "Thinking" && !pill.reduced && pill.visible
                    loops: Animation.Infinite
                    NumberAnimation { from: 1; to: 0.5; duration: 650; easing.type: Easing.InOutSine }
                    NumberAnimation { from: 0.5; to: 1; duration: 650; easing.type: Easing.InOutSine }
                    onStopped: label.opacity = 1
                }
                // One short shake when something went wrong, then still.
                transform: Translate { id: nudge }
                SequentialAnimation {
                    id: shake
                    NumberAnimation { target: nudge; property: "x"; to: -4 * pill.unit; duration: 60 }
                    NumberAnimation { target: nudge; property: "x"; to: 4 * pill.unit; duration: 90 }
                    NumberAnimation { target: nudge; property: "x"; to: 0; duration: 60 }
                }
            }

            Waveform {
                anchors.verticalCenter: parent.verticalCenter
                visible: pill.phase === "Listening" || pill.phase === "Speaking"
                samples: pill.samples
                color: pill.tone
                unit: pill.unit
                reduced: pill.reduced
            }

            BarButton {
                anchors.verticalCenter: parent.verticalCenter
                visible: pill.phase === "Paused"
                label: pill.labels.carryOn
                strong: true
                tone: pill.tone
                ink: pill.ink
                textColor: pill.textColor
                unit: pill.unit
                reduced: pill.reduced
                onClicked: pill.carryOn()
            }
        }

        Row {
            id: trailing
            anchors.right: parent.right
            anchors.rightMargin: pill.margin
            anchors.verticalCenter: parent.verticalCenter
            spacing: 6 * pill.unit

            BarButton {
                visible: !pill.busy
                glyph: "settings"
                label: ""
                Accessible.name: pill.labels.settings
                textColor: pill.textColor
                unit: pill.unit
                reduced: pill.reduced
                onClicked: pill.settings()
            }

            BarButton {
                visible: !pill.busy || (pill.phase === "Acting" || pill.phase === "Thinking"
                    || pill.phase === "Waiting") && !pill.queued
                glyph: pill.typing ? "close" : "keyboard"
                Accessible.name: pill.labels.type
                textColor: pill.textColor
                unit: pill.unit
                reduced: pill.reduced
                onClicked: pill.type()
            }

            BarButton {
                visible: !pill.busy || pill.voice
                glyph: "mic"
                strong: pill.voice
                tone: pill.accent
                ink: pill.ink
                textColor: pill.textColor
                unit: pill.unit
                reduced: pill.reduced
                Accessible.name: pill.voice ? pill.labels.endMic : pill.labels.startMic
                onClicked: pill.microphone()
            }

            BarButton {
                visible: pill.busy
                glyph: "stop"
                label: ""
                Accessible.name: pill.labels.stop
                strong: true
                tone: pill.textColor
                ink: pill.surfaceColor
                textColor: pill.textColor
                unit: pill.unit
                reduced: pill.reduced
                onClicked: pill.stop()
            }
        }
    }

    onPhaseChanged: if (phase === "Error" && !reduced) shake.restart()

    Item {
        id: sheet
        y: pill.headHeight + pill.separation
        width: parent.width
        height: Math.max(0, parent.height - y)
        opacity: pill.open ? 1 : 0
        visible: opacity > 0.01
        Behavior on opacity {
            enabled: !pill.reduced
            NumberAnimation { duration: 200; easing.type: Easing.OutQuad }
        }

        Rectangle {
            visible: pill.floating
            anchors.fill: parent
            radius: 17 * pill.unit
            color: pill.surfaceColor
            border.color: pill.contrast ? pill.textColor : "#45516a"
        }

        Rectangle {
            visible: !pill.floating
            x: pill.margin * 2
            width: parent.width - 4 * pill.margin
            height: 1
            color: Qt.rgba(pill.textColor.r, pill.textColor.g, pill.textColor.b, 0.14)
        }

        Column {
            id: body
            x: pill.margin * 2
            y: 12 * pill.unit
            width: parent.width - 4 * pill.margin
            spacing: 8 * pill.unit

            Repeater {
                model: !pill.busy && pill.approval === "" ? pill.history : []
                delegate: Text {
                    required property string modelData
                    width: body.width
                    text: modelData
                    color: pill.faint
                    font.pixelSize: Math.round(13 * pill.unit)
                    textFormat: Text.PlainText
                    elide: Text.ElideRight
                    maximumLineCount: 1
                }
            }

            Text {
                visible: pill.approval === "" && text.length > 0
                width: body.width
                text: pill.transcript
                textFormat: Text.PlainText
                color: pill.textColor
                opacity: 0.8
                font.pixelSize: Math.round(pill.subtitleSize * pill.unit)
                elide: Text.ElideLeft
                maximumLineCount: 1
            }

            Text {
                visible: pill.approval === "" && text.length > 0
                width: body.width
                text: pill.reply
                textFormat: Text.PlainText
                color: pill.textColor
                font.pixelSize: Math.round(pill.subtitleSize * pill.unit)
                wrapMode: Text.Wrap
                maximumLineCount: 4
                elide: Text.ElideRight
            }

            Column {
                visible: pill.planned
                width: body.width
                spacing: 7 * pill.unit

                Row {
                    width: parent.width
                    spacing: 4 * pill.unit
                    Repeater {
                        model: pill.planned ? pill.milestones.length : 0
                        delegate: Rectangle {
                            required property int index
                            width: (body.width + 4 * pill.unit) / Math.max(1, pill.milestones.length) - 4 * pill.unit
                            height: 3 * pill.unit
                            radius: height / 2
                            color: index < pill.current ? pill.tone : pill.faint
                            opacity: index < pill.current ? 1 : 0.28
                        }
                    }
                }
                Item {
                    width: parent.width
                    height: Math.max(26 * pill.unit, planLabel.implicitHeight)
                    Accessible.role: Accessible.Button
                    Accessible.name: pill.labels.planDetails
                    Accessible.onPressAction: pill.fullPlan = !pill.fullPlan
                    Text {
                        id: planLabel
                        anchors.left: parent.left
                        anchors.verticalCenter: parent.verticalCenter
                        width: parent.width - 26 * pill.unit
                        text: pill.planned ? pill.current + " / " + pill.milestones.length + "   ·   " + pill.milestones[pill.current - 1] : ""
                        color: pill.tone
                        font.pixelSize: Math.round(14 * pill.unit)
                        font.weight: Font.DemiBold
                        textFormat: Text.PlainText
                        wrapMode: Text.Wrap
                        maximumLineCount: 2
                        elide: Text.ElideRight
                    }
                    Glyph {
                        anchors.right: parent.right
                        anchors.verticalCenter: parent.verticalCenter
                        kind: "expand"
                        color: pill.tone
                        size: 18 * pill.unit
                        rotation: pill.fullPlan ? 180 : 0
                        Behavior on rotation {
                            enabled: !pill.reduced
                            NumberAnimation { duration: 160; easing.type: Easing.OutQuad }
                        }
                    }
                    MouseArea {
                        anchors.fill: parent
                        cursorShape: Qt.PointingHandCursor
                        onClicked: pill.fullPlan = !pill.fullPlan
                    }
                }
                Repeater {
                    model: pill.planned && pill.fullPlan ? pill.milestones : []
                    delegate: Text {
                        required property int index
                        required property string modelData
                        width: body.width
                        text: (index + 1) + "   " + modelData
                        textFormat: Text.PlainText
                        color: index + 1 === pill.current ? pill.tone : pill.textColor
                        font.pixelSize: Math.round(14 * pill.unit)
                        wrapMode: Text.Wrap
                        maximumLineCount: 2
                        elide: Text.ElideRight
                    }
                }
            }

            Text {
                visible: pill.queued && pill.approval === ""
                text: pill.labels.queued
                color: pill.faint
                font.pixelSize: Math.round(13 * pill.unit)
                textFormat: Text.PlainText
            }

            // The question: what is about to happen, the exact words, the way out first.
            Column {
                id: ask
                visible: pill.approval !== ""
                width: body.width
                spacing: 8 * pill.unit

                Text {
                    width: ask.width
                    text: pill.labels.allowTitle
                    textFormat: Text.PlainText
                    color: pill.textColor
                    font.pixelSize: Math.round(16 * pill.unit)
                    font.weight: Font.DemiBold
                }

                Rectangle {
                    width: ask.width
                    height: detail.implicitHeight + 18 * pill.unit
                    radius: 12 * pill.unit
                    color: Qt.rgba(pill.textColor.r, pill.textColor.g, pill.textColor.b, 0.08)
                    // Whatever is on screen is untrusted: plain text, never markup.
                    Text {
                        id: detail
                        x: 10 * pill.unit
                        y: 9 * pill.unit
                        width: parent.width - 20 * pill.unit
                        text: pill.approval
                        textFormat: Text.PlainText
                        wrapMode: Text.Wrap
                        maximumLineCount: 5
                        elide: Text.ElideRight
                        color: pill.textColor
                        font.pixelSize: Math.round(14 * pill.unit)
                    }
                }

                Row {
                    spacing: 8 * pill.unit
                    readonly property real each: (ask.width - spacing) / 2
                    BarButton {
                        width: parent.each
                        label: pill.labels.deny
                        ringed: true
                        ready: pill.armed
                        textColor: pill.textColor
                        unit: pill.unit
                        reduced: pill.reduced
                        onClicked: pill.deny()
                    }
                    BarButton {
                        width: parent.each
                        label: pill.labels.allow
                        strong: true
                        tone: pill.accent
                        ink: pill.ink
                        ready: pill.armed
                        textColor: pill.textColor
                        unit: pill.unit
                        reduced: pill.reduced
                        onClicked: pill.allow()
                    }
                }

                Row {
                    visible: pill.voice && pill.voiceReady
                    spacing: 6 * pill.unit
                    Glyph {
                        anchors.verticalCenter: parent.verticalCenter
                        kind: "mic"
                        size: 14 * pill.unit
                        color: pill.faint
                    }
                    Text {
                        anchors.verticalCenter: parent.verticalCenter
                        text: pill.labels.hint
                        textFormat: Text.PlainText
                        color: pill.faint
                        font.pixelSize: Math.round(13 * pill.unit)
                    }
                }
            }
        }
    }
}
