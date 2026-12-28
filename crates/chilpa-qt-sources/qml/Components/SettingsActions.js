function set(actions, rows, removing, servers, language, key, value) {
    if (key === "appearance.language") { language.choose(value); return }
    if (key.startsWith("sources.server/") && value === "edit") { servers.begin("edit/" + key.split("/")[1]); actions.editingServerKey = key; return }
    if (key.startsWith("sources.server/") && value === "close-edit") { servers.cancel(); actions.editingServerKey = ""; rows.refresh(); return }
    if (key.startsWith("sources.server/") && value === "remove") { removing.serverId = Number(key.split("/")[1]); removing.message = servers.removal(removing.serverId); return removing.open() }
    rows.set(key, value)
}

function press(actions, rows, casting, adding, diagnosis, inventory, servers, key) {
    if (key === "library.analysis.inventory") return inventory.show()
    if (key === "devices.cast") return casting.show(actions)
    if (key === "sources.addServer") { servers.cancel(); actions.editingServerKey = ""; return adding.open() }
    if (key === "audio.wizard" && rows.diagnosisRequiresStop()) return diagnosis.request()
    rows.press(key)
}
