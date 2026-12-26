#!/usr/bin/env python3
"""Measures `cargo testimony build` and `check` on generated recordings of several sizes.

    python3 scripts/benchmark/run.py              every size, 5 runs each
    python3 scripts/benchmark/run.py --runs 9     more runs
    python3 scripts/benchmark/run.py --sizes 25   one size, by its endpoint count

For each size it generates recordings like a real suite's: several statuses per endpoint,
some endpoints called more than once with different IDs, UUIDs and dates, and list responses
of 10 items. It builds the release binary, then times `build` and `check` RUNS times each and
reports the median, with the peak memory, the size of index.html and of testimony.json, and
the machine it ran on. The report is printed and written to target/benchmark/report.md.

It needs only Python 3.8+ and cargo.
"""

import argparse
import json
import os
import platform
import shutil
import statistics
import subprocess
import sys
import time
import uuid
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
WORK = ROOT / "target" / "benchmark"

# (endpoints, recordings per endpoint)
SIZES = [(25, 4), (250, 4), (2000, 5)]


def recording(endpoint, call):
    """One exchange, different on every call as a real test run's are."""
    resource = f"resource-{endpoint // 4}"
    method, status = [("GET", 200), ("POST", 201), ("GET", 404), ("POST", 422)][call % 4]
    uri = f"/api/{resource}/{{id}}/items-{endpoint % 4}"
    item_id = 1000 + endpoint * 10 + call
    day = 1 + call % 28
    if status == 200:
        body = {
            "data": [
                {
                    "id": item_id + index,
                    "uuid": str(uuid.uuid4()),
                    "name": f"Item {index}",
                    "price": 1999 + index,
                    "tags": ["alpha", "beta"],
                    "owner": {"id": 7, "email": "owner@example.com"},
                    "created_at": f"2026-12-{day:02d}T09:41:07.{index:06d}Z",
                }
                for index in range(10)
            ],
            "meta": {"page": 1, "per_page": 10, "total": 10},
        }
    elif status == 201:
        body = {"id": item_id, "uuid": str(uuid.uuid4()), "created_at": f"2026-12-{day:02d}T09:41:07Z"}
    elif status == 404:
        body = {"message": "Not Found."}
    else:
        body = {"message": "The name field is required.", "errors": {"name": ["The name field is required."]}}
    return {
        "method": method,
        "uri": uri,
        "handler": f"app::http::{resource.replace('-', '_')}::action_{endpoint % 4}",
        "request": {
            "path": f"/api/{resource}/{item_id}/items-{endpoint % 4}",
            "query": "page=1&include=owner" if method == "GET" else None,
            "headers": [["accept", "application/json"], ["authorization", "[hidden]"]],
            "body": {"name": "Item", "price": 1999} if method == "POST" else None,
        },
        "response": {
            "status": status,
            "headers": [["content-type", "application/json"], ["date", "Tue, 22 Dec 2026 09:41:07 GMT"]],
            "body": body,
        },
    }


def generate(directory, endpoints, per_endpoint):
    shutil.rmtree(directory, ignore_errors=True)
    directory.mkdir(parents=True)
    count = 0
    for endpoint in range(endpoints):
        for call in range(per_endpoint):
            path = directory / f"{endpoint:06d}-{call}.json"
            path.write_text(json.dumps(recording(endpoint, call), indent=2), encoding="utf-8")
            count += 1
    return count


def run_measured(command):
    """Run a command; return its exit code, seconds and peak memory in MiB."""
    start = time.perf_counter()
    if os.name == "nt":
        process = subprocess.Popen(command, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        process.wait()
        seconds = time.perf_counter() - start
        return process.returncode, seconds, windows_peak(process)
    process = subprocess.Popen(command, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    _, status, usage = os.wait4(process.pid, 0)
    seconds = time.perf_counter() - start
    # Kilobytes on Linux, bytes on macOS.
    peak = usage.ru_maxrss / (1024 * 1024 if sys.platform == "darwin" else 1024)
    return os.waitstatus_to_exitcode(status), seconds, peak


def windows_peak(process):
    import ctypes
    from ctypes import wintypes

    class Counters(ctypes.Structure):
        _fields_ = [
            ("cb", wintypes.DWORD),
            ("PageFaultCount", wintypes.DWORD),
            ("PeakWorkingSetSize", ctypes.c_size_t),
            ("WorkingSetSize", ctypes.c_size_t),
            ("QuotaPeakPagedPoolUsage", ctypes.c_size_t),
            ("QuotaPagedPoolUsage", ctypes.c_size_t),
            ("QuotaPeakNonPagedPoolUsage", ctypes.c_size_t),
            ("QuotaNonPagedPoolUsage", ctypes.c_size_t),
            ("PagefileUsage", ctypes.c_size_t),
            ("PeakPagefileUsage", ctypes.c_size_t),
        ]

    counters = Counters()
    counters.cb = ctypes.sizeof(Counters)
    ctypes.windll.psapi.GetProcessMemoryInfo(
        wintypes.HANDLE(int(process._handle)), ctypes.byref(counters), counters.cb
    )
    return counters.PeakWorkingSetSize / (1024 * 1024)


def machine():
    cpu = platform.processor() or platform.machine()
    memory = None
    if os.name == "nt":
        import ctypes

        class Status(ctypes.Structure):
            _fields_ = [("dwLength", ctypes.c_ulong), ("dwMemoryLoad", ctypes.c_ulong)] + [
                (name, ctypes.c_ulonglong)
                for name in ("total", "avail", "totalPage", "availPage", "totalVirtual", "availVirtual", "availExtended")
            ]

        status = Status()
        status.dwLength = ctypes.sizeof(Status)
        ctypes.windll.kernel32.GlobalMemoryStatusEx(ctypes.byref(status))
        memory = status.total / 1024**3
    elif Path("/proc/meminfo").exists():
        for line in Path("/proc/meminfo").read_text().splitlines():
            if line.startswith("MemTotal:"):
                memory = int(line.split()[1]) / 1024**2
        for line in Path("/proc/cpuinfo").read_text().splitlines():
            if line.startswith("model name"):
                cpu = line.split(":", 1)[1].strip()
                break
    elif sys.platform == "darwin":
        cpu = subprocess.run(["sysctl", "-n", "machdep.cpu.brand_string"], capture_output=True, text=True).stdout.strip()
        memory = int(subprocess.run(["sysctl", "-n", "hw.memsize"], capture_output=True, text=True).stdout) / 1024**3
    rust = subprocess.run(["rustc", "-V"], capture_output=True, text=True).stdout.strip()
    return {
        "CPU": f"{cpu} ({os.cpu_count()} threads)",
        "RAM": f"{memory:.0f} GiB" if memory else "unknown",
        "OS": f"{platform.system()} {platform.release()} ({platform.version()})",
        "Rust": rust,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--runs", type=int, default=5)
    parser.add_argument("--sizes", type=int, nargs="*", help="endpoint counts to run, from 25, 250 and 2000")
    arguments = parser.parse_args()
    sizes = [size for size in SIZES if not arguments.sizes or size[0] in arguments.sizes]

    print("Building cargo-testimony in release mode", flush=True)
    subprocess.run(["cargo", "build", "--release", "--quiet", "-p", "cargo-testimony"], cwd=ROOT, check=True)
    binary = ROOT / "target" / "release" / ("cargo-testimony.exe" if os.name == "nt" else "cargo-testimony")

    rows = []
    for endpoints, per_endpoint in sizes:
        recordings = WORK / f"{endpoints}" / "recordings"
        out = WORK / f"{endpoints}" / "docs"
        count = generate(recordings, endpoints, per_endpoint)
        on_disk = sum(path.stat().st_size for path in recordings.iterdir()) / 1024**2
        print(f"{endpoints} endpoints, {count} recordings ({on_disk:.1f} MiB)", flush=True)

        results = {}
        for command in ("build", "check"):
            times, peaks = [], []
            for _ in range(arguments.runs):
                code, seconds, peak = run_measured(
                    [str(binary), "testimony", command, "--recordings", str(recordings), "--out", str(out)]
                )
                if code != 0:
                    sys.exit(f"`{command}` failed with exit code {code} on {endpoints} endpoints")
                times.append(seconds)
                peaks.append(peak)
            results[command] = (statistics.median(times), max(peaks))
            print(f"  {command}: median {results[command][0]:.3f} s, peak {results[command][1]:.0f} MiB", flush=True)

        rows.append(
            (
                endpoints,
                count,
                on_disk,
                results,
                (out / "index.html").stat().st_size / 1024**2,
                (out / "testimony.json").stat().st_size / 1024**2,
            )
        )

    lines = [
        f"Median of {arguments.runs} runs of the release binary. Peak memory is the highest of the runs.",
        "",
        "| Endpoints | Recordings | Recordings on disk | `build` | `check` | Peak memory, build / check | `index.html` | `testimony.json` |",
        "| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |",
    ]
    for endpoints, count, on_disk, results, page, snapshot in rows:
        lines.append(
            f"| {endpoints:,} | {count:,} | {on_disk:.1f} MiB | {results['build'][0]:.2f} s | {results['check'][0]:.2f} s "
            f"| {results['build'][1]:.0f} / {results['check'][1]:.0f} MiB | {page:.1f} MiB | {snapshot:.1f} MiB |"
        )
    lines += ["", "| Machine | |", "| --- | --- |"]
    lines += [f"| {name} | {value} |" for name, value in machine().items()]
    report = "\n".join(lines) + "\n"
    (WORK / "report.md").write_text(report, encoding="utf-8")
    print()
    print(report)


if __name__ == "__main__":
    main()
