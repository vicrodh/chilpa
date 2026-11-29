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
    // "library", "any" or a source's id.
    property string from: "library"
    property bool onlyNew: false
    property alias prompt: field.text
    signal start(var request)

    readonly property var modes: ["playlist", "songs", "albums"]
    readonly property var range: (options.modes || {})[mode] || SlopTheme.bounds[mode]
    readonly property string provider: options.provider_name || options.provider || ""
    readonly property string request: field.text.trim()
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
    // Again what an earlier request asked, from Recent.
    function fill(entry) {
        choose(entry.mode || "playlist")
        count = Math.max(range[0], Math.min(range[1], Number(entry.count) || count))
        from = !entry.from || entry.from.kind === "library" ? "library" : entry.from.kind === "any" ? "any" : (entry.from.source || "library")
        field.text = entry.prompt || ""
    }
    function payload() {
        const where = from === "library" || from === "any" ? { kind: from } : { kind: "source", source: from }
        return { mode: mode, count: count, from: where, only_new: from !== "library" && onlyNew, prompt: request }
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
        Row {
            width: ask.width
            spacing: Metrics.gap8
            Text { id: tryLabel; text: I18n.tr("Try", I18n.rev); color: Theme.color.textTertiary; font.pixelSize: Type.small; anchors.verticalCenter: parent.verticalCenter }
            Flow {
                width: ask.width - tryLabel.width - chars.width - Metrics.gap8 * 2 // derived: what the label and the counter leave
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
            Text {
                id: chars
                objectName: "slopChars"
                text: I18n.trArgs("{} / {}", [field.text.length, SlopTheme.promptLimit], I18n.rev)
                color: Theme.color.textTertiary
                font.pixelSize: Type.small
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
            font.pixelSize: Type.small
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
                    active: ask.from === modelData.id
                    onClicked: ask.from = modelData.id
                }
            }
        }
    }

    Row {
        visible: ask.from !== "library"
        spacing: Metrics.gap8
        Toggle { objectName: "slopOnlyNew"; checked: ask.onlyNew; onToggled: on => ask.onlyNew = on }
        Text { text: I18n.tr("Only what I don't have yet", I18n.rev); color: Theme.color.textPrimary; font.pixelSize: Type.row; anchors.verticalCenter: parent.verticalCenter }
    }

    Text {
        objectName: "slopPrivacy"
        width: ask.width
        wrapMode: Text.WordWrap
        text: ask.options.local === true ? I18n.tr("The model runs on this computer: your request does not leave it.", I18n.rev)
            : ask.from === "library" ? I18n.trArgs("{} receives your request. If your library falls short, you choose how to go on.", [ask.provider], I18n.rev)
            : I18n.trArgs("{} receives your request and nothing from your library.", [ask.provider], I18n.rev)
        color: Theme.color.textSecondary
        font.pixelSize: Type.small
    }

    PillButton {
        objectName: "slopStart"
        kind: "primary"
        glyph: Icons.soup
        enabled: !ask.busy && ask.request !== ""
        text: ask.mode === "songs" ? I18n.tr("Recommend songs", I18n.rev)
            : ask.mode === "albums" ? I18n.tr("Recommend albums", I18n.rev) : I18n.tr("Make the playlist", I18n.rev)
        onClicked: ask.start(ask.payload())
    }
}
