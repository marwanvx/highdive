pragma ComponentBehavior: Bound
import QtQuick

// The level of the voice, newest on the right. It is spatial, not reading order, so Arabic does not mirror it.
// A quiet room still shows a low ridge, so the bar never looks dead while it listens.
Item {
    id: wave
    // 0 to 1, oldest first.
    property var samples: []
    property color color: "white"
    property real unit: 1
    property bool reduced: false
    readonly property real bar: 3 * unit
    readonly property real gap: 2 * unit

    implicitWidth: samples.length * (bar + gap) - gap
    implicitHeight: 24 * unit
    LayoutMirroring.enabled: false
    LayoutMirroring.childrenInherit: true
    Accessible.ignored: true

    Repeater {
        model: wave.samples.length
        delegate: Rectangle {
            id: column
            required property int index
            // Tallest in the middle, so it reads as one soft ridge.
            readonly property real ridge: 0.45 + 0.55 * Math.sin(Math.PI * (index + 0.5) / wave.samples.length)
            x: index * (wave.bar + wave.gap)
            width: wave.bar
            height: Math.max(wave.bar, (wave.samples[index] ?? 0) * ridge * wave.height)
            y: (wave.height - height) / 2
            radius: width / 2
            color: wave.color
            opacity: 0.5 + 0.5 * ridge
            Behavior on height {
                enabled: !wave.reduced
                NumberAnimation { duration: 90; easing.type: Easing.OutQuad }
            }
        }
    }
}
