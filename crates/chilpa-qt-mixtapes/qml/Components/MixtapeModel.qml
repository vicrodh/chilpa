import QtQuick
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Theme/MixtapeItems.js" as MixtapeItems

// The items of a collection for whichever view shows them. A change of it
// costs what it touches: patched from the top, as the kit does, one row less
// moves each of those below it, and the view loses its place.
KeyedModel {
    id: rows
    function follow(next) {
        // From nothing there is nobody to stay or to move.
        if (count > 0) patch(next)
        items = next
        reconcile()
        pending.stop()
    }
    function patch(next) {
        const wanted = {}
        for (const item of next) wanted[item.id] = true
        const now = Array.from({ length: count }, (_, at) => get(at).key)
        for (let end = now.length; end > 0; end--) {
            let from = end
            while (from > 0 && !wanted[now[from - 1]]) from--
            if (from === end) continue
            remove(from, end - from)
            now.splice(from, end - from)
            end = from
        }
        // Those that keep their order stay, and each of the others goes after
        // the one it follows.
        const stay = MixtapeItems.standing(now, next.map(item => String(item.id)))
        let before = -1
        for (const item of next) {
            const key = String(item.id)
            const at = stay[key] ? now.indexOf(key, before + 1) : now.indexOf(key)
            if (stay[key]) { before = at; continue }
            const to = at >= 0 && at <= before ? before : before + 1
            if (at < 0) insert(to, { key: key, entry: item, signature: JSON.stringify(item) })
            else {
                if (at !== to) move(at, to, 1)
                now.splice(at, 1)
            }
            now.splice(to, 0, key)
            before = to
        }
    }
}
