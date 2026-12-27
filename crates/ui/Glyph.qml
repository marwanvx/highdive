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
        "back": "M15 5L8 12L15 19",
        "next": "M9 5L16 12L9 19",
        "spark": "M12 3C12.6 8.6 15.4 11.4 21 12C15.4 12.6 12.6 15.4 12 21C11.4 15.4 8.6 12.6 3 12C8.6 11.4 11.4 8.6 12 3z",
        "bubble": "M6 5h12a3 3 0 0 1 3 3v5a3 3 0 0 1-3 3h-6l-4.5 4v-4H6a3 3 0 0 1-3-3V8a3 3 0 0 1 3-3z",
        "send": "M12 20V4 M5 11L12 4L19 11",
        "mic": "M12 3a3 3 0 0 0-3 3v5a3 3 0 0 0 6 0V6a3 3 0 0 0-3-3z M6 11a6 6 0 0 0 12 0 M12 17v4",
        "keyboard": "M3 6h18a1 1 0 0 1 1 1v10a1 1 0 0 1-1 1H3a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1z M6 10h.01 M10 10h.01 M14 10h.01 M18 10h.01 M7 14h10",
        "settings": "M4 7h9 M17 7h3 M4 17h3 M11 17h9 M15 7m-2 0a2 2 0 1 0 4 0a2 2 0 1 0-4 0 M9 17m-2 0a2 2 0 1 0 4 0a2 2 0 1 0-4 0",
        "refresh": "M20 12a8 8 0 0 1-13.7 5.6 M4 12a8 8 0 0 1 13.7-5.6 M20 4v5h-5 M4 20v-5h5",
        "check": "M5 12.5l4.5 4.5L19 7.5",
        "warn": "M12 4L21.5 20h-19z M12 10v4.5 M12 17.2v.01",
        "info": "M12 3a9 9 0 1 0 0 18a9 9 0 0 0 0-18z M12 11v6 M12 7.5v.01",
        "close": "M6 6l12 12 M18 6L6 18",
        "pencil": "M4 20l1-4L16 5a2.1 2.1 0 0 1 3 3L8 19z M14 7l3 3",
        "bookmark": "M7 4h10a1 1 0 0 1 1 1v15l-6-4l-6 4V5a1 1 0 0 1 1-1z",
        "key": "M8 11a4 4 0 1 0 0 8a4 4 0 0 0 0-8z M11 12l9-9 M16 7l3 3",
        "pointer": "M5 3l15 8l-7 2l-3 7z",
        "shield": "M12 3l8 3v5c0 5-3.3 8.5-8 10c-4.7-1.5-8-5-8-10V6z"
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
            fillColor: "transparent"
            PathSvg { path: glyph.paths[glyph.kind] ?? "" }
        }
    }
}
