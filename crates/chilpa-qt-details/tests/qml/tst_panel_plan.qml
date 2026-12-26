import QtQuick
import QtTest
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "../../qml/Components"

// The queue, the lyrics and the details in one height: what each one gets,
// and which one folds to its title when they do not fit.
TestCase {
    name: "PanelPlan"

    PanelPlan { id: plan; onShared: (name, value) => saved.push([name, value]) }
    property var saved: []

    readonly property var names: ["queue", "lyrics", "details"]
    readonly property var least: ({ queue: Metrics.queueMin, lyrics: Metrics.lyricsMin, details: Metrics.detailsMin })

    function init() {
        saved = []
        plan.height = 1000; plan.front = ""
        plan.pair = 0; plan.beside = 0; plan.first = 0; plan.second = 0
        opened("")
    }
    function opened(which) { for (const name of names) plan[name] = which.split(" ").includes(name) }
    function heights() { return names.map(name => plan.at[name].height) }
    function folded() { return names.filter(name => plan.at[name].folded).join(" ") }

    // What holds at any height: the panels follow each other from the top to
    // the very end, a folded one is its title and an open one has its minimum,
    // which only the lyrics lose, beside the queue alone.
    function whole(said) {
        let y = 0
        const open = names.filter(name => plan[name])
        const kept = open.filter(name => !plan.at[name].folded)
        verify(open.length === 0 || kept.length > 0, said + ": one is always whole")
        for (const name of names) {
            const at = plan.at[name]
            if (!plan[name]) { compare(at.height, 0, said + ": " + name + " is closed"); continue }
            compare(at.y, y, said + ": " + name + " starts where the one above ends")
            if (at.folded) compare(at.height, Metrics.panelHeader, said + ": " + name + " is its title")
            else if (kept.length > 1 && (plan.details || name === "queue")) verify(at.height >= least[name], said + ": " + name + " has " + at.height)
            y += at.height
        }
        if (open.length) compare(y, plan.height, said + ": they fill the card")
        compare(names.filter(name => plan.at[name].seam).length, Math.max(0, kept.length - 1), said + ": a divider between each two that are whole")
    }

    function test_every_height_is_filled_and_nothing_is_cut() {
        for (const which of ["queue", "lyrics", "details", "queue lyrics", "queue details", "lyrics details", "queue lyrics details"])
            for (const front of ["", "queue", "lyrics", "details"])
                for (const shares of [[0, 0, 0, 0], [1, 1, 1, 1], [999, 999, 999, 999], [700, 300, 500, 450]]) {
                    opened(which); plan.front = front;
                    [plan.pair, plan.beside, plan.first, plan.second] = shares
                    for (let height = 200; height <= 1500; height += 7) {
                        plan.height = height
                        whole(which + " / " + front + " / " + shares + " / " + height)
                    }
                }
    }

    function test_one_has_it_all_two_a_half_and_three_a_third() {
        plan.height = 900
        opened("details"); compare(heights(), [0, 0, 900])
        opened("queue details"); compare(heights(), [450, 0, 450])
        opened("lyrics details"); compare(heights(), [0, 450, 450])
        opened("queue lyrics details"); compare(heights(), [300, 300, 300])
        compare(folded(), "")
    }

    // 768 px of window leave the card 720 under a floating player and 644
    // over a docked one; 800 leave 752.
    function test_a_low_window_folds_the_third() {
        opened("queue lyrics details")
        for (const height of [644, 720, 749]) {
            plan.height = height
            compare(folded(), "details")
            compare(heights()[0] + heights()[1], height - Metrics.panelHeader, "the other two share what is left")
        }
        for (const height of [750, 752, 1000]) {
            plan.height = height
            compare(folded(), "")
        }
    }

    function test_its_title_brings_it_back_and_folds_another() {
        opened("queue lyrics details"); plan.height = 720
        plan.front = "details"
        compare(folded(), "lyrics")
        compare(heights(), [340, 40, 340])
        plan.front = "lyrics"
        compare(folded(), "details", "the details fold first again")
        plan.front = "details"; plan.height = 420
        compare(folded(), "queue lyrics", "and where only one fits, it is the one asked for")
        compare(plan.at.details.height, 420 - 2 * Metrics.panelHeader)
    }

    function test_two_fold_only_when_their_minimums_do_not_fit() {
        for (const [which, room] of [["queue details", 450], ["lyrics details", 310]]) {
            opened(which)
            plan.height = room; compare(folded(), "", which)
            plan.height = room - 1; compare(folded(), which.split(" ")[1], which)
        }
    }

    // Without the details nothing folds, in a small card either: the queue
    // keeps its minimum and the lyrics take what is left.
    function test_the_pair_alone_never_folds() {
        opened("queue lyrics")
        for (const front of ["", "queue", "lyrics", "details"]) for (const share of [0, 1, 600, 999])
            for (let height = 200; height <= 1000; height += 3) {
                plan.front = front; plan.pair = share; plan.height = height
                const queue = Math.max(Metrics.queueMin, Math.min(height * (share > 0 ? share / 1000 : 0.5), height - Metrics.lyricsMin))
                compare(folded(), "", "at " + height)
                verify(Math.abs(plan.at.queue.height - queue) <= 0.5 && plan.at.lyrics.y === plan.at.queue.height && plan.at.lyrics.height === height - plan.at.queue.height, "at " + height + " / " + share + ": " + heights())
            }
    }

    // Who never opens the details keeps the split they had.
    function test_the_share_of_the_pair_is_the_one_it_was() {
        opened("queue lyrics"); plan.pair = 600
        compare(heights(), [600, 400, 0])
        plan.beside = 300; plan.first = 200; plan.second = 200
        compare(heights(), [600, 400, 0], "no other share moves it")
        plan.height = 500
        compare(heights(), [300, 200, 0], "a share and not a height")
        opened("queue lyrics details"); plan.height = 700; plan.first = 0; plan.second = 0
        compare(heights(), [396, 264, 40], "beside a folded title they split the rest by the same share")
        opened("queue details"); plan.height = 1000
        compare(heights(), [300, 0, 700])
    }

    function test_a_divider_moves_two_panels_and_keeps_shares() {
        opened("queue lyrics details"); plan.height = 1000; plan.first = 400; plan.second = 300
        compare(heights(), [400, 300, 300])
        plan.grab("queue"); plan.drag(50)
        compare(heights(), [450, 250, 300], "the third stays")
        plan.drag(900)
        compare(heights(), [590, 110, 300], "up to the other's minimum")
        plan.drag(-900)
        compare(heights(), [250, 450, 300])
        plan.drag(20); compare(saved, [], "nothing is kept before it is let go")
        plan.drop()
        compare(saved, [["first", 420], ["second", 280]])
        plan.grab("lyrics"); plan.drag(60)
        compare(heights(), [400, 360, 240], "the first stays")
        plan.drag(900); compare(heights(), [400, 400, 200])
        plan.cancel(); compare(heights(), [400, 300, 300], "a drag that was taken away leaves nothing")
    }

    function test_two_keep_a_share_of_their_own() {
        opened("queue lyrics"); plan.grab("queue"); plan.drag(100); plan.drop()
        compare(saved, [["pair", 600]])
        saved = []
        opened("lyrics details"); plan.grab("lyrics"); plan.drag(-100); plan.drop()
        compare(saved, [["beside", 400]])
        saved = []
        plan.height = 720; opened("queue lyrics details"); plan.front = "details"
        plan.grab("queue"); plan.drag(34); plan.drop()
        compare(saved, [["beside", 550]], "the share of the two that are whole, of the room they have")
        plan.grab("queue"); plan.drop()
        compare(saved.length, 1, "a press that moved nothing keeps nothing")
    }
}
