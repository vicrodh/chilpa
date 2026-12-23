import QtQuick
import app.chilpa
import app.chilpa.kit
import app.chilpa.lyrics
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// I keep lyric actions above the source footer, with their menu to the left.
Item {
    id: actions
    property var lyrics: null
    property bool translationAvailable: false
    property bool translating: false
    readonly property bool found: lyrics !== null && !!lyrics.document && !!lyrics.revision
    signal translationToggled()
    implicitWidth: Metrics.button28
    implicitHeight: (translationAvailable ? translationButton.height : 0) + (found ? more.height : 0)
        + (translationAvailable && found ? Metrics.gap6 : 0)
    // The sources that have these lyrics, while the menu lists them.
    property bool choosing: false
    property var known: ({ looking: false, failed: false, sources: [] })
    function read() { known = JSON.parse(LyricsSources.found()) }
    function look() { if (LyricsSources.look(lyrics.revision)) { read(); choosing = true } }
    // Lyrics that change close the menu, unless the list is still for them:
    // a translation that arrives does not take it away.
    onLyricsChanged: {
        if (!actionsMenu || !actionsMenu.opened) return
        if (choosing && found) read()
        if (!choosing || !found || known.sources.length === 0) actionsMenu.close()
    }
    function timing(kind) {
        return kind === "word" || kind === "syllable" ? I18n.tr("Word by word", I18n.rev) : kind === "line" ? I18n.tr("Line by line", I18n.rev) : I18n.tr("Not synced", I18n.rev)
    }
    readonly property var actionEntries: [
        {text: I18n.tr("Change source", I18n.rev), glyph: Lucide.searchCode, family: Lucide.font, act: "sources", keepOpen: true, enabled: !!lyrics && lyrics.can_change_source === true},
        {text: I18n.tr("Wrong lyric", I18n.rev), glyph: Lucide.flagTriangleRight, family: Lucide.font, act: "wrong"}
    ]
    readonly property var sourceEntries: known.sources.map(source => ({text: source.name, hint: timing(source.timing), act: "choose", source: source.id, checked: source.current})).concat(
        known.looking ? [{text: I18n.tr("Searching…", I18n.rev), note: true}]
        : known.sources.length < 2 && !known.failed ? [{text: I18n.tr("No other source has them", I18n.rev), note: true}]
        : known.failed ? [{text: I18n.tr("Some sources did not answer", I18n.rev), note: true}] : [])
    // It runs only while somebody is still to answer and the list is seen.
    Timer { interval: Motion.poll; repeat: true; running: actions.choosing && actions.known.looking && actionsMenu.opened; onTriggered: actions.read() }
    onVisibleChanged: if (!visible && actionsMenu) actionsMenu.close()

    IconButton {
        id: translationButton
        objectName: "translateButton"
        visible: actions.translationAvailable
        tip: actions.translating ? I18n.tr("Hide translation", I18n.rev) : I18n.tr("Show translation", I18n.rev)
        glyph: Lucide.languages
        iconFamily: Lucide.font
        round: true
        checked: actions.translating
        onClicked: actions.translationToggled()
    }
    IconButton {
        id: more
        objectName: "lyricsActionsButton"
        y: actions.translationAvailable ? translationButton.height + Metrics.gap6 : 0
        visible: actions.found
        tip: I18n.tr("More options", I18n.rev)
        glyph: Lucide.ellipsis
        iconFamily: Lucide.font
        round: true
        checked: actionsMenu.opened
        onClicked: actionsMenu.opened ? actionsMenu.close() : actionsMenu.open()
    }
    Menu {
        id: actionsMenu
        objectName: "lyricsActionsMenu"
        parent: more
        x: -width - Metrics.gap6
        y: more.height - height
        title: actions.choosing ? I18n.tr("Lyrics source", I18n.rev) : ""
        entries: actions.choosing ? actions.sourceEntries : actions.actionEntries
        // On opening, not on closing: a choice is read after the menu closes.
        onAboutToShow: actions.choosing = false
        onChosen: index => {
            if (!actions.found) return
            const revision = actions.lyrics.revision, entry = entries[index]
            if (entry.act === "sources") actions.look()
            else if (entry.act === "wrong") Player.rejectLyrics(revision)
            else if (entry.act === "choose" && !entry.checked) LyricsSources.choose(revision, entry.source)
        }
    }
}
