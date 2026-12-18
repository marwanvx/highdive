pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Shapes

// The mark on the bar: a soft disc whose motion says what the agent is doing. Listening and speaking swell
// with the level, thinking breathes, acting turns a ring, done settles in with a tick.
Item {
    id: orb
    property string phase: "Idle"
    property color tone: "#46d4c4"
    property color ink: "#0b1116"
    // 0 to 1
    property real level: 0
    property real unit: 1
    property bool reduced: false
    readonly property bool swells: phase === "Listening" || phase === "Speaking"

    implicitWidth: 28 * unit
    implicitHeight: 28 * unit
    Accessible.ignored: true

    Rectangle {
        anchors.centerIn: parent
        width: orb.width * (orb.swells ? 1.2 + 0.44 * orb.level : 1.35)
        height: width
        radius: width / 2
        color: orb.tone
        opacity: orb.swells ? 0.3 : 0.16
        Behavior on width {
            enabled: !orb.reduced
            NumberAnimation { duration: 120; easing.type: Easing.OutQuad }
        }
    }

    // Translucent folded lobes catch the edge of the core as the level rises.
    Item {
        anchors.fill: parent
        scale: orb.swells && !orb.reduced ? 0.94 + 0.15 * orb.level : 1
        Behavior on scale { NumberAnimation { duration: 100 } }
        Repeater {
            model: 6
            delegate: Item {
                required property int index
                anchors.fill: parent
                rotation: index * 60
                Rectangle {
                    x: 4 * orb.unit
                    y: -5 * orb.unit
                    width: 17 * orb.unit
                    height: 25 * orb.unit
                    radius: width / 2
                    rotation: 30
                    color: parent.index % 2 ? orb.tone : "#659bff"
                    opacity: 0.9
                }
            }
        }
        RotationAnimator on rotation {
            running: orb.phase === "Thinking" && !orb.reduced && orb.visible
            from: 0
            to: 360
            duration: 4200
            loops: Animation.Infinite
        }
    }

    Rectangle {
        id: disc
        anchors.fill: parent
        radius: width / 2
        gradient: Gradient {
            GradientStop { position: 0; color: Qt.lighter(orb.tone, 1.08) }
            GradientStop { position: 1; color: orb.tone }
        }

        SequentialAnimation on opacity {
            running: orb.phase === "Thinking" && !orb.reduced && orb.visible
            loops: Animation.Infinite
            NumberAnimation { from: 1; to: 0.45; duration: 650; easing.type: Easing.InOutSine }
            NumberAnimation { from: 0.45; to: 1; duration: 650; easing.type: Easing.InOutSine }
            onStopped: disc.opacity = 1
        }

        Glyph {
            anchors.centerIn: parent
            visible: kind !== ""
            size: 15 * orb.unit
            color: orb.ink
            kind: orb.phase === "Paused" ? "pause"
                : orb.phase === "Error" ? "warn"
                : orb.phase === "Done" ? "check"
                : orb.swells ? "mic" : "dive"
        }

        ScaleAnimator on scale {
            id: pop
            running: false
            from: 0.6
            to: 1
            duration: 300
            easing.type: Easing.OutCubic
        }
    }

    onPhaseChanged: if (phase === "Done" && !reduced) pop.restart()

    // The ring that turns while the agent works.
    Shape {
        anchors.centerIn: parent
        width: orb.width + 8 * orb.unit
        height: width
        visible: orb.phase === "Acting"
        // CurveRenderer needs Qt 6.6; Ubuntu 24.04 ships 6.4, where the property does not exist.
        Component.onCompleted: if (Shape.CurveRenderer !== undefined) preferredRendererType = Shape.CurveRenderer
        ShapePath {
            strokeColor: orb.tone
            strokeWidth: 2 * orb.unit
            fillColor: "transparent"
            capStyle: ShapePath.RoundCap
            PathAngleArc {
                centerX: orb.width / 2 + 4 * orb.unit
                centerY: centerX
                radiusX: orb.width / 2 + 2 * orb.unit
                radiusY: radiusX
                startAngle: 0
                sweepAngle: orb.reduced ? 360 : 110
            }
        }
        RotationAnimator on rotation {
            running: orb.phase === "Acting" && !orb.reduced && orb.visible
            from: 0
            to: 360
            duration: 1100
            loops: Animation.Infinite
        }
    }
}
