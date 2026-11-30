import QtQuick
import app.chilpa.kit
import app.chilpa
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Theme"

// A new request: the mode, how many, the request in the listener's words,
// where the music may come from, and what leaves this computer. The count
// is bounded by the mode; the number in the text does not decide it.
Column {
    id: ask
    // The plugin's options: {provider, model, local, modes}.
    property var options: ({})
    // The sources the list may come from: [{id, name}].
    property var sources: []
    property bool busy: false
    property string mode: "playlist"
    property int count: SlopTheme.starts.playlist
    // "any" alone, or the picked ones: "library" and the sources' ids.
    property var picked: ["library"]
    readonly property bool libraryOnly: picked.length === 1 && picked[0] === "library"
    property bool onlyNew: false
    property alias prompt: field.text
    signal start(var request)
    // The listener knows the way: the examples go for good.
    signal hideExamples()

    readonly property var modes: ["playlist", "songs", "albums"]
    readonly property var range: (options.modes || {})[mode] || SlopTheme.bounds[mode]
    readonly property string provider: options.provider_name || options.provider || ""
    readonly property string request: field.text.trim()
    readonly property bool showExamples: options.examples !== false
    readonly property var examples: [
        I18n.tr("Make me a playlist of the 100 metal hits of the 80s", I18n.rev),
        I18n.tr("The 50 best pop songs of all time", I18n.rev),
        I18n.tr("A playlist of 20 covers of Juan Gabriel songs", I18n.rev)
    ]

    function choose(next) {
        mode = next
        count = Math.max(range[0], Math.min(range[1], SlopTheme.starts[next]))
    }
    function step(by) { count = Math.max(range[0], Math.min(range[1], count + by * SlopTheme.steps[mode])) }
    // Any of my sources stands alone; the library and each source add up,
    // and the last one picked stays.
    function pick(id) {
        if (id === "any") { picked = ["any"]; return }
        const rest = picked.filter(p => p !== "any")
        const next = rest.indexOf(id) >= 0 ? rest.filter(p => p !== id) : rest.concat([id])
        picked = next.length > 0 ? next : [id]
    }
    function where() {
        if (picked[0] === "any") return { kind: "any" }
        if (libraryOnly) return { kind: "library" }
        const library = picked.indexOf("library") >= 0
        const sources = picked.filter(p => p !== "library")
        return sources.length === 1 && !library ? { kind: "source", source: sources[0] } : { kind: "sources", sources: sources, library: library }
    }
    // Again what an earlier request asked, from Recent.
    function fill(entry) {
        choose(entry.mode || "playlist")
        count = Math.max(range[0], Math.min(range[1], Number(entry.count) || count))
        const from = entry.from || {}
        const ids = from.kind === "any" ? ["any"] : from.kind === "source" ? [from.source]
            : from.kind === "sources" ? (from.library ? ["library"] : []).concat(from.sources || []) : ["library"]
        picked = ids.filter(id => !!id).length > 0 ? ids.filter(id => !!id) : ["library"]
        onlyNew = entry.only_new === true
        field.text = entry.prompt || ""
    }
    function payload() {
        return { mode: mode, count: count, from: where(), only_new: !libraryOnly && onlyNew, prompt: request }
    }

    spacing: Metrics.gap16

    SegmentedControl {
        objectName: "slopMode"
        options: [{ text: I18n.tr("Playlist", I18n.rev) }, { text: I18n.tr("Songs", I18n.rev) }, { text: I18n.tr("Albums", I18n.rev) }]
        current: ask.modes.indexOf(ask.mode)
        onActivated: index => ask.choose(ask.modes[index])
    }

    Column {
        width: ask.width
        spacing: Metrics.gap8
        Text {
            text: ask.mode === "songs" ? I18n.tr("What should the songs be like?", I18n.rev)
                : ask.mode === "albums" ? I18n.tr("What kind of albums?", I18n.rev) : I18n.tr("Describe the playlist", I18n.rev)
            color: Theme.color.textPrimary
            font.pixelSize: Type.body
            font.weight: Type.semibold
        }
        MultilineField {
            id: field
            objectName: "slopPrompt"
            width: ask.width
            maximumLength: SlopTheme.promptLimit
            placeholder: ask.mode === "songs" ? I18n.tr("Songs that sound like early Portishead", I18n.rev)
                : ask.mode === "albums" ? I18n.tr("Albums like Blackwater Park, heavier and newer", I18n.rev)
                : I18n.tr("A road trip through 70s Brazilian funk, no ballads", I18n.rev)
        }
        Item {
            width: ask.width
            height: Math.max(examples.visible ? examples.implicitHeight : 0, chars.implicitHeight)
            Row {
                id: examples
                objectName: "slopExamples"
                visible: ask.showExamples
                width: parent.width - chars.width - Metrics.gap8 // derived: what the counter leaves
                spacing: Metrics.gap8
                Text { id: tryLabel; text: I18n.tr("Try", I18n.rev); topPadding: Metrics.gap6; color: Theme.color.textTertiary; font.pixelSize: Type.row }
                Flow {
                    width: examples.width - tryLabel.width - hide.width - Metrics.gap8 * 2 // derived: what the label and the close button leave
                    spacing: Metrics.gap6
                    Repeater {
                        model: ask.examples
                        delegate: Chip {
                            required property string modelData
                            required property int index
                            objectName: "slopExample" + index
                            text: modelData
                            onClicked: field.text = modelData
                        }
                    }
                }
                IconButton { id: hide; objectName: "slopHideExamples"; glyph: Icons.x; size: Metrics.button24; tip: I18n.tr("Hide the examples for good", I18n.rev); onClicked: ask.hideExamples() }
            }
            Text {
                id: chars
                anchors.right: parent.right
                objectName: "slopChars"
                text: I18n.trArgs("{} / {}", [field.text.length, SlopTheme.promptLimit], I18n.rev)
                color: Theme.color.textTertiary
                font.pixelSize: Type.row
                font.features: { "tnum": 1 }
            }
        }
    }

    Row {
        spacing: Metrics.gap8
        Text { text: I18n.tr("How many", I18n.rev); width: SlopTheme.counter; color: Theme.color.textSecondary; font.pixelSize: Type.row; anchors.verticalCenter: parent.verticalCenter }
        IconButton { objectName: "slopLess"; tip: I18n.tr("Lower the count", I18n.rev); glyph: Icons.minus; enabled: ask.count > ask.range[0]; onClicked: ask.step(-1) }
        Text {
            objectName: "slopCount"
            text: String(ask.count)
            width: SlopTheme.number
            horizontalAlignment: Text.AlignHCenter
            color: Theme.color.textPrimary
            font.pixelSize: Type.body
            font.weight: Type.semibold
            font.features: { "tnum": 1 }
            anchors.verticalCenter: parent.verticalCenter
        }
        IconButton { objectName: "slopMore"; tip: I18n.tr("Raise the count", I18n.rev); glyph: Icons.plus; enabled: ask.count < ask.range[1]; onClicked: ask.step(1) }
        Text {
            text: (ask.mode === "songs" ? I18n.tr("songs", I18n.rev) : ask.mode === "albums" ? I18n.tr("albums", I18n.rev) : I18n.tr("tracks", I18n.rev))
                + " · " + I18n.trArgs("{} to {}", [ask.range[0], ask.range[1]], I18n.rev)
            color: Theme.color.textTertiary
            font.pixelSize: Type.row
            anchors.verticalCenter: parent.verticalCenter
        }
    }

    Row {
        width: ask.width
        spacing: Metrics.gap8
        Text { id: fromLabel; text: I18n.tr("Where from", I18n.rev); width: SlopTheme.counter; color: Theme.color.textSecondary; font.pixelSize: Type.row; anchors.verticalCenter: parent.verticalCenter }
        Flow {
            width: ask.width - fromLabel.width - Metrics.gap8 // derived: what the label leaves
            spacing: Metrics.gap6
            Repeater {
                model: [{ id: "library", name: I18n.tr("My library", I18n.rev) }, { id: "any", name: I18n.tr("Any of my sources", I18n.rev) }].concat(ask.sources)
                delegate: Chip {
                    required property var modelData
                    objectName: "slopFrom_" + modelData.id
                    text: modelData.name
                    active: ask.picked.indexOf(modelData.id) >= 0
                    onClicked: ask.pick(modelData.id)
                }
            }
        }
    }

    Row {
        visible: !ask.libraryOnly
        spacing: Metrics.gap8
        Toggle { objectName: "slopOnlyNew"; checked: ask.onlyNew; onToggled: on => ask.onlyNew = on }
        Text { text: I18n.tr("Only what I don't have yet", I18n.rev); color: Theme.color.textPrimary; font.pixelSize: Type.row; anchors.verticalCenter: parent.verticalCenter }
    }

    Text {
        objectName: "slopPrivacy"
        width: ask.width
        wrapMode: Text.WordWrap
        text: ask.options.local === true ? I18n.tr("The model runs on this computer: your request does not leave it.", I18n.rev)
            : ask.libraryOnly ? I18n.trArgs("{} receives your request. If your library falls short, you choose how to go on.", [ask.provider], I18n.rev)
            : I18n.trArgs("{} receives your request and nothing from your library.", [ask.provider], I18n.rev)
        color: Theme.color.textSecondary
        font.pixelSize: Type.row
    }

    // The click is on its way to the plugin until the request shows.
    Row {
        spacing: Metrics.gap12
        PillButton {
            objectName: "slopStart"
            kind: "primary"
            glyph: Lucide.botMessageSquare
            iconFamily: Lucide.font
            enabled: !ask.busy && ask.request !== ""
            text: ask.mode === "songs" ? I18n.tr("Recommend songs", I18n.rev)
                : ask.mode === "albums" ? I18n.tr("Recommend albums", I18n.rev) : I18n.tr("Make the playlist", I18n.rev)
            onClicked: ask.start(ask.payload())
        }
        BusyMark { objectName: "slopStartBusy"; anchors.verticalCenter: parent.verticalCenter; size: Metrics.iconSm; color: Theme.color.accent; visible: ask.busy; active: visible; clock: Pulse }
    }
}
