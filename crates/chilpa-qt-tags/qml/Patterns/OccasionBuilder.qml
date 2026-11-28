import QtQuick
import app.chilpa.kit
import app.chilpa
import app.chilpa.tags
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Theme"
import "../Components"

// An occasion list, said as a sentence: tracks with all (or any) of some
// tags, but not others, about so long, at most so many per artist. The list
// writes itself again when a tag it names changes; "Save as playlist" keeps
// what it holds today as a playlist of its own.
Modal {
    id: builder
    objectName: "occasionBuilder"
    preferredWidth: Math.min(TagsTheme.builderWide, parent ? parent.width - Metrics.modalInset : TagsTheme.builderWide)

    property int playlist: 0
    property string name
    property var allOf: []
    property var noneOf: []
    property bool matchAny: false
    property int minutes: 0
    property int perArtist: 0
    property string error
    // Which side the tag menu adds to: "with" or "without".
    property string adding: "with"
    readonly property var tags: JSON.parse(Tags.all(Tags.rev + I18n.rev) || "[]")
    readonly property var rule: ({ all_of: matchAny ? [] : allOf, any_of: matchAny ? allOf : [], none_of: noneOf, minutes: minutes || null, per_artist: perArtist || null })
    readonly property var preview: JSON.parse(Tags.preview(JSON.stringify(rule), Tags.rev) || "{}")
    readonly property var offered: tags.filter(tag => allOf.indexOf(tag.id) < 0 && noneOf.indexOf(tag.id) < 0)
    signal saved(string note)

    function show(list, picked) {
        playlist = list ? list.playlist : 0
        name = list ? list.name : ""
        matchAny = !!list && list.all_of.length === 0 && list.any_of.length > 0
        allOf = list ? (matchAny ? list.any_of : list.all_of) : (picked || [])
        noneOf = list ? list.none_of : []
        minutes = list ? list.minutes || 0 : 0
        perArtist = list ? list.per_artist || 0 : 0
        error = ""
        open()
    }
    function tagOf(id) { return tags.find(tag => tag.id === id) || ({ label: "", group: "mine" }) }
    function next(values, now) { return values[(values.indexOf(now) + 1) % values.length] }
    function save() {
        const done = JSON.parse(Tags.saveList(JSON.stringify(Object.assign({ playlist: playlist, name: name }, rule))) || "{}")
        if (done.error) {
            error = done.error
            return
        }
        saved(I18n.trArgs("“{}” saved", [name], I18n.rev))
        close()
    }
    function copy() {
        const named = I18n.trArgs("{} ({})", [name, Qt.formatDate(new Date(), Qt.locale().dateFormat(Locale.ShortFormat))], I18n.rev)
        const done = JSON.parse(Tags.copyList(playlist, named) || "{}")
        saved(done.error || I18n.trArgs("Saved as “{}”", [named], I18n.rev))
        close()
    }

    Column {
        width: parent.width
        spacing: Metrics.gap14

        Text {
            text: builder.playlist ? I18n.tr("Edit occasion list", I18n.rev) : I18n.tr("New occasion list", I18n.rev)
            color: Theme.color.textPrimary
            font.pixelSize: Type.section
            font.weight: Type.heading
        }
        TextField {
            objectName: "occasionName"
            width: parent.width
            placeholder: I18n.tr("Name", I18n.rev)
            text: builder.name
            onTextEdited: builder.name = text
        }

        Rectangle {
            width: parent.width
            height: sentence.implicitHeight + Metrics.gap12 * 2 // derived: padding above and below
            radius: Metrics.radiusCard
            color: Theme.color.surfaceWindow
            border.color: Theme.color.strokeHairline
            Column {
                id: sentence
                anchors { left: parent.left; right: parent.right; top: parent.top; margins: Metrics.gap12 }
                spacing: Metrics.gap10
                Flow {
                    width: parent.width
                    spacing: Metrics.gap6
                    Text { height: Metrics.chipHeight; verticalAlignment: Text.AlignVCenter; text: I18n.tr("Tracks with", I18n.rev); color: Theme.color.textSecondary; font.pixelSize: Type.body }
                    PillButton {
                        objectName: "occasionMatch"
                        text: builder.matchAny ? I18n.tr("any of", I18n.rev) : I18n.tr("all of", I18n.rev)
                        onClicked: builder.matchAny = !builder.matchAny
                    }
                    Repeater {
                        model: builder.allOf
                        delegate: TagChip {
                            required property int modelData
                            label: builder.tagOf(modelData).label
                            group: builder.tagOf(modelData).group
                            onRemoved: builder.allOf = builder.allOf.filter(id => id !== modelData)
                        }
                    }
                    IconButton { objectName: "occasionAddWith"; tip: I18n.tr("Add a tag", I18n.rev); glyph: Icons.plus; round: true; onClicked: { builder.adding = "with"; picker.open() } }
                }
                Flow {
                    width: parent.width
                    spacing: Metrics.gap6
                    Text { height: Metrics.chipHeight; verticalAlignment: Text.AlignVCenter; text: I18n.tr("but not", I18n.rev); color: Theme.color.textSecondary; font.pixelSize: Type.body }
                    Repeater {
                        model: builder.noneOf
                        delegate: TagChip {
                            required property int modelData
                            label: builder.tagOf(modelData).label
                            group: builder.tagOf(modelData).group
                            onRemoved: builder.noneOf = builder.noneOf.filter(id => id !== modelData)
                        }
                    }
                    IconButton { tip: I18n.tr("Leave a tag out", I18n.rev); glyph: Icons.plus; round: true; onClicked: { builder.adding = "without"; picker.open() } }
                }
                Flow {
                    width: parent.width
                    spacing: Metrics.gap6
                    Text { height: Metrics.pillHeight; verticalAlignment: Text.AlignVCenter; text: I18n.tr("about", I18n.rev); color: Theme.color.textSecondary; font.pixelSize: Type.body }
                    PillButton {
                        objectName: "occasionLength"
                        text: builder.minutes ? I18n.trCount("{} hour", "{} hours", builder.minutes / 60, I18n.rev) : I18n.tr("any length", I18n.rev) // derived: minutes to hours
                        onClicked: builder.minutes = builder.next(TagsTheme.hours, builder.minutes / 60) * 60 // derived: hours to minutes
                    }
                    Text { height: Metrics.pillHeight; verticalAlignment: Text.AlignVCenter; text: I18n.tr("· at most", I18n.rev); color: Theme.color.textSecondary; font.pixelSize: Type.body }
                    PillButton {
                        text: builder.perArtist ? I18n.trCount("{} per artist", "{} per artist", builder.perArtist, I18n.rev) : I18n.tr("any per artist", I18n.rev)
                        onClicked: builder.perArtist = builder.next(TagsTheme.perArtist, builder.perArtist)
                    }
                }
            }
        }

        Text {
            objectName: "occasionPreview"
            width: parent.width
            wrapMode: Text.WordWrap
            text: (builder.allOf.length === 0) ? I18n.tr("Pick at least one tag for the list.", I18n.rev)
                : I18n.trArgs("{} match · the list holds {}, {}", [builder.preview.matched || 0, builder.preview.picked || 0, builder.preview.length || ""], I18n.rev)
            color: Theme.color.textSecondary
            font.pixelSize: Type.row
        }
        Text {
            visible: builder.error !== ""
            width: parent.width
            wrapMode: Text.WordWrap
            text: builder.error
            color: Theme.color.statusNegative
            font.pixelSize: Type.row
        }
        Row {
            anchors.right: parent.right
            spacing: Metrics.gap8
            PillButton { kind: "ghost"; text: I18n.tr("Cancel", I18n.rev); onClicked: builder.close() }
            PillButton {
                objectName: "occasionCopy"
                visible: builder.playlist > 0
                text: I18n.tr("Save as playlist…", I18n.rev)
                onClicked: builder.copy()
            }
            PillButton {
                objectName: "occasionSave"
                kind: "primary"
                enabled: builder.allOf.length > 0 && builder.name.trim() !== ""
                text: builder.playlist ? I18n.tr("Save", I18n.rev) : I18n.tr("Create list", I18n.rev)
                onClicked: builder.save()
            }
        }
    }

    Menu {
        id: picker
        searchable: true
        heightLimit: Metrics.menuMaxWidth
        entries: builder.offered.map(tag => ({ text: tag.label }))
        onChosen: index => {
            const id = builder.offered[index].id
            if (builder.adding === "with") builder.allOf = builder.allOf.concat([id])
            else builder.noneOf = builder.noneOf.concat([id])
        }
    }
}
