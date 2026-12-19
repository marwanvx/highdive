import QtQuick

// Appearance: a live subtitle preview and the three atomic subtitle settings. A draft that would
// fail the contrast or size rules stays visible for explanation and is never written.
Column {
    id: root
    property var controller

    width: parent ? parent.width : 640
    spacing: 26

    readonly property var cfg: controller.config
    readonly property var paletteOptions: controller.palette.map(function(p) {
        const name = p[0]
        return { id: p[1], label: name.charAt(0).toUpperCase() + name.slice(1), swatch: p[1] }
    })
    // The config default (#f5f8ff) is not one of the ten presets; show it so it starts selected and
    // can be restored after trying another color.
    readonly property var textPalette: {
        const presets = paletteOptions
        if (presets.some(function(o) { return o.id.toLowerCase() === "#f5f8ff" }))
            return presets
        return [{ id: "#f5f8ff", label: qsTr("Default"), swatch: "#f5f8ff" }].concat(presets)
    }
    property string draftColor: "#f5f8ff"
    property string draftBackground: "#161c26"
    property int draftSize: 17
    property string saveError: ""

    readonly property color previewText: isHex(draftColor) ? draftColor : "#f5f8ff"
    readonly property color previewBackground: isHex(draftBackground) ? draftBackground : "#161c26"
    readonly property real contrastRatio: contrastOf(draftColor, draftBackground)
    readonly property bool colorsValid: isHex(draftColor) && isHex(draftBackground)
    readonly property bool sizeValid: draftSize >= 14 && draftSize <= 48
    readonly property bool readable: colorsValid && contrastRatio >= 4.5
    readonly property string draftProblem: {
        if (!colorsValid) return qsTr("Subtitle colours must be six-digit hex values such as #f5f8ff. Nothing was saved.")
        if (!sizeValid) return qsTr("Subtitle size must stay between 14 and 48 pixels. Nothing was saved.")
        if (!readable)
            return qsTr("That text on that background is too hard to read (%1 : 1). WCAG AA needs at least 4.5 : 1. Nothing was saved.")
                .arg(contrastRatio.toFixed(1))
        return ""
    }
    readonly property bool draftValid: draftProblem === "" && saveError === ""
    readonly property bool dirty: draftColor.toLowerCase() !== String(cfg.subtitle_color).toLowerCase()
                              || draftBackground.toLowerCase() !== String(cfg.subtitle_background).toLowerCase()
                              || draftSize !== cfg.subtitle_size

    function isHex(value) {
        return /^#[0-9a-fA-F]{6}$/.test(String(value))
    }

    function luminance(hex) {
        if (!isHex(hex)) return NaN
        const digits = hex.slice(1)
        function channel(offset) {
            const v = parseInt(digits.slice(offset, offset + 2), 16) / 255
            return v <= 0.04045 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4)
        }
        return 0.2126 * channel(0) + 0.7152 * channel(2) + 0.0722 * channel(4)
    }

    function contrastOf(a, b) {
        const la = luminance(a)
        const lb = luminance(b)
        if (isNaN(la) || isNaN(lb)) return 0
        return (Math.max(la, lb) + 0.05) / (Math.min(la, lb) + 0.05)
    }

    function syncDraft() {
        draftColor = controller.config.subtitle_color
        draftBackground = controller.config.subtitle_background
        draftSize = controller.config.subtitle_size
        saveError = ""
    }

    function trySave() {
        if (draftProblem !== "") return false
        saveError = ""
        if (!dirty) return true
        const saved = controller.apply({
            subtitle_color: draftColor,
            subtitle_background: draftBackground,
            subtitle_size: String(draftSize)
        })
        if (!saved) saveError = controller.problem
        return saved
    }

    function chooseColor(hex) {
        if (hex === draftColor) return
        draftColor = hex
        trySave()
    }

    function chooseBackground(hex) {
        if (hex === draftBackground) return
        draftBackground = hex
        trySave()
    }

    function changeSize(delta) {
        const next = Math.max(14, Math.min(48, draftSize + delta))
        if (next === draftSize) return
        draftSize = next
        trySave()
    }

    function resetDraft() {
        syncDraft()
        controller.clearProblem()
    }

    Connections {
        target: root.controller
        function onReloaded() { root.syncDraft() }
        function onVisibleChanged() {
            if (root.controller.visible && root.visible) root.syncDraft()
        }
    }

    onVisibleChanged: if (visible) syncDraft()
    Component.onCompleted: syncDraft()

    // Live preview: the draft stays on screen even when it fails the contrast check.
    Rectangle {
        width: parent.width
        height: previewColumn.implicitHeight + 32
        radius: 12
        color: "#151f2c"
        border.color: root.draftValid ? "#2a3d54" : "#6b3b42"

        Column {
            id: previewColumn
            x: 18
            y: 16
            width: parent.width - 36
            spacing: 12

            Row {
                width: parent.width
                spacing: 10

                Text {
                    width: parent.width - contrastChip.width - 10
                    anchors.verticalCenter: parent.verticalCenter
                    text: qsTr("Live preview")
                    color: "#93a7be"
                    font.pixelSize: 12
                    font.weight: Font.DemiBold
                    font.letterSpacing: 0.8
                    textFormat: Text.PlainText
                    Accessible.role: Accessible.Heading
                    Accessible.name: text
                }

                StatusChip {
                    id: contrastChip
                    anchors.verticalCenter: parent.verticalCenter
                    text: root.readable
                          ? qsTr("%1 : 1 · AA").arg(root.contrastRatio.toFixed(1))
                          : qsTr("%1 : 1 · below 4.5").arg(root.contrastRatio.toFixed(1))
                    tone: root.readable ? "success" : "danger"
                }
            }

            Rectangle {
                width: parent.width
                height: 158
                radius: 10
                color: "#0a1018"
                border.color: "#233246"

                Rectangle {
                    anchors.fill: parent
                    anchors.margins: 17
                    radius: 8
                    color: "transparent"
                    border.color: "#1d2c3f"
                    border.width: 1
                }

                Rectangle {
                    anchors.centerIn: parent
                    width: Math.min(parent.width - 56, 520)
                    height: previewCaption.implicitHeight + 26
                    radius: 10
                    color: root.previewBackground
                    border.color: root.readable ? "#4d6079" : "#9f4b54"

                    Text {
                        id: previewCaption
                        anchors.centerIn: parent
                        width: parent.width - 36
                        text: qsTr("Opening your settings")
                        color: root.previewText
                        font.pixelSize: root.draftSize
                        font.weight: Font.DemiBold
                        horizontalAlignment: Text.AlignHCenter
                        wrapMode: Text.Wrap
                        textFormat: Text.PlainText
                    }
                }
            }

            Row {
                width: parent.width
                spacing: 10

                Rectangle {
                    width: 18
                    height: 18
                    radius: 5
                    color: root.previewText
                    border.color: "#61748e"
                    anchors.verticalCenter: parent.verticalCenter
                }

                Text {
                    anchors.verticalCenter: parent.verticalCenter
                    text: qsTr("Text %1").arg(root.draftColor)
                    color: "#c8d6e7"
                    font.pixelSize: 12
                    font.family: "monospace"
                    textFormat: Text.PlainText
                }

                Rectangle {
                    width: 18
                    height: 18
                    radius: 5
                    color: root.previewBackground
                    border.color: "#61748e"
                    anchors.verticalCenter: parent.verticalCenter
                }

                Text {
                    anchors.verticalCenter: parent.verticalCenter
                    text: qsTr("Background %1").arg(root.draftBackground)
                    color: "#c8d6e7"
                    font.pixelSize: 12
                    font.family: "monospace"
                    textFormat: Text.PlainText
                }
            }

            Row {
                width: parent.width
                spacing: 10

                StatusChip {
                    anchors.verticalCenter: parent.verticalCenter
                    text: !root.draftValid ? qsTr("Not saved")
                        : root.dirty ? qsTr("Unsaved preview") : qsTr("Saved")
                    tone: !root.draftValid ? "danger" : root.dirty ? "warning" : "success"
                }

                SettingsButton {
                    visible: root.dirty || !root.draftValid
                    label: qsTr("Reset to saved")
                    glyph: "refresh"
                    kind: "ghost"
                    onClicked: root.resetDraft()
                }
            }

            Notice {
                visible: root.draftProblem !== ""
                width: parent.width
                tone: "danger"
                title: qsTr("Preview not saved")
                text: root.draftProblem
            }

            Notice {
                visible: root.draftProblem === "" && root.saveError !== ""
                width: parent.width
                tone: "danger"
                title: qsTr("Could not save subtitles")
                text: root.saveError
            }
        }
    }

    SettingsSection {
        width: parent.width
        title: qsTr("Subtitle colors")
        hint: qsTr("Pick a text color and a background. Pairs below 4.5 : 1 are shown in the preview but refused by config validation.")

        SettingRow {
            width: parent.width
            title: qsTr("Text color")
            hint: qsTr("The subtitle lettering. Current: %1").arg(root.draftColor)

            SwatchGrid {
                width: parent.width
                options: root.textPalette
                value: root.draftColor
                onPicked: function(id) { root.chooseColor(id) }
            }
        }

        SettingRow {
            width: parent.width
            title: qsTr("Background")
            hint: qsTr("The panel behind subtitle text. Current: %1").arg(root.draftBackground)

            SwatchGrid {
                width: parent.width
                options: root.paletteOptions
                value: root.draftBackground
                onPicked: function(id) { root.chooseBackground(id) }
            }
        }
    }

    SettingsSection {
        width: parent.width
        title: qsTr("Subtitle size")
        hint: qsTr("From 14 to 48 pixels. Larger text is easier to read from farther away; the preview updates at the real size.")

        SettingRow {
            width: parent.width
            title: qsTr("Text size")
            hint: qsTr("Current draft: %1 px. Saved: %2 px.").arg(root.draftSize).arg(root.cfg.subtitle_size)

            Row {
                spacing: 10

                SettingsButton {
                    label: qsTr("Smaller")
                    enabled: root.draftSize > 14
                    onClicked: root.changeSize(-1)
                }

                Rectangle {
                    width: 86
                    height: 36
                    radius: 8
                    color: "#0d1621"
                    border.color: root.sizeValid ? "#2b3d53" : "#6b3b42"

                    Text {
                        anchors.centerIn: parent
                        text: qsTr("%1 px").arg(root.draftSize)
                        color: "#ffffff"
                        font.pixelSize: 15
                        font.weight: Font.DemiBold
                        textFormat: Text.PlainText
                    }
                }

                SettingsButton {
                    label: qsTr("Larger")
                    enabled: root.draftSize < 48
                    onClicked: root.changeSize(1)
                }
            }
        }
    }
}
