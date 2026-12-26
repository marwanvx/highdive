import QtQuick

// The logo a new install shows once, in a window of its own, before the setup guide. It closes by itself; a click or
// a key closes it sooner. Everything follows from the one clock.
Window {
    id: splash
    title: "Highdive welcome"
    property bool reduced: false
    signal ended
    // Apart from `visible`, which a desktop may not grant: the setup opens either way.
    property bool playing: false

    width: Math.round(Math.min(640, Screen.width * 0.8))
    height: Math.round(width * 540 / 960)
    flags: Qt.SplashScreen | Qt.FramelessWindowHint
    color: "transparent"
    visible: false

    // Less motion, or no shaders: only the finished logo.
    readonly property bool still: reduced || stage.plain
    readonly property real leaves: 3.1
    property real clock: 0
    readonly property real t: still ? leaves : clock

    function play() {
        x = Screen.virtualX + Math.round((Screen.width - width) / 2)
        y = Screen.virtualY + Math.round((Screen.height - height) / 2)
        playing = true
        visible = true
        raise()
        requestActivate()
    }
    function end() {
        if (!playing) return
        playing = false
        visible = false
        ended()
    }
    onClosing: end()

    // 0 to 1 between two moments, and the ways to go there.
    function part(from, to) { return Math.max(0, Math.min(1, (t - from) / (to - from))) }
    function soft(from, to) { return 1 - Math.pow(1 - part(from, to), 4) }
    function mix(a, b, k) { return a + (b - a) * k }
    // A knock that swings out.
    function knock(at) { return t < at ? 0 : Math.exp(-(t - at) * 7) * Math.cos((t - at) * 22) }

    FrameAnimation {
        running: splash.playing
        // A slow computer plays it slower instead of skipping.
        onTriggered: {
            splash.clock += Math.min(0.033, frameTime)
            if (splash.clock > splash.leaves + 0.35) splash.end()
        }
    }
    // Where no frames come, the setup must still open.
    Timer { interval: 9000; running: splash.playing; onTriggered: splash.end() }

    Item {
        id: stage
        readonly property bool plain: GraphicsInfo.api === GraphicsInfo.Software
        width: 960
        height: 540
        scale: splash.width / width
        transformOrigin: Item.TopLeft
        focus: true
        Keys.onPressed: splash.end()
        opacity: Math.min(1, splash.clock / 0.25) * (1 - Math.max(0, Math.min(1, (splash.clock - splash.leaves) / 0.3)))

        Rectangle { visible: !light.visible; anchors.fill: parent; radius: 44; color: "#07080b" }
        ShaderEffect {
            id: light
            anchors.fill: parent
            visible: !stage.plain
            blending: true
            fragmentShader: "shaders/welcome.frag.qsb"

            readonly property real t: splash.t
            readonly property real fallen: Math.pow(splash.part(1.55, 1.9), 2)
            property real unit: splash.width / 960
            property real drift: t * 0.5 + 0.4
            property real lit: splash.part(0.2, 0.95)
            property real ripple: splash.soft(1.9, 3.1) * 900
            property real rippleShown: t < 1.9 ? 0 : 0.5 * (1 - splash.soft(1.9, 3))
            property size squash: {
                const k = 0.08 * splash.knock(0.95) * (t < 1.9 ? 1 : 0) - 0.35 * splash.knock(1.9)
                const drop = t < 1.9 ? fallen * 0.35 : 0
                return Qt.size(1 + (t < 1.9 ? k : -k) - drop * 0.6, 1 + k + drop)
            }
            property real radius: splash.mix(84 + 16 * splash.soft(0, 0.95), name.dot, splash.soft(1.15, 1.55))
            property point orb: Qt.point(splash.mix(480, name.x + name.second, splash.soft(1.15, 1.55)),
                t < 1.55 ? splash.mix(270, 70, splash.soft(1.15, 1.55)) : splash.mix(70, name.dotY, fallen))
        }

        // The name, drawn without the dots of its two i: those are the ball and its friend.
        Image {
            id: name
            readonly property real dot: 12.5
            readonly property real first: 130.5
            readonly property real second: 449
            readonly property real dotY: y + 12.4
            source: "wordmark.png"
            mipmap: true
            x: 160
            y: 190 + 13 * splash.knock(1.9)
            width: 640
            height: 174
            opacity: splash.part(1.3, 1.65)
            Accessible.role: Accessible.Graphic
            Accessible.name: "Highdive"
        }
        component Dot: Rectangle {
            property real along
            x: name.x + along - width / 2
            y: name.dotY - height / 2
            width: name.dot * 2
            height: width
            radius: name.dot
        }
        Dot { along: name.first; color: "#ff7a3d"; scale: splash.t < 1.94 ? 0 : 1 - splash.knock(1.94) }
        // Without shaders the ball is a plain dot.
        Dot { visible: !light.visible; along: name.second; color: "#1c6dff" }
        TapHandler { onTapped: splash.end() }
    }
}
