from textwrap import fill

import matplotlib.pyplot as plt
import pandas as pd


def create_grouped_bar_charts(csv_filepath):
    try:
        df = pd.read_csv(csv_filepath)
    except FileNotFoundError:
        print(f"Error: file {csv_filepath} not found.")
        return

    metrics = df.loc[:, 'dedup_ratio':].drop(columns='path', errors='ignore')
    metrics = metrics.select_dtypes(include='number')

    for metric in metrics:
        metric_file = metric
        pivot_df = df.pivot_table(index='name', columns='chunker', values=metric)

        metric = metric.replace("_", " ").title()
        if "Throughput" in metric:
            metric += " (MB/s)"
        elif "Time" in metric:
            metric += " (s)"

        count = len(pivot_df.columns)
        palette = None
        if count > 20:
            palette = plt.get_cmap('gist_rainbow', count)
        elif count > 10:
            palette = 'tab20'

        ax = pivot_df.plot(kind='bar', figsize=(12, 6), width=0.8, colormap=palette)
        # plt.title(f'{metric}')
        plt.xlabel('Dataset', fontsize=15)
        plt.ylabel(metric, fontsize=15)
        plt.xticks(rotation=0)
        handles, labels = ax.get_legend_handles_labels()
        ax.legend(handles, [fill(label, 52) for label in labels],
                  loc='center left', bbox_to_anchor=(1, 0.5))
        plt.tight_layout()
        # plt.grid(True)

        ax.tick_params(axis='y', which='major', labelsize=14)
        ax.tick_params(axis='x', which='major', labelsize=14)

        plt.savefig(f'graph_{metric_file}.png', bbox_inches='tight')
        plt.close()

    print("Диаграммы успешно созданы.")


if __name__ == "__main__":
    create_grouped_bar_charts("../measurements.csv")
