import QtQuick

// Advanced: a plain-language summary of how settings and secrets are stored.
Column {
    id: root
    property var controller

    width: parent ? parent.width : 640
    spacing: 26

    SettingsSection {
        width: parent.width
        title: qsTr("Storage and security")

        InfoRow {
            width: parent.width
            glyph: "provider"
            title: qsTr("Settings file")
            text: qsTr("highdive/config.toml in your config directory. Your comments are kept.")
        }

        InfoRow {
            width: parent.width
            glyph: "key"
            title: qsTr("API keys")
            text: qsTr("Kept in your system keyring, never in the settings file, and never shown again.")
        }

        InfoRow {
            width: parent.width
            glyph: "privacy"
            title: qsTr("What leaves this computer")
            text: qsTr("Requests and screenshots go to your provider. Data already sent cannot be recalled.")
        }

        InfoRow {
            width: parent.width
            glyph: "controls"
            title: qsTr("Local features")
            text: qsTr("Local speech models, spoken replies, Stop and double Escape run here. Deepgram, if you choose it, receives your push-to-talk audio.")
        }
    }
}
