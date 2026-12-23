# Benchmarks

How long `cargo testimony build` and `check` take, and how much memory they use, as the number of recordings grows. Run them yourself with:

```shell
python3 scripts/benchmark/run.py
```

The [script](../scripts/benchmark/run.py) generates recordings like a real suite's. Each endpoint has several statuses, some calls repeat with different IDs, UUIDs and dates, and list responses have 10 items each. It then runs the release binary 5 times per command and reports the median time and the highest peak memory. The report is also written to `target/benchmark/report.md`.

## Baseline, 22 December 2026

| Endpoints | Recordings | Recordings on disk | `build` | `check` | Peak memory, build / check | `index.html` | `testimony.json` |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 25 | 100 | 0.2 MiB | 0.06–0.15 s | 0.06–0.15 s | 9 / 11 MiB | 0.6 MiB | 0.2 MiB |
| 250 | 1,000 | 1.7 MiB | 0.39–0.92 s | 0.49–1.12 s | 33 / 53 MiB | 6.0 MiB | 2.1 MiB |
| 2,000 | 10,000 | 22.2 MiB | 3.7–8.4 s | 4.7–10.0 s | 235 / 370 MiB | 48.0 MiB | 17.2 MiB |

| Machine | |
| --- | --- |
| CPU | Intel64 Family 6 Model 186 (12 threads) |
| RAM | 16 GiB |
| OS | Windows 11 Home (10.0.26300) |
| Rust | 1.100.1 |

Each time is the range of the medians of two runs of the script. On this machine, times swing by up to 2× between runs, so treat them as rough. Memory and file sizes were the same in both runs. For steadier times to compare versions against, run the **Benchmark** workflow from the Actions tab. It runs the same script on a Linux runner and shows the report on the run's summary page.

## After making the page smaller, 23 December 2026

The same script, after the page stopped wrapping JSON keys in tags, stopped escaping quotes in text and gave code samples short ids. Median of 3 runs, on the same machine.

| Endpoints | Recordings | Recordings on disk | `build` | `check` | Peak memory, build / check | `index.html` | `testimony.json` |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 25 | 100 | 0.2 MiB | 0.05 s | 0.02 s | 8 / 10 MiB | 0.5 MiB | 0.2 MiB |
| 250 | 1,000 | 1.7 MiB | 0.16 s | 0.17 s | 29 / 45 MiB | 4.4 MiB | 2.1 MiB |
| 2,000 | 10,000 | 22.2 MiB | 1.32 s | 1.59 s | 235 / 306 MiB | 35.1 MiB | 17.2 MiB |

The page is about a quarter smaller: 4.4 MiB where it was 6.0, and 35.1 where it was 48.0. The times are lower than the baseline's, but they swing by up to 2× on this machine, so they don't show a change.

Opened from disk in headless Chrome 159, on the same machine:

| Endpoints | First paint | `load` |
| ---: | ---: | ---: |
| 250 | 0.09 s | 0.15 s |
| 2,000 | 0.12 s | 0.86 s |

Each benchmark endpoint has a `GET` and a `POST`, so the page lists twice as many: 500 and 4,000.

## What the numbers say

- **Nothing grows faster than the input.** Timing each phase on its own showed loading, rendering and comparing all growing linearly with the number of recordings or endpoints. Loading is the slowest phase: each file is read, parsed, hidden, normalised and written as JSON again to choose the example.
- **`check` uses about 1.5× the memory of `build`**, because it holds the committed snapshot and the new one at once.
- **The page grows by about 18 KiB per endpoint** (24 KiB before it was made smaller). Every example carries three code samples, now about a third of the page; the JSON bodies are another third. At 2,000 endpoints the page is 35 MiB. It opens in under a second, because the browser only lays out what's on screen, but it's a large download. An API that large would want a page per group, which Testimony doesn't make yet.
