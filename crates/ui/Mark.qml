import QtQuick
import QtQuick.Shapes

// Who or what a choice is, at a glance: a company's official mark, one of our own icons, or a letter.
// Decoration only: the name beside it says it in words.
Item {
    id: root
    // [view box, path, fill, even-odd] of the mark, or the name of a picture.
    property var mark
    property string glyph
    property string letter
    property real size: 18
    readonly property bool drawn: !!mark && typeof mark !== "string"

    width: size
    height: size
    Accessible.ignored: true

    Text {
        visible: !root.mark && root.glyph === ""
        anchors.centerIn: parent
        text: root.letter
        color: "#cdd2dc"
        font.pixelSize: 14
        font.weight: Font.DemiBold
        textFormat: Text.PlainText
        Accessible.ignored: true
    }

    Glyph {
        visible: !root.mark && root.glyph !== ""
        anchors.centerIn: parent
        kind: root.glyph
        size: root.size
        color: "#cdd2dc"
    }

    Image {
        visible: !!root.mark && !root.drawn
        anchors.fill: parent
        source: visible ? root.mark : ""
        mipmap: true
        Accessible.ignored: true
    }

    Shape {
        id: shape
        visible: root.drawn
        // left, top, width, height
        readonly property var box: root.drawn ? root.mark[0].split(" ").map(Number) : [0, 0, 1, 1]
        readonly property real fit: root.size / Math.max(box[2], box[3])
        transform: [
            Translate { x: -shape.box[0]; y: -shape.box[1] },
            Scale { xScale: shape.fit; yScale: shape.fit },
            Translate { x: (root.size - shape.box[2] * shape.fit) / 2; y: (root.size - shape.box[3] * shape.fit) / 2 }
        ]
        // CurveRenderer needs Qt 6.6; Ubuntu 24.04 ships 6.4, where the property does not exist.
        Component.onCompleted: if (Shape.CurveRenderer !== undefined) preferredRendererType = Shape.CurveRenderer

        ShapePath {
            strokeWidth: -1
            fillColor: root.drawn ? root.mark[2] : "transparent"
            fillRule: root.drawn && root.mark[3] ? ShapePath.OddEvenFill : ShapePath.WindingFill
            PathSvg { path: root.drawn ? root.mark[1] : "" }
        }
    }
}
