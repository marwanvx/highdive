pragma ComponentBehavior: Bound
import QtQuick

// One out of many: a list with the chosen one ticked, and a search above it once it is long.
Column {
    id: list
    // [{id, label, detail, audio, badged, mark}]
    property var options: []
    property string value
    property string label
    property string searchLabel
    // Something that is not in the list can be typed.
    property bool free: false
    property bool searching: options.length > 7
    // As high as it may get.
    property real room: 280
    signal picked(string id)

    readonly property string typed: search.text.trim()
    readonly property bool unlisted: free && typed !== "" && !options.some(o => o.id === typed)
    readonly property var entries: {
        const want = typed.toLowerCase()
        const found = options.filter(o => want === "" || [o.id, o.label, o.detail || ""].some(t => String(t).toLowerCase().includes(want)))
        // Return takes the first, so a name that starts like this goes before one that only mentions it.
        const starts = o => String(o.label).toLowerCase().startsWith(want)
        const sorted = found.filter(starts).concat(found.filter(o => !starts(o)))
        return unlisted ? sorted.concat([{ id: typed, label: qsTr("Use “%1”").arg(typed) }]) : sorted
    }
    function choose(id) {
        search.text = ""
        picked(id)
    }
    function clear() { search.text = "" }
    function find() { search.edit() }

    width: parent ? parent.width : 320
    padding: 6
    spacing: 6

    Field {
        id: search
        visible: list.searching
        width: list.width - 12
        label: list.searchLabel
        placeholder: list.searchLabel
        onEntered: {
            if (list.typed === "" || list.entries.length === 0) return
            const exact = list.options.find(o => o.id === list.typed)
            list.choose(exact || list.free ? list.typed : list.entries[0].id)
        }
    }

    Text {
        visible: list.entries.length === 0
        x: 16
        height: 40
        verticalAlignment: Text.AlignVCenter
        text: qsTr("Nothing found")
        color: "#8f96a4"
        font.pixelSize: 13
    }

    ListView {
        id: view
        readonly property bool ring: activeFocus && Window.window !== null && Window.window.byKeys === true
        visible: count > 0
        width: list.width - 12
        height: Math.min(contentHeight, list.room - 12 - (search.visible ? search.height + 6 : 0))
        clip: true
        boundsBehavior: Flickable.StopAtBounds
        interactive: contentHeight > height
        Wheel { area: view }
        model: list.entries
        currentIndex: -1
        activeFocusOnTab: count > 0
        Accessible.role: Accessible.List
        Accessible.name: list.label
        onActiveFocusChanged: if (activeFocus && currentIndex < 0) currentIndex = Math.max(0, list.entries.findIndex(o => o.id === list.value))
        function step(by) {
            currentIndex = Math.max(0, Math.min(count - 1, currentIndex + by))
            positionViewAtIndex(currentIndex, ListView.Contain)
        }
        function pick() { if (currentIndex >= 0 && currentIndex < count) list.choose(list.entries[currentIndex].id) }
        Keys.onUpPressed: step(-1)
        Keys.onDownPressed: step(1)
        Keys.onReturnPressed: pick()
        Keys.onSpacePressed: pick()

        delegate: Rectangle {
            id: entry
            required property var modelData
            required property int index
            readonly property bool chosen: modelData.id === list.value
            width: ListView.view.width
            height: 40
            radius: 12
            color: over.pressed ? "#262a33" : over.containsMouse ? "#1a1d25" : "transparent"
            border.width: ListView.isCurrentItem && view.ring ? 2 : 0
            border.color: "#8cc4ff"
            Accessible.role: Accessible.ListItem
            Accessible.name: modelData.audio ? modelData.label + ", " + qsTr("Audio") : modelData.label
            Accessible.selected: chosen
            Accessible.onPressAction: list.choose(modelData.id)

            Mark {
                visible: !!entry.modelData.badged
                x: 12
                anchors.verticalCenter: parent.verticalCenter
                mark: entry.modelData.mark
                letter: entry.modelData.label.charAt(0)
            }
            Text {
                id: name
                x: entry.modelData.badged ? 42 : 10
                anchors.verticalCenter: parent.verticalCenter
                width: Math.min(implicitWidth, parent.width - 38 - x - (tag.visible ? tag.width + 8 : 0))
                text: entry.modelData.label
                color: entry.chosen ? "#ffffff" : "#cdd2dc"
                font.pixelSize: 14
                elide: Text.ElideRight
                textFormat: Text.PlainText
            }
            OptionRow.AudioTag {
                id: tag
                visible: !!entry.modelData.audio
                x: name.x + name.width + 8
                anchors.verticalCenter: parent.verticalCenter
            }
            Text {
                x: tag.visible ? tag.x + tag.width + 8 : name.x + name.width + 8
                anchors.verticalCenter: parent.verticalCenter
                width: Math.max(0, parent.width - x - 40)
                text: entry.modelData.detail || ""
                color: "#8f96a4"
                font.pixelSize: 12
                elide: Text.ElideRight
                textFormat: Text.PlainText
            }
            Glyph {
                x: parent.width - 28
                anchors.verticalCenter: parent.verticalCenter
                visible: entry.chosen
                kind: "check"
                size: 16
                color: "#ffffff"
            }
            MouseArea {
                id: over
                anchors.fill: parent
                hoverEnabled: true
                cursorShape: Qt.PointingHandCursor
                onClicked: list.choose(entry.modelData.id)
            }
        }
    }
}
