import QtQuick

// Advanced: explicit diagnostics and a plain-language summary of how settings and secrets are stored.
Column {
    id: root
    property var controller

    width: parent ? parent.width : 640
    spacing: 26

    readonly property var cfg: controller.config

    SettingsSection {
        width: parent.width
        title: qsTr("Diagnostics")
        hint: qsTr("Content stays off disk by default. This switch is only a permission gate; it never starts recording on its own.")

        SwitchRow {
            width: parent.width
            title: qsTr("Content diagnostics")
            hint: qsTr("Permits explicitly requested diagnostic files (screenshots, audio or transcripts) to be written with owner-only permissions. Each file must be new and is never overwritten. Highdive does not record content automatically.")
            checked: root.cfg.diagnostics
            onToggled: root.controller.apply({ diagnostics: root.cfg.diagnostics ? "false" : "true" })
        }

        Notice {
            visible: root.cfg.diagnostics
            width: parent.width
            tone: "warning"
            title: qsTr("Diagnostic content writes are allowed")
            text: qsTr("Turn this off when you are not troubleshooting. Normal requests still keep no screenshots, audio or transcripts on disk, and this page never writes screen content.")
        }
    }

    SettingsSection {
        width: parent.width
        title: qsTr("Storage and security")
        hint: qsTr("How Highdive handles your settings, credentials and provider consent.")

        InfoRow {
            width: parent.width
            glyph: "provider"
            title: qsTr("Settings file")
            text: qsTr("Saved under your XDG config directory at highdive/config.toml. Each change is written atomically through the core config layer, preserving your comments, ordering and spacing. Invalid or partial changes write nothing.")
        }

        InfoRow {
            width: parent.width
            glyph: "key"
            title: qsTr("API keys")
            text: qsTr("Keys saved on the Provider page go to your system Secret Service keyring and are never written to config.toml. This window never reads back or displays a saved key. Supported providers can also read an environment key when Highdive runs.")
        }

        InfoRow {
            width: parent.width
            glyph: "privacy"
            title: qsTr("Sharing and consent")
            text: qsTr("New tasks can share requests, screenshots and focused-window details only when Sharing is on for that provider. Press Stop to end an active task. Turning Sharing off cannot recall data already sent. Changing providers or the compatible endpoint clears consent and the saved model.")
        }

        InfoRow {
            width: parent.width
            glyph: "controls"
            title: qsTr("Local features")
            text: qsTr("Speech recognition, spoken replies, pointer control, Stop, double Escape and other reflexes run locally and do not need provider sharing. Teach-me mode refuses desktop actions.")
        }
    }
}
