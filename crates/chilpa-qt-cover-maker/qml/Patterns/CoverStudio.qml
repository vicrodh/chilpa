import QtQuick
import QtQuick.Controls.Basic
import app.chilpa.kit
import app.chilpa.cover.maker
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Components"
import "../Theme"

// A cover being made: on the left what it looks like, on the right what it
// is made of. Every change is seen at once; nothing is kept until asked.
Column {
    id: root
    // "playlist", "album" or "collection", and which.
    property string kind: "playlist"
    property real subjectId: 0
    // What it can take; past it what is chosen scrolls, and never the buttons.
    property real tallest: Infinity
    readonly property var subject: CoverMaker.document === "" ? null : JSON.parse(CoverMaker.document)
    property var recipe: null
    // The covers Shuffle left behind, the last one last.
    property var past: []
    // Reads the scene again only when the recipe moves.
    readonly property string written: recipe ? JSON.stringify(recipe) : ""
    readonly property var scene: written === "" ? null : JSON.parse(CoverMaker.scene(written))
    readonly property var looks: written === "" ? [] : JSON.parse(CoverMaker.looks(written))
    readonly property var designs: recipe && recipe.layout === "type" ? JSON.parse(CoverMaker.designs(written)) : []
    readonly property var pictures: {
        const found = subject ? subject.covers : [], brought = recipe && recipe.added ? recipe.added : []
        return found.concat(brought, CoverMaker.portrait === "" ? [] : [CoverMaker.portrait]).filter((path, at, all) => all.indexOf(path) === at)
    }
    // The palettes of the pictures brought come first.
    property var lent: []
    readonly property var palettes: lent.concat(subject ? subject.palettes : [])
    readonly property string source: kind === "album" ? I18n.tr("Album cover, discs and artist", I18n.rev)
        : kind === "collection" ? I18n.tr("Covers in this collection", I18n.rev) : I18n.tr("Covers in this playlist", I18n.rev)
    readonly property bool made: subject !== null && subject.made
    // What the drawing under way is for: "keep", "save", or nothing.
    property string task: ""
    // The drawing asked for: an answer about another one is not for this dialog.
    property string draft: ""
    // A cover that was not drawn or not kept.
    property bool unsaved: false
    readonly property bool side: width >= CoverSizes.dialog * 0.75
    readonly property var finishes: ["original", "mono", "duotone", "faded"]
    signal closeAsked()
    signal kept()

    spacing: Metrics.gap16
    onSubjectChanged: if (subject && !recipe) recipe = subject.recipe

    function change(what) { recipe = Object.assign({}, recipe, what) }
    function shuffle() {
        past = past.concat([recipe]).slice(-20)
        recipe = JSON.parse(CoverMaker.shuffled(written, JSON.stringify(palettes)))
    }
    function back() {
        const last = past[past.length - 1]
        past = past.slice(0, -1)
        recipe = Object.assign({}, last, { title: recipe.title, added: recipe.added || [] })
    }
    function begin(what) {
        if (task !== "" || !scene) return
        task = what
        draft = CoverMaker.draft()
        paper.draw(scene, draft)
    }

    CoverExport {
        id: paper
        onDrawn: path => {
            if (root.task === "keep") CoverMaker.keep(root.kind, root.subjectId, root.written, path)
            else CoverMaker.saveAs(path, root.recipe.title.trim() || root.subject.title)
        }
        onFailed: { CoverMaker.discard(root.draft); root.task = ""; root.unsaved = true }
    }
    Connections {
        target: CoverMaker
        function onKept(drawn, done) {
            if (drawn !== root.draft) return
            root.task = ""
            root.unsaved = !done
            if (done) root.kept()
        }
        function onPictureAdded(path, palettes) {
            if (!root.recipe) return
            const known = root.palettes.map(one => JSON.stringify(one))
            root.lent = JSON.parse(palettes).filter(one => !known.includes(JSON.stringify(one))).slice(0, 3).concat(root.lent)
            root.recipe = JSON.parse(CoverMaker.withPicture(root.written, path))
        }
        function onSaved(drawn) { if (drawn === root.draft) root.task = "" }
    }

    Item {
        id: head
        width: parent.width
        height: close.height
        Text {
            anchors { left: parent.left; right: close.left; verticalCenter: parent.verticalCenter }
            elide: Text.ElideRight
            text: root.made ? I18n.tr("Edit cover", I18n.rev) : I18n.tr("Create cover", I18n.rev)
            font.pointSize: Type.section
            font.weight: Type.bold
            color: Theme.color.textPrimary
        }
        IconButton { id: close; anchors.right: parent.right; glyph: Icons.x; tip: I18n.tr("Close", I18n.rev); onClicked: root.closeAsked() }
    }
    Flickable {
        id: body
        objectName: "coverBody"
        readonly property real taken: head.height + actions.height + root.spacing * 2 + (notice.visible ? notice.height + root.spacing : 0)
        width: parent.width
        height: Math.min(choices.implicitHeight, Math.max(CoverSizes.look, root.tallest - taken))
        contentHeight: choices.implicitHeight
        interactive: contentHeight > height
        clip: interactive
        boundsBehavior: Flickable.StopAtBounds
        ScrollBar.vertical: ViewportScrollBar {}
        Grid {
            id: choices
            width: body.width
            columns: root.side ? 2 : 1
            columnSpacing: Metrics.gap24
            rowSpacing: Metrics.gap16
            enabled: root.recipe !== null && root.task === ""
            Column {
                id: left
                width: root.side ? CoverSizes.preview : parent.width
                spacing: Metrics.gap14
                Rectangle {
                    width: Math.min(parent.width, CoverSizes.preview)
                    height: width
                    color: Theme.color.fillField
                    CoverDrawing { objectName: "coverPreview"; anchors.fill: parent; scene: root.scene }
                    // Only a long collection takes long enough to say so.
                    BusyMark {
                        objectName: "coverReading"
                        anchors.centerIn: parent
                        clock: Pulse
                        visible: patience.done && root.subject === null && CoverMaker.problem === ""
                        Timer { id: patience; property bool done: false; interval: 300; running: true; onTriggered: done = true }
                    }
                }
                Row {
                    spacing: Metrics.gap8
                    PillButton { objectName: "coverShuffle"; glyph: Icons.arrowsShuffle; text: I18n.tr("Shuffle", I18n.rev); onClicked: root.shuffle() }
                    PillButton { objectName: "coverBack"; glyph: Icons.arrowBackUp; text: I18n.tr("Previous cover", I18n.rev); enabled: root.past.length > 0; onClicked: root.back() }
                }
                Column {
                    width: parent.width
                    spacing: Metrics.gap8
                    PickerLabel { text: I18n.tr("Colors, from the covers", I18n.rev) }
                    PalettePicker { width: parent.width; palettes: root.palettes; used: root.recipe ? root.recipe.palette : null; onPicked: palette => root.change({ palette: palette }) }
                }
                Column {
                    width: parent.width
                    spacing: Metrics.gap8
                    PickerLabel { text: I18n.tr("Color finish", I18n.rev) }
                    SegmentedControl {
                        objectName: "coverFinish"
                        options: [{ text: I18n.tr("Original", I18n.rev) }, { text: I18n.tr("Mono", I18n.rev) }, { text: I18n.tr("Duotone", I18n.rev) }, { text: I18n.tr("Faded", I18n.rev) }]
                        current: root.recipe ? root.finishes.indexOf(root.recipe.finish) : 0
                        onActivated: index => root.change({ finish: root.finishes[index] })
                    }
                }
            }
            Column {
                width: root.side ? parent.width - left.width - parent.columnSpacing : parent.width
                spacing: Metrics.gap14
                Column {
                    width: parent.width
                    spacing: Metrics.gap8
                    PickerLabel { text: I18n.tr("Layout", I18n.rev) }
                    LookPicker { width: parent.width; looks: root.looks; chosen: root.recipe ? root.recipe.layout : ""; onPicked: layout => root.change({ layout: layout }) }
                }
                Column {
                    visible: root.designs.length > 0
                    width: parent.width
                    spacing: Metrics.gap8
                    PickerLabel { text: I18n.tr("Background", I18n.rev) }
                    LookPicker {
                        objectName: "coverDesigns"
                        width: parent.width
                        field: "design"
                        face: "coverDesign"
                        looks: root.designs
                        chosen: root.recipe ? root.recipe.design || "circle" : ""
                        names: ({
                            circle: I18n.tr("Circle", I18n.rev), rings: I18n.tr("Rings", I18n.rev), sun: I18n.tr("Sunset", I18n.rev), stripes: I18n.tr("Stripes", I18n.rev),
                            dots: I18n.tr("Dots", I18n.rev), blocks: I18n.tr("Blocks", I18n.rev), arches: I18n.tr("Arches", I18n.rev), flat: I18n.tr("Flat color", I18n.rev)
                        })
                        onPicked: design => root.change({ design: design })
                    }
                }
                Column {
                    width: parent.width
                    spacing: Metrics.gap8
                    Item {
                        width: parent.width
                        height: count.implicitHeight
                        PickerLabel { objectName: "coverSource"; width: parent.width - count.width - Metrics.gap8; elide: Text.ElideRight; text: root.source }
                        PickerLabel { id: count; anchors.right: parent.right; text: I18n.trArgs("{} of {} used", [String(root.recipe ? root.recipe.covers.length : 0), String(root.pictures.length)], I18n.rev) }
                    }
                    PicturePicker {
                        width: parent.width
                        pictures: root.pictures
                        used: root.recipe ? root.recipe.covers : []
                        onAddAsked: CoverMaker.addPicture()
                        onChanged: used => root.recipe = JSON.parse(CoverMaker.withCovers(root.written, JSON.stringify(used)))
                    }
                }
                TitleEditor { width: parent.width; recipe: root.recipe; onChanged: what => root.change(what) }
            }
        }
    }
    Text {
        id: notice
        objectName: "coverNotice"
        visible: root.unsaved || CoverMaker.problem !== ""
        width: parent.width
        wrapMode: Text.WordWrap
        text: CoverMaker.problem || I18n.tr("The cover could not be saved. Please try again.", I18n.rev)
        font.pointSize: Type.small
        color: Theme.color.statusWarning
    }
    Item {
        id: actions
        width: parent.width
        height: use.height
        PillButton { objectName: "coverSaveAs"; text: I18n.tr("Save as…", I18n.rev); enabled: root.scene !== null && root.task === ""; onClicked: root.begin("save") }
        Row {
            anchors.right: parent.right
            spacing: Metrics.gap8
            PillButton { text: I18n.tr("Cancel", I18n.rev); onClicked: root.closeAsked() }
            PillButton { id: use; objectName: "coverUse"; kind: "primary"; text: I18n.tr("Use cover", I18n.rev); enabled: root.scene !== null && root.task === ""; onClicked: root.begin("keep") }
        }
    }
}
