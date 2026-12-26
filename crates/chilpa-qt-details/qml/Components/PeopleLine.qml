import QtQuick
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme/TextLinks.js" as TextLinks

// The people of a record in one line of its header: each name with its role
// as long as they fit, then "+N" for the rest, which asks for all of them.
AlbumArtistLine {
    id: line

    // `{artist_html, artist_links}`, the whole line and its names. One that
    // is `joined` only repeats others, and is not one of the rest.
    property var people: ({})
    signal more()

    readonly property var names: people.artist_links || []
    readonly property int hidden: fitted.hidden
    property var fitted: ({ html: "", hidden: 0 })
    // What was laid out for these people in this font, by its markup.
    property var sizes: ({})

    onPeopleChanged: measured()
    onWidthChanged: fit()
    Component.onCompleted: measured()

    function measured() { sizes = ({}); fit() }
    // The width of a text as it is laid out: each run in it takes its own.
    function size(html) {
        if (sizes[html] === undefined) {
            ruler.text = html
            sizes[html] = ruler.implicitWidth
        }
        return sizes[html]
    }
    function link(index, text) { return '<a href="' + index + '">' + TextLinks.plain(text) + "</a>" }
    function tail(left) { return left > 0 ? '&nbsp; <a href="more">+' + left + "</a>" : "" }

    function fit() {
        const all = people.artist_links || [], whole = people.artist_html || ""
        if (all.length === 0 || size(whole) <= width) { fitted = { html: whole, hidden: 0 }; return }
        const some = all.map((who, index) => ({ who: who, index: index })).filter(name => !name.who.joined)
        const between = some.some(name => name.who.role) ? " \u00b7 " : ", "
        const first = count => some.slice(0, count).map(name => link(name.index, name.who.name) + role(name.who)).join(between)
        const rest = count => tail(some.length - count)
        const fits = html => size(html) <= width
        // What a record of several artists says around its names. It gives way
        // to all of them, but a line that is cut anyway keeps it.
        const lead = whole.split("<a ")[0], end = lead ? after(whole, all[all.length - 1]) : ""
        if (lead) {
            const bare = most(some.length, count => fits(first(count)))
            if (bare === some.length) { fitted = { html: first(bare), hidden: 0 }; return }
            const said = count => lead + first(count) + end + rest(count)
            const shown = most(bare, count => fits(said(count)))
            if (shown > 0) { fitted = { html: said(shown), hidden: some.length - shown }; return }
        }
        const shown = most(some.length, count => fits(first(count) + rest(count)))
        fitted = { html: shown > 0 ? first(shown) + rest(shown) : alone(some[0], some.length - 1), hidden: some.length - Math.max(1, shown) }
    }
    function role(who) { return who.role ? " (" + TextLinks.plain(who.role) + ")" : "" }
    // The words that follow the last name and its role.
    function after(whole, last) {
        const words = TextLinks.words(whole.slice(whole.lastIndexOf("</a>") + 4)), own = TextLinks.words(role(last))
        return TextLinks.plain(words.startsWith(own) ? words.slice(own.length) : words)
    }
    // The most of `total` that fit. Doubled until it is too many, then halved:
    // a record of hundreds lays out few more names than the line shows.
    function most(total, fits) {
        let shown = 0, over = 1
        while (over <= total && fits(over)) { shown = over; over = over === total ? over + 1 : Math.min(over * 2, total) }
        while (over - shown > 1) {
            const middle = Math.floor((shown + over) / 2)
            if (fits(middle)) shown = middle
            else over = middle
        }
        return shown
    }
    // Not even the first with its role: its name, as much as there is room for.
    function alone(name, left) {
        let room = width - size(tail(left)), html = ""
        for (;;) {
            const cut = metrics.elidedText(name.who.name, Text.ElideRight, Math.max(0, room))
            html = link(name.index, cut) + tail(left)
            const over = size(html) - width
            if (over <= 0 || cut === "" || room <= 0) return html
            room -= Math.max(1, over)
        }
    }

    wrapMode: Text.NoWrap
    document: ({ artist_html: fitted.html, artist_links: names })
    onLinkActivated: link => { if (link === "more") more() }
    FontMetrics { id: metrics; font: line.font }
    // Last to take a new font, and then all is measured again.
    Text { id: ruler; visible: false; textFormat: Text.RichText; font: metrics.font; onFontChanged: line.measured() }
}
