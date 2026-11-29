import QtQuick
import app.chilpa.kit
import app.chilpa
import app.chilpa.tags
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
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
            Accessible.description: I18n.trCount("{} track", "{} tracks", tag.value || 0, I18n.rev)
            Behavior on x { enabled: cloud.glide; NumberAnimation { duration: Motion.panel; easing.type: Easing.OutCubic } }
            Behavior on y { enabled: cloud.glide; NumberAnimation { duration: Motion.panel; easing.type: Easing.OutCubic } }
            Behavior on font.pixelSize { enabled: cloud.glide; NumberAnimation { duration: Motion.panel; easing.type: Easing.OutCubic } }
            Behavior on opacity { enabled: cloud.glide; NumberAnimation { duration: Motion.base } }
            HoverHandler { id: pointer; cursorShape: Qt.PointingHandCursor }
            TapHandler { onTapped: cloud.toggled(word.modelData.id) }
        }
    }
}
