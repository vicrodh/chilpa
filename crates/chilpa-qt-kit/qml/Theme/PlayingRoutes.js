.pragma library

function openParent(sources, navigation, parentSource) {
    sources.command("playing_parent", "", "")
    navigation.goKey("source", parentSource)
}

function openAlbum(sources, navigation, parentSource, albumId) {
    if (parentSource) openParent(sources, navigation, parentSource)
    else if (albumId !== 0) navigation.go("album", albumId)
}

function openCredit(sources, navigation, target, place) {
    if (target.person) { navigation.goKey(target.person.target, target.person.key); return }
    if (target.parentSource) { openParent(sources, navigation, target.parentSource); return }
    const route = sources.artistKey(target.albumId, target.trackPath)
    if (route) navigation.goKey("source", route)
    else if (target.entry) navigation.goKey("sourceEntry", target.entry)
    else navigation.openCredit(target.credit, place)
}

// Opens the list that plays, at its playing track. A search has no list of its own.
function openSource(navigation, visit, origin) {
    if (!origin) return
    navigation.goOrigin(origin)
    let screen = ""
    try { screen = JSON.parse(origin).screen } catch (_) {}
    visit.sought = screen === "search" ? -1 : navigation.visit
}
