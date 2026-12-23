import QtQuick

// Provider: who answers, how Highdive authenticates, which model it uses and how spending is
// limited. Nothing here claims a connection or capability that was not
// observed: the model list only changes state after the provider really answered.
Column {
    id: root
    property var controller
    property string lastEngine: ""
    property string filterText: filterField.text

    width: parent ? parent.width : 640
    spacing: 26

    readonly property var cfg: controller.config
    readonly property bool usesKey: controller.usesKey
    readonly property bool chosen: controller.chosen
    readonly property bool codexPathShown: cfg.engine === "codex"
        && (cfg.codex_path !== "" || controller.modelsProblem.indexOf("codex not found") >= 0)
    readonly property string providerTitle: controller.providerName(cfg.engine)
    readonly property string envKey: controller.envKey
    readonly property string modelLabel: cfg.model.trim() !== ""
        ? cfg.model
        : cfg.engine === "compatible" ? qsTr("No model chosen") : qsTr("Provider default")
    readonly property string authChipText: {
        if (!usesKey) return qsTr("Codex sign-in")
        if (controller.keyStateKind === "checking") return qsTr("Checking keyring…")
        if (controller.keyStateKind === "saved") return qsTr("Key saved")
        if (controller.environmentKeyInBar) return qsTr("Environment key seen by Settings")
        if (controller.keyStateKind === "unavailable") return qsTr("Keyring unavailable")
        if (cfg.engine === "compatible") return qsTr("No key (optional)")
        return qsTr("No key saved")
    }
    readonly property string authChipTone: {
        if (!usesKey || controller.keyStateKind === "checking") return "info"
        if (controller.keyringKeySaved) return "success"
        if (controller.environmentKeyInBar) return "info"
        if (controller.keyStateKind === "unavailable") return "warning"
        return cfg.engine === "compatible" ? "neutral" : "warning"
    }
    readonly property string modelChipText: {
        switch (controller.modelState) {
        case "blocked": return qsTr("No provider")
        case "loading": return qsTr("Checking models…")
        case "error": return qsTr("Model list failed")
        case "empty": return qsTr("No models listed")
        case "ready": return controller.models.length === 1
                    ? qsTr("1 model listed") : qsTr("%1 models listed").arg(controller.models.length)
        default: return qsTr("Models not checked")
        }
    }
    readonly property string modelChipTone: {
        switch (controller.modelState) {
        case "loading": return "info"
        case "error": return "danger"
        case "empty": return "warning"
        case "ready": return "info"
        default: return "neutral"
        }
    }
    readonly property string spendingChipText: {
        if (!usesKey) return qsTr("Plan billing")
        if (!controller.capped) return qsTr("Runs on this computer")
        const cents = cfg.daily_spend_cap_cents
        return cents === 0 ? qsTr("Cap $0.00 · blocked")
                           : qsTr("Cap $%1/day").arg((cents / 100).toFixed(2))
    }
    readonly property string spendingChipTone: {
        if (!usesKey) return "info"
        return controller.capped && cfg.daily_spend_cap_cents === 0 ? "danger" : "neutral"
    }
    readonly property string keyStateText: {
        if (!usesKey) return ""
        if (controller.keyStateKind === "checking") return qsTr("Checking the system keyring…")
        if (controller.keyStateKind === "saved") return qsTr("A key is saved in your system keyring.")
        if (controller.environmentKeyInBar)
            return qsTr("%1 is set for Settings. The Highdive background process needs access to the key too.").arg(envKey)
        if (controller.keyStateKind === "unavailable")
            return qsTr("The keyring could not be read. %1 may still work when Highdive runs.").arg(envKey)
        if (cfg.engine === "compatible")
            return qsTr("No key is saved. That is fine for an endpoint on this computer.")
        return qsTr("No key is saved in the keyring. %1 may still work when Highdive runs.").arg(envKey)
    }
    readonly property color keyStateColor: {
        if (controller.keyringKeySaved) return "#8ef0d2"
        if (controller.keyStateKind === "unavailable") return "#ffc17a"
        return "#97a7bc"
    }
    readonly property string keyHint: cfg.engine === "compatible"
        ? qsTr("Optional for a server on this computer. Kept in your system keyring; HIGHDIVE_COMPATIBLE_API_KEY also works.")
        : qsTr("Kept in your system keyring; %1 also works.").arg(envKey)
    readonly property string modelsActionLabel: {
        if (controller.modelsLoading) return qsTr("Checking models…")
        if (controller.modelState === "error") return qsTr("Retry model list")
        if (controller.modelState === "ready" || controller.modelState === "empty")
            return qsTr("Refresh model list")
        return qsTr("Check model list")
    }
    readonly property string modelFieldHint: cfg.engine === "compatible"
        ? qsTr("The ID your endpoint expects. It must accept images and tool calls.")
        : qsTr("Empty uses the default. Any model that accepts images and tool calls works.")
    readonly property string modelsErrorTitle: {
        const why = (controller.modelsProblem || "").toLowerCase()
        if (why.indexOf("base_url") >= 0 || why.indexOf("https://") >= 0 || why.indexOf("endpoint") >= 0)
            return qsTr("Endpoint address is not valid")
        if (why.indexOf("401") >= 0 || why.indexOf("403") >= 0 || why.indexOf("unauthor") >= 0
            || why.indexOf("api key") >= 0 || why.indexOf("authentication") >= 0
            || why.indexOf("credential") >= 0 || why.indexOf("save a key") >= 0)
            return qsTr("Authentication failed")
        if (why.indexOf("429") >= 0 || why.indexOf("rate limit") >= 0)
            return qsTr("The provider rate-limited the request")
        return qsTr("Could not load models")
    }
    readonly property string spendingHint: cfg.engine === "compatible"
        ? qsTr("Counts the cost the endpoint reports for each request. Resets at midnight UTC.")
        : qsTr("Paid requests stop at this cap; it resets at midnight UTC. A model with no listed price is counted at this provider's highest, so its cost is an estimate.")
    readonly property string capStateText: cfg.daily_spend_cap_cents === 0
        ? qsTr("$0.00 blocks every request for %1.").arg(providerTitle)
        : qsTr("Up to $%1 per day.").arg((cfg.daily_spend_cap_cents / 100).toFixed(2))
    readonly property var speedOptions: {
        const names = { faster: qsTr("Faster"), smarter: qsTr("Smarter") }
        return controller.tiers.map(function(id) { return { id: id, label: names[id] || id } })
    }
    readonly property var filteredModels: {
        const text = filterText.trim().toLowerCase()
        if (text === "") return controller.models
        return controller.models.filter(function(id) {
            return id.toLowerCase().indexOf(text) >= 0
        })
    }

    function syncFields() {
        const engine = controller.config.engine
        if (lastEngine !== engine) {
            keyField.text = ""
            lastEngine = engine
        }
        codexField.text = controller.config.codex_path
        baseField.text = controller.config.base_url
        modelField.text = controller.config.model
        capField.text = (controller.config.daily_spend_cap_cents / 100).toFixed(2)
    }

    function commitCodexPath() {
        const path = codexField.text.trim()
        if (path === controller.config.codex_path) {
            codexField.text = path
            return
        }
        controller.apply({ codex_path: path })
    }

    function commitBaseUrl() {
        const url = baseField.text.trim()
        if (url === controller.config.base_url) {
            baseField.text = url
            return
        }
        if (!controller.validEndpoint(url)) {
            controller.showProblem(qsTr("Enter an https:// address. Plain http is allowed only for localhost, 127.0.0.1 or [::1]."))
            return
        }
        // A model belongs to one destination: changing the address clears it.
        controller.apply({ base_url: url, model: "" })
    }

    function commitModel() {
        const id = modelField.text.trim()
        if (id === controller.config.model) {
            modelField.text = id
            return
        }
        controller.apply({ model: id })
    }

    function commitCap() {
        const raw = capField.text.trim()
        if (!/^\d+(\.\d{1,2})?$/.test(raw)) {
            controller.showProblem(qsTr("The daily spend cap must be dollars and cents, such as 25 or 12.50."))
            return
        }
        const cents = Math.round(Number(raw) * 100)
        if (!isFinite(cents) || cents < 0 || cents > 9007199254740991) {
            controller.showProblem(qsTr("The daily spend cap is too large."))
            return
        }
        if (cents === controller.config.daily_spend_cap_cents) {
            capField.text = (cents / 100).toFixed(2)
            return
        }
        controller.apply({ daily_spend_cap_cents: String(cents) })
    }

    function saveKey() {
        if (keyField.text.trim() === "") {
            controller.showKeyProblem(qsTr("Paste an API key first."))
            return
        }
        controller.saveKey(keyField.text)
    }

    Connections {
        target: root.controller
        function onReloaded() { root.syncFields() }
        function onKeySettled() {
            if (root.controller.keyProblem === "") keyField.text = ""
        }
        function onVisibleChanged() {
            if (!root.controller.visible) keyField.text = ""
        }
        function onDestinationChanged() {
            if (root.controller.destination !== "provider") keyField.text = ""
        }
    }

    Component.onCompleted: syncFields()

    // What is true right now, before reading the rest of the page.
    Rectangle {
        width: parent.width
        height: hero.implicitHeight + 30
        radius: 14
        color: "#132131"
        border.color: "#29425e"

        Column {
            id: hero
            x: 19
            y: 16
            width: parent.width - 38
            spacing: 11

            Row {
                width: parent.width
                spacing: 12

                Column {
                    width: parent.width
                    spacing: 3

                    Text {
                        width: parent.width
                        text: root.chosen ? root.providerTitle : qsTr("Choose a provider")
                        color: "#ffffff"
                        font.pixelSize: 21
                        font.weight: Font.DemiBold
                        elide: Text.ElideRight
                        textFormat: Text.PlainText
                    }

                    Text {
                        visible: root.chosen
                        width: parent.width
                        text: qsTr("Model: %1").arg(root.modelLabel)
                        color: "#a4b6cb"
                        font.pixelSize: 13
                        elide: Text.ElideRight
                        textFormat: Text.PlainText
                    }
                }
            }

            Flow {
                visible: root.chosen
                width: parent.width
                spacing: 7

                StatusChip { text: root.authChipText; tone: root.authChipTone }
                StatusChip { text: root.modelChipText; tone: root.modelChipTone }
                StatusChip { text: root.spendingChipText; tone: root.spendingChipTone }
            }

            Rectangle {
                width: parent.width
                height: 1
                color: "#243850"
            }

            Row {
                width: parent.width
                spacing: 9

                Glyph {
                    anchors.verticalCenter: parent.verticalCenter
                    kind: root.controller.stepTone === "success" ? "check" : "info"
                    size: 16
                    color: root.controller.stepTone === "success" ? "#63e6be" : "#ffc17a"
                }

                Text {
                    width: parent.width - 25
                    text: root.controller.nextStep
                    color: root.controller.stepTone === "success" ? "#a9edd9" : "#f0d4a8"
                    font.pixelSize: 13
                    lineHeight: 1.15
                    wrapMode: Text.WordWrap
                    textFormat: Text.PlainText
                }
            }
        }
    }

    SettingsSection {
        width: parent.width
        title: qsTr("Provider")
        hint: qsTr("Your requests, screenshots of the focused window and what the agent reads for you (screen text, clipboard, files) go to the provider you pick.")

        Flow {
            id: providerFlow
            width: parent.width
            spacing: 10

            Repeater {
                model: root.controller.providers

                delegate: ChoiceCard {
                    id: providerCard
                    required property var modelData
                    readonly property string providerId: modelData[0]

                    width: providerFlow.width >= 520
                           ? Math.floor((providerFlow.width - 10) / 2)
                           : providerFlow.width
                    title: modelData[1]
                    subtitle: modelData[2]
                    selected: root.cfg.engine === providerId
                    onPicked: root.controller.chooseEngine(providerId)
                }
            }
        }
    }

    SettingsSection {
        visible: root.usesKey || root.codexPathShown
        width: parent.width
        title: qsTr("Connection")

        // Codex
        SettingRow {
            visible: root.codexPathShown
            width: parent.width
            title: qsTr("Codex installation")
            hint: qsTr("Where the codex program is. Leave empty to search the usual folders.")

            Field {
                id: codexField
                width: Math.min(parent.width, 460)
                label: qsTr("Codex executable path")
                placeholder: qsTr("Automatic")
                onAccepted: root.commitCodexPath()
            }
        }

        // Compatible endpoint
        SettingRow {
            visible: root.cfg.engine === "compatible"
            width: parent.width
            title: qsTr("Endpoint address")
            hint: qsTr("Without /chat/completions. Use https://, or http:// for this computer.")

            Field {
                id: baseField
                width: parent.width
                label: qsTr("Endpoint address")
                placeholder: qsTr("https://openrouter.ai/api/v1")
                invalid: root.controller.problem !== "" && root.controller.problem.indexOf("address") >= 0
                onAccepted: root.commitBaseUrl()
            }
        }

        // Key-based authentication
        SettingRow {
            visible: root.usesKey
            width: parent.width
            title: qsTr("API key")
            hint: root.keyHint

            Field {
                id: keyField
                width: Math.min(parent.width, 460)
                secret: true
                label: qsTr("API key")
                placeholder: controller.keyStateKind === "saved"
                    ? qsTr("Saved — paste a new key to replace it")
                    : qsTr("Paste your key")
                onAccepted: root.saveKey()
            }

            Flow {
                width: parent.width
                spacing: 8

                SettingsButton {
                    label: controller.keyBusy && controller.keyOp === "save"
                        ? qsTr("Saving key…") : qsTr("Save key")
                    kind: "primary"
                    enabled: !controller.keyBusy && keyField.text.trim() !== ""
                    onClicked: root.saveKey()
                }

                SettingsButton {
                    visible: controller.keyStateKind === "saved"
                    label: controller.keyBusy && controller.keyOp === "remove"
                        ? qsTr("Removing…") : qsTr("Remove key")
                    kind: "danger"
                    enabled: !controller.keyBusy
                    onClicked: controller.forgetKey()
                }
            }

            Text {
                width: parent.width
                text: root.keyStateText
                color: root.keyStateColor
                font.pixelSize: 13
                lineHeight: 1.14
                wrapMode: Text.WordWrap
                textFormat: Text.PlainText
            }

            Notice {
                visible: controller.keyProblem !== ""
                width: parent.width
                tone: "danger"
                title: qsTr("Keyring problem")
                text: controller.keyProblem
            }
        }
    }

    SettingsSection {
        visible: root.chosen
        width: parent.width
        title: qsTr("Model")

        Flow {
            width: parent.width
            spacing: 8

            Item {
                width: modelChip.implicitWidth
                height: 36

                StatusChip {
                    id: modelChip
                    anchors.verticalCenter: parent.verticalCenter
                    text: root.modelChipText
                    tone: root.modelChipTone
                }
            }

            SettingsButton {
                label: root.modelsActionLabel
                glyph: "refresh"
                enabled: !controller.modelsLoading && controller.keyStateKind !== "checking"
                onClicked: controller.checkModels()
            }
        }

        SettingRow {
            width: parent.width
            title: qsTr("Model ID")
            hint: root.modelFieldHint

            Field {
                id: modelField
                width: parent.width
                label: qsTr("Model ID")
                placeholder: root.cfg.engine === "compatible"
                    ? qsTr("e.g. google/gemini-2.5-flash")
                    : qsTr("Provider default")
                onAccepted: root.commitModel()
            }

            SettingsButton {
                visible: root.cfg.model !== ""
                label: root.cfg.engine === "compatible"
                    ? qsTr("Clear model") : qsTr("Use provider default")
                kind: "ghost"
                onClicked: controller.apply({ model: "" })
            }
        }

        Text {
            visible: controller.modelState === "loading"
            width: parent.width
            text: qsTr("Asking %1 for its models…").arg(root.providerTitle)
            color: "#a8d5ff"
            font.pixelSize: 13
            wrapMode: Text.WordWrap
            textFormat: Text.PlainText
        }

        Text {
            visible: controller.modelState === "idle"
            width: parent.width
            text: qsTr("Models have not been checked yet.")
            color: "#97a7bc"
            font.pixelSize: 13
            wrapMode: Text.WordWrap
            textFormat: Text.PlainText
        }

        Notice {
            visible: controller.modelState === "error"
            width: parent.width
            tone: "danger"
            title: root.modelsErrorTitle
            text: cfg.engine === "codex"
                ? qsTr("%1\n%2 must list a model before it can start. Check its setup and try again.").arg(controller.modelsProblem).arg(root.providerTitle)
                : qsTr("%1\nYou can still enter a model ID and try a request.").arg(controller.modelsProblem)
        }

        Notice {
            visible: controller.modelState === "empty"
            width: parent.width
            tone: "warning"
            title: qsTr("No models were listed")
            text: cfg.engine === "codex"
                ? qsTr("%1 listed no model that reads images. Check its setup and try again.").arg(root.providerTitle)
                : qsTr("No listed model reads images and calls tools. You can still enter a model ID above.")
        }

        Column {
            visible: controller.modelState === "ready" && controller.models.length > 0
            width: parent.width
            spacing: 9

            Field {
                id: filterField
                visible: controller.models.length > 6
                width: parent.width
                label: qsTr("Filter models")
                placeholder: qsTr("Filter by name")
            }

            Rectangle {
                visible: root.filteredModels.length > 0
                width: parent.width
                height: Math.min(modelList.contentHeight, 232) + 10
                radius: 10
                color: "#0e1722"
                border.width: 1
                border.color: modelList.activeFocus ? "#7ebfff" : "#253548"

                ListView {
                    id: modelList
                    x: 5
                    y: 5
                    width: parent.width - 10
                    height: parent.height - 10
                    clip: true
                    boundsBehavior: Flickable.StopAtBounds
                    spacing: 3
                    model: root.filteredModels
                    currentIndex: -1
                    activeFocusOnTab: count > 0
                    Accessible.role: Accessible.List
                    Accessible.name: qsTr("Available models")
                    Keys.onUpPressed: {
                        if (count === 0) return
                        currentIndex = Math.max(0, currentIndex <= 0 ? 0 : currentIndex - 1)
                        positionViewAtIndex(currentIndex, ListView.Contain)
                    }
                    Keys.onDownPressed: {
                        if (count === 0) return
                        currentIndex = Math.min(count - 1, currentIndex < 0 ? 0 : currentIndex + 1)
                        positionViewAtIndex(currentIndex, ListView.Contain)
                    }
                    Keys.onReturnPressed: {
                        if (currentIndex >= 0 && currentIndex < count)
                            controller.apply({ model: root.filteredModels[currentIndex] })
                    }
                    Keys.onSpacePressed: {
                        if (currentIndex >= 0 && currentIndex < count)
                            controller.apply({ model: root.filteredModels[currentIndex] })
                    }

                    delegate: Rectangle {
                        id: modelRow
                        required property string modelData
                        required property int index
                        readonly property bool saved: modelData === root.cfg.model
                        readonly property bool cursor: ListView.isCurrentItem

                        width: modelList.width
                        height: 38
                        radius: 8
                        color: saved ? "#2d4a6e"
                             : cursor ? "#1d2d40"
                             : rowHover.containsMouse ? "#172432" : "transparent"
                        border.width: 1
                        border.color: saved ? "#4f7fae" : "transparent"

                        Text {
                            x: 12
                            anchors.verticalCenter: parent.verticalCenter
                            width: parent.width - 24
                            text: modelRow.modelData
                            color: modelRow.saved ? "#ffffff" : "#c9d5e5"
                            font.pixelSize: 13
                            font.weight: modelRow.saved ? Font.DemiBold : Font.Normal
                            elide: Text.ElideRight
                            textFormat: Text.PlainText
                        }

                        MouseArea {
                            id: rowHover
                            anchors.fill: parent
                            hoverEnabled: true
                            cursorShape: Qt.PointingHandCursor
                            onClicked: {
                                modelList.currentIndex = modelRow.index
                                modelList.forceActiveFocus()
                                controller.apply({ model: modelRow.modelData })
                            }
                        }
                    }
                }
            }

            Text {
                visible: root.filteredModels.length === 0
                width: parent.width
                text: qsTr("No models match this filter.")
                color: "#97a7bc"
                font.pixelSize: 13
                textFormat: Text.PlainText
            }

        }
    }

    SettingsSection {
        visible: controller.tiers.length > 0
        width: parent.width
        title: qsTr("Speed")
        hint: qsTr("How long %1 thinks before each step.").arg(root.providerTitle)

        Choice {
            width: parent.width
            value: root.cfg.speed
            options: root.speedOptions
            onPicked: function(id) { controller.apply({ speed: id }) }
        }
    }

    SettingsSection {
        visible: root.controller.capped
        width: parent.width
        title: qsTr("Spending limit")
        hint: root.spendingHint

        SettingRow {
            width: parent.width
            title: qsTr("Daily spend cap")
            hint: qsTr("US dollars per day.")

            Field {
                id: capField
                width: 190
                prefix: "$"
                label: qsTr("Daily spend cap in US dollars")
                placeholder: "0.00"
                onAccepted: root.commitCap()
            }

            Text {
                width: parent.width
                text: root.capStateText
                color: root.cfg.daily_spend_cap_cents === 0 ? "#ff8a8a" : "#9fd7ba"
                font.pixelSize: 13
                wrapMode: Text.WordWrap
                textFormat: Text.PlainText
            }
        }
    }
}
