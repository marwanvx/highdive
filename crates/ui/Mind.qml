import QtQuick

// Highdive's body: about a thousand dots that take the shape of what it is doing, moved on the
// graphics card. It draws only while something changes; settled, it costs nothing.
// The idea of an orb made of dots comes from thinking-orbs by Jakub Antalik (MIT).
ShaderEffect {
    id: mind
    property string shape: "idle"
    // The order is the one mind.vert knows them by.
    readonly property var shapes: ["idle", "listen", "think", "act", "ask", "done", "wrong", "type", "read", "click", "scroll", "open"]
    // Shapes that mean work in progress keep moving; the others come to rest.
    property bool busy: false
    property bool reduced: false
    // Whoever shows it moves the clock.
    property bool driven: false
    property color light: "#ffffff"

    property real clock: 0
    property real since: -10
    property real shapeA: 0
    property real shapeB: 0
    readonly property real age: reduced ? 10 : clock - since
    property real low: 0
    property real mid: 0
    property real high: 0
    property size cells: Qt.size(36, 30)
    property size area: Qt.size(width, height)

    function take() { shapeA = shapeB; shapeB = Math.max(0, shapes.indexOf(shape)); since = clock }
    onShapeChanged: take()
    Component.onCompleted: { take(); shapeA = shapeB }

    mesh: GridMesh { resolution: Qt.size(71, 59) }
    vertexShader: "shaders/mind.vert.qsb"
    fragmentShader: "shaders/mind.frag.qsb"

    // Where shaders cannot run, one plain mark in the same light.
    Rectangle {
        visible: GraphicsInfo.api === GraphicsInfo.Software
        anchors.centerIn: parent
        width: parent.width * (mind.shape === "listen" ? 0.36 + 0.24 * mind.low : 0.5)
        height: width
        radius: width / 2
        color: mind.light
        Glyph {
            anchors.centerIn: parent
            visible: mind.shape === "done" || mind.shape === "wrong"
            kind: mind.shape === "done" ? "check" : "close"
            size: parent.width * 0.7
            color: "#08090c"
        }
    }

    FrameAnimation {
        running: !mind.driven && mind.visible && !mind.reduced && (mind.busy || mind.age < 2.2)
        onTriggered: mind.clock += Math.min(0.033, frameTime)
    }
}
