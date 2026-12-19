import QtQuick

// An inline message with an icon, a headline, a detail line and optional content (e.g. a button).
Rectangle {
    id: notice
    // info · warning · danger · success
    property string tone: "info"
    property string title
    property string text
    default property alias content: extras.data

    readonly property color accent: tone === "danger" ? "#ff8a8a"
                                 : tone === "warning" ? "#ffc17a"
                                 : tone === "success" ? "#63e6be"
                                 : "#7ebfff"
    readonly property string glyphKind: tone === "info" ? "info"
                                      : tone === "success" ? "check"
                                      : "warn"

    width: parent ? parent.width : 320
    height: inner.implicitHeight + 26
    radius: 10
    color: tone === "danger" ? "#24161a"
         : tone === "warning" ? "#241d14"
         : tone === "success" ? "#10211e"
         : "#111f30"
    border.width: 1
    border.color: tone === "danger" ? "#5b2c33"
                : tone === "warning" ? "#584123"
                : tone === "success" ? "#1f4b41"
                : "#284665"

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
                font.pixelSize: 14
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
            color: "#d6dfec"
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
