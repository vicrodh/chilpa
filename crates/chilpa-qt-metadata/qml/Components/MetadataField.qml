import QtQuick
import app.chilpa
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"

// One field of the metadata editor: its name above what it holds, and what
// the facade says about it -- the tracks disagree ("mixed"), it was changed,
// a sidecar lays it over the file, or it cannot be saved as it is. As a
// `cell` it is one cell of the tracks' spreadsheet: no name, no frame until
// it has the keyboard. `field` is one entry of the editor's view; the value
// goes back through `edited`.
Item {
    id: root

    property var field: ({})
    // A track's "title" is its own; a record's is the record's.
    property bool ofTrack: false
    property bool cell: false
    // The record is on a server: what is laid over a field was set on this
    // device, not by a sidecar beside a file, and a field it cannot take is
    // one the server does not keep.
    property bool hosted: false

    signal edited(string name, string value)
    // The edit is whole: the field lost the keyboard, or it was picked,
    // toggled or taken off at once.
    signal finished()

    readonly property string name: field.name || ""
    readonly property bool toggle: name === "compilation"
    readonly property bool advisory: name === "explicit"
    readonly property string invalid: field.invalid || ""
    readonly property bool labelled: !cell && !toggle
    // It has the keyboard.
    readonly property bool editing: input.editing

    implicitWidth: Metrics.selectWidth
    implicitHeight: cell ? Metrics.metadataRow
        : (labelled ? caption.height + Metrics.gap2 : 0) + Metrics.fieldHeight + (invalid !== "" ? note.height + Metrics.gap2 : 0)

    function label(n) {
        switch (n) {
        case "title": return ofTrack ? I18n.tr("Title", I18n.rev) : I18n.tr("Album", I18n.rev)
        case "album_artist": return I18n.tr("Album artist", I18n.rev)
        case "album_artists": return I18n.tr("Album artists", I18n.rev)
        case "album_composers": return I18n.tr("Album composers", I18n.rev)
        case "compilation": return I18n.tr("Compilation", I18n.rev)
        case "explicit": return I18n.tr("Content advisory", I18n.rev)
        case "date": return I18n.tr("Date", I18n.rev)
        case "genres": return I18n.tr("Genres", I18n.rev)
        case "catalog_number": return I18n.tr("Catalog number", I18n.rev)
        case "label": return I18n.tr("Label", I18n.rev)
        case "musicbrainz_release_id": return I18n.tr("MusicBrainz release", I18n.rev)
        case "musicbrainz_release_group_id": return I18n.tr("MusicBrainz release group", I18n.rev)
        case "musicbrainz_album_artist_ids": return I18n.tr("MusicBrainz album artists", I18n.rev)
        case "discogs_release_id": return I18n.tr("Discogs release", I18n.rev)
        case "artist_credit": return I18n.tr("Artist", I18n.rev)
        case "artists": return I18n.tr("Artists", I18n.rev)
        case "track_number": return I18n.tr("Track", I18n.rev)
        case "disc_number": return I18n.tr("Disc", I18n.rev)
        case "disc_subtitle": return I18n.tr("Disc subtitle", I18n.rev)
        case "work": return I18n.tr("Work", I18n.rev)
        case "section": return I18n.tr("Section", I18n.rev)
        case "movement": return I18n.tr("Movement", I18n.rev)
        case "movement_number": return I18n.tr("Movement number", I18n.rev)
        case "movement_total": return I18n.tr("Movement total", I18n.rev)
        case "work_type": return I18n.tr("Work type", I18n.rev)
        case "opus": return I18n.tr("Opus", I18n.rev)
        case "composers": return I18n.tr("Composers", I18n.rev)
        case "composer_sort": return I18n.tr("Composer sort", I18n.rev)
        case "musicbrainz_composer_ids": return I18n.tr("MusicBrainz composers", I18n.rev)
        case "musicbrainz_work_id": return I18n.tr("MusicBrainz work", I18n.rev)
        case "musicbrainz_recording_work_id": return I18n.tr("MusicBrainz recording work", I18n.rev)
        case "lyricists": return I18n.tr("Lyricists", I18n.rev)
        case "arrangers": return I18n.tr("Arrangers", I18n.rev)
        case "conductors": return I18n.tr("Conductors", I18n.rev)
        case "orchestras": return I18n.tr("Orchestras", I18n.rev)
        case "ensembles": return I18n.tr("Ensembles", I18n.rev)
        case "choirs": return I18n.tr("Choirs", I18n.rev)
        case "performers": return I18n.tr("Performers", I18n.rev)
        case "musicbrainz_recording_id": return I18n.tr("MusicBrainz recording", I18n.rev)
        case "musicbrainz_track_id": return I18n.tr("MusicBrainz track", I18n.rev)
        case "musicbrainz_artist_ids": return I18n.tr("MusicBrainz artists", I18n.rev)
        case "replaygain_album_gain": return I18n.tr("Album gain", I18n.rev)
        case "replaygain_album_peak": return I18n.tr("Album peak", I18n.rev)
        case "replaygain_track_gain": return I18n.tr("Track gain", I18n.rev)
        case "replaygain_track_peak": return I18n.tr("Track peak", I18n.rev)
        }
        return n
    }

    // Gives the field the keyboard, with what it holds selected.
    function focusInput() { input.focusInput() }

    // What the facade holds, unless it is being typed over.
    function refresh() {
        if (!input.editing)
            input.text = field.value || ""
    }
    onFieldChanged: refresh()
    Component.onCompleted: refresh()

    Text {
        id: caption
        visible: root.labelled
        width: parent.width - (layer.visible ? layer.width + Metrics.gap4 : 0)
        text: root.label(root.name)
        elide: Text.ElideRight
        font.pointSize: Type.small
        font.weight: root.field.dirty ? Type.semibold : Type.regular
        color: root.field.dirty ? Theme.color.textPrimary : Theme.color.textSecondary
    }

    Icon {
        id: layer
        objectName: "metadataLaidOver"
        visible: root.field.overridden === true && !root.cell
        anchors.right: parent.right
        glyph: Icons.stack2
        size: Metrics.iconXs
        color: Theme.color.textTertiary

        // A click takes it off: the field says what is under it again, and
        // a save stops laying it over.
        HoverHandler {
            cursorShape: Qt.PointingHandCursor
            onHoveredChanged: hovered
                ? TipState.show(root.hosted ? I18n.tr("Set on this device, over what the server says. Click to use the server's value.", I18n.rev)
                                            : I18n.tr("A sidecar sets this, not the file. Click to use the file's value.", I18n.rev), layer)
                : TipState.hide(layer)
        }
        TapHandler {
            onTapped: { root.edited(root.name, root.field.beneath || ""); root.finished() }
        }
    }

    TextField {
        id: input
        visible: !root.toggle && !root.advisory
        y: root.labelled ? caption.height + Metrics.gap2 : 0
        width: parent.width
        height: root.cell ? Metrics.metadataRow : Metrics.fieldHeight
        flat: root.cell
        enabled: root.field.editable !== false
        opacity: enabled ? 1 : Metrics.disabledOpacity
        placeholder: root.field.mixed ? I18n.tr("Mixed", I18n.rev) : ""
        border.color: root.invalid !== "" ? Theme.color.statusNegative : Theme.color.accent
        border.width: editing ? (root.cell ? 1 : Metrics.focusRing) : (root.invalid !== "" ? 1 : 0)
        // Every key reaches the form: a Save or a Close pressed while a
        // field still has the keyboard sees what is in it.
        onTextEdited: root.edited(root.name, text)
        onEditingFinished: {
            if (text !== (root.field.value || ""))
                root.edited(root.name, text)
            root.finished()
        }
    }

    SelectField {
        objectName: "metadataAdvisory"
        visible: root.advisory
        y: root.labelled ? caption.height + Metrics.gap2 : 0
        width: parent.width
        height: Metrics.fieldHeight
        enabled: root.field.editable !== false
        options: [I18n.tr("Unknown", I18n.rev), I18n.tr("Clean", I18n.rev), I18n.tr("Explicit", I18n.rev)]
        values: ["", "false", "true"]
        value: root.field.value || ""
        onPicked: value => { root.edited(root.name, value); root.finished() }
    }

    Row {
        visible: root.toggle
        height: Metrics.fieldHeight
        spacing: Metrics.gap8
        Toggle {
            anchors.verticalCenter: parent.verticalCenter
            enabled: root.field.editable !== false
            checked: root.field.value === "true"
            onToggled: (on) => { root.edited(root.name, on ? "true" : "false"); root.finished() }
        }
        Text {
            anchors.verticalCenter: parent.verticalCenter
            text: I18n.tr("Compilation (various artists)", I18n.rev)
            font.pointSize: Type.meta
            font.weight: root.field.dirty ? Type.semibold : Type.regular
            color: root.field.dirty ? Theme.color.textPrimary : Theme.color.textSecondary
        }
    }

    Text {
        id: note
        visible: root.invalid !== "" && !root.cell
        y: input.y + input.height + Metrics.gap2
        width: parent.width
        text: root.invalid
        wrapMode: Text.WordWrap
        font.pointSize: Type.small
        color: Theme.color.statusNegative
    }

    // A cell has no room under it: why it cannot be saved shows on hover.
    HoverHandler {
        enabled: root.cell && root.invalid !== ""
        onHoveredChanged: hovered ? TipState.show(root.invalid, input) : TipState.hide(input)
    }

    // A field the server does not keep says so where it cannot be typed in.
    HoverHandler {
        objectName: "metadataNotKept"
        enabled: root.hosted && root.field.editable === false && root.invalid === ""
        onHoveredChanged: hovered ? TipState.show(I18n.tr("The server does not keep this. Choose Sidecar to change it here.", I18n.rev), input) : TipState.hide(input)
    }
}
