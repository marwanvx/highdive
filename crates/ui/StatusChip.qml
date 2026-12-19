import QtQuick

// A short state label: sharing off, key saved, checking, and so on.
Rectangle {
    id: chip
    property string text
    // neutral · info · success · warning · danger
    property string tone: "neutral"

    readonly property color ink: tone === "success" ? "#8ef0d2"
                               : tone === "warning" ? "#ffd296"
                               : tone === "danger" ? "#ffa3a3"
                               : tone === "info" ? "#a8d5ff"
                               : "#b8c6d9"
    readonly property color fill: tone === "success" ? "#11261f"
                                : tone === "warning" ? "#2b2116"
                                : tone === "danger" ? "#2c181c"
                                : tone === "info" ? "#12243a"
                                : "#182331"
    readonly property color line: tone === "success" ? "#235243"
                                : tone === "warning" ? "#5a4125"
                                : tone === "danger" ? "#5f3037"
                                : tone === "info" ? "#2a4a70"
                                : "#2d3d52"

    implicitWidth: caption.implicitWidth + 18
    implicitHeight: 23
    width: implicitWidth
    height: implicitHeight
    radius: height / 2
    color: fill
    border.color: line

    Text {
        id: caption
        anchors.centerIn: parent
        text: chip.text
        color: chip.ink
        font.pixelSize: 12
        font.weight: Font.DemiBold
        textFormat: Text.PlainText
    }
}
