from io import StringIO
from unittest import TestCase
from unittest.mock import patch

import matplotlib.pyplot as plt
from matplotlib.colors import to_rgba

from measurements import create_grouped_bar_charts


class MeasurementChartsTest(TestCase):
    def test_fixed_sizes_have_separate_bars(self):
        long_label = 'QuickCDC ' + 'size, ' * 35 + 'normalization_bits: 1'
        csv = StringIO(
            'name,chunker,dedup_ratio,path\n'
            'demo,"Fixed size chunking, chunk size: 1024",2,/demo\n'
            'demo,"Fixed size chunking, chunk size: 2048",3,/demo\n'
            'demo,"Fixed size chunking, chunk size: 4096",5,/demo\n'
            f'demo,"{long_label}",7,/demo\n'
        )
        bars = {}

        def capture_chart(_, **kwargs):
            ax = plt.gca()
            ax.figure.canvas.draw()
            legend = ax.get_legend()
            bounds = legend.get_window_extent()
            self.assertFalse(ax.bbox.overlaps(bounds))
            self.assertTrue(ax.figure.bbox.contains(bounds.x0, bounds.y0))
            self.assertTrue(ax.figure.bbox.contains(bounds.x1, bounds.y1))
            self.assertIn(long_label, [text.get_text().replace('\n', ' ')
                                       for text in legend.get_texts()])
            for series in ax.containers:
                bars[series.get_label()] = series.patches[0].get_height()

        with patch.object(plt, 'savefig', side_effect=capture_chart) as save:
            create_grouped_bar_charts(csv)
            save.assert_called_once_with('graph_dedup_ratio.png', bbox_inches='tight')
        self.assertEqual(bars, {
            'Fixed size chunking, chunk size: 1024': 2,
            'Fixed size chunking, chunk size: 2048': 3,
            'Fixed size chunking, chunk size: 4096': 5,
            long_label: 7,
        })

    def test_series_colors_match_legend(self):
        for count in (3, 10, 11, 16, 20, 21, 24):
            with self.subTest(count=count):
                csv = StringIO('name,chunker,dedup_ratio\n' + ''.join(
                    f'demo,config-{i:02},1\n' for i in range(count)
                ))
                charts = []

                def capture_chart(*args, **kwargs):
                    charts.append(plt.gca())

                with patch.object(plt, 'savefig', side_effect=capture_chart):
                    create_grouped_bar_charts(csv)

                ax, = charts
                bars = {c.get_label(): c.patches[0].get_facecolor() for c in ax.containers}
                legend = ax.get_legend()
                colors = {
                    text.get_text(): swatch.get_facecolor()
                    for text, swatch in zip(legend.get_texts(), legend.get_patches())
                }
                self.assertEqual(colors, bars)
                self.assertEqual(len(set(bars.values())), count)
                if count <= 10:
                    expected = [to_rgba(f'C{i}') for i in range(count)]
                    self.assertEqual(list(bars.values()), expected)
