import QtQuick
import app.chilpa.kit
import app.chilpa.themes
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"

// The theme's control in Settings (QBZ's Theme row): a button that cycles
// the list through every theme, the dark ones and the light ones, and the
// list itself, with its search. Auto and Custom are listed only with every
// theme, as QBZ lists them. The heart marks the theme chosen, and the marked
// ones come first; the menu takes a theme from a file or to one.
Row {
    id: picker

    // Every theme, as the row of Settings carries them.
    property var options: []
    property var values: []
    property string value

    signal picked(string value)

    readonly property var doc: {
        try { return JSON.parse(ThemeEditor.state) } catch (_) { return ({}) }
    }
    readonly property int filter: picker.doc.filter || 0
    readonly property var light: picker.doc.light || []
    readonly property var favorites: picker.doc.favorites || []
    readonly property bool favorite: picker.favorites.indexOf(picker.value) >= 0
    readonly property string themeFiles: JSON.stringify([{name: I18n.tr("Chilpa theme", I18n.rev), extensions: ["json"]}])
    function isFavorite(place) { return picker.favorites.indexOf(picker.values[place]) >= 0 }
    // The places in the full list the filter keeps, the favorites first and
    // both parts in the list's order.
    readonly property var kept: {
        const out = []
        for (let i = 0; i < picker.values.length; i++) {
            const slug = picker.values[i]
            const synthetic = slug === "auto" || slug === "custom"
            const isLight = picker.light.indexOf(slug) >= 0
            if (picker.filter === 1 && (isLight || synthetic)) continue
            if (picker.filter === 2 && (!isLight || synthetic)) continue // derived: the light filter
            out.push(i)
        }
        return out.filter(picker.isFavorite).concat(out.filter((i) => !picker.isFavorite(i)))
    }

    spacing: Metrics.gap8

    Component.onCompleted: ThemeEditor.reload()
    Connections { target: ThemeModel; function onModeChanged() { ThemeEditor.reload() } }
    Connections { target: I18n; function onRevChanged() { ThemeEditor.reload() } }

    IconButton {
        objectName: "themeFavorite"
        anchors.verticalCenter: parent.verticalCenter
        heart: true
        checked: picker.favorite
        glyph: picker.favorite ? Icons.heartFilled : Icons.heart
        tip: picker.favorite ? I18n.tr("Remove from favorites", I18n.rev) : I18n.tr("Add to favorites", I18n.rev)
        onClicked: ThemeEditor.setFavorite(picker.value, !picker.favorite)
    }
    IconButton {
        objectName: "themeFilter"
        anchors.verticalCenter: parent.verticalCenter
        glyph: picker.filter === 1 ? Icons.moon : picker.filter === 2 ? Icons.sun : Icons.sunMoon // derived: the light filter
        tip: picker.filter === 1 ? I18n.tr("Dark themes", I18n.rev)
            : picker.filter === 2 ? I18n.tr("Light themes", I18n.rev) // derived: the light filter
            : I18n.tr("All themes", I18n.rev)
        onClicked: ThemeEditor.setFilter((picker.filter + 1) % 3) // derived: three filters
    }
    SelectField {
        objectName: "themeList"
        anchors.verticalCenter: parent.verticalCenter
        options: picker.kept.map((i) => picker.options[i])
        values: picker.kept.map((i) => picker.values[i])
        glyphs: picker.kept.map((i) => picker.isFavorite(i) ? Icons.heartFilled : "")
        value: picker.value
        onPicked: (value) => picker.picked(value)
    }
    IconButton {
        id: more
        objectName: "themeFile"
        anchors.verticalCenter: parent.verticalCenter
        glyph: Icons.dots
        tip: I18n.tr("More options", I18n.rev)
        onClicked: fileMenu.need().open()

        Deferred {
            id: fileMenu
            sourceComponent: Menu {
                objectName: "themeFileMenu"
                y: more.height + Metrics.gap4
                x: more.width - width
                entries: [
                    { text: I18n.tr("Import…", I18n.rev) },
                    { text: I18n.tr("Export…", I18n.rev) }
                ].concat(picker.doc.imported === true ? [{ text: I18n.tr("Delete theme", I18n.rev) }] : [])
                onChosen: (index) => index === 0
                    ? SystemDialogs.pickFile("themeImport", I18n.tr("Import theme", I18n.rev), picker.themeFiles)
                    : index === 1 ? SystemDialogs.saveFile("themeExport", I18n.tr("Export theme", I18n.rev), picker.doc.file || "", picker.themeFiles)
                    : confirm.need().open()
            }
        }
        Deferred {
            id: confirm
            sourceComponent: ConfirmationDialog {
                objectName: "themeDelete"
                title: I18n.trArgs("Delete {}?", [picker.doc.title || ""], I18n.rev)
                message: I18n.tr("It is no longer in the list. The file it was imported from stays.", I18n.rev)
                confirmText: I18n.tr("Delete", I18n.rev)
                destructive: true
                // The desktop's theme takes its place.
                onConfirmed: if (ThemeEditor.remove(picker.value)) picker.picked("system")
            }
        }
    }

    Connections {
        target: SystemDialogs
        function onChosen(asker, path) {
            if (asker === "themeExport") ThemeEditor.exportFile(path, ThemeModel.systemDark)
            if (asker !== "themeImport") return
            const slug = ThemeEditor.importFile(path)
            if (slug !== "") picker.picked(slug)
        }
    }
}
