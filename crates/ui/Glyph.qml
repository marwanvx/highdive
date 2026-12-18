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
        "check": "M5 12.5l4.5 4.5L19 7.5",
        "stop": "M7 7h10v10H7z",
        "pause": "M8 6v12 M16 6v12",
        "warn": "M12 4L21.5 20h-19z M12 10v4.5 M12 17.2v.01",
        "close": "M6 6l12 12 M18 6L6 18"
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
            fillColor: glyph.kind === "stop" || glyph.kind === "dive" ? glyph.color : "transparent"
            PathSvg { path: glyph.paths[glyph.kind] ?? "" }
        }
    }
}
