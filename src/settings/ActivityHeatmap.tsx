import type { ActivityStats } from "../types/ipc.generated";

interface ActivityHeatmapProps {
  stats: ActivityStats;
}

function formatUtcDate(date: Date): string {
  const y = date.getUTCFullYear();
  const m = String(date.getUTCMonth() + 1).padStart(2, "0");
  const d = String(date.getUTCDate()).padStart(2, "0");
  return `${y}-${m}-${d}`;
}

export function ActivityHeatmap({ stats }: ActivityHeatmapProps) {
  const byDate = new Map<string, { keys: number; clicks: number }>();
  let maxDaily = 0;

  for (const pt of stats.daily_heatmap) {
    const total = pt.keys + pt.clicks;
    if (total > maxDaily) {
      maxDaily = total;
    }
    byDate.set(pt.date, { keys: pt.keys, clicks: pt.clicks });
  }

  // Build 365 calendar days ending today (UTC)
  const today = new Date();
  const todayUtc = new Date(
    Date.UTC(today.getUTCFullYear(), today.getUTCMonth(), today.getUTCDate()),
  );
  const cells: {
    date: string;
    keys: number;
    clicks: number;
    level: number;
  }[] = [];

  for (let offset = 364; offset >= 0; offset--) {
    const d = new Date(todayUtc.getTime() - offset * 86_400_000);
    const key = formatUtcDate(d);
    const entry = byDate.get(key) ?? { keys: 0, clicks: 0 };
    const total = entry.keys + entry.clicks;
    let level = 0;
    if (total > 0 && maxDaily > 0) {
      const ratio = total / maxDaily;
      if (ratio >= 0.75) level = 4;
      else if (ratio >= 0.5) level = 3;
      else if (ratio >= 0.25) level = 2;
      else level = 1;
    }
    cells.push({ date: key, keys: entry.keys, clicks: entry.clicks, level });
  }

  const maxHourly = Math.max(
    1,
    ...stats.peak_hours.map((h) => h.keys + h.clicks),
  );

  return (
    <>
      <div className="card">
        <h2>365-Day Activity Heatmap</h2>
        <div className="heatmap-scroll">
          <div className="heatmap-grid" aria-label="365-day contribution heatmap">
            {cells.map((cell) => (
              <div
                key={cell.date}
                className={`heatmap-cell ${cell.level > 0 ? `lvl-${cell.level}` : ""}`}
                title={`${cell.date}: ${cell.keys.toLocaleString()} keys, ${cell.clicks.toLocaleString()} clicks`}
              />
            ))}
          </div>
        </div>
      </div>

      <div className="card">
        <h2>Peak Focus Hours (UTC 00–23)</h2>
        <div className="hours-chart">
          {stats.peak_hours.map((h) => {
            const total = h.keys + h.clicks;
            const heightPct = Math.max(3, Math.round((total / maxHourly) * 100));
            return (
              <div
                key={h.hour}
                className="hour-col"
                title={`${String(h.hour).padStart(2, "0")}:00 — ${h.keys.toLocaleString()} keys, ${h.clicks.toLocaleString()} clicks`}
              >
                <div className="hour-bar" style={{ height: `${heightPct}%` }} />
                <span className="hour-label">
                  {h.hour % 3 === 0 ? String(h.hour).padStart(2, "0") : ""}
                </span>
              </div>
            );
          })}
        </div>
      </div>
    </>
  );
}
