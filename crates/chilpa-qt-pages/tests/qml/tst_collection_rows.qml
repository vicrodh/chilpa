import QtQuick
import QtTest
import app.chilpa
import app.chilpa.kit
import app.chilpa.sources
import "../../qml/Components"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components" as KitUi
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme" as KitTheme

TestCase {
    id: test
    name: "CollectionRows"
    when: windowShown
    width: 1000; height: 400
    visible: true

    readonly property var full: ({
        track: {kind: "track", title: "Song", artist: "Singer", album: "Record", ref: "track:1", image: "cover:track",
                duration_ms: 3767000, quality_tier: 3, quality_label: "FLAC 24/96", explicit: true, favorite: true, rowToken: "row:0"},
        album: {kind: "album", title: "Record", artist: "Singer", label: "Imprint", year: 1999, ref: "album:1", image: "cover:album",
                quality_tier: 2, quality_label: "FLAC 16/44.1", rowToken: "row:1"},
        playlist: {kind: "playlist", title: "Mix", artist: "Curator", tracks: 12, ref: "playlist:1", image: "cover:playlist", rowToken: "row:2"},
        artist: {kind: "artist", title: "Singer", ref: "artist:1", rowToken: "row:3"},
        label: {kind: "label", title: "Imprint", ref: "label:1", rowToken: "row:5"},
        award: {kind: "award", title: "Prize", ref: "award:1", rowToken: "row:4"}
    })

    Component { id: feedFactory; CollectionFeedRow { width: 900 } }
    Component { id: releaseFactory; CollectionReleaseRow { width: 900 } }
    Component { id: playlistFactory; CollectionPlaylistRow { width: 900 } }
    Component { id: trackFactory; CollectionTrackRow { width: 900; cols: columns } }
    Component { id: spyFactory; SignalSpy {} }
    KitUi.TrackColumns {
        id: columns
        width: 900
        showArtist: true; showAlbum: true; showPlays: false; showRating: false; showSource: false
    }

    function init() {
        columns.rich = false
        failOnWarning(/Binding loop|Cannot assign|Unable to assign|is not a function|ReferenceError|TypeError/)
    }

    function factory(name) {
        return { feed: feedFactory, release: releaseFactory, playlist: playlistFactory, track: trackFactory }[name]
    }
    function make(name, entry, index) {
        const row = createTemporaryObject(factory(name), test, { entry: entry, rowIndex: index || 0, plugin: "fixture" })
        verify(row, name + " row was not created")
        return row
    }
    function spy(row, signal) { return createTemporaryObject(spyFactory, test, { target: row, signalName: signal }) }
    // What the row says on screen: every visible Text under it.
    function texts(item, out) {
        out = out || []
        for (const child of item.children) {
            if (!child.visible)
                continue
            if (typeof child.text === "string" && child.text !== "")
                out.push(child.text)
            texts(child, out)
        }
        return out
    }
    function find(item, name) {
        for (const child of item.children) {
            if (child.objectName === name)
                return child
            const found = find(child, name)
            if (found)
                return found
        }
        return null
    }
    function textItem(item, value) {
        for (const child of item.children) {
            if (child.visible && child.text === value)
                return child
            const found = child.visible ? textItem(child, value) : null
            if (found)
                return found
        }
        return null
    }
    function token(name) {
        return { feed: KitTheme.Metrics.rowFeed, release: KitTheme.Metrics.rowRelease, playlist: KitTheme.Metrics.rowPlaylist,
                 track: columns.rich ? KitTheme.Metrics.rowRich : KitTheme.Metrics.rowCompact }[name]
    }

    function test_each_row_has_its_height_and_shows_its_title_data() {
        return [
            { tag: "feed full", row: "feed", entry: "track" },
            { tag: "feed bare", row: "feed", entry: "track", bare: true },
            { tag: "release full", row: "release", entry: "album" },
            { tag: "release bare", row: "release", entry: "album", bare: true },
            { tag: "playlist full", row: "playlist", entry: "playlist" },
            { tag: "playlist bare", row: "playlist", entry: "playlist", bare: true },
            { tag: "track full", row: "track", entry: "track" },
            { tag: "track bare", row: "track", entry: "track", bare: true },
            { tag: "track rich", row: "track", entry: "track", rich: true }
        ]
    }
    function test_each_row_has_its_height_and_shows_its_title(data) {
        columns.rich = data.rich === true
        const source = test.full[data.entry]
        const entry = data.bare ? { kind: source.kind, title: source.title, ref: source.ref } : source
        const row = make(data.row, entry)
        verify(token(data.row) > 0, "the row's height token is missing")
        compare(row.height, token(data.row))
        verify(texts(row).indexOf(source.title) >= 0, "the title is not shown: " + JSON.stringify(texts(row)))
    }

    function test_a_bare_entry_shows_no_placeholder_words_data() {
        return [
            { tag: "feed track", row: "feed", entry: "track" },
            { tag: "feed artist", row: "feed", entry: "artist" },
            { tag: "release", row: "release", entry: "album" },
            { tag: "playlist", row: "playlist", entry: "playlist" },
            { tag: "track", row: "track", entry: "track" }
        ]
    }
    function test_a_bare_entry_shows_no_placeholder_words(data) {
        const source = test.full[data.entry]
        const row = make(data.row, { kind: source.kind, title: source.title, ref: source.ref })
        const said = texts(row)
        for (const text of said)
            verify(!/undefined|NaN|null/.test(text), "a visible text reads " + JSON.stringify(text))
    }

    function test_an_entry_that_cannot_play_is_dimmed_data() {
        return [{ tag: "feed", entry: "track" }, { tag: "release", entry: "album" }, { tag: "playlist", entry: "playlist" }, { tag: "track", entry: "track" }]
    }
    function test_an_entry_that_cannot_play_is_dimmed(data) {
        compare(make(data.tag, test.full[data.entry]).opacity, 1)
        compare(make(data.tag, Object.assign({}, test.full[data.entry], { available: false })).opacity, KitTheme.Metrics.disabledOpacity)
    }

    function test_a_double_click_on_a_track_feed_row_plays_it_once() {
        const row = make("feed", test.full.track)
        const played = spy(row, "played")
        mouseDoubleClickSequence(row, row.width / 2, row.height / 2)
        compare(played.count, 1)
    }

    function test_an_album_feed_row_opens_on_a_click_and_never_plays_on_a_double_click() {
        const row = make("feed", test.full.album)
        const played = spy(row, "played")
        const activated = spy(row, "activated")
        mouseDoubleClickSequence(row, row.width / 2, row.height / 2)
        compare(played.count, 0)
        compare(activated.count, 1, "the second click of a double click opens nothing again")
        const other = make("feed", test.full.album, 1)
        const opened = spy(other, "activated")
        mouseClick(other, other.width / 2, other.height / 2)
        compare(opened.count, 1)
    }

    function test_a_release_or_playlist_row_opens_once_on_a_double_click_and_plays_nothing_data() {
        return [{ tag: "release", entry: "album" }, { tag: "playlist", entry: "playlist" }]
    }
    function test_a_release_or_playlist_row_opens_once_on_a_double_click_and_plays_nothing(data) {
        const row = make(data.tag, test.full[data.entry])
        const played = spy(row, "played")
        const activated = spy(row, "activated")
        mouseDoubleClickSequence(row, row.width / 3, row.height / 2)
        compare(played.count, 0)
        compare(activated.count, 1)
    }

    function test_the_feed_row_names_its_kind() {
        verify(texts(make("feed", test.full.album)).indexOf(I18n.tr("Album", I18n.rev)) >= 0)
        verify(texts(make("feed", test.full.label)).indexOf(I18n.tr("Label", I18n.rev)) >= 0)
        verify(texts(make("feed", test.full.award)).indexOf("Award") >= 0, "another kind shows itself capitalized")
    }

    function test_the_feed_art_plays_what_it_shows_and_an_artist_is_round() {
        const row = make("feed", test.full.album)
        const art = find(row, "collectionArt")
        compare(art.width, KitTheme.Metrics.artFeed)
        compare(art.height, KitTheme.Metrics.artFeed)
        const played = spy(row, "played")
        const activated = spy(row, "activated")
        mouseClick(art, art.width / 2, art.height / 2)
        compare(played.count, 1)
        compare(activated.count, 0)
        const artist = find(make("feed", test.full.artist, 1), "collectionArt")
        compare(artist.radius, artist.width / 2)
    }

    function test_the_release_row_shows_label_and_year() {
        const row = make("release", test.full.album)
        const said = texts(row)
        verify(said.indexOf("Imprint") >= 0, JSON.stringify(said))
        verify(said.indexOf("1999") >= 0, JSON.stringify(said))
        verify(said.indexOf("FLAC 16/44.1") >= 0, JSON.stringify(said))
        compare(find(row, "collectionArt").width, KitTheme.Metrics.artRelease)
        const activated = spy(row, "activated")
        mouseClick(row, row.width / 3, row.height / 2)
        compare(activated.count, 1)
    }

    function test_the_playlist_row_counts_its_tracks_and_plays_from_its_button() {
        const row = make("playlist", test.full.playlist)
        const count = I18n.trCount("{} track", "{} tracks", 12, I18n.rev)
        verify(texts(row).some(text => text.indexOf("Curator") >= 0 && text.indexOf(count) >= 0), JSON.stringify(texts(row)))
        const played = spy(row, "played")
        const activated = spy(row, "activated")
        const play = find(row, "collectionPlay")
        mouseClick(play, play.width / 2, play.height / 2)
        compare(played.count, 1)
        compare(activated.count, 0)
    }

    function test_the_menu_button_and_a_right_click_ask_for_the_menu_data() {
        return [{ tag: "feed", entry: "album" }, { tag: "release", entry: "album" }, { tag: "playlist", entry: "playlist" }, { tag: "track", entry: "track" }]
    }
    function test_the_menu_button_and_a_right_click_ask_for_the_menu(data) {
        const row = make(data.tag, test.full[data.entry])
        const menu = spy(row, "menuRequested")
        const more = find(row, "collectionMore")
        mouseClick(more, more.width / 2, more.height / 2)
        compare(menu.count, 1)
        verify(menu.signalArguments[0][0] >= 0 && menu.signalArguments[0][0] <= row.width)
        mouseClick(row, row.width / 3, row.height / 2, Qt.RightButton)
        compare(menu.count, 2)
    }

    function test_the_track_row_lines_up_with_the_sheet_and_its_heart_toggles() {
        const row = make("track", test.full.track, 4)
        const album = textItem(row, "Record")
        verify(album, "the album is not shown")
        compare(Math.round(album.mapToItem(row, 0, 0).x), Math.round(columns.albumX))
        const artist = textItem(row, "Singer")
        compare(Math.round(artist.mapToItem(row, 0, 0).x), Math.round(columns.artistX))
        verify(texts(row).indexOf("5") >= 0, "the number is the row's position plus one")
        verify(texts(row).indexOf("1:02:47") >= 0, "the time is written as Tracks writes it: " + JSON.stringify(texts(row)))
        verify(texts(row).indexOf("FLAC 24/96") >= 0)
        const favorite = spy(row, "favoriteRequested")
        const heart = find(row, "collectionFavorite")
        mouseMove(test, 0, test.height - 1)
        verify(!heart.children.some(child => child instanceof Rectangle && child.visible), "a favorite's heart has no square behind it")
        mouseClick(heart, heart.width / 2, heart.height / 2)
        compare(favorite.count, 1)
        compare(favorite.signalArguments[0][0], false)
        const played = spy(row, "played")
        mouseDoubleClickSequence(row, columns.titleX + 4, row.height / 2)
        compare(played.count, 1)
    }

    function test_the_artist_opens_its_page_where_the_plugin_gives_it_data() {
        return [{ tag: "feed", row: "feed" }, { tag: "track", row: "track" }]
    }
    function test_the_artist_opens_its_page_where_the_plugin_gives_it(data) {
        const row = make(data.row, Object.assign({}, test.full.track, { artist_ref: "artist:9" }))
        const followed = spy(row, "referenceRequested"), activated = spy(row, "activated")
        const artist = find(row, "collectionArtist")
        waitForRendering(row)
        mouseMove(test, 0, test.height - 1)
        mouseMove(artist, 2, artist.height / 2)
        tryVerify(() => artist.font.underline, 1000, "the artist reads as a link under the pointer")
        mouseClick(artist, 2, artist.height / 2)
        compare(followed.count, 1)
        compare(followed.signalArguments[0][0], "artist:9")
        compare(activated.count, 0, "following the artist does not pick the row")
        const plain = make(data.row, test.full.track)
        const unlinked = spy(plain, "referenceRequested"), picked = spy(plain, "activated")
        const name = find(plain, "collectionArtist")
        waitForRendering(plain)
        mouseClick(name, 2, name.height / 2)
        compare(unlinked.count, 0, "an artist without a page is no link")
        compare(picked.count, 1, "and its click picks the row")
    }

    // A feed row names no album: only the track row's album column links.
    function test_the_album_opens_its_page_where_the_plugin_gives_it() {
        const row = make("track", Object.assign({}, test.full.track, { album_ref: "album:4" }))
        const followed = spy(row, "referenceRequested"), activated = spy(row, "activated")
        const album = find(row, "collectionAlbum")
        waitForRendering(row)
        mouseMove(test, 0, test.height - 1)
        mouseMove(album, 2, album.height / 2)
        tryVerify(() => album.font.underline, 1000, "the album reads as a link under the pointer")
        mouseClick(album, 2, album.height / 2)
        compare(followed.count, 1)
        compare(followed.signalArguments[0][0], "album:4")
        compare(activated.count, 0, "following the album does not pick the row")
        // The artist's ref alone makes no link of the album.
        const plain = make("track", Object.assign({}, test.full.track, { artist_ref: "artist:9" }))
        const unlinked = spy(plain, "referenceRequested"), picked = spy(plain, "activated")
        const name = find(plain, "collectionAlbum")
        waitForRendering(plain)
        mouseMove(test, 0, test.height - 1)
        mouseMove(name, 2, name.height / 2)
        verify(!name.font.underline, "an album without a page is not underlined")
        mouseClick(name, 2, name.height / 2)
        compare(unlinked.count, 0, "an album without a page is no link")
        compare(picked.count, 1, "and its click picks the row")
    }

    function test_nothing_draws_outside_the_row_data() {
        return [{ tag: "feed", entry: "track" }, { tag: "release", entry: "album" }, { tag: "playlist", entry: "playlist" }, { tag: "track", entry: "track" }]
    }
    function test_nothing_draws_outside_the_row(data) {
        const long = Object.assign({}, test.full[data.entry], { title: "A title long enough to run past any column it is given ".repeat(8),
            artist: "An artist with a name long enough to fill a column ".repeat(6), label: "A label name that keeps going ".repeat(8) })
        const row = make(data.tag, long)
        function check(item) {
            for (const child of item.children) {
                if (!child.visible || child.width === 0)
                    continue
                const at = child.mapToItem(row, 0, 0)
                const wide = typeof child.text === "string" ? Math.min(child.width, child.contentWidth) : child.width
                verify(at.x >= -0.5 && at.x + wide <= row.width + 0.5, data.tag + ": " + child + " spans " + at.x + ".." + (at.x + wide))
                verify(at.y >= -0.5 && at.y + child.height <= row.height + 0.5, data.tag + ": " + child + " is " + at.y + ".." + (at.y + child.height) + " tall")
                check(child)
            }
        }
        check(row)
    }

    Component { id: headerFactory; CollectionColumnHeader { width: 900 } }
    // Every glyph, and every button that holds one, under an item.
    function glyphs(item, out) {
        out = out || []
        for (const child of item.children) {
            if (!child.visible)
                continue
            if ((typeof child.glyph === "string" && child.glyph !== "") || child.tier !== undefined)
                out.push(child)
            glyphs(child, out)
        }
        return out
    }
    function wholePixels(item, what) {
        const found = glyphs(item)
        verify(found.length > 0, what + " has no glyph to check")
        for (const glyph of found) {
            const at = glyph.mapToItem(null, 0, 0)
            verify(at.x === Math.round(at.x) && at.y === Math.round(at.y), what + ": " + glyph + " sits at " + at.x + "," + at.y)
        }
    }
    function test_every_glyph_sits_on_a_whole_pixel_data() {
        return [
            { tag: "feed track", row: "feed", entry: "track" },
            { tag: "feed album", row: "feed", entry: "album" },
            { tag: "feed artist", row: "feed", entry: "artist" },
            { tag: "release", row: "release", entry: "album" },
            { tag: "playlist", row: "playlist", entry: "playlist" },
            { tag: "track", row: "track", entry: "track" },
            { tag: "track rich", row: "track", entry: "track", rich: true }
        ]
    }
    function test_every_glyph_sits_on_a_whole_pixel(data) {
        columns.rich = data.rich === true
        const row = make(data.row, test.full[data.entry])
        if (row.favorites !== undefined)
            row.favorites = true
        waitForRendering(row)
        wholePixels(row, data.tag)
    }
    function test_the_column_names_glyphs_sit_on_whole_pixels() {
        const head = createTemporaryObject(headerFactory, test, { cells: [
            { field: "item", label: "Item", x: 48, width: 301 },
            { field: "type", label: "Type", x: 361, width: 120, filter: "kind" },
            { field: "year", label: "Year", x: 493, width: 75, center: true, filter: "year" }] })
        waitForRendering(head)
        wholePixels(head, "column names")
    }
    function test_a_pending_track_heart_waits() {
        const row = make("track", test.full.track)
        const heart = find(row, "collectionFavorite"), favorite = spy(row, "favoriteRequested")
        const mark = () => glyphs(heart).length
        compare(mark(), 1, "the heart shows")
        row.favoriteBusy = true
        compare(mark(), 0, "a pending heart hides its mark, as the grid's does")
        mouseClick(heart, heart.width / 2, heart.height / 2)
        compare(favorite.count, 0, "a pending heart takes no second click")
        row.favoriteBusy = false
        mouseClick(heart, heart.width / 2, heart.height / 2)
        compare(favorite.count, 1)
    }
    function test_the_feed_heart_shows_only_a_favorite_where_favorites_exist_data() {
        return [
            { tag: "favorite, with favorites", favorites: true, favorite: true, shown: true },
            { tag: "favorite, without favorites", favorites: false, favorite: true, shown: false },
            { tag: "not favorite, with favorites", favorites: true, favorite: false, shown: false }
        ]
    }
    function test_the_feed_heart_shows_only_a_favorite_where_favorites_exist(data) {
        const row = make("feed", Object.assign({}, test.full.track, { favorite: data.favorite }))
        row.favorites = data.favorites
        const hearts = glyphs(row).filter(item => item.glyph === KitTheme.Icons.heartFilled || item.glyph === KitTheme.Icons.heart)
        compare(hearts.length, data.shown ? 1 : 0)
        const more = find(row, "collectionMore")
        waitForRendering(row)
        const end = () => Math.round(more.mapToItem(row, 0, 0).x + more.width)
        tryVerify(() => end() === row.width - 2 * KitTheme.Metrics.gap12, 1000, "the menu keeps its place, a gap early as QBZ ends it, either way: " + end())
    }
}
