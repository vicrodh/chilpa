import QtQuick
import app.chilpa.kit
import app.chilpa
import app.chilpa.tags
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Theme"

// The packed cloud: the words on a spiral, the largest at the centre, as the
// facade lays them out (`Tags.pack`). Each word is measured once, as its
// advance per pixel at the regular and the bold weight, and laid out again
// when the pick or the area changes; then the words glide to their places.
// Nothing moves at rest. A word that does not fit is counted in `hidden`,
// not shrunk: View all shows it.
Item {
    id: cloud
    // The facade's words: {id, label, group, value, picked}.
    property var tags: []
    property bool tint: false
    property var placed: []
    property int hidden: 0
    property var units: ({})
    // The first layout lands; only later ones glide.
    property bool glide: false
    signal toggled(int id)

    // One stop of Tab: the arrows go from word to word, in the order they are
    // read or to the nearest line, and Enter or Space picks the one marked.
    property int marked: 0
    readonly property var walk: placed.filter(word => word.shown).sort((a, b) => middle(a.y, a.height) - middle(b.y, b.height) || a.x - b.x)
    activeFocusOnTab: walk.length > 0
    onActiveFocusChanged: if (activeFocus && !walk.some(word => word.id === marked)) marked = walk.reduce((most, word) => word.size > most.size ? word : most).id
    function middle(from, length) { return from + length / 2 } // derived: half of it
    function step(by) {
        const at = walk.findIndex(word => word.id === marked)
        if (walk.length > 0) marked = walk[Math.max(0, Math.min(walk.length - 1, at + by))].id
    }
    function line(by) {
        const from = walk.find(word => word.id === marked)
        if (!from) return
        let best = null, near = Infinity
        for (const word of walk) {
            const down = (middle(word.y, word.height) - middle(from.y, from.height)) * by
            if (down < middle(0, Math.min(from.height, word.height))) continue // The same line.
            const far = down + Math.abs(middle(word.x, word.width) - middle(from.x, from.width))
            if (far < near) { near = far; best = word }
        }
        if (best) marked = best.id
    }
    Keys.onPressed: event => {
        if (event.key === Qt.Key_Space || event.key === Qt.Key_Return || event.key === Qt.Key_Enter) { if (!event.isAutoRepeat && byId[marked]) toggled(marked) }
        else if (event.key === Qt.Key_Right) step(1)
        else if (event.key === Qt.Key_Left) step(-1)
        else if (event.key === Qt.Key_Down) line(1)
        else if (event.key === Qt.Key_Up) line(-1)
        else return
        event.accepted = true
    }

    readonly property var byId: {
        const out = {}
        for (const tag of tags) out[tag.id] = tag
        return out
    }

    TextMetrics { id: regular }
    TextMetrics { id: heavy }

    function measure() {
        // Set here, not bound: a cloud born with its words measures them
        // before its bindings run, and a word measured at the default size
        // is laid out a fifth as wide as it is drawn.
        regular.font.pixelSize = TagsTheme.measure
        regular.font.weight = Type.medium
        heavy.font.pixelSize = TagsTheme.measure
        heavy.font.weight = Type.bold
        const next = {}
        for (const tag of tags) {
            const known = units[tag.id]
            if (known && known.label === tag.label) {
                next[tag.id] = known
                continue
            }
            regular.text = tag.label
            heavy.text = tag.label
            next[tag.id] = { label: tag.label, unit: regular.advanceWidth / TagsTheme.measure, bold: heavy.advanceWidth / TagsTheme.measure }
        }
        units = next
    }
    function layout() {
        if (width <= 0 || height <= 0) return
        const words = tags.map(tag => ({ id: tag.id, unit: units[tag.id]?.unit ?? 0, bold: units[tag.id]?.bold ?? 0, value: tag.value, picked: tag.picked === true }))
        const doc = JSON.parse(Tags.pack(JSON.stringify(words), width, height) || "{}")
        placed = doc.words || []
        hidden = doc.hidden || 0
        glide = true
    }
    onTagsChanged: { measure(); layout() }
    onWidthChanged: layout()
    onHeightChanged: layout()

    Repeater {
        model: cloud.placed
        delegate: Text {
            id: word
            required property var modelData
            readonly property var tag: cloud.byId[modelData.id] || ({})
            objectName: "tagWord" + modelData.id
            visible: modelData.shown
            x: modelData.x
            y: modelData.y
            width: modelData.width
            height: modelData.height
            text: tag.label || ""
            font.pixelSize: modelData.size
            font.weight: modelData.weight
            horizontalAlignment: Text.AlignHCenter
            verticalAlignment: Text.AlignVCenter
            color: tag.picked ? Theme.color.accent : cloud.tint ? TagsTheme.of(tag.group) : Theme.color.textPrimary
            opacity: modelData.faded ? TagsTheme.faded : 1
            font.underline: pointer.hovered
            Accessible.role: Accessible.Button
            Accessible.name: tag.label || ""
            Accessible.focusable: true
            Accessible.checkable: true
            Accessible.checked: tag.picked === true
            Accessible.onPressAction: cloud.toggled(word.modelData.id)
            Accessible.description: I18n.trCount("{} track", "{} tracks", tag.value || 0, I18n.rev)
            Behavior on x { enabled: cloud.glide; NumberAnimation { duration: Motion.panel; easing.type: Easing.OutCubic } }
            Behavior on y { enabled: cloud.glide; NumberAnimation { duration: Motion.panel; easing.type: Easing.OutCubic } }
            Behavior on font.pixelSize { enabled: cloud.glide; NumberAnimation { duration: Motion.panel; easing.type: Easing.OutCubic } }
            Behavior on opacity { enabled: cloud.glide; NumberAnimation { duration: Motion.base } }
            FocusRing { objectName: "tagWordRing"; control: word; gap: Metrics.gap2; visible: cloud.activeFocus && cloud.marked === word.modelData.id }
            HoverHandler { id: pointer; cursorShape: Qt.PointingHandCursor }
            TapHandler { onTapped: cloud.toggled(word.modelData.id) }
        }
    }
}
