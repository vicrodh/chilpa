import QtQuick
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme/TextLinks.js" as TextLinks

// The people of a record in one line of its header: each name with its role
// as long as they fit, then "+N" for the rest, which asks for all of them.
AlbumArtistLine {
    id: line

    // `{artist_html, artist_links}`, the whole line and its names.
    property var people: ({})
    signal more()

    readonly property var names: people.artist_links || []
    readonly property int hidden: fitted.hidden

    readonly property var fitted: {
        const whole = people.artist_html || ""
        if (names.length === 0) return { html: whole, hidden: 0 }
        // Text rounds each run's width up.
        const room = width - Metrics.gap4
        // "Various Artists (" before its names, when the record is theirs:
        // narrow, it goes before a role does.
        const lead = whole.split("<a ")[0]
        const some = fit(lead, whole, room) || (lead ? fit("", "", room) : null)
        if (some) return some
        // Not even the first with its role: its name, as much as there is room for.
        const left = names.length - 1
        return { html: link(0, metrics.elidedText(names[0].name, Text.ElideRight, Math.max(0, room - measure(rest(left))))) + tail(left), hidden: left }
    }
    // The names that fit after `lead`, with the rest counted, or null when
    // none does; all of them are `whole`.
    function fit(lead, whole, room) {
        const between = names.some(who => who.role) ? " \u00b7 " : ", "
        const end = lead.endsWith("(") ? ")" : ""
        const role = who => who.role ? " (" + who.role + ")" : ""
        const sizes = []
        let used = measure(TextLinks.words(lead) + end)
        for (const who of names) {
            used += measure((sizes.length ? between : "") + who.name + role(who))
            if (used > room) break
            sizes.push(used)
        }
        if (whole && sizes.length === names.length) return { html: whole, hidden: 0 }
        let shown = Math.min(sizes.length, names.length - 1)
        while (shown > 0 && sizes[shown - 1] + measure(rest(names.length - shown)) > room) --shown
        if (shown === 0) return null
        const some = names.slice(0, shown).map((who, index) => link(index, who.name) + TextLinks.plain(role(who)))
        return { html: lead + some.join(between) + end + tail(names.length - shown), hidden: names.length - shown }
    }
    function rest(count) { return count > 0 ? "  +" + count : "" }
    function link(index, text) { return '<a href="' + index + '">' + TextLinks.plain(text) + "</a>" }
    function tail(left) { return left > 0 ? '&nbsp; <a href="more">+' + left + "</a>" : "" }
    function measure(text) { return metrics.advanceWidth(text) }

    wrapMode: Text.NoWrap
    document: ({ artist_html: fitted.html, artist_links: names })
    onLinkActivated: link => { if (link === "more") more() }
    FontMetrics { id: metrics; font: line.font }
}
