"""Read-only, first-page comparison. Uses the Everything SDK bundled with PowerToys Run."""
import argparse
import ctypes as c
import json
import math
import os
from pathlib import Path
from random import Random
import statistics
import subprocess
import time

ROOT = Path(__file__).resolve().parents[1]
SDK = Path(os.environ["LOCALAPPDATA"]) / "Microsoft/PowerToys/PowerToys Run/Plugins/Everything/Everything2_x64.dll"
QUERIES = (ROOT / "tools/queries.txt").read_text(encoding="utf-8").splitlines()
kernel = c.WinDLL("kernel32", use_last_error=True)
kernel.OpenProcess.argtypes = [c.c_uint32, c.c_bool, c.c_uint32]
kernel.OpenProcess.restype = c.c_void_p
kernel.CloseHandle.argtypes = [c.c_void_p]
kernel.K32GetProcessMemoryInfo.argtypes = [c.c_void_p, c.c_void_p, c.c_uint32]


class Counters(c.Structure):
    _fields_ = [("cb", c.c_uint32), ("faults", c.c_uint32)] + [
        (name, c.c_size_t) for name in (
            "peak_ws", "ws", "peak_paged", "paged", "peak_nonpaged", "nonpaged",
            "pagefile", "peak_pagefile", "private",
        )
    ]


def memory(pid):
    handle = kernel.OpenProcess(0x1010, False, pid)
    if not handle:
        raise c.WinError(c.get_last_error())
    try:
        pc = Counters()
        pc.cb = c.sizeof(pc)
        if not kernel.K32GetProcessMemoryInfo(handle, c.byref(pc), pc.cb):
            raise c.WinError(c.get_last_error())
        return {"working_set_mib": round(pc.ws / 2**20, 2), "private_commit_mib": round(pc.private / 2**20, 2)}
    finally:
        kernel.CloseHandle(handle)


class Everything:
    def __init__(self, sdk, pid):
        self.pid = pid
        self.lib = c.WinDLL(str(sdk.resolve()))
        d = self.lib
        d.Everything_SetSearchW.argtypes = [c.c_wchar_p]
        d.Everything_GetResultFullPathNameW.argtypes = [c.c_uint32, c.c_wchar_p, c.c_uint32]
        if not d.Everything_IsDBLoaded():
            raise RuntimeError("Everything is not running or its database is loading")
        d.Everything_SetMax(10)
        d.Everything_SetSort(1)
        self.buf = c.create_unicode_buffer(32768)

    def query(self, term):
        d = self.lib
        d.Everything_SetSearchW(term)
        if not d.Everything_QueryW(1):
            raise RuntimeError(f"SDK failure {d.Everything_GetLastError()}")
        paths = []
        for i in range(d.Everything_GetNumResults()):
            if not d.Everything_GetResultFullPathNameW(i, self.buf, len(self.buf)):
                raise RuntimeError("Cannot resolve result path")
            paths.append(self.buf.value)
        return paths, d.Everything_GetTotResults()


class Needle:
    def __init__(self, exe, mode):
        self.proc = subprocess.Popen([str(exe), "serve", *mode], stdin=subprocess.PIPE,
                                     stdout=subprocess.PIPE, text=True, encoding="utf-8")
        self.pid = self.proc.pid

    def query(self, term):
        self.proc.stdin.write(term + "\n")
        self.proc.stdin.flush()
        line = self.proc.stdout.readline()
        if not line:
            raise RuntimeError("Needle exited early")
        response = json.loads(line)
        if response.get("refresh_recommended"):
            raise RuntimeError("Watcher missed events. Refresh before a live comparison.")
        return [hit[0] for hit in response["hits"]], response["matches"]

    def close(self):
        self.proc.stdin.close()
        self.proc.wait(timeout=10)
        if self.proc.returncode:
            raise RuntimeError("Needle failed")


def summary(samples):
    return {"median_ms": round(statistics.median(samples), 3),
            "p95_ms": round(sorted(samples)[math.ceil(len(samples) * .95) - 1], 3)}


def compare(args):
    rng = Random(1219)
    ev = Everything(args.sdk, args.pid)
    stats = json.loads(subprocess.check_output([str(args.exe), "stats"], encoding="utf-8"))
    report = {"entries": {"needle": stats["entries"], "everything": ev.query("")[1]},
              "rounds": args.rounds, "mode": "live" if args.live else ("count" if args.count else "snapshot"),
              "result_limit": 10, "queries": {}}
    needle = Needle(args.exe, ["--live"] if args.live else (["--count"] if args.count else []))
    engines = {"needle": needle, "everything": ev}
    samples = {name: [] for name in engines}
    memory_samples = {name: [] for name in engines}
    times = {term: {name: [] for name in engines} for term in QUERIES}
    try:
        for turn in range(args.rounds + 1):
            for term in rng.sample(QUERIES, len(QUERIES)):
                row = report["queries"].setdefault(term, {})
                for name in rng.sample(list(engines), len(engines)):
                    start = time.perf_counter_ns()
                    paths, count = engines[name].query(term)
                    ms = (time.perf_counter_ns() - start) / 1e6
                    if len(paths) > 10 or any(term not in Path(path).name.lower() for path in paths):
                        raise RuntimeError(f"{name} returned unexpected results for {term}")
                    if turn:
                        samples[name].append(ms)
                        times[term][name].append(ms)
                    row[name + "_returned"] = len(paths)
                    if name == "everything":
                        row["everything_total"] = count
            for name, engine in engines.items():
                memory_samples[name].append(memory(engine.pid))
        for name, data in samples.items():
            report[name] = {**summary(data), "requests":len(data),
                            "after":memory_samples[name][-1],
                            "max_sampled_ws_mib":max(r["working_set_mib"] for r in memory_samples[name])}
    finally:
        needle.close()
        ev.lib.Everything_CleanUp()
    counter = Needle(args.exe, ["--count"])
    try:
        for term, row in report["queries"].items():
            for name in engines:
                row[name] = summary(times[term][name])
            row["needle_total"] = counter.query(term)[1]
    finally:
        counter.close()
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--pid", type=int, required=True, help="Everything desktop process ID")
    parser.add_argument("--sdk", type=Path, default=SDK)
    parser.add_argument("--exe", type=Path, default=ROOT / "target/release/needle.exe")
    parser.add_argument("--rounds", type=int, default=7)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--live", action="store_true")
    mode.add_argument("--count", action="store_true")
    parser.add_argument("--out", type=Path, default=ROOT / "bench-results/latest.json")
    args = parser.parse_args()
    if args.rounds < 1:
        parser.error("Use at least one timed round")
    report = compare(args)
    args.out.parent.mkdir(exist_ok=True, parents=True)
    args.out.write_text(json.dumps(report, indent=2), encoding="utf-8")
    print(json.dumps({k: v for k, v in report.items() if k != "queries"}, indent=2))
    print("Full results:", args.out)
