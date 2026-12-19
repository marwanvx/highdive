pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Shapes

// An icon from a 24 x 24 grid, drawn as strokes so it stays sharp at every text scale.
Item {
    id: glyph
    property string kind
    property color color: "white"
    property real size: 18
    readonly property var paths: ({
        "expand": "M5 9L12 16L19 9",
        "dive": "M5 6 Q4 3 8 4 L20 9 Q23 10 20 13 L14 15 L11 21 Q9 23 8 20 Z",
        "send": "M12 20V4 M5 11L12 4L19 11",
        "mic": "M12 3a3 3 0 0 0-3 3v5a3 3 0 0 0 6 0V6a3 3 0 0 0-3-3z M6 11a6 6 0 0 0 12 0 M12 17v4",
        "keyboard": "M3 6h18a1 1 0 0 1 1 1v10a1 1 0 0 1-1 1H3a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1z M6 10h.01 M10 10h.01 M14 10h.01 M18 10h.01 M7 14h10",
        "settings": "M4 7h9 M17 7h3 M4 17h3 M11 17h9 M15 7m-2 0a2 2 0 1 0 4 0a2 2 0 1 0-4 0 M9 17m-2 0a2 2 0 1 0 4 0a2 2 0 1 0-4 0",
        "provider": "M12 4a8 8 0 1 0 0 16a8 8 0 0 0 0-16z M12 2v3 M12 19v3 M2 12h3 M19 12h3 M5.2 5.2l2.1 2.1 M16.7 16.7l2.1 2.1 M18.8 5.2l-2.1 2.1 M7.3 16.7l-2.1 2.1 M12 9a3 3 0 1 0 0 6a3 3 0 0 0 0-6z",
        "controls": "M4 6h10 M18 6h2 M4 12h4 M12 12h8 M4 18h8 M16 18h4 M16 4v4 M10 10v4 M14 16v4",
        "appearance": "M4 6h16a1 1 0 0 1 1 1v10a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1z M7 10h10 M7 14h6",
        "advanced": "M12 8a4 4 0 1 0 0 8a4 4 0 0 0 0-8z M12 2v3 M12 19v3 M2 12h3 M19 12h3 M5.6 5.6l2.1 2.1 M16.3 16.3l2.1 2.1 M18.4 5.6l-2.1 2.1 M7.7 16.3l-2.1 2.1",
        "refresh": "M20 12a8 8 0 0 1-13.7 5.6 M4 12a8 8 0 0 1 13.7-5.6 M20 4v5h-5 M4 20v-5h5",
        "check": "M5 12.5l4.5 4.5L19 7.5",
        "stop": "M7 7h10v10H7z",
        "pause": "M8 6v12 M16 6v12",
        "warn": "M12 4L21.5 20h-19z M12 10v4.5 M12 17.2v.01",
        "info": "M12 3a9 9 0 1 0 0 18a9 9 0 0 0 0-18z M12 11v6 M12 7.5v.01",
        "close": "M6 6l12 12 M18 6L6 18",
        "key": "M14.5 7a3.5 3.5 0 1 1-3.2 4.9L9 14.2V17H6v-3l5.3-5.3A3.5 3.5 0 0 1 14.5 7z M15.5 9.5h.01",
        "power": "M12 3v9 M7.1 6.6a8 8 0 1 0 9.8 0",
        "privacy": "M12 3l7 3v5c0 4.2-3 7.4-7 9-4-1.6-7-4.8-7-9V6z M9.5 12l1.8 1.8L15 10"
    })

    implicitWidth: size
    implicitHeight: size
    Accessible.ignored: true

    Shape {
        width: 24
        height: 24
        scale: glyph.size / 24
        transformOrigin: Item.TopLeft
        // CurveRenderer needs Qt 6.6; Ubuntu 24.04 ships 6.4, where the property does not exist.
        Component.onCompleted: if (Shape.CurveRenderer !== undefined) preferredRendererType = Shape.CurveRenderer

        ShapePath {
            strokeColor: glyph.color
            strokeWidth: 2
            capStyle: ShapePath.RoundCap
            joinStyle: ShapePath.RoundJoin
            fillColor: glyph.kind === "stop" || glyph.kind === "dive" || glyph.kind === "check" ? glyph.color : "transparent"
            PathSvg { path: glyph.paths[glyph.kind] ?? "" }
        }
    }
}
