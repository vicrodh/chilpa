import QtQuick
import QtTest
import app.chilpa
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "../../qml/Components"

TestCase {
    id: suite
    name: "PeopleLine"
    when: windowShown
    visible: true
    width: 1200
    height: 200

    PeopleLine { id: line; x: 10; y: 10; width: 1000; onMore: ++asked }
    // The same font without a width of its own.
    PeopleLine { id: single; visible: false; width: 1000 }
    property int asked: 0

    // As the facade writes it.
    function people(list, various) {
        const between = list.some(who => who[1]) ? " · " : ", "
        const links = list.map((who, i) => '<a href="' + i + '">' + who[0].replace(/&/g, "&amp;").replace(/</g, "&lt;") + "</a>" + (who[1] ? " (" + who[1] + ")" : "")).join(between)
        return { artist_html: various ? "Various Artists (" + links + ")" : links,
            artist_links: list.map(who => who[1] ? { name: who[0], role: who[1], target: "artist", key: who[0] } : { name: who[0], target: "artist", key: who[0] }) }
    }
    readonly property var languages: ({
        en: [["Sir Example Conductor", "Conductor"], ["The Example Philharmonic", "Orchestra"], ["Example Choir", "Choir"], ["Ann Reed", "Soloist"], ["An Example Composer", "Composer"]],
        de: [["Beispielname von Musterhausen", "Dirigent"], ["Rundfunk-Sinfonieorchester Musterstadt", "Kammerorchester"], ["Beispielchor", "Chorleiter"], ["Anna Muster", "Solist"], ["Johann Beispiel", "Komponist"]],
        ru: [["Александр Примеров", "Дирижёр"], ["Государственный симфонический оркестр", "Оркестр"], ["Академический хор", "Хормейстер"], ["Анна Примерова", "Солист"], ["Иван Образцов", "Композитор"]],
        ja: [["例山 太郎", "指揮者"], ["例市フィルハーモニー管弦楽団", "オーケストラ"], ["例市合唱団", "合唱指揮者"], ["見本 花子", "ソリスト"], ["作例 次郎", "作曲家"]]
    })
    function init() { asked = 0; Navigation.went = []; line.width = 1000; line.people = {} }
    function plain(text) { return text.replace(/<[^>]*>/g, "").replace(/&nbsp;/g, " ") }

    function test_it_is_one_line_at_any_width_in_any_language_and_size() {
        single.people = people([["A", ""]]); const one = single.implicitHeight
        for (const language in languages)
            for (const scale of [1, 1.5]) {
                line.font.pointSize = Type.body * scale
                line.people = people(languages[language])
                for (let width = 120; width <= 1100; width += 20) {
                    line.width = width
                    const said = language + " x" + scale + " at " + width
                    verify(line.contentWidth <= width + 0.5, said + ": " + line.contentWidth)
                    compare(line.lineCount, 1, said)
                    const names = line.names.filter((who, i) => line.text.includes('href="' + i + '"')).length
                    compare(names + line.hidden, 5, said + ": everyone is named or counted")
                    compare(line.text.includes('href="more"'), line.hidden > 0, said)
                    if (line.hidden) verify(plain(line.text).endsWith("+" + line.hidden), said + ": " + plain(line.text))
                }
            }
        line.font.pointSize = Qt.binding(() => Type.body)
    }

    function test_all_of_them_are_the_line_it_was() {
        const all = people(languages.en)
        line.width = 1150; line.people = all
        compare(line.hidden, 0)
        compare(line.document.artist_html, all.artist_html)
        line.people = { artist_html: "Various Artists", artist_links: [] }
        compare(line.document.artist_html, "Various Artists")
    }

    function test_the_rest_opens_the_panel_and_a_name_its_page() {
        line.width = 420; line.people = people(languages.en)
        verify(line.hidden > 0)
        const at = link => { for (let y = 0; y < line.height; y += 2) for (let x = 0; x < line.width; x += 2) if (line.linkAt(x, y) === link) return Qt.point(x + 2, y + 2); fail("no " + link) }
        const more = at("more")
        mouseClick(line, more.x, more.y)
        compare(asked, 1)
        compare(Navigation.went, [])
        const name = at("0")
        mouseClick(line, name.x, name.y)
        compare(Navigation.went, ["artist", "Sir Example Conductor"])
        compare(asked, 1)
    }

    function test_a_record_of_several_keeps_what_goes_before_its_names() {
        line.width = 320
        line.people = people(Array.from({ length: 30 }, (_, i) => ["Singer & Band " + i, ""]), true)
        const said = plain(line.text)
        verify(said.startsWith("Various Artists (Singer &amp; Band 0"), said)
        verify(/\)\s+\+\d+$/.test(said), said)
    }

    // Narrow, "Various Artists (" goes before a role does.
    function test_a_narrow_line_drops_what_goes_before_the_names_and_keeps_the_role() {
        line.people = people([["Ann Reed", "Conductor"], ["The Example Philharmonic", "Orchestra"], ["Example Choir", "Choir"]], true)
        line.width = 210
        compare(plain(line.text).replace(/\s+/g, " "), "Ann Reed (Conductor) +2")
        line.width = 330
        verify(plain(line.text).startsWith("Various Artists (Ann Reed (Conductor))"), plain(line.text))
    }

    function test_one_long_name_ends_in_an_ellipsis() {
        line.width = 160
        line.people = people([["Donaudampfschifffahrtsgesellschaftskapellmeister", "Conductor"], ["Other", ""]])
        verify(plain(line.text).includes("…"), line.text)
        compare(line.hidden, 1)
        verify(line.contentWidth <= 160.5)
    }
}
