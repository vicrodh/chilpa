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
    Text { id: ruler; visible: false; textFormat: Text.RichText; font: line.font }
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
    function init() { asked = 0; Navigation.went = []; line.font.pointSize = Qt.binding(() => Type.body); line.width = 1000; line.people = {} }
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

    // "Various Artists (" goes before any name or role does.
    function test_a_narrow_line_drops_what_goes_before_the_names_and_keeps_them() {
        const roles = [["Ann Reed", "Conductor"], ["The Example Philharmonic", "Orchestra"], ["Example Choir", "Choir"]]
        line.people = people(roles, true)
        line.width = 210
        compare(plain(line.text).replace(/\s+/g, " "), "Ann Reed (Conductor) +2")
        line.width = 330
        verify(plain(line.text).startsWith("Ann Reed (Conductor)"), plain(line.text))
        for (const list of [[["Ann Reed", ""]], [["Ann Reed", ""], ["Bea Stone", ""]], [["Ann Reed", "Conductor"]], roles]) {
            const whole = people(list, true)
            ruler.text = whole.artist_html
            line.width = ruler.implicitWidth; line.people = whole
            compare(line.document.artist_html, whole.artist_html, "with room for all of it nothing goes")
            line.width = ruler.implicitWidth - 2
            compare(plain(line.text), plain(people(list).artist_html), "at " + line.width)
            compare(line.hidden, 0)
        }
    }

    // What the panel leaves out is not counted either.
    function test_a_joined_credit_is_not_one_more_of_the_rest() {
        const all = people([["Ann Reed & Bea Stone", ""], ["Ann Reed", ""], ["Bea Stone", ""], ["Cy Park", ""]])
        all.artist_links[0].joined = true
        line.width = 1000; line.people = all
        compare(line.document.artist_html, all.artist_html, "with room for it the line is the one it was")
        ruler.text = people([["Ann Reed", ""], ["Bea Stone", ""], ["Cy Park", ""]]).artist_html
        line.width = ruler.implicitWidth
        compare(plain(line.text), "Ann Reed, Bea Stone, Cy Park")
        compare(line.hidden, 0)
        line.width = 110
        compare(plain(line.text).replace(/\s+/g, " "), "Ann Reed +2")
        const at = (() => { for (let x = 0; x < line.width; x += 2) if (line.linkAt(x, line.height / 2) === "1") return x + 2; fail("no name") })()
        mouseClick(line, at, line.height / 2)
        compare(Navigation.went, ["artist", "Ann Reed"], "the name keeps its own page")
    }

    // Short names make many runs of text, and each is laid out on its own.
    function test_many_short_names_never_run_past_the_end() {
        const sets = {
            names: Array.from({ length: 40 }, (_, i) => ["Li " + i, ""]),
            roles: Array.from({ length: 40 }, () => ["Al", "Oud"]),
            "right to left": [["דוגמה ראשונה", "Conductor"], ["مثال ثان", "Orchestra"], ["Third", "Choir"], ["עוד שם", ""]],
            mixed: Array.from({ length: 12 }, (_, i) => ["مثال " + i, ""])
        }
        for (const which in sets) for (const various of [false, true]) for (const scale of [1, 1.5]) {
            line.font.pointSize = Type.body * scale
            line.people = people(sets[which], various)
            for (let width = 60; width <= 1100; width += 1) {
                line.width = width
                if (line.contentWidth > width || line.lineCount !== 1) fail([which, various, "x" + scale, "at", width, "is", line.contentWidth].join(" "))
            }
        }
    }

    function test_a_larger_letter_is_measured_again() {
        line.width = 500
        line.people = people(Array.from({ length: 6 }, (_, i) => ["Person " + i, "Soloist"]))
        const before = line.hidden
        line.font.pointSize = Type.body * 1.5
        verify(line.hidden > before)
        verify(line.contentWidth <= line.width)
        line.font.pointSize = Qt.binding(() => Type.body)
        compare(line.hidden, before)
    }

    function test_one_long_name_ends_in_an_ellipsis() {
        line.width = 160
        line.people = people([["Donaudampfschifffahrtsgesellschaftskapellmeister", "Conductor"], ["Other", ""]])
        verify(plain(line.text).includes("…"), line.text)
        compare(line.hidden, 1)
        verify(line.contentWidth <= 160.5)
    }
}
