import QtQuick
import app.chilpa
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme/SectionChoices.js" as SectionChoices

// Which sections a genre's overview shows between its description and its
// genre tags, and in what order: one choice for every genre, kept as the
// Home keeps its own. The screen hands in the Customize dialog the Home
// opens, the sources' SectionsCustomizer, without a count per section.
Item {
    id: choices
    property string preference: "ui.genre.sections"
    property Component dialog
    // [{id, enabled}], read when the overview is made so it opens in that order.
    property var kept: read()
    readonly property var available: [
        { id: "albums", title: I18n.tr("Albums in your library", I18n.rev) },
        { id: "artists", title: I18n.tr("Artists in your library", I18n.rev) },
        { id: "releases", title: I18n.tr("New releases from your plugins", I18n.rev) },
        { id: "discovery", title: I18n.tr("Artist discovery", I18n.rev) },
        { id: "subgenres", title: I18n.tr("Subgenres", I18n.rev) }
    ]
    readonly property var sections: SectionChoices.order(available, kept)
    // Only these are placed: a hidden section is never made.
    readonly property var shown: sections.filter(section => section.enabled !== false).map(section => ({ id: section.id }))
    function read() { try { return JSON.parse(SettingsModel.kept(preference) || "[]") } catch (_) { return [] } }
    function restore() { kept = read() }
    function change(index, field, value) {
        const rows = sections.map(s => ({ id: s.id, enabled: s.enabled !== false }))
        rows[index][field] = value
        keep(rows)
    }
    function move(index, delta) {
        const rows = sections.map(s => ({ id: s.id, enabled: s.enabled !== false }))
        const other = index + delta
        if (other < 0 || other >= rows.length)
            return
        const row = rows[index]; rows[index] = rows[other]; rows[other] = row
        keep(rows)
    }
    function keep(rows) { kept = rows; SettingsModel.keep(preference, JSON.stringify(rows)) }
    function customize() {
        if (!dialog) return
        customization.active = true; customization.item.open()
    }

    Loader { id: customization; active: false; sourceComponent: choices.dialog }
    Binding { target: customization.item; property: "sections"; value: choices.sections; when: !!customization.item }
    Connections {
        target: customization.item
        function onToggled(index, on) { choices.change(index, "enabled", on) }
        function onMoved(index, delta) { choices.move(index, delta) }
        function onRestored() { choices.keep([]) }
    }
}
