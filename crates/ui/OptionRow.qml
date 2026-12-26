import QtQuick
import QtQuick.Shapes

// One way to do something, out of a few that need a word of explanation: a radio button with its row.
Item {
    id: row
    property string title
    property string subtitle
    // Shown at the right: a size or a state.
    property string detail
    property bool selected
    // The model can hear.
    property bool audio
    // A provider's mark beside its name, or its initial where the mark may not be shown.
    property bool badged
    // [view box, path, fill] of the mark.
    property var mark
    readonly property bool ruled: true
    readonly property bool ring: activeFocus && Window.window !== null && Window.window.byKeys === true
    signal picked

    // A quiet mark beside the name of a model that hears.
    component AudioTag: Rectangle {
        implicitWidth: word.implicitWidth + 12
        implicitHeight: word.implicitHeight + 2
        width: implicitWidth
        height: implicitHeight
        radius: height / 2
        color: "transparent"
        border.width: 1
        border.color: "#3a4150"
        Accessible.role: Accessible.StaticText
        Accessible.name: word.text

        Text {
            id: word
            anchors.centerIn: parent
            text: qsTr("Audio")
            color: "#8f96a4"
            font.pixelSize: 10
            textFormat: Text.PlainText
            Accessible.ignored: true
        }
    }

    width: parent ? parent.width : 320
    implicitHeight: Math.max(48, words.implicitHeight + 24)
    height: implicitHeight
    activeFocusOnTab: true
    Accessible.role: Accessible.RadioButton
    Accessible.name: title
    Accessible.description: [audio ? qsTr("Audio") : "", subtitle, detail].filter(t => t !== "").join(". ")
    Accessible.checkable: true
    Accessible.checked: selected
    Accessible.onPressAction: picked()
    Keys.onReturnPressed: picked()
    Keys.onSpacePressed: picked()

    Rectangle {
        anchors.fill: parent
        anchors.margins: 4
        radius: 14
        color: over.pressed ? "#262a33" : over.containsMouse ? "#1a1d25" : "transparent"
        border.width: row.ring ? 2 : 0
        border.color: "#8cc4ff"
        Behavior on color { ColorAnimation { duration: 120 } }
    }

    Rectangle {
        x: 16
        anchors.verticalCenter: parent.verticalCenter
        width: 18
        height: 18
        radius: 9
        color: row.selected ? "#f2f4f8" : "transparent"
        border.width: row.selected ? 0 : 2
        border.color: "#4a5262"
        Rectangle {
            anchors.centerIn: parent
            width: 8
            height: 8
            radius: 4
            color: "#0a0b0f"
            scale: row.selected ? 1 : 0
            Behavior on scale { NumberAnimation { duration: 140; easing.type: Easing.OutCubic } }
        }
    }

    // Decoration only: the name beside it says who this is.
    Rectangle {
        id: badge
        visible: row.badged
        x: 47
        anchors.verticalCenter: parent.verticalCenter
        width: 30
        height: 30
        radius: 9
        color: "#191c24"
        Accessible.ignored: true

        Text {
            visible: !row.mark
            anchors.centerIn: parent
            text: row.title.charAt(0)
            color: "#cdd2dc"
            font.pixelSize: 14
            font.weight: Font.DemiBold
            textFormat: Text.PlainText
            Accessible.ignored: true
        }

        Shape {
            id: shape
            visible: !!row.mark
            // left, top, width, height
            readonly property var box: row.mark ? row.mark[0].split(" ").map(Number) : [0, 0, 1, 1]
            readonly property real fit: 18 / Math.max(box[2], box[3])
            transform: [
                Translate { x: -shape.box[0]; y: -shape.box[1] },
                Scale { xScale: shape.fit; yScale: shape.fit },
                Translate { x: (30 - shape.box[2] * shape.fit) / 2; y: (30 - shape.box[3] * shape.fit) / 2 }
            ]
            // CurveRenderer needs Qt 6.6; Ubuntu 24.04 ships 6.4, where the property does not exist.
            Component.onCompleted: if (Shape.CurveRenderer !== undefined) preferredRendererType = Shape.CurveRenderer

            ShapePath {
                strokeWidth: -1
                fillColor: row.mark ? row.mark[2] : "transparent"
                fillRule: ShapePath.WindingFill
                PathSvg { path: row.mark ? row.mark[1] : "" }
            }
        }
    }

    Column {
        id: words
        x: row.badged ? 89 : 47
        width: parent.width - x - 16 - (row.detail !== "" ? side.implicitWidth + 12 : 0)
        anchors.verticalCenter: parent.verticalCenter
        spacing: 3

        Row {
            width: parent.width
            spacing: 8

            Text {
                width: Math.min(implicitWidth, parent.width - (row.audio ? tag.width + 8 : 0))
                text: row.title
                color: "#f2f4f8"
                font.pixelSize: 14
                elide: Text.ElideRight
                textFormat: Text.PlainText
            }
            AudioTag {
                id: tag
                visible: row.audio
                anchors.verticalCenter: parent.verticalCenter
            }
        }
        Text {
            visible: row.subtitle !== ""
            width: parent.width
            text: row.subtitle
            color: "#8f96a4"
            font.pixelSize: 12
            wrapMode: Text.Wrap
            textFormat: Text.PlainText
        }
    }

    Text {
        id: side
        x: parent.width - width - 16
        anchors.verticalCenter: parent.verticalCenter
        text: row.detail
        color: "#8f96a4"
        font.pixelSize: 12
        textFormat: Text.PlainText
    }

    MouseArea {
        id: over
        anchors.fill: parent
        hoverEnabled: true
        cursorShape: Qt.PointingHandCursor
        onClicked: {
            row.forceActiveFocus()
            row.picked()
        }
    }
}
