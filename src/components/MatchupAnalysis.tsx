import { CLASS_META, type MatchupBreakdown } from "../types/tracker";

function rate(wins: number, games: number) {
  return games ? `${((wins / games) * 100).toFixed(1)}%` : "—";
}

function classNameOf(id: string) {
  return id === "UNKNOWN" ? "未知职业" : CLASS_META[id]?.zh || id;
}

export function MatchupAnalysis({ rows, opponent, onChoose }: {
  rows: MatchupBreakdown[];
  opponent: string;
  onChoose: (id: string) => void;
}) {
  const total = rows.reduce((acc, row) => {
    if (opponent !== "ALL" && opponent !== row.opponentClass) return acc;
    acc.games += row.games;
    acc.wins += row.wins;
    acc.losses += row.losses;
    acc.firstGames += row.firstGames;
    acc.firstWins += row.firstWins;
    acc.duration += row.durationSec;
    return acc;
  }, { games: 0, wins: 0, losses: 0, firstGames: 0, firstWins: 0, duration: 0 });
  const { games, wins, losses, firstGames, firstWins, duration } = total;
  const seconds = games ? Math.round(duration / games) : 0;
  const metrics = [
    ["胜率", rate(wins, games), `${wins} 胜 · ${losses} 负 · ${games - wins - losses} 平`],
    ["先手胜率", rate(firstWins, firstGames), `${firstGames} 局`],
    ["后手胜率", rate(wins - firstWins, games - firstGames), `${games - firstGames} 局`],
    ["场均耗时", seconds ? `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}` : "—", "分钟与秒"],
  ];

  return (
    <section aria-label="对阵分析" className="space-y-3 rounded-xl border border-[var(--border)] p-3">
      <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
        <h3 className="font-semibold text-[var(--text-primary)]">
          {opponent === "ALL" ? "全部对手" : `对阵${classNameOf(opponent)}`} · {games} 局
        </h3>
        <span className="text-[11px] text-[var(--text-secondary)]">按筛选后的全部页统计，平局计入总局数</span>
      </div>
      <div className="grid grid-cols-2 gap-2 sm:grid-cols-4">
        {metrics.map(([label, value, detail]) => (
          <div key={label} className="apple-subtle rounded-lg px-3 py-2 text-[11px] text-[var(--text-secondary)]">
            {label}
            <div className="my-0.5 text-lg font-semibold tabular-nums text-[var(--text-primary)]">{value}</div>
            {detail}
          </div>
        ))}
      </div>
      <div className="flex flex-wrap items-center gap-1.5" aria-label="按对手职业筛选">
        <button type="button" aria-pressed={opponent === "ALL"} onClick={() => onChoose("ALL")}
          className={`rounded-lg px-2.5 py-1.5 text-[11px] ${opponent === "ALL" ? "apple-btn-primary" : "apple-btn-secondary"}`}>
          全部职业
        </button>
        {rows.map(({ opponentClass, games, wins }) => (
          <button type="button" key={opponentClass} aria-pressed={opponent === opponentClass}
            onClick={() => onChoose(opponentClass === opponent ? "ALL" : opponentClass)}
            className={`inline-flex items-center gap-1.5 rounded-lg border px-2.5 py-1.5 text-[11px] transition ${opponent === opponentClass
              ? "border-[var(--accent)] bg-[var(--accent-soft)] text-[var(--accent-text)]"
              : "border-[var(--border)] text-[var(--text-secondary)] hover:bg-[var(--bg-hover)]"}`}>
            <span className="h-2 w-2 rounded-full" style={{ backgroundColor: CLASS_META[opponentClass]?.color ?? "currentColor" }} />
            {classNameOf(opponentClass)} · {games} 局
            <strong className="tabular-nums">{rate(wins, games)}</strong>
          </button>
        ))}
      </div>
    </section>
  );
}
