import QtQuick
import app.chilpa.kit
import app.chilpa
import app.chilpa.tags
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "../Theme"
import "../Patterns"

// The listener's tags: the packed cloud, a third of the window at most, with every tag in View
// all; picking words selects what carries all of them, to play, to keep as
// an occasion list or to see in Library. Under it the occasion lists and
// the suggestions; what needs the analyzer waits until it is ready.
Flickable {
    id: page
    // The picked tag ids.
    property var picked: []
    // cloud, all or review.
    property string mode: "cloud"
    property string query
    property bool tint: SettingsModel.kept("ui.tags.tint") === "true"
    property var suggestions: []
    property string note
    readonly property var doc: JSON.parse(Tags.cloud(JSON.stringify(picked), Tags.rev + I18n.rev + Library.contentRev) || "{}")
    readonly property var everything: doc.tags || []
    readonly property var words: everything.filter(tag => query === "" || tag.label.toLocaleLowerCase().indexOf(query.toLocaleLowerCase()) >= 0)
    readonly property var lists: JSON.parse(Tags.lists(Tags.rev + I18n.rev) || "[]")
    readonly property string mood: JSON.parse(Tags.mood(Tags.rev) || "{}").state || "absent"

    function toggle(id) {
        picked = picked.indexOf(id) >= 0 ? picked.filter(other => other !== id) : picked.concat([id])
    }
    function say(text) {
        note = text
        forget.restart()
    }

    Connections {
        target: Tags
        function onSuggested(found) { page.suggestions = JSON.parse(found || "{}").groups || [] }
        function onNoticed(text) { page.say(text) }
        function onRevChanged() { Tags.suggest() }
    }
    Component.onCompleted: Tags.suggest()
    Timer { id: forget; interval: Motion.toast; onTriggered: page.note = "" }

    contentWidth: width
    contentHeight: column.implicitHeight + Metrics.contentTop + Metrics.contentBottom
    clip: true

    Column {
        id: column
        x: Metrics.contentX
        y: Metrics.contentTop
        width: page.width - Metrics.contentX * 2 // derived: padding on both sides
        spacing: Metrics.gap16

        ScreenHead {
            width: column.width
            title: I18n.tr("Tags", I18n.rev)
            count: page.everything.length > 0 ? String(page.everything.length) : ""
            SearchField {
                objectName: "tagsFind"
                width: Metrics.screenSearch
                placeholder: I18n.tr("Find a tag", I18n.rev)
                onTextChanged: page.query = text
            }
            PillButton {
                objectName: "tagsNewList"
                kind: "primary"
                glyph: Icons.plus
                text: I18n.tr("New occasion list", I18n.rev)
                onClicked: builder.show(null, page.picked)
            }
            IconButton {
                id: more
                tip: I18n.tr("More", I18n.rev)
                glyph: Icons.dots
                onClicked: menu.open()
                Menu {
                    id: menu
                    y: more.height
                    entries: [
                        { text: I18n.tr("Color by group", I18n.rev), checked: page.tint, keepOpen: true },
                        { separator: true },
                        { text: I18n.tr("Export tags…", I18n.rev) },
                        { text: I18n.tr("Import tags…", I18n.rev) }
                    ]
                    onChosen: index => {
                        if (index === 0) {
                            page.tint = !page.tint
                            SettingsModel.keep("ui.tags.tint", String(page.tint))
                        } else if (index === 2) Tags.exportTags()
                        else if (index === 3) Tags.importTags()
                    }
                }
            }
        }

        Text {
            objectName: "tagsNote"
            visible: page.note !== ""
            text: page.note
            color: Theme.color.textSecondary
            font.pixelSize: Type.row
        }

        Text {
            objectName: "tagsEmpty"
            visible: page.everything.length === 0 && page.mode !== "review"
            width: column.width
            wrapMode: Text.WordWrap
            text: I18n.tr("No tags yet. Open a track's or a record's menu and choose Tags, or take one of the suggestions below.", I18n.rev)
            color: Theme.color.textSecondary
            font.pixelSize: Type.body
        }

        TagCloud {
            id: cloud
            objectName: "tagsCloud"
            visible: page.mode === "cloud" && page.words.length > 0
            width: column.width
            height: Math.max(TagsTheme.cloudMin, Math.round(page.Window.height * TagsTheme.cloudShare))
            tags: page.words
            tint: page.tint
            onToggled: id => page.toggle(id)
        }
        Text {
            objectName: "tagsViewAll"
            visible: page.mode === "cloud" && page.words.length > 0
            anchors.right: parent.right
            text: cloud.hidden > 0 ? I18n.trArgs("View all {} · {} not shown", [page.words.length, cloud.hidden], I18n.rev)
                                   : I18n.trArgs("View all {}", [page.words.length], I18n.rev)
            color: viewAll.hovered ? Theme.color.textPrimary : Theme.color.textSecondary
            font.pixelSize: Type.meta
            HoverHandler { id: viewAll; cursorShape: Qt.PointingHandCursor }
            TapHandler { onTapped: page.mode = "all" }
        }

        PillButton {
            objectName: "tagsBackToCloud"
            visible: page.mode === "all"
            kind: "ghost"
            glyph: Icons.chevronLeft
            text: I18n.tr("Cloud", I18n.rev)
            onClicked: page.mode = "cloud"
        }
        TagBars {
            objectName: "tagsAll"
            visible: page.mode === "all"
            width: column.width
            tags: page.words
            onToggled: id => page.toggle(id)
        }

        TagPickBar {
            objectName: "tagsPick"
            visible: page.picked.length > 0 && page.mode !== "review"
            width: column.width
            picked: page.everything.filter(tag => tag.picked)
            count: page.doc.count || 0
            length: page.doc.length || ""
            onSaveAsList: builder.show(null, page.picked)
            onClear: page.picked = []
        }

        Flow {
            visible: page.mode !== "review"
            width: column.width
            spacing: Metrics.gap20
            OccasionShelf {
                width: Math.max(column.width * 0.6, Math.min(column.width, TagsTheme.card * 3)) // derived: most of the row, at least three cards
                lists: page.lists
                onCreate: builder.show(null, page.picked)
                onChange: list => builder.show(list, [])
                onCopied: text => page.say(text)
            }
            TagSuggestionsCard {
                objectName: "tagsSuggestions"
                width: Math.min(column.width, Math.max(TagsTheme.reviewSide, column.width * 0.35)) // derived: a column beside the lists
                groups: page.suggestions
                mood: page.mood
                onReview: page.mode = "review"
            }
        }

        TagReview {
            objectName: "tagsReview"
            visible: page.mode === "review"
            width: column.width
            groups: page.suggestions
            onBack: page.mode = "cloud"
        }
    }

    OccasionBuilder {
        id: builder
        onSaved: text => { Playlists.rev += 1; page.say(text) }
    }
}
