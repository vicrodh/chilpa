import QtQuick
import app.chilpa.kit
import app.chilpa
import app.chilpa.tags
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "../Theme"
import "../Components"
import "../Patterns"

// The listener's tags: the packed cloud, a third of the window at most, with
// every tag in View all; picking words selects what carries all of them, to
// play, to keep as an occasion list or to see in Library. Under it the
// occasion lists and the ideas for more. With no tag there is an explanation
// in place of the cloud, and something to begin with.
//
// It is read once, when it opens, and again only for what the listener does:
// the ideas are the ones it opened with, and each says what became of it.
Flickable {
    id: page
    property int visit: 0
    // The tags and the lists; null until they come.
    property var doc: null
    // The ideas, which take longer.
    property var found: null
    // What was answered to each idea, by its key.
    property var answers: ({})
    // The picked tag ids.
    property var picked: []
    // cloud or all.
    property string mode: "cloud"
    property string note
    // Moods was not sent away on this page.
    property bool mention: true
    // The explanation stays while ideas are answered, or what was answered
    // would move from under the pointer; it gives way to the cloud when a tag
    // comes from anywhere else.
    property bool fresh: false
    // Only an answer to an idea has changed the tags since they were read.
    property bool answering: false

    readonly property var everything: doc ? doc.tags : []
    readonly property var words: everything.filter(tag => tag.label.toLocaleLowerCase().indexOf(head.query.toLocaleLowerCase()) >= 0)
    readonly property var lists: doc ? doc.lists : []
    readonly property bool listed: !fresh && lists.length > 0
    readonly property var sections: found ? found.sections : []
    function section(kind) { return sections.find(section => section.kind === kind) || null }
    readonly property var ready: section("ready")
    readonly property var copies: section("copies")
    readonly property var moods: section("moods")
    readonly property var heard: section("heard")
    // Beside the lists there is room for the ideas, kept for them until they
    // come: the lists do not move.
    readonly property bool aside: !!doc && doc.moods && listed && column.width >= TagsTheme.asideFrom

    function read() { Tags.read(visit, JSON.stringify(picked)) }
    function toggle(id) {
        picked = picked.indexOf(id) >= 0 ? picked.filter(other => other !== id) : picked.concat([id])
        read()
    }
    function say(text) {
        note = text
        forget.restart()
    }
    function settle(key, what) {
        const next = Object.assign({}, answers)
        next[key] = what
        answers = next
    }
    function sent(key) { settle(key, { state: "busy", count: 0 }) }

    Component.onCompleted: visit = Tags.open("[]")
    Component.onDestruction: Tags.leave(visit)
    Connections {
        target: Tags
        function onArrived(visit, told) {
            if (visit !== page.visit) return
            const doc = JSON.parse(told)
            if (doc.error) { page.say(doc.error); return }
            if (!page.doc || !page.answering) page.fresh = doc.tags.length === 0
            const first = !page.doc
            page.answering = false
            page.doc = doc
            // One that is gone cannot be picked; one picked since stays.
            page.picked = page.picked.filter(id => doc.tags.some(tag => tag.id === id))
            if (first) Tags.ideas(visit)
        }
        function onIdeasArrived(visit, told) { if (visit === page.visit) page.found = JSON.parse(told) }
        function onAnswered(visit, told) {
            if (visit !== page.visit) return
            const said = JSON.parse(told)
            if (said.error) page.say(I18n.tr("That change couldn't be saved.", I18n.rev))
            page.settle(said.key, { state: said.state, count: said.count || 0 })
            if (!said.error) page.answering = true
        }
        function onNoticed(text) { page.say(text) }
        function onRevChanged() { page.read() }
    }
    // The names of Chilpa's own words are the window's.
    readonly property int tongue: I18n.rev
    onTongueChanged: if (doc) read()
    Timer { id: forget; interval: Motion.toast; onTriggered: page.note = "" }

    // What takes the keyboard comes into sight.
    readonly property Item focused: Window.activeFocusItem
    onFocusedChanged: {
        let at = focused
        while (at && at !== column) at = at.parent
        if (!at || focused === column) return
        const top = focused.mapToItem(column, 0, 0).y + column.y, foot = top + focused.height
        const seen = Math.min(height, height - Metrics.contentBottom + Metrics.gap24) // The player covers the rest.
        if (top - Metrics.gap24 < contentY) contentY = Math.max(0, top - Metrics.gap24)
        else if (foot > contentY + seen) contentY = Math.max(0, Math.min(contentHeight - height, foot - seen))
    }

    contentWidth: width
    contentHeight: column.implicitHeight + Metrics.contentTop + Metrics.contentBottom
    clip: true

    Column {
        id: column
        x: Metrics.contentX
        y: Metrics.contentTop
        width: page.width - Metrics.contentX * 2 // derived: padding on both sides
        spacing: Metrics.gap24

        TagsHead {
            id: head
            width: column.width
            fresh: page.fresh
            total: page.everything.length
            onNewList: builder.show(null, page.picked)
        }

        Text {
            objectName: "tagsNote"
            visible: page.note !== ""
            width: column.width
            wrapMode: Text.WordWrap
            text: page.note
            color: Theme.color.textSecondary
            font.pointSize: Type.row
        }

        TagsWelcome {
            objectName: "tagsFresh"
            visible: page.fresh
            width: Math.min(column.width, TagsTheme.reading)
        }

        TagCloud {
            id: cloud
            objectName: "tagsCloud"
            visible: !page.fresh && page.mode === "cloud" && page.words.length > 0
            width: column.width
            height: Math.max(TagsTheme.cloudMin, Math.round(page.Window.height * TagsTheme.cloudShare))
            tags: page.words
            tint: head.tint
            onToggled: id => page.toggle(id)
        }
        PagePill {
            objectName: "tagsViewAll"
            visible: cloud.visible
            anchors.right: parent.right
            kind: "ghost"
            text: cloud.hidden > 0 ? I18n.trArgs("View all {} · {} not shown", [page.words.length, cloud.hidden], I18n.rev)
                                   : I18n.trArgs("View all {}", [page.words.length], I18n.rev)
            onClicked: { page.mode = "all"; back.forceActiveFocus(Qt.OtherFocusReason) }
        }

        PagePill {
            id: back
            objectName: "tagsBackToCloud"
            visible: !page.fresh && page.mode === "all"
            kind: "ghost"
            glyph: Icons.chevronLeft
            text: I18n.tr("Cloud", I18n.rev)
            onClicked: page.mode = "cloud"
        }
        TagBars {
            objectName: "tagsAll"
            visible: back.visible
            width: column.width
            tags: page.words
            onToggled: id => page.toggle(id)
        }

        TagPickBar {
            objectName: "tagsPick"
            visible: page.picked.length > 0 && !!page.doc
            width: column.width
            picked: page.everything.filter(tag => tag.picked)
            count: page.doc ? page.doc.count : 0
            length: page.doc ? page.doc.length : ""
            onSaveAsList: builder.show(null, page.picked)
            onClear: { page.picked = []; page.read() }
        }

        Flow {
            visible: page.listed || !!page.ready
            width: column.width
            spacing: Metrics.gap24
            OccasionShelf {
                id: shelf
                objectName: "tagsLists"
                visible: page.listed
                width: page.aside ? Math.floor((column.width - Metrics.gap24) * TagsTheme.listsShare) : column.width
                lists: page.lists
                onChange: list => builder.show(list, [])
                onCopied: text => page.say(text)
            }
            IdeaRows {
                id: besides
                objectName: "tagsReady"
                visible: !!page.ready
                width: page.aside ? column.width - shelf.width - Metrics.gap24 : column.width
                title: I18n.tr("Ready to become tags", I18n.rev)
                ideas: page.ready ? page.ready.ideas : []
                visit: page.visit
                answers: page.answers
                onSent: key => page.sent(key)
            }
        }
        IdeaRows {
            objectName: "tagsCopies"
            visible: !!page.copies
            width: column.width
            title: I18n.tr("Same recording, no tag yet", I18n.rev)
            ideas: page.copies ? page.copies.ideas : []
            visit: page.visit
            answers: page.answers
            onSent: key => page.sent(key)
        }
        IdeaCards {
            objectName: "tagsMoods"
            visible: !!page.moods
            width: column.width
            ideas: page.moods ? page.moods.ideas : []
            visit: page.visit
            answers: page.answers
            onSent: key => page.sent(key)
        }
        HeardCards {
            objectName: "tagsHeard"
            visible: !!page.heard
            width: column.width
            albums: page.heard ? page.heard.albums : []
            first: page.heard ? page.heard.first : true
        }
        Text {
            objectName: "tagsAnywhere"
            visible: page.fresh && !!page.found && !page.moods
            width: column.width
            wrapMode: Text.WordWrap
            text: I18n.tr("You can also tag from the menu of any track or album.", I18n.rev)
            color: Theme.color.textSecondary
            font.pointSize: Type.row
        }
        MoodsLine {
            objectName: "tagsMention"
            visible: !!page.found && page.found.mention && page.mention
            width: column.width
            onSeen: Navigation.goKey("settings", "moods")
            onSentAway: {
                page.mention = false
                SettingsModel.keep("ui.tags.mentionMoods", "false")
            }
        }
    }

    OccasionBuilder {
        id: builder
        onSaved: text => { Playlists.rev += 1; page.say(text) }
    }
}
