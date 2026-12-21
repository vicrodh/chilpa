import QtQuick
import QtTest
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme/NaturalOrder.js" as NaturalOrder

// The lists QML sorts count up the way the library's do.
TestCase {
    name: "NaturalOrder"

    function sorted(names) { return names.slice().sort(NaturalOrder.compare) }

    function test_b_labels_count_up() {
        compare(sorted(["B10", "B2", "B11", "B1", "B9", "B3", "B4"]), ["B1", "B2", "B3", "B4", "B9", "B10", "B11"])
    }

    function test_numbers_inside_names_compare_by_value() {
        compare(NaturalOrder.compare("Track 2", "Track 10"), -1)
        compare(NaturalOrder.compare("Disc 9", "Disc 10"), -1)
        compare(NaturalOrder.compare("2 Unlimited", "10cc"), -1)
        compare(NaturalOrder.compare("Record 100", "Record 99"), 1)
    }

    function test_leading_zeros_only_break_a_tie() {
        compare(NaturalOrder.compare("Track 07", "Track 8"), -1)
        compare(NaturalOrder.compare("7", "07"), -1)
        compare(NaturalOrder.compare("a01b", "a1c"), -1)
        compare(sorted(["01", "1", "001", "2", "0"]), ["0", "1", "01", "001", "2"])
    }

    function test_case_only_breaks_a_tie_and_long_numbers_do_not_overflow() {
        compare(NaturalOrder.compare("ABC", "abc"), -1)
        compare(NaturalOrder.compare("abd", "ABC"), 1)
        compare(sorted(["cherry", "Banana", "apple"]), ["apple", "Banana", "cherry"])
        compare(NaturalOrder.compare("x" + "1".repeat(40), "x" + "9".repeat(39)), 1)
        compare(NaturalOrder.compare("x" + "1".repeat(39) + "2", "x" + "1".repeat(40)), 1)
    }

    function test_nothing_goes_first() {
        compare(NaturalOrder.compare("", ""), 0)
        compare(NaturalOrder.compare("", "a"), -1)
        compare(NaturalOrder.compare(undefined, "a"), -1)
        compare(NaturalOrder.compare(null, null), 0)
    }

    // The cases of chilpa-collate's own tests, with its answers: a list
    // sorted here and by the library comes in one order.
    function test_the_library_order_case_for_case() {
        compare(NaturalOrder.compare("\u00c9mile", "\u00e9mile"), -1)
        compare(NaturalOrder.compare("\u00d6lander 2", "\u00d6lander 10"), -1)
        compare(sorted(["Zulu", "\u00d1and\u00fa", "Nube", "Oso", "\u00c1ngel", "Azul", "\u00c9chelle", "Ed\u00e9n"]),
                ["\u00c1ngel", "Azul", "\u00c9chelle", "Ed\u00e9n", "\u00d1and\u00fa", "Nube", "Oso", "Zulu"], "an accent files with its letter")
        compare(NaturalOrder.compare("Stra\u00dfe", "Strasse"), 1)
        compare(NaturalOrder.compare("\u00c6r\u00f8sk\u00f8bing", "Aerz"), -1)
        compare(NaturalOrder.compare("\u0141\u00f3d\u017a", "Lodz"), 1)
        compare(NaturalOrder.compare("\u0141\u00f3d\u017a", "Lodzi"), -1)
        compare(NaturalOrder.compare("A\u0301ngel", "Azul"), -1)
        compare(NaturalOrder.compare("\u0130stanbul 3", "istanbul 4"), -1)
        compare(sorted(["\u00e1ngel", "\u00c1ngel", "angel", "Angel"]), ["Angel", "angel", "\u00c1ngel", "\u00e1ngel"])
        compare(NaturalOrder.compare("Track \uff12", "Track \uff11\uff10"), 1, "digits that are not ASCII are text")
        compare(NaturalOrder.compare("\u03a9mega", "Zulu"), 1)
        compare(NaturalOrder.compare("A 2", "A2"), -1)
        compare(NaturalOrder.compare("A-2", "A2"), -1)
        compare(NaturalOrder.compare("A2", "Ab"), -1)
        compare(NaturalOrder.compare("A2", "A_"), -1)
        compare(NaturalOrder.compare("10", "9a"), 1)
        compare(NaturalOrder.compare("0", "00"), -1)
        compare(NaturalOrder.compare("a1b", "a01b"), -1)
        compare(sorted(["Zulu", "\u00d1and\u00fa", "apple", "\u00c9chelle", "B10", "b2"]), ["apple", "b2", "B10", "\u00c9chelle", "\u00d1and\u00fa", "Zulu"])
    }

    function test_an_accent_files_under_its_letter_on_the_bar() {
        compare(NaturalOrder.initial("\u00c1ngel"), "A")
        compare(NaturalOrder.initial("\u00f1u"), "N")
        compare(NaturalOrder.initial("  zebra"), "Z")
        compare(NaturalOrder.initial("2 Unlimited"), "#")
        compare(NaturalOrder.initial(""), "#")
        compare(NaturalOrder.initial("\u4ea4\u97ff\u66f2"), "#")
    }

    function test_an_artist_key_leaves_out_its_article_and_spaces() {
        compare(NaturalOrder.artistKey("The Beatles"), "Beatles")
        compare(NaturalOrder.artistKey("  a Tribe Called Quest "), "Tribe Called Quest")
        compare(NaturalOrder.artistKey("AN  Albatross"), "Albatross")
        compare(NaturalOrder.artistKey("The"), "The", "a name that is only the article keeps it")
        compare(NaturalOrder.artistKey("Theatre of Tragedy"), "Theatre of Tragedy")
        compare(NaturalOrder.artistKey("  Zoé"), "Zoé")
        compare(NaturalOrder.initial(NaturalOrder.artistKey("The Ñu")), "N")
    }
}
