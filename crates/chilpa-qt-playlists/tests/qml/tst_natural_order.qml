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

    function test_case_does_not_order_and_long_numbers_do_not_overflow() {
        compare(NaturalOrder.compare("abc", "ABC"), 0)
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
        compare(NaturalOrder.compare("Émile", "émile"), 0)
        compare(NaturalOrder.compare("Ölander 2", "Ölander 10"), -1)
        compare(NaturalOrder.compare("Ñandú", "Zulu"), 1, "an accented letter after Z, as the library has it")
        compare(NaturalOrder.compare("Échelle", "zebra"), 1)
        compare(NaturalOrder.compare("Track \uff12", "Track \uff11\uff10"), 1, "digits that are not ASCII are text")
        compare(NaturalOrder.compare("\u0130stanbul 3", "i\u0307stanbul 3"), 0)
        compare(NaturalOrder.compare("A 2", "A2"), -1)
        compare(NaturalOrder.compare("A-2", "A2"), -1)
        compare(NaturalOrder.compare("A2", "Ab"), -1)
        compare(NaturalOrder.compare("A2", "A_"), -1)
        compare(NaturalOrder.compare("10", "9a"), 1)
        compare(NaturalOrder.compare("0", "00"), -1)
        compare(NaturalOrder.compare("a1b", "a01b"), -1)
        compare(sorted(["Zulu", "Ñandú", "apple", "Échelle", "B10", "b2"]), ["apple", "b2", "B10", "Zulu", "Échelle", "Ñandú"])
    }
}
