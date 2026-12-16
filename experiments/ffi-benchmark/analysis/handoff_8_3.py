"""Analysis for Task 8.3 (tap from Dispatchers.Main).

  uv run --with perfetto --with pandas python -I experiments/ffi-benchmark/analysis/handoff_8_3.py samples RUN_DIR...
  uv run --with perfetto --with pandas python -I experiments/ffi-benchmark/analysis/handoff_8_3.py trace TRACE_DIR

samples: reads RUN_DIR/taps-main.json, writes RUN_DIR/summary.json and prints a table.
trace:   reads TRACE_DIR/trace.pftrace (tapA async slices, workerDone/mainResume markers written by TapOnMainTest),
         writes TRACE_DIR/analysis.json and TRACE_DIR/per-tap.csv.
"""

import json
import re
import sys
from pathlib import Path

# Tensor G4 (Pixel 9): cpu0-3 little (A520), cpu4-6 mid (A720), cpu7 big (X4).
CLUSTER = {**{c: "little" for c in range(4)}, **{c: "mid" for c in range(4, 7)}, 7: "big"}


def pct(values, p):
    """Nearest-rank percentile, so every reported value is an observed sample."""
    s = sorted(values)
    return s[max(0, min(len(s) - 1, -(-len(s) * p // 100) - 1))]


def stats(values_ns):
    us = [v / 1000 for v in values_ns]
    return {"n": len(us), "p50": pct(us, 50), "p95": pct(us, 95), "p99": pct(us, 99), "min": min(us), "max": max(us)}


def samples(run_dirs):
    for d in map(Path, run_dirs):
        raw = json.loads((d / "taps-main.json").read_text())
        summary = {"source": str(d / "taps-main.json"), "seed": raw["seed"], "debuggable": raw["debuggable"],
                   "fingerprint": raw["fingerprint"], "groups": {}}
        print(f"\n{d.name}  debuggable={raw['debuggable']}")
        print(f"{'phase':10} {'var':3} {'n':>4} {'p50':>9} {'p95':>9} {'p99':>9} {'q50':>8} {'q95':>8} {'q-first50':>10}")
        for phase in ("rendering", "idle"):
            for variant in ("A", "B"):
                rows = [s for s in raw["samples"] if s["phase"] == phase and s["variant"] == variant]
                tap = stats([r["tap_to_result_ns"] for r in rows])
                last = stats([r["queue_delays_ns"][-1] for r in rows])
                first = stats([r["queue_delays_ns"][0] for r in rows])
                summary["groups"][f"{phase}/{variant}"] = {"tap_to_result_us": tap, "queue_delay_last_us": last,
                                                           "queue_delay_first_us": first}
                print(f"{phase:10} {variant:3} {tap['n']:>4} {tap['p50']:9.0f} {tap['p95']:9.0f} {tap['p99']:9.0f} "
                      f"{last['p50']:8.0f} {last['p95']:8.0f} {first['p50']:10.0f}")
        # Paired comparison: same round, same phase.
        for phase in ("rendering", "idle"):
            by = {}
            for s in raw["samples"]:
                if s["phase"] == phase:
                    by.setdefault(s["round"], {})[s["variant"]] = s["tap_to_result_ns"]
            diffs = [v["A"] - v["B"] for v in by.values()]
            summary["groups"][f"{phase}/A-B paired"] = stats(diffs)
            summary["groups"][f"{phase}/A-B paired"]["a_slower_share"] = sum(x > 0 for x in diffs) / len(diffs)
            print(f"{phase:10} A-B paired per round (us): p50={pct([x / 1000 for x in diffs], 50):.0f} "
                  f"A slower in {sum(x > 0 for x in diffs)}/{len(diffs)} rounds")
        (d / "summary.json").write_text(json.dumps(summary, indent=2))


def trace(trace_dir):
    import pandas as pd
    from perfetto.trace_processor import TraceProcessor

    d = Path(trace_dir)
    tp = TraceProcessor(trace=str(d / "trace.pftrace"))

    def q(sql):
        return tp.query(sql).as_pandas_dataframe()

    taps = q("select id, ts, dur from slice where name = 'tapA' and dur > 0 order by ts")
    marks = q("""select s.ts, s.dur, s.name, t.utid, t.tid, t.name tname from slice s
                 join thread_track tt on s.track_id = tt.id join thread t using (utid)
                 where s.name in ('workerDone', 'mainResume') order by s.ts""")
    main_utid = int(marks[marks.name == "mainResume"].utid.iloc[0])
    worker_utid = int(marks[marks.name == "workerDone"].utid.iloc[0])
    main_slices = q(f"""select s.ts, s.dur, s.name from slice s join thread_track tt on s.track_id = tt.id
                        where tt.utid = {main_utid} and s.depth = 0 order by s.ts""")
    main_slices = main_slices[~main_slices.name.isin(["workerDone", "mainResume"])]
    states = q(f"select ts, dur, state, cpu from thread_state where utid = {main_utid} order by ts")
    worker_sched = q(f"select ts, dur, cpu from sched where utid = {worker_utid} and dur > 0 order by ts")
    freq = q("""select c.ts, t.cpu, c.value from counter c join cpu_counter_track t on c.track_id = t.id
                where t.name = 'cpufreq' order by c.ts""")

    def freq_at(cpu, ts):
        f = freq[(freq.cpu == cpu) & (freq.ts <= ts)]
        return float(f.value.iloc[-1]) if len(f) else None

    rows = []
    for tap in taps.itertuples():
        lo, hi = tap.ts, tap.ts + tap.dur
        wd = marks[(marks.name == "workerDone") & (marks.ts >= lo) & (marks.ts <= hi)].reset_index(drop=True)
        mr = marks[(marks.name == "mainResume") & (marks.ts >= lo) & (marks.ts <= hi)].reset_index(drop=True)
        if len(wd) != 2 or len(mr) != 2:
            continue  # tap cut by the end of the trace buffer
        ws = worker_sched[(worker_sched.ts >= lo) & (worker_sched.ts <= hi)]
        row = {"tap_us": tap.dur / 1000,
               "worker_cpus": ",".join(str(int(c)) for c in ws.cpu),
               "worker_run_us": ws.dur.sum() / 1000}
        if len(ws):
            first = ws.iloc[0]
            row["worker_first_cpu"] = int(first.cpu)
            row["worker_first_cluster"] = CLUSTER[int(first.cpu)]
            row["worker_first_khz"] = freq_at(int(first.cpu), first.ts)
        for i in (0, 1):
            t = int(wd.ts[i])
            row[f"queue{i}_us"] = (int(mr.ts[i]) - t) / 1000
            busy = main_slices[(main_slices.ts <= t) & (main_slices.ts + main_slices.dur > t)]
            row[f"main_busy{i}"] = bool(len(busy))
            row[f"main_busy{i}_name"] = re.sub(r"\d+", "N", busy.name.iloc[0]) if len(busy) else ""
            st = states[(states.ts <= t) & (states.ts + states.dur > t)]
            row[f"main_state{i}"] = st.state.iloc[0] if len(st) else ""
            if len(busy):
                row[f"main_busy{i}_remaining_us"] = (int(busy.ts.iloc[0] + busy.dur.iloc[0]) - t) / 1000
        rows.append(row)
    df = pd.DataFrame(rows)
    df.to_csv(d / "per-tap.csv", index=False)

    out = {"taps_in_trace": len(taps), "taps_analysed": len(df)}
    for i in (0, 1):
        col = df[f"queue{i}_us"].tolist()
        out[f"queue{i}_us"] = {"p50": pct(col, 50), "p95": pct(col, 95), "max": max(col), "n": len(col)}
        out[f"main_busy{i}_count"] = int(df[f"main_busy{i}"].sum())
        out[f"main_busy{i}_names"] = df[f"main_busy{i}_name"].value_counts().to_dict()
        out[f"main_state{i}"] = df[f"main_state{i}"].value_counts().to_dict()
        busy_q = df[df[f"main_busy{i}"]][f"queue{i}_us"].tolist()
        idle_q = df[~df[f"main_busy{i}"]][f"queue{i}_us"].tolist()
        out[f"queue{i}_us_when_main_busy"] = {"n": len(busy_q), "p50": pct(busy_q, 50) if busy_q else None,
                                              "max": max(busy_q) if busy_q else None}
        out[f"queue{i}_us_when_main_idle"] = {"n": len(idle_q), "p50": pct(idle_q, 50) if idle_q else None,
                                              "max": max(idle_q) if idle_q else None}
    out["tap_us"] = {"p50": pct(df.tap_us.tolist(), 50), "p95": pct(df.tap_us.tolist(), 95)}
    out["worker_run_us_per_tap"] = {"p50": pct(df.worker_run_us.tolist(), 50), "p95": pct(df.worker_run_us.tolist(), 95)}
    out["worker_first_cpu"] = df.worker_first_cpu.value_counts().to_dict()
    out["worker_first_cluster"] = df.worker_first_cluster.value_counts().to_dict()
    out["worker_first_khz"] = {"p50": pct(df.worker_first_khz.dropna().tolist(), 50),
                               "min": float(df.worker_first_khz.min()), "max": float(df.worker_first_khz.max())}
    out["worker_first_khz_by_cluster"] = {k: sorted(set(v.dropna().astype(int))) for k, v in
                                          df.groupby("worker_first_cluster").worker_first_khz}
    # Main-thread frame cadence while the taps ran.
    frames = main_slices[main_slices.name.str.startswith("Choreographer#doFrame")]
    window = frames[(frames.ts >= taps.ts.min()) & (frames.ts <= taps.ts.max())]
    out["doFrame_in_tap_window"] = {"n": len(window), "dur_us_p50": pct((window.dur / 1000).tolist(), 50),
                                    "dur_us_p95": pct((window.dur / 1000).tolist(), 95),
                                    "dur_us_max": float(window.dur.max() / 1000)}
    (d / "analysis.json").write_text(json.dumps(out, indent=2, default=str))
    print(json.dumps(out, indent=2, default=str))


if __name__ == "__main__":
    if sys.argv[1] == "samples":
        samples(sys.argv[2:])
    else:
        trace(sys.argv[2])
