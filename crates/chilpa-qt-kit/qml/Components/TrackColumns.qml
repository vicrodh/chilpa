import QtQuick
import app.chilpa.kit
import "../Theme"

// The widths of a track list's columns, computed once and shared by the
// header and every row, so they cannot disagree (design/03 TrackRow). A
// hidden column measures zero, padding included. It draws nothing: its texts
// are what the fixed columns must hold, set as the header and the rows set
// them, so the widths follow the language, the face and the platform.
Item {
    id: cols
    visible: false

    property bool rich: false
    // Tracks opts into a table; other lists retain their existing layout.
    property bool sheet: false
    // The listener chose the columns of an ordinary list, as Tracks does.
    property bool chosen: false
    readonly property bool picked: sheet || chosen
    // Answers for the columns a row carries nothing for: genre, label, year.
    property var facts: null
    function fact(row, name) { return name === "composer" ? row.composer : facts ? facts.of(row.trackId, name, facts.revision) : "" }
    property real viewportLeft: 0
    property real viewportRight: width
    function inView(x, width) { return x + width > viewportLeft && x < viewportRight }
    property var optionalColumns: []
    function includes(name) { return !picked || optionalColumns.indexOf(name) >= 0 }
    readonly property bool showFavorite: includes("favorite")
    readonly property bool showIndex: includes("index")
    readonly property int format: picked && includes("format") ? named(Metrics.colQualityCompact, formatName) : 0
    property bool showArtist: true
    property bool showAlbum: true
    property bool showSource: false
    property bool showArt: true
    property bool showPlays: false
    property bool showRating: true
    // The list is kept in its own order: the arrows that move a row go
    // before its number, and the album column gives up the room.
    property bool reorder: false
    // A row can be taken out of the list from its end, beside its menu.
    property bool removable: false
    // Or what a screen does with it, { text, glyph }, in the same place.
    property var action: null

    readonly property int pad: rich ? Metrics.rowPadRich : Metrics.rowPadCompact
    // How many rows the list has: past three digits, the number column
    // grows a digit's width for each one more, so 10308 is not cut to 0308.
    property int rows: 0
    readonly property int index: !showIndex ? Metrics.rowAction : (rich ? Metrics.colIndexRich : Metrics.colIndexCompact) + Math.max(0, String(rows).length - 3) * Metrics.gap8
    readonly property int move: !reorder ? 0 : rich ? Metrics.colMoveRich : Metrics.colMoveCompact
    readonly property real fromAlbum: Math.min(move, flex.album)
    readonly property int art: rich && showArt && includes("art") ? Metrics.colArt : 0
    readonly property int sourceWidth: showSource && includes("source") ? named(Metrics.colSource, sourceName) : 0
    readonly property int quality: !includes("quality") ? 0 : named(rich ? Metrics.colQualityRich : Metrics.colQualityCompact, qualityName)
    readonly property int bits: picked && includes("bits") ? named(Metrics.nerdyDepth, bitsName) : 0
    readonly property int rate: picked && includes("rate") ? named(Metrics.nerdyRate, rateName) : 0
    readonly property int composer: picked && includes("composer") ? named(Metrics.colName, composerName) : 0
    readonly property int genre: picked && includes("genre") ? named(Metrics.colName, genreName) : 0
    readonly property int label: picked && includes("label") ? named(Metrics.colName, labelName) : 0
    readonly property int year: picked && includes("year") ? named(Metrics.nerdyYear, yearName) : 0
    readonly property int asked: composer + genre + label + year
    readonly property int rating: showRating && Prefs.ratings && includes("rating") ? named(Metrics.colRating, ratingName) : 0
    readonly property int plays: showPlays && includes("plays") ? named(rich ? Metrics.colPlaysRich : Metrics.colPlaysCompact, playsName) : 0
    // An hour-long track's time fits too: "1:02:47", not cut into the next column.
    readonly property int time: !includes("time") ? 0 : Math.max(named(rich ? Metrics.colTimeRich : Metrics.colTimeCompact, timeName), Math.ceil(clock.implicitWidth))

    // The header's names. A fixed column is the design's width, or as wide
    // as its name in the header's bold (a sorted column's) and the header's
    // inset, so no language cuts it.
    readonly property var names: ({ title: I18n.tr("Title", I18n.rev), artist: I18n.tr("Artist", I18n.rev), album: I18n.tr("Album", I18n.rev),
        source: I18n.tr("Source", I18n.rev), quality: I18n.tr("Quality", I18n.rev), rating: I18n.tr("Rating", I18n.rev),
        bits: I18n.tr("Bit depth", I18n.rev), rate: I18n.tr("Sample rate", I18n.rev), format: I18n.tr("Format", I18n.rev), favorite: I18n.tr("Favorite", I18n.rev), composer: I18n.tr("Composer", I18n.rev), genre: I18n.tr("Genre", I18n.rev), label: I18n.tr("Label", I18n.rev), year: I18n.tr("Year", I18n.rev), plays: I18n.tr("Plays", I18n.rev), time: I18n.tr("Time", I18n.rev) })
    function named(design, name) { return Math.max(design, Math.ceil(name.implicitWidth) + (sheet ? Metrics.gap16 + Metrics.iconSm + Metrics.gap8 : Metrics.gap8)) }
    Text { id: favoriteName; text: cols.names.favorite; font.pointSize: Type.label; font.weight: Type.bold }
    Text { id: composerName; text: cols.names.composer; font.pointSize: Type.label; font.weight: Type.bold }
    Text { id: genreName; text: cols.names.genre; font.pointSize: Type.label; font.weight: Type.bold }
    Text { id: labelName; text: cols.names.label; font.pointSize: Type.label; font.weight: Type.bold }
    Text { id: yearName; text: cols.names.year; font.pointSize: Type.label; font.weight: Type.bold }
    Text { id: bitsName; text: cols.names.bits; font.pointSize: Type.label; font.weight: Type.bold }
    Text { id: rateName; text: cols.names.rate; font.pointSize: Type.label; font.weight: Type.bold }
    Text { id: formatName; text: cols.names.format; font.pointSize: Type.label; font.weight: Type.bold }
    Text { id: sourceName; text: cols.names.source; font.pointSize: Type.label; font.weight: Type.bold }
    Text { id: qualityName; text: cols.names.quality; font.pointSize: Type.label; font.weight: Type.bold }
    Text { id: ratingName; text: cols.names.rating; font.pointSize: Type.label; font.weight: Type.bold }
    Text { id: playsName; text: cols.names.plays; font.pointSize: Type.label; font.weight: Type.bold }
    Text { id: timeName; text: cols.names.time; font.pointSize: Type.label; font.weight: Type.bold }
    // The longest time a row says, in the rows' figures.
    Text { id: clock; text: "0:00:00"; font.pointSize: Type.row; font.features: { "tnum": 1 } }
    // The time ends flush right; what follows it keeps its distance.
    readonly property int afterTime: time > 0 ? Metrics.gap16 : 0
    readonly property int favorite: !showFavorite ? 0 : sheet ? named(Metrics.rowAction, favoriteName) : Metrics.rowAction
    readonly property int remove: removable || action ? Metrics.rowAction : 0
    readonly property int more: favorite + remove + Metrics.rowAction

    // The longest texts the compact rows hold: "title" as [title, credit]
    // pairs, "artist" and "album", measured here in the rows' own fonts into
    // what each flexible column wants, or nothing when the list does not say.
    property var widest: ({})
    readonly property FontMetrics rowFont: FontMetrics { font.pointSize: Type.row }
    readonly property FontMetrics creditFont: FontMetrics { font.pointSize: Type.meta }
    function widthOf(texts) { return Math.max(0, ...(texts || []).map(text => rowFont.advanceWidth(text))) }
    property var wants: widest.title === undefined ? ({}) : ({
        title: Math.max(0, ...widest.title.map(pair => rowFont.advanceWidth(pair[0]) + (pair[1] ? Metrics.gap6 + creditFont.advanceWidth(pair[1]) : 0) + (Prefs.trackComposers && pair[2] ? Metrics.gap6 + creditFont.advanceWidth(pair[2]) : 0))),
        artist: widthOf(widest.artist), album: widthOf(widest.album)})
    // A column is never narrower than a header's name.
    readonly property int least: Metrics.gap16 * 4 // derived: room for a header's name

    // The flexible columns share what is left, in the design's proportions,
    // and by what they hold: a column that wants less than its share takes
    // what it wants, the others split the rest, and once every one has what
    // it wants the room left goes by share. Nothing is cut while another
    // column has room to give; without wants, the proportions alone.
    readonly property real titleShare: 2.4
    readonly property real artistShare: showArtist && (!rich || sheet) ? 1.4 : 0
    readonly property real albumShare: showAlbum ? (rich ? 1.4 : 1.5) : 0
    readonly property real free: Math.max(0, width - pad * 2 - index - art - asked - sourceWidth - format - bits - rate - quality - rating - plays - time - afterTime - more) // derived: padding on both sides
    readonly property real minimumWidth: pad * 2 + index + art + asked + sourceWidth + format + bits + rate + quality + rating + plays + time + afterTime + more + (sheet ? least * 6 : (least + move) * 4) // derived: two header widths per mandatory column in a sheet; elsewhere what leaves the narrowest share one, and the album the arrows it gives up; padding on both sides
    readonly property var flex: share(free, [["title", titleShare], ["artist", artistShare], ["album", albumShare]], wants || ({}))
    function share(room, shares, wanted) {
        const out = ({title: 0, artist: 0, album: 0})
        const want = key => wanted[key] > 0 ? Math.max(least, wanted[key] + Metrics.gap12) : Infinity // derived: the row's own inset
        let open = shares.filter(entry => entry[1] > 0), left = room
        while (open.length > 0) {
            const total = open.reduce((sum, entry) => sum + entry[1], 0)
            const content = open.filter(entry => want(entry[0]) <= left * entry[1] / total)
            if (content.length === 0) {
                open.forEach(entry => out[entry[0]] = left * entry[1] / total)
                return out
            }
            content.forEach(entry => { out[entry[0]] = want(entry[0]); left -= want(entry[0]) })
            open = open.filter(entry => content.indexOf(entry) < 0)
        }
        const all = shares.filter(entry => entry[1] > 0), total = all.reduce((sum, entry) => sum + entry[1], 0)
        if (left > 0 && total > 0) all.forEach(entry => out[entry[0]] += left * entry[1] / total)
        return out
    }

    readonly property real moveX: pad
    readonly property real indexX: moveX + move
    readonly property real artX: indexX + index
    readonly property real titleX: artX + art
    readonly property real titleW: flex.title - (move - fromAlbum)
    readonly property real artistX: titleX + titleW
    readonly property real artistW: flex.artist
    readonly property real albumX: artistX + artistW
    readonly property real albumW: flex.album - fromAlbum
    readonly property real composerX: albumX + albumW
    readonly property real genreX: composerX + composer
    readonly property real labelX: genreX + genre
    readonly property real yearX: labelX + label
    readonly property real sourceX: yearX + year
    // The row closes in one order everywhere: time, stars, format, and
    // then the heart and the menu.
    readonly property real playsX: sourceX + sourceWidth
    readonly property real timeX: playsX + plays
    readonly property real ratingX: timeX + time + afterTime
    readonly property real qualityX: ratingX + rating
    readonly property real formatX: qualityX + quality
    readonly property real bitsX: formatX + format
    readonly property real rateX: bitsX + bits
    readonly property real moreX: rateX + rate
    // Resolve horizontal visibility once per list, not for every recycled row.
    readonly property bool sourceShown: sourceWidth > 0 && inView(sourceX, sourceWidth)
    readonly property bool qualityShown: quality > 0 && inView(qualityX, quality)
    readonly property bool ratingShown: rating > 0 && inView(ratingX, rating)
    readonly property bool favoriteShown: favorite > 0 && inView(moreX, favorite)
    readonly property bool composerShown: composer > 0 && inView(composerX, composer)
    readonly property bool genreShown: genre > 0 && inView(genreX, genre)
    readonly property bool labelShown: label > 0 && inView(labelX, label)
    readonly property bool yearShown: year > 0 && inView(yearX, year)
    readonly property bool bitsShown: bits > 0 && inView(bitsX, bits)
    readonly property bool rateShown: rate > 0 && inView(rateX, rate)
    readonly property bool formatShown: format > 0 && inView(formatX, format)
    readonly property bool timeShown: time > 0 && inView(timeX, time)
    readonly property bool playsShown: plays > 0 && inView(playsX, plays)
    readonly property bool artShown: art > 0 && inView(artX, art)
}
