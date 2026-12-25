// Stands in for the daemon in the Windows screen test (screen.ps1): the real bar, with the status
// stream's signals raised from here. Run as `highdive-ui <state>` with HIGHDIVE_UI_DRIVER naming this file.
import QtQuick
import Highdive

QtObject {
    id: drive
    readonly property string wanted: Qt.application.arguments[Qt.application.arguments.length - 1]
    property Bar bar: Bar {}

    function part(method) {
        for (let i = 0; i < bar.data.length; i++)
            if (bar.data[i] && typeof bar.data[i][method] === "function") return bar.data[i]
        throw new Error("the bar has no part with " + method)
    }

    property Timer soon: Timer {
        interval: 1500
        running: true
        onTriggered: {
            const daemon = drive.part("subscribe"), state = drive.wanted
            if (state === "working") {
                daemon.status('plan {"steps":["Open the report","Fix the total","Save it"],"current":2}', "working")
                daemon.status('open_app {"name":"Éditeur 名前 📝"}', "working")
            } else if (state === "approval") {
                daemon.approval(1, "Send “See you tomorrow 👋” to Zoë Müller and 山田?")
            } else if (state === "reply") {
                daemon.status("Saved as Résumé – 履歴書 – مرحبا.docx ✅ The total is now 1 234,50 €.", "done")
            } else if (state === "error") {
                daemon.status("Could not find the Save button.", "failed")
            } else if (state === "listening") {
                daemon.push(true)
                daemon.level(60)
                daemon.partial("Öffne die Datei von gestern…")
            } else if (state === "listening-long") {
                daemon.push(true)
                daemon.level(100)
                daemon.partial("Please open the spreadsheet with last month's numbers, fix the total in the third column and then send it to Zoë")
            } else if (state === "reply-mixed") {
                daemon.status("€. The total is now 1 234,50 مرحبا and it is saved.\nتم حفظ الملف Report 2026.docx الآن.\n📝 12 apps, שלום עולם.", "done")
            } else if (state === "drawing") {
                daemon.annotate(JSON.stringify([{kind: "circle", x: 300, y: 380, w: 160, h: 70},
                    {kind: "text", x: 300, y: 520, text: "Click Senden 📨"}]), 60)
            } else if (state === "text") {
                daemon.opened("text")
            } else if (state === "microphone") {
                drive.bar.microphone(true)
            } else if (state.startsWith("settings")) {
                const page = drive.part("openSettings")
                page.openSettings(state.split("-")[1])
                // Sample values where the settings cannot be read yet.
                if (page.problem !== "") {
                    page.problem = ""
                    page.config = Object.assign({}, page.config, {engine: "openai", model: "gpt-5.6", voice_model: "medium"})
                    page.keyStateKind = "saved"
                }
            }
        }
    }
}
