import QtQuick

// An inline message with an icon, a headline, a detail line and optional content (e.g. a button).
Rectangle {
    id: notice
    // info · warning · danger · success
    property string tone: "info"
    property string title
    property string text
    default property alias content: extras.data

    readonly property color accent: tone === "danger" ? "#ff8f8a"
                                 : tone === "warning" ? "#ffbe6b"
                                 : tone === "success" ? "#7fe0b0"
                                 : "#8cc4ff"
    readonly property string glyphKind: tone === "info" ? "info"
                                      : tone === "success" ? "check"
                                      : "warn"

    width: parent ? parent.width : 320
    height: inner.implicitHeight + 26
    radius: 14
    color: tone === "danger" ? "#2a1718"
         : tone === "warning" ? "#2a2114"
         : tone === "success" ? "#12211b"
         : "#262a33"

    Accessible.role: tone === "danger" || tone === "warning" ? Accessible.AlertMessage : Accessible.StaticText
    Accessible.name: title !== "" && text !== "" ? title + ". " + text : title !== "" ? title : text

    Column {
        id: inner
        x: 14
        y: 13
        width: parent.width - 28
        spacing: 5

        Row {
            width: parent.width
            spacing: 8

            Glyph {
                anchors.verticalCenter: parent.verticalCenter
                kind: notice.glyphKind
                size: 16
                color: notice.accent
            }

            Text {
                width: parent.width - 24
                text: notice.title
                visible: notice.title !== ""
                color: notice.accent
                font.pixelSize: 13
                font.weight: Font.DemiBold
                wrapMode: Text.Wrap
                textFormat: Text.PlainText
            }
        }

        Text {
            visible: notice.text !== ""
            x: 24
            width: parent.width - 24
            text: notice.text
            color: "#cdd2dc"
            font.pixelSize: 13
            lineHeight: 1.18
            wrapMode: Text.WordWrap
            textFormat: Text.PlainText
        }

        Column {
            id: extras
            x: 24
            width: parent.width - 24
            spacing: 8
        }
    }
}
