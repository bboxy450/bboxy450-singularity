# bboxy450-singularity · Keep credit attached when reusing this test.
# https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
import unittest
from xml.etree import ElementTree

from chart_export import FONT_DIR, prepare_plot
from voice_visual import SAMPLE, timings


class VoiceVisual(unittest.TestCase):
    def test_follow_up(self):
        first = timings(SAMPLE)
        rows = dict(sorted(SAMPLE.items(), key=lambda row: row[1]))
        second = timings(rows, focus=4, compare=True)
        for plot in first, second:
            selected = [r["run"] for r in plot["data"]["values"] if r["selected"]]
            self.assertEqual(selected, ["Run 4"])
            svg, _, _ = prepare_plot(plot, FONT_DIR)
            labels = " ".join("".join(ElementTree.fromstring(svg).itertext()).split())
            self.assertIn("Run 4 / 176 ms", labels)
            self.assertEqual("+87 ms vs median (89 ms)" in labels, plot is second)
        self.assertEqual(second["layer"][-1]["data"]["values"], [{"median": 89}])
        self.assertEqual(timings(SAMPLE), first)

    def test_correction(self):
        corrected = timings(SAMPLE, focus=2, compare=True)
        self.assertIn("+3 ms", corrected["title"]["text"])
        with self.assertRaises(ValueError):
            timings({1: 80}, focus=4)
        for bad in [{}, {1: float("nan")}, {1: -1}]:
            with self.assertRaises(ValueError):
                timings(bad)


if __name__ == "__main__":
    unittest.main()
