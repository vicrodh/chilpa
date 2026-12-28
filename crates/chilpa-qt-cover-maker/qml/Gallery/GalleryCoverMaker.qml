import QtQuick
import app.chilpa.cover.maker
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Components"
import "../Patterns"
import "../Theme"

// A cover in its layouts, what one is made with, and the dialog.
Column {
    id: page
    spacing: Metrics.gap16
    width: CoverSizes.dialog
    // Five covers that cannot be read: the shapes show without them.
    readonly property var recipe: Object.assign(JSON.parse(CoverMaker.withCovers("", JSON.stringify(["a", "b", "c", "d", "e"]))), { title: "Night Drive", layout: "fan" })
    readonly property var scene: JSON.parse(CoverMaker.scene(JSON.stringify(recipe)))
    PickerLabel { text: "Layouts" }
    LookPicker { width: CoverSizes.dialog - CoverSizes.preview; chosen: "fan"; looks: JSON.parse(CoverMaker.looks(JSON.stringify(page.recipe))) }
    Row {
        spacing: Metrics.gap16
        CoverDrawing { width: CoverSizes.look; height: width; scene: page.scene }
        Item { width: CoverSizes.look; height: width; CoverTile { tile: page.scene.tiles[0]; scene: page.scene; side: parent.width } }
        Item { width: CoverSizes.look; height: width; CoverTitle { title: page.scene.title; scene: page.scene; side: parent.width } }
        Pick { width: CoverSizes.look; height: width; chosen: true }
    }
    PalettePicker { width: parent.width; palettes: [page.recipe.palette]; used: page.recipe.palette }
    PicturePicker { width: parent.width; pictures: page.recipe.covers; used: ["b", "a"] }
    TitleEditor { width: parent.width; recipe: page.recipe }
    CoverExport {}
    PlaylistCoverActions { id: actions }
    PillButton { text: "Cover menu"; onClicked: actions.popupAt(0, 0) }
    PillButton { text: "Create cover"; onClicked: CoverMaker.request("playlist", 0) }
    Loader { active: false; sourceComponent: CoverStudio {} }
    CoverMakerModal {}
    CoverMakerHost {}
}
