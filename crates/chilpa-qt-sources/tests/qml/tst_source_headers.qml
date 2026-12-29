import QtQuick
import QtTest
import app.chilpa
import app.chilpa.details
import app.chilpa.sources
import app.chilpa.artwork
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme/TextLinks.js" as TextLinks
import "../../qml/Patterns"
import "../../qml/Screens"

TestCase {
    name: "SourceHeaders"; when:windowShown; visible:true; width:1100; height:800
    SourcePageHeader { id:header; width:parent.width; info:({kind:"album",title:"Album",quality_label:"WAV 24/96",quality_tier:3}) }
    SourceShelf { id:shelf; y:header.height; width:parent.width; wrap:true; section:({title:"Releases",key:"fixture native:artist:1|albums",more:"page:2",error:"Loading"}) }
    SourceRecordDetails { id:details; y:600; width:900; cardId:-5; record:({title:"List",art:"file:///covers/list.jpg"}) }
    SignalSpy { id: reread; target: details; signalName: "infoChanged" }
    SignalSpy { id: information; target: header; signalName: "information" }
    Text { id: plain; visible: false; textFormat: Text.PlainText }
    function init() { header.record = undefined; header.info = {kind:"album",title:"Album",quality_label:"WAV 24/96",quality_tier:3} }
    function test_content_advisories_follow_the_selected_album_and_keep_its_name() {
        header.info = {kind:"album",title:"Album",ai_generated:true,explicit:true}
        verify(findChild(header, "aiBadge") !== null)
        verify(findChild(header, "explicitBadge") !== null)
        compare(findChild(header, "advisoryText").text, "Album")
        header.record = {aiGenerated:false,explicitContent:false,versions:"[]",selectedId:0}
        tryVerify(() => findChild(header, "aiBadge") === null)
        tryVerify(() => findChild(header, "explicitBadge") === null)
        header.record = undefined
        tryVerify(() => findChild(header, "aiBadge") !== null)
        header.info = {kind:"artist",title:"Artist",ai_generated:true,explicit:true}
        tryVerify(() => findChild(header, "aiBadge") === null)
        tryVerify(() => findChild(header, "explicitBadge") === null)
        for (const value of [false, null, "true"]) {
            header.info = {kind:"album",title:"Album",ai_generated:value}
            tryVerify(() => findChild(header, "aiBadge") === null)
        }
    }
    function test_a_chosen_cover_is_read_again_by_the_page_of_a_plugin_s_record() {
        reread.clear()
        Artwork.follow()
        compare(reread.count, 1)
    }
    function findText(item,text) {
        if(item.text===text) return item
        for(const child of item.children || []) { const found=findText(child,text); if(found) return found }
        return null
    }
    function test_radio_is_a_header_action_for_albums_and_artists() {
        const button = findChild(header, "radioAction")
        header.info = {kind:"album",title:"Album"}
        verify(!button.visible)
        header.info = {kind:"album",title:"Album",radio_id:-42}
        verify(button.visible)
        compare(button.tip, "Album radio")
        waitForRendering(header)
        mouseClick(button)
        compare(AlbumActions.playedId, -42)
        header.info = {kind:"artist",title:"Artist",radio_id:-43}
        compare(button.tip, "Artist radio")
        waitForRendering(header)
        mouseClick(button)
        compare(AlbumActions.playedId, -43)
        header.info = {kind:"album",title:"Album",quality_label:"WAV 24/96",quality_tier:3}
    }
    // A record's header stays white on the dynamic background of a dark theme,
    // as QBZ's album page; a playlist's, and any over a light theme's light
    // veil, reads in the theme's colors.
    function test_on_the_dynamic_background_only_a_record_s_header_stays_white() {
        const kept = Sources.state
        SettingsModel.albumHeader = "full"
        Sources.state = Object.assign({}, kept, {cards: {"-5": {plugin: "fixture", kind: "playlist", ref: "playlist:1"}}})
        verify(details.contrasted, "white over the cover's field")
        ThemeModel.ambient = true
        verify(!details.contrasted, "a playlist in the theme's colors")
        Sources.state = Object.assign({}, kept, {cards: {"-5": {plugin: "fixture", kind: "album", ref: "album:1"}}})
        verify(details.contrasted, "a record stays white")
        ThemeModel.dark = false
        verify(!details.contrasted, "over a light theme's light veil, the theme's colors")
        ThemeModel.dark = true
        ThemeModel.ambient = false
        SettingsModel.albumHeader = "off"
        Sources.state = kept
    }
    // A record kept by the library and by sources offers its copies here too.
    function test_a_record_with_copies_offers_them() {
        const versions = findChild(header, "recordVersions")
        header.record = { title: "Album", art: "", selectedId: -7, versions: JSON.stringify([
            { id: -7, label: "Source · FLAC", brief: "Source", detail: "", source: { local: false } },
            { id: 9, label: "Local library · FLAC", brief: "Local", detail: "", source: { local: true } }]), selectVersion: function(value) {} }
        tryCompare(versions, "visible", true)
        header.cardId = 7
        const marks = findChild(header, "recordMarks")
        tryCompare(marks, "visible", true)
        tryVerify(() => marks.y === versions.y && marks.x < versions.x, 1000, "the heart and the stars stand with the round buttons, the copies last: " + marks.x + "," + marks.y + " " + versions.x + "," + versions.y)
        header.cardId = 0
        header.record = { title: "Album", art: "", selectedId: -7, versions: JSON.stringify([{ id: -7, label: "Source", brief: "", detail: "", source: {} }]), selectVersion: function(value) {} }
        tryCompare(versions, "visible", false, 1000, "one copy offers no choice")
        header.record = undefined
    }
    function test_technical_quality_is_visible_before_playback() {
        const label=findText(header,"WAV 24/96")
        verify(label); verify(label.visible)
        header.info=Object.assign({},header.info,{quality_label:"WAV 16/44.1",quality_tier:2})
        verify(findText(header,"WAV 16/44.1").visible)
    }
    function test_album_genres_follow_the_artist_in_their_own_row() {
        const key = JSON.stringify({kind:"genre",name:"Heavy Metal",excluded_sources:["local:default"]})
        header.cardId = -7
        header.record = {artistInformation:JSON.stringify({artist_html:"Artist",artist_links:[]}),genreLinks:JSON.stringify({items:[{name:"heavy-metal",key:key}]}),versions:"[]",selectedId:-7}
        const artist = findChild(header, "albumArtistLine")
        const genres = findChild(header, "albumGenreLine")
        const tag = findChild(header, "albumGenre:heavy-metal")
        verify(artist.visible); verify(genres.visible); verify(tag)
        waitForRendering(header)
        verify(genres.mapToItem(header, 0, 0).y >= artist.mapToItem(header, 0, artist.height).y)
        compare(findChild(header, "albumChips").height, Metrics.chipCompact, "one line of small chips")
        mouseClick(tag)
        compare(Navigation.went, ["genres",key])
        header.cardId = 0
    }
    function test_the_people_take_one_line_and_the_rest_open_the_details() {
        const names = Array.from({length: 24}, (_, i) => ({name: "Example Player " + i, role: "Soloist", target: "artist", key: "Example Player " + i}))
        header.cardId = -7
        header.record = {artistInformation:JSON.stringify({artist_html:names.map((who, i) => '<a href="' + i + '">' + who.name + "</a> (Soloist)").join(" · "),artist_links:names}),genreLinks:"{}",versions:"[]",selectedId:-7}
        const line = findChild(header, "albumArtistLine")
        waitForRendering(header)
        compare(line.lineCount, 1)
        verify(line.hidden > 0 && line.contentWidth <= line.width)
        for (let x = line.contentWidth - 2; x > 0; x -= 2)
            if (line.linkAt(x, line.height / 2) === "more") { mouseClick(line, x, line.height / 2); break }
        verify(Details.open, "the rest are in the panel")
        compare(Details.front, "details", "whole, whatever has to fold")
        Details.open = false
        header.cardId = 0
    }
    function test_the_page_of_a_record_opens_its_details() {
        header.record = {artistInformation:"{}",genreLinks:"{}",versions:"[]",selectedId:-7}
        const button = findChild(header, "albumDetails")
        waitForRendering(header)
        verify(button.visible)
        mouseClick(button)
        verify(Details.open && button.checked)
        compare(Details.front, "details")
        mouseClick(button)
        verify(!Details.open && !button.checked)
        header.info = Object.assign({}, header.info, {kind:"playlist"})
        verify(!button.visible, "a playlist has none")
    }
    // A record's description keeps two lines, and "Read more" closes the
    // second only when there is more to read.
    function test_a_long_description_ends_in_read_more() {
        header.externalInformation = true
        header.record = {versions:"[]",selectedId:-7}
        header.info = {kind:"album",title:"Album",description:"A record about the sea and the people who sail it. ".repeat(30)}
        const more = findChild(header, "readMore"), description = more.parent
        tryCompare(more, "visible", true)
        verify(description.lineCount <= 2, "two lines: " + description.lineCount)
        waitForRendering(header)
        const asked = information.count
        mouseClick(more)
        compare(information.count, asked + 1)
        header.info = {kind:"album",title:"Album",description:"A short note."}
        tryCompare(more, "visible", false)
        header.externalInformation = false
    }
    // An artist's, a label's or a source home's description keeps its three
    // lines, its links and the button under them.
    function test_other_pages_keep_three_lines_and_a_read_more_button() {
        header.info = {kind:"artist",title:"Artist",description:"A <a href=\"artist:1\">singer</a> from the coast who sings about the sea. ".repeat(30)}
        const button = findChild(header, "readMoreButton"), more = findChild(header, "readMore")
        tryCompare(button, "visible", true)
        verify(!more.visible, "no line-end link")
        const lines = Array.from(button.parent.children).find(item => item.textFormat === Text.RichText && item.visible)
        verify(lines, "the description is rich text, with its links")
        plain.font = lines.font; plain.text = "Line"
        verify(lines.implicitHeight > lines.height && lines.height <= plain.implicitHeight * 3 + 1, "cut at three lines: " + lines.height + " of " + plain.implicitHeight)
        header.info = {kind:"artist",title:"Artist",description:"A short note."}
        tryCompare(button, "visible", false)
    }
    // A bare "&" in a record's description does not swallow what follows it,
    // and the entities keep their characters.
    function test_a_bare_ampersand_keeps_the_rest_of_a_record_s_description() {
        header.record = {versions:"[]",selectedId:-7}
        const preview = findChild(header, "readMore").parent
        for (const [markup, text] of [["Ends in R&B", "Ends in R&B"], ["Rock &amp; roll &#x41;&#66;", "Rock & roll AB"], ["Q&A; then more", "Q&A; then more"],
                                      ["Caf&eacute;", "Caf\u00e9"], ["It&rsquo;s", "It\u2019s"], ["Wait&hellip;", "Wait\u2026"], ["Now &mdash; then", "Now \u2014 then"]]) {
            header.info = {kind:"album",title:"Album",description:markup}
            plain.font = preview.font; plain.text = text
            fuzzyCompare(preview.implicitWidth, plain.implicitWidth, 1, markup)
        }
        // A link keeps every "&" of its address, written bare or as "&amp;".
        header.info = {kind:"album",title:"Album",description:'See <a href="https://x/?a=1&b=2">one</a> and <a href="https://y/?c=1&amp;d=2">two</a>'}
        plain.font = preview.font
        const at = text => { plain.text = text; return plain.implicitWidth + 2 }
        compare(preview.linkAt(at("See "), preview.height / 4), "https://x/?a=1&b=2")
        compare(preview.linkAt(at("See one and "), preview.height / 4), "https://y/?c=1&d=2")
        compare(TextLinks.words("Beyonc&eacute;&#8217;s <a href='x'>band</a><br/>R&amp;B &#x2014; &amp;eacute; &bogus;"), "Beyoncé’s band\nR&B — &eacute; &bogus;")
        const linked = TextLinks.styled('<a href="artist:1">A</a> and <a href=\'artist:2\'>B</a>', "artist:2", "white", "red")
        compare(linked, '<a href="artist:1"><font color="white">A</font></a> and <a href="artist:2"><font color="red">B</font></a>', "the hovered link takes its color")
    }
    // A state of the record takes a line under the facts; none takes none.
    function test_a_record_s_state_has_a_line_only_when_there_is_one() {
        header.cardId = -7
        header.record = {versions:"[]",selectedId:-7,info:""}
        const below = findChild(header, "albumInformation")
        waitForRendering(header)
        const bare = below.mapToItem(header, 0, 0).y
        header.record = {versions:"[]",selectedId:-7,info:"Reading it from Source…"}
        verify(findText(header, "Reading it from Source…").visible)
        tryVerify(() => below.mapToItem(header, 0, 0).y > bare)
        header.cardId = 0
    }
    // A source record's label is a chip that opens the label's page, and its
    // playlist tools join the header's buttons.
    function test_a_source_record_s_label_and_playlist_tools_sit_in_the_header() {
        const kept = Sources.state
        Sources.state = Object.assign({}, kept, {cards: {"-5": {plugin: "fixture", kind: "playlist", ref: "playlist:1", label: "Harbour", label_ref: "label:9", editable: true, copyable: true}}})
        const label = findChild(details, "albumLabel")
        tryCompare(label, "visible", true)
        compare(label.text, "Harbour")
        waitForRendering(details)
        mouseClick(label)
        compare(Navigation.went, ["source", "fixture native:label:9"])
        const edit = findText(details, "Edit playlist"), info = findChild(details, "albumInformation")
        verify(edit.visible); verify(findText(details, "Copy playlist").visible)
        const top = edit.mapToItem(details, 0, 0).y, row = info.mapToItem(details, 0, 0).y
        verify(Math.abs(top - row) < 1, "in the row of buttons: " + top + " " + row)
        Sources.state = kept
    }
    // Chilpa's own label page only has the records its library shows.
    function test_a_plain_label_is_a_chip_only_on_an_integrated_record() {
        const label = findChild(header, "albumLabel")
        header.cardId = -9
        header.info = {kind:"album",title:"Album",label:"Harbour"}
        header.record = {versions:"[]",selectedId:-9,info:"",genreLinks:JSON.stringify({integrated:false})}
        verify(!label.visible)
        header.record = {versions:"[]",selectedId:-9,info:""}
        verify(!label.visible, "not known yet")
        header.record = {versions:"[]",selectedId:-9,info:"",genreLinks:JSON.stringify({integrated:true})}
        tryCompare(label, "visible", true)
        Navigation.went = []
        label.clicked()
        compare(Navigation.went[0], "labels")
        compare(JSON.parse(Navigation.went[1]), {kind:"label",name:"Harbour"})
        header.record = {versions:"[]",selectedId:-9,info:"",genreLinks:"{}"}
        header.info = {kind:"album",title:"Album",label:"Harbour",label_ref:"label:9"}
        tryCompare(label, "visible", true)
        header.cardId = 0
    }
    function test_favorites_are_filled_and_wait_for_the_matching_source_reply() {
        header.info = {kind:"album",title:"Album",plugin:"fixture",ref:"album:seed",favorite:true}
        const button = findChild(header, "sourceFavorite")
        compare(button.glyph, Icons.heartFilled)
        compare(button.filled, true)
        Sources.show({native_actions:{fixture:{pending:true,favorite:{ref:"album:other",on:true}}}})
        compare(button.busy, false)
        Sources.show({native_actions:{fixture:{pending:true,favorite:{ref:"album:seed",on:true}}}})
        compare(button.busy, true)
        waitForRendering(header)
        const count = Sources.asked.length
        mouseClick(button)
        compare(Sources.asked.length, count)
        Sources.show({native_actions:{fixture:{pending:false,error:"Write failed"}}})
        compare(button.busy, false)
        compare(button.glyph, Icons.heartFilled)
        Sources.show({native_actions:{fixture:{pending:true,favorite:{ref:"album:seed",on:true}}}})
        Sources.show({native_actions:{fixture:{pending:false,result:{}}}})
        header.info = Object.assign({}, header.info, {favorite:false})
        compare(button.busy, false)
        compare(button.glyph, Icons.heart)
        compare(button.filled, false)
        Sources.show({native_actions:{}})
    }
    function test_more_is_below_the_content_and_centered() {
        const button=findText(shelf,"Load more")
        verify(button)
        compare(Math.round(button.x+button.width/2),Math.round(shelf.width/2))
        verify(button.y>findText(shelf,"Loading").y)
        button.clicked()
        compare(Sources.asked[Sources.asked.length-1],["section_more",shelf.activeKey,""])
    }
    // A shelf offers the orders and groupings its records differ by, as the
    // facade says; until it says, only Default, Alphabetical and what is kept.
    function test_a_shelf_offers_only_the_orders_and_groupings_its_records_differ_by() {
        const cards = findChild(shelf, "shelfCards"), order = findChild(shelf, "sourceOrder"), grouping = findChild(shelf, "sourceGrouping")
        cards.choices = JSON.stringify({orders: ["default", "title", "added", "label", "duration"], groups: ["year"]})
        const offered = [order.options.map(o => o.value), grouping.options.map(o => o.value), grouping.visible]
        cards.choices = JSON.stringify({orders: ["default", "title"], groups: []})
        const fewest = [order.options.map(o => o.value), grouping.visible]
        cards.choices = ""
        compare(offered, [["default", "added", "title", "label", "duration"], ["", "year"], true])
        compare(fewest, [["default", "title"], false], "no grouping is no choice")
        compare([order.options.map(o => o.value), grouping.options.map(o => o.value), grouping.visible], [["default", "title"], [""], true], "until the facade says, nothing that may do nothing; the button keeps its place")
    }
    // Between two shelves the order kept for the new one stands until its own
    // records say what they offer; the old shelf's choices never decide it.
    function test_a_shelf_keeps_its_own_order_while_its_records_are_on_their_way() {
        const was = shelf.section, cards = findChild(shelf, "shelfCards"), order = findChild(shelf, "sourceOrder"), grouping = findChild(shelf, "sourceGrouping"), key = "fixture native:artist:2|albums"
        SettingsModel.keep("ui.source." + key + ".order", "label")
        SettingsModel.keep("ui.source." + key + ".descending", "false")
        SettingsModel.keep("ui.source." + key + ".group", "year")
        cards.choices = JSON.stringify({orders: ["default", "title"], groups: []})
        shelf.section = Object.assign({}, was, {key: key})
        const waiting = [cards.choices, cards.order, cards.group, order.options.map(o => o.value), grouping.options.map(o => o.value)]
        cards.choices = JSON.stringify({orders: ["default", "title", "label"], groups: ["year"]})
        const known = [cards.order, cards.group]
        cards.choices = JSON.stringify({orders: ["default", "title"], groups: []})
        const gone = [cards.order, cards.group]
        cards.choices = ""
        shelf.section = was
        compare(waiting, ["", "label:asc", "year", ["default", "title", "label"], ["", "year"]], "the kept order and grouping, and nothing of the other shelf")
        compare(known, ["label:asc", "year"])
        compare(gone, ["default:asc", ""], "once known, what is not offered reads as Default")
    }
    // A shelf of a source's tracks reads them in the order chosen above them,
    // and offers what its tracks differ by.
    function test_a_track_shelf_reads_its_tracks_in_the_chosen_order() {
        const was = shelf.section, key = "fixture native:artist:3|tracks"
        SettingsModel.keep("ui.source." + key + ".order", "duration")
        SettingsModel.keep("ui.source." + key + ".descending", "true")
        SettingsModel.keep("ui.source." + key + ".group", "")
        shelf.section = {title: "Tracks", key: key, kind: "track", tracks: true}
        const tracks = findChild(shelf, "shelfTracks")
        const order = findChild(shelf, "sourceOrder")
        const waiting = tracks.key
        tracks.choices = JSON.stringify({orders: ["default", "title", "duration"], groups: ["name"]})
        const offered = [order.options.map(o => o.value), tracks.key]
        tracks.choices = JSON.stringify({orders: ["default", "title"], groups: ["name"]})
        const gone = tracks.key
        tracks.choices = ""
        shelf.section = was
        compare(waiting, [key, "duration:desc", ""].join("\u001f"))
        compare(offered, [["default", "title", "duration"], [key, "duration:desc", ""].join("\u001f")])
        compare(gone, [key, "default:asc", ""].join("\u001f"))
    }
    // An order or a grouping kept from when the shelf offered it reads as
    // Default, in its own direction, or as none.
    function test_a_shelf_reads_what_it_no_longer_offers_as_default() {
        const was = shelf.section, cards = findChild(shelf, "shelfCards"), order = findChild(shelf, "sourceOrder"), grouping = findChild(shelf, "sourceGrouping"), key = "local artist:Band|album"
        SettingsModel.keep("ui.source." + key + ".order", "added")
        SettingsModel.keep("ui.source." + key + ".descending", "true")
        SettingsModel.keep("ui.source." + key + ".group", "decade")
        shelf.section = Object.assign({}, was, {key: key})
        const kept = [cards.order, cards.group]
        cards.choices = JSON.stringify({orders: ["default", "title"], groups: ["year"]})
        const shown = [order.base, order.current, order.descending, cards.order, grouping.current, cards.group]
        cards.choices = ""
        shelf.section = was
        compare(kept, ["added:desc", "decade"], "until the facade says, what was kept")
        compare(shown, ["default", 0, false, "default:asc", 0, ""])
    }
    // While more is on its way the button says so and takes no click.
    function test_more_on_its_way_says_so() {
        const was = shelf.section
        shelf.section = Object.assign({}, was, { loading: true })
        const button = findText(shelf, "Loading…")
        verify(button && button.visible)
        verify(!button.enabled)
        shelf.section = was
        verify(findText(shelf, "Load more").enabled)
    }
    Component { id: contextMaker; SourceShelf { width:1100; section:({id:"context",key:"fixture native:home|context",kind:"album",
        header:{kind:"album",ref:"album:seed",title:"Seed"},header_key:"fixture native:home|context-header"}) } }
    function test_recommendation_context_has_the_library_card_and_its_actions() {
        Sources.show({cards:{"-1":{plugin:"fixture",ref:"album:seed",favorite:false}}})
        SettingsModel.quickViewClick = false
        const module = createTemporaryObject(contextMaker, this)
        const context = findChild(module, "sourceContextCard")
        verify(context)
        tryVerify(() => findChild(context, "albumTitle") !== null)
        const card = findChild(context, "albumTitle").parent.parent
        compare(card.width, CardLayout.cardWidth)
        mouseClick(card, card.width / 2, card.width / 2)
        compare(Navigation.page, "album")
        compare(Navigation.selectedId, -1)
        mouseMove(card, card.width / 2, card.width / 2)
        tryVerify(() => findChild(card, "albumFavorite") !== null)
        const favorite = findChild(card, "albumFavorite")
        verify(favorite.visible)
        mouseClick(favorite)
        compare(Sources.asked[Sources.asked.length - 1], ["native", "fixture", JSON.stringify({action:"favorite",ref:"album:seed",on:true})])
        const quick = findChild(context, "albumQuickLoader")
        card.quick()
        tryCompare(quick, "active", true)
        compare(quick.width, context.width - Metrics.cardRing * 2)
    }
    // A page read again with the same shelves keeps each shelf's item on
    // screen; only a shelf that comes or goes is built or dropped.
    Component { id: homeMaker; SourceHome { width: 1100; height: 600; key: "fixture native:artist:1" } }
    Component { id: discoverMaker; SourceHome { width: 1100; height: 600; key: "fixture native:discover:home" } }
    function test_cached_discovery_modules_show_actual_cards() {
        Sources.pages = {"fixture native:discover:home": JSON.stringify({plugin:"fixture", tab:"home", title:"Source", shelves:[
            {id:"recent", kind:"album", title:"Recently played", key:"fixture native:discover:home|recent", items:[{ref:"album:1"}]},
            {id:"releases", kind:"album", title:"New releases", key:"fixture native:discover:home|releases", items:[{ref:"album:2"}]}
        ]})}
        const discover = createTemporaryObject(discoverMaker, this)
        tryVerify(() => shelvesOf(discover).some(shelf => shelf.activeKey === "fixture native:discover:home|recent" && shelf.ready && shelf.shown && shelf.visible
            && shelf.width > 0 && shelf.height > 0), 1000, "a cached provider module must reveal its cards")
    }
    Component {
        id: pendingMaker
        HomeSection {
            width: 1100; started: true
            entry: ({id:"pending",kind:"shelf",title:"Albums",key:"fixture native:pending|albums"})
            content: Component { SourceShelf { section: parent.entry; oneRow: true } }
        }
    }
    function test_a_pending_provider_keeps_its_skeleton_footprint() {
        Sources.pages = {
            "fixture native:pending": JSON.stringify({shelves:[{id:"albums",items:[]}]}),
            "fixture native:pending|albums": JSON.stringify({loading:true})
        }
        const module = createTemporaryObject(pendingMaker, this)
        wait(50)
        compare(module.ready, false, "an empty local query does not finish the provider request")
        const height = module.height
        verify(height >= CardLayout.cardHeight)
        Sources.pages = {
            "fixture native:pending": JSON.stringify({shelves:[{id:"albums",items:[{ref:"album:1"}]}]}),
            "fixture native:pending|albums": JSON.stringify({loading:false})
        }
        Library.remoteRev++
        tryCompare(module, "ready", true)
        verify(module.height >= height, "the first polished rail must not contract its placeholder")
    }
    function shelvesOf(item) {
        let out = []
        for (const child of item.children || []) {
            if (child.hasOwnProperty("activeKey")) out.push(child)
            out = out.concat(shelvesOf(child))
        }
        return out
    }
    function test_a_page_read_again_keeps_its_shelves() {
        const page = (n) => JSON.stringify({ music: true, title: "Artist", header: { kind: "artist", title: "Artist" }, shelves: [
            { id: "album", key: "fixture native:artist:1|album", title: "Albums", kind: "album", items: Array.from({ length: n }, (_, i) => ({ ref: "album:" + i })), more: "x" },
            { id: "similar", key: "fixture native:artist:1|similar", title: "Similar", kind: "artist", items: [] }
        ] })
        Sources.pages = { "fixture native:artist:1": page(2) }
        // Made with its page already there: the shelves show without a change.
        const home = createTemporaryObject(homeMaker, this)
        waitForRendering(home)
        tryVerify(() => shelvesOf(home).length === 2 && shelvesOf(home)[0].section.items?.length === 2)
        const before = shelvesOf(home)
        compare(before.length, 2)
        compare(before[0].section.items.length, 2)
        tryVerify(() => before[0].visible && before[0].height > 0 && before[0].width > 0,
            1000, "cached source albums must be visible, not only mounted under a skeleton")
        Sources.pages = { "fixture native:artist:1": page(4) }
        Library.remoteRev++
        tryVerify(() => shelvesOf(home)[0].section.items.length === 4)
        const after = shelvesOf(home)
        compare(after.length, 2)
        verify(after[0] === before[0] && after[1] === before[1], "the same shelves stand")
        compare(after[0].section.items.length, 4, "with what came")
    }
}
