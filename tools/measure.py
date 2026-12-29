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


if WINDOWS:
    kernel32 = ctypes.windll.kernel32

    def efficiency_on(pid):
        """M7 (UPD-041, WIN-054): execution-speed throttling plus idle priority class."""
        # shortcut: set from outside on the started process, not by the app itself; same process state, move into the app when chosen
        h = kernel32.OpenProcess(0x0200 | 0x1000, False, pid)  # SET_INFORMATION | QUERY_LIMITED
        state = (ctypes.c_ulong * 3)(1, 1, 1)  # Version 1, ControlMask = StateMask = EXECUTION_SPEED
        ok = kernel32.SetProcessInformation(h, 4, state, ctypes.sizeof(state))  # ProcessPowerThrottling
        kernel32.CloseHandle(h)
        psutil.Process(pid).nice(psutil.IDLE_PRIORITY_CLASS)
        assert ok, "SetProcessInformation failed"

    def give_back(pid):
        """M7 (UPD-015, WIN-008): SetProcessWorkingSetSize(-1, -1)."""
        # shortcut: called from outside, at rest only (no notch or GIF window to open yet); the full M7 sequence needs the pieces
        h = kernel32.OpenProcess(0x0100 | 0x1000, False, pid)  # SET_QUOTA | QUERY_LIMITED
        ok = kernel32.SetProcessWorkingSetSize(h, ctypes.c_size_t(-1), ctypes.c_size_t(-1))
        kernel32.CloseHandle(h)
        assert ok, "SetProcessWorkingSetSize failed"


def idle(exe, warmup, sample, shots=None, efficiency=False, giveback=False):
    proc, _, _ = start(exe)
    try:
        if efficiency:
            time.sleep(0.5)
            efficiency_on(proc.pid)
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
        def switches():  # M6 from outside: voluntary context switches are the wake-ups
            return sum(p.num_ctx_switches().voluntary for p in procs if p.is_running())

        th0, c0, w, wakes, t0 = thread_cpu(procs), cpu(), switches(), 0, time.perf_counter()
        while time.perf_counter() - t0 < sample:
            time.sleep(1)
            # shortcut: the sum drops when a thread ends (Windows), so only rises count: a lower bound; ETW if it matters
            n = switches()
            wakes, w = wakes + max(0, n - w), n
        per_min = 1000 * 60 / (time.perf_counter() - t0)
        result["idle_cpu_ms_per_min"] = (cpu() - c0) * per_min
        result["wakeups_per_min"] = wakes * per_min / 1000
        th1 = thread_cpu(procs)
        busy = sorted(((th1[k] - th0.get(k, 0)) * per_min, k[2] or str(k[1])) for k in th1)
        result["busiest_threads_ms_per_min"] = [[n, round(ms)] for ms, n in busy[-6:][::-1] if ms >= 1]
        shot(shots and shots + "-2.png")
        if giveback:
            mb = lambda: proc.memory_info().rss / 2**20  # noqa: E731, working set on Windows
            result["giveback_before_mb"] = mb()
            give_back(proc.pid)
            for wait, key in ((10, "giveback_10s_mb"), (50, "giveback_60s_mb")):
                time.sleep(wait)
                result[key] = mb()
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
    ap.add_argument("--repeat", type=int, default=1, help="idle runs; the idle CPU of the result is their median")
    ap.add_argument("--efficiency", action="store_true", help="Windows, M7: efficiency mode on")
    ap.add_argument("--giveback", action="store_true", help="Windows, M7: give working set back at rest")
    ap.add_argument("--table", help="also append the result as a Markdown table to this file")
    a = ap.parse_args()
    EXTRA_ARGS[:] = a.args.split()
    exe = os.path.abspath(a.exe)

    result = {"label": a.label, "system": platform.platform(), "cpus": psutil.cpu_count(),
              "file_mb": os.path.getsize(exe) / 2**20}
    t = time.perf_counter()
    visible_windows(set())
    result["window_poll_ms"] = round((time.perf_counter() - t) * 1000 + 10, 1)  # precision of start_s
    if a.runs:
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
    runs = [idle(exe, a.warmup, a.sample, a.shots, a.efficiency, a.giveback) for _ in range(a.repeat)]
    result.update(runs[-1])
    for k in ("idle_cpu_ms_per_min", "wakeups_per_min"):
        result[k + "_runs"] = [round(r[k], 1) for r in runs]
        result[k] = statistics.median(r[k] for r in runs)

    with open(a.out, "w", encoding="utf-8") as f:
        json.dump(result, f, indent=2)
    print(json.dumps(result, indent=2))
    for summary in (os.environ.get("GITHUB_STEP_SUMMARY"), a.table):
        if not summary:
            continue
        with open(summary, "a", encoding="utf-8") as f:
            f.write("### %s on %s\n\n| Measure | Value |\n| --- | --- |\n" % (a.label, result["system"]))
            for k, v in result.items():
                if k not in ("label", "system"):
                    f.write("| %s | %s |\n" % (k, round(v, 2) if isinstance(v, float) else v))
            f.write("\n")
    # A measurement with most starts failed is not a measurement.
    assert a.runs == 0 or len(starts) >= a.runs * 0.8, "too many failed starts: %s" % failures
    assert result["rss_mb"] > 1 and result["threads"] >= 1, "implausible reading"


if __name__ == "__main__":
    sys.exit(main())
