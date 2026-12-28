pragma Singleton
import QtQuick

// The dialog's test double: scenes with one tile per cover, and what was
// asked of it.
QtObject {
    property string document: ""
    property string portrait: ""
    property string problem: ""
    property int rev: 0
    property var calls: []
    property string folder: ""
    // What a test gives as the subject of the next dialog.
    property var subject: null
    // The playlists whose cover was chosen, and those made here.
    property var chosen: []
    property var made: []
    signal kept(string drawn, bool done)
    signal saved(string drawn)
    signal requested(string kind, real id)
    function request(kind, id) { calls = calls.concat([["request", kind, id]]); requested(kind, id) }

    function begin(kind, id) { calls = calls.concat([["begin", kind, id]]); document = subject ? JSON.stringify(subject) : "" }
    function finish() { calls = calls.concat([["finish"]]); document = ""; portrait = ""; problem = "" }
    function drawn(recipe) {
        const count = Math.max(1, recipe.covers.length)
        const shape = { records: "disc", fan: "card", strips: "slanted" }[recipe.layout] || "square"
        return {
            bg: recipe.palette.bg, ink: recipe.palette.ink, hot: recipe.palette.hot, dark: recipe.palette.bg, light: recipe.palette.ink,
            soft: recipe.palette.bg, veil: recipe.palette.bg, clear: "transparent", shadow: "transparent", finish: recipe.finish,
            marks: recipe.layout === "type" && recipe.design !== "flat" ? [{ x: 0.1, y: 0.2, w: 0.5, h: 0.5, round: 0.25, turn: 0, line: 0, color: recipe.palette.hot }] : [],
            tiles: recipe.layout === "type" ? [] : recipe.covers.map((cover, i) => ({ cover: cover, x: i / count, y: 0.25, w: 1 / count, h: 0.5, shape: shape, turn: 0, focus: 0.5 })),
            title: recipe.title.trim() === "" || recipe.place === "off" ? null : { lines: [recipe.title], size: 0.2, line: 1, spacing: 0, font: recipe.font, y: 0.7, centered: recipe.place === "center", fill: "band", fill_y: 0.666, fill_h: 0.334 }
        }
    }
    function read(recipe) { return recipe === "" ? { layout: "type", covers: [], title: "", font: "clean", place: "bottom", palette: { bg: "black", ink: "white", hot: "red" }, finish: "original", seed: 0 } : JSON.parse(recipe) }
    function scene(recipe) { return JSON.stringify(drawn(JSON.parse(recipe))) }
    function looks(recipe) {
        const one = read(recipe)
        const least = { grid: 2, wall: 5, lead: 3, strips: 1, fan: 1, records: 1, full: 1, type: 0 }
        return JSON.stringify(Object.keys(least).filter(layout => one.covers.length >= least[layout])
            .map(layout => ({ layout: layout, scene: drawn(Object.assign({}, one, { layout: layout })) })))
    }
    signal pictureAdded(string path, string palettes)
    function addPicture() { calls = calls.concat([["addPicture"]]) }
    function withPicture(recipe, path) {
        const one = JSON.parse(recipe)
        return JSON.stringify(Object.assign(one, { covers: [path].concat(one.covers), added: (one.added || []).concat([path]), layout: one.layout === "type" ? "full" : one.layout }))
    }
    function designs(recipe) { return JSON.stringify(["circle", "rings", "flat"].map(design => ({ design: design, scene: drawn(Object.assign({}, JSON.parse(recipe), { design: design })) }))) }
    function shuffled(recipe, palettes) {
        const one = JSON.parse(recipe)
        return JSON.stringify(Object.assign(one, { seed: one.seed + 1, layout: one.layout === "fan" ? "records" : "fan" }))
    }
    function withCovers(recipe, covers) { return JSON.stringify(Object.assign(read(recipe), { covers: JSON.parse(covers) })) }
    function draft() { return folder + "/cover.png" }
    function discard(drawn) { calls = calls.concat([["discard", drawn]]) }
    function keep(kind, id, recipe, drawn) { calls = calls.concat([["keep", kind, id, JSON.parse(recipe), drawn]]) }
    function saveAs(drawn, title) { calls = calls.concat([["saveAs", drawn, title]]) }
    function editable(kind, id, rev) { return made.includes(id) }
    function playlistChosen(id, rev) { return chosen.includes(id) }
    function choosePlaylist(id) { calls = calls.concat([["choosePlaylist", id]]) }
    function savePlaylist(id, title) { calls = calls.concat([["savePlaylist", id, title]]) }
    function forgetPlaylist(id) { calls = calls.concat([["forgetPlaylist", id]]) }
}
