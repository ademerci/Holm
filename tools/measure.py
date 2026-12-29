"""Measures what a Holm build costs: file size, start time, memory, idle CPU, threads.

The same script measures the old .NET Holm (baseline) and the Rust Holm, on Windows and on
Linux (under Xvfb), so the numbers can be compared. Needs psutil; on Linux also xdotool.

  python tools/measure.py <path to Holm executable> --label old-2.10.1 --out result.json

Method (docs/baseline.md): one uncounted start (fills the disk cache, creates the data folder),
then RUNS starts timed from process creation to the first visible window, then one run that sits
idle for WARMUP seconds before memory and threads are read and CPU time is sampled for SAMPLE
seconds. Only the process tree started here is read and ended.
"""
import argparse, json, os, platform, statistics, subprocess, sys, time

import psutil

WINDOWS = platform.system() == "Windows"


def tree(proc):
    try:
        return [proc] + proc.children(recursive=True)
    except psutil.NoSuchProcess:
        return []


def stop(proc):
    procs = tree(proc)
    for p in procs:
        try:
            p.kill()
        except psutil.NoSuchProcess:
            pass
    psutil.wait_procs(procs, timeout=10)
    time.sleep(1)  # the single-instance lock is released when the process is gone


if WINDOWS:
    import ctypes
    from ctypes import wintypes

    user32 = ctypes.windll.user32
    ENUM = ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)

    def visible_windows(pids=None):
        found = set()

        def each(hwnd, _):
            pid = wintypes.DWORD()
            user32.GetWindowThreadProcessId(hwnd, ctypes.byref(pid))
            if user32.IsWindowVisible(hwnd) and (pids is None or pid.value in pids):
                found.add(hwnd)
            return True

        user32.EnumWindows(ENUM(each), 0)
        return found
else:
    def visible_windows(pids=None):
        # Under Xvfb nothing else opens windows, so every new visible window is Holm's.
        out = subprocess.run(["xdotool", "search", "--onlyvisible", "--name", ""],
                             capture_output=True, text=True).stdout
        return set(out.split())


EXTRA_ARGS = []  # --args: passed to every start (prototype.md: --piece, --pose)


def start(exe):
    before = visible_windows() if not WINDOWS else set()
    t0 = time.perf_counter()
    proc = psutil.Popen([exe] + EXTRA_ARGS, cwd=os.path.dirname(exe))
    return proc, t0, before


def time_to_window(exe, limit=60.0):
    proc, t0, before = start(exe)
    try:
        while time.perf_counter() - t0 < limit:
            if not proc.is_running() or proc.status() == psutil.STATUS_ZOMBIE:
                raise RuntimeError("Holm exited during start-up")
            pids = {p.pid for p in tree(proc)} if WINDOWS else None
            if visible_windows(pids) - before:
                return time.perf_counter() - t0
            time.sleep(0.01)  # shortcut: polling bounds the precision (window_poll_ms in the result)
        raise RuntimeError("no visible window within %d s" % limit)
    finally:
        stop(proc)


def thread_cpu(procs):
    """CPU seconds per thread, keyed by (pid, thread id, name). Names only on Linux."""
    out = {}
    for p in procs:
        try:
            for t in p.threads():
                name = ""
                if not WINDOWS:
                    try:
                        with open("/proc/%d/task/%d/comm" % (p.pid, t.id)) as f:
                            name = f.read().strip()
                    except OSError:
                        pass
                out[(p.pid, t.id, name)] = t.user_time + t.system_time
        except psutil.Error:
            pass
    return out


def shot(path):
    if path and not WINDOWS:  # says whether something is on screen or moving while "idle"
        subprocess.run(["scrot", "-o", path], capture_output=True)


def idle(exe, warmup, sample, shots=None):
    proc, _, _ = start(exe)
    try:
        time.sleep(warmup)
        procs = tree(proc)
        if not procs or not proc.is_running():
            raise RuntimeError("Holm exited while idle")

        def cpu():
            return sum(sum(p.cpu_times()[:2]) for p in procs if p.is_running())

        mem = [p.memory_full_info() for p in procs]
        result = {
            "processes": len(procs),
            "threads": sum(p.num_threads() for p in procs),
            "rss_mb": sum(m.rss for m in mem) / 2**20,       # Windows: working set
            "uss_mb": sum(m.uss for m in mem) / 2**20,       # memory only this process holds
        }
        if WINDOWS:
            result["private_mb"] = sum(m.private for m in mem) / 2**20
            result["peak_wset_mb"] = sum(m.peak_wset for m in mem) / 2**20
        shot(shots and shots + "-1.png")
        th0, c0, t0 = thread_cpu(procs), cpu(), time.perf_counter()
        time.sleep(sample)
        per_min = 1000 * 60 / (time.perf_counter() - t0)
        result["idle_cpu_ms_per_min"] = (cpu() - c0) * per_min
        th1 = thread_cpu(procs)
        busy = sorted(((th1[k] - th0.get(k, 0)) * per_min, k[2] or str(k[1])) for k in th1)
        result["busiest_threads_ms_per_min"] = [[n, round(ms)] for ms, n in busy[-6:][::-1] if ms >= 1]
        shot(shots and shots + "-2.png")
        return result
    finally:
        stop(proc)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("exe")
    ap.add_argument("--label", default="holm")
    ap.add_argument("--runs", type=int, default=10)
    ap.add_argument("--warmup", type=int, default=25)
    ap.add_argument("--sample", type=int, default=60)
    ap.add_argument("--out", default="measure.json")
    ap.add_argument("--shots", help="Linux: file prefix for two screenshots of the idle screen")
    ap.add_argument("--args", default="", help="arguments for the program, split at blanks")
    a = ap.parse_args()
    EXTRA_ARGS[:] = a.args.split()
    exe = os.path.abspath(a.exe)

    result = {"label": a.label, "system": platform.platform(), "cpus": psutil.cpu_count(),
              "file_mb": os.path.getsize(exe) / 2**20}
    t = time.perf_counter()
    visible_windows(set())
    result["window_poll_ms"] = round((time.perf_counter() - t) * 1000 + 10, 1)  # precision of start_s
    time_to_window(exe)  # uncounted
    starts, failures = [], []
    for _ in range(a.runs):
        try:
            starts.append(time_to_window(exe))
        except RuntimeError as e:
            failures.append(str(e))
    result["start_s"] = sorted(round(s, 3) for s in starts)
    result["start_failures"] = failures
    if starts:
        result["start_median_s"] = statistics.median(starts)
    result.update(idle(exe, a.warmup, a.sample, a.shots))

    with open(a.out, "w", encoding="utf-8") as f:
        json.dump(result, f, indent=2)
    print(json.dumps(result, indent=2))
    summary = os.environ.get("GITHUB_STEP_SUMMARY")
    if summary:
        with open(summary, "a", encoding="utf-8") as f:
            f.write("### %s on %s\n\n| Measure | Value |\n| --- | --- |\n" % (a.label, result["system"]))
            for k, v in result.items():
                if k not in ("label", "system"):
                    f.write("| %s | %s |\n" % (k, round(v, 2) if isinstance(v, float) else v))
    # A measurement with most starts failed is not a measurement.
    assert len(starts) >= a.runs * 0.8, "too many failed starts: %s" % failures
    assert result["rss_mb"] > 1 and result["threads"] >= 1, "implausible reading"


if __name__ == "__main__":
    sys.exit(main())
