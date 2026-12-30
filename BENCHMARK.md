# Measuring Needle

These are measurements from one Windows x64 machine with about 10.4 million indexed entries. Results depend on the query set, disk, Windows cache, number of matching paths and current load. The desktop measurements include the search engine. The Settings window was closed during these samples. The historical comparison measures the CLI engine separately.

## Website icons in v0.4.2

The isolated desktop test started with a temporary three-entry index and the five built-in websites. Before typing `@`, the launcher used 2.96 MiB private and 14.77 MiB total resident. Showing the five icons brought those readings to 3.00 MiB and 14.89 MiB. The difference covers the entire picker, including text and website rows. It is a single sample with rounded readings.

A separate v0.4.2 run on a 10,417,268-entry index used 9.84 MiB private and 155.57 MiB total resident after the search set. The extra pages touched by file searches are independent of the small website icon cache. For the idle comparison, see the earlier run below.

## Desktop memory

The v0.4.0 release launcher ran in the background against an existing index. A test queried its process memory counters at five points. All values use MiB, where 1 MiB equals 1,048,576 bytes.

| Moment | Private resident | Total resident | Private commit |
| --- | ---: | ---: | ---: |
| Startup | 8.22 | 33.65 | 13.66 |
| After a search for `unity` | 8.52 | 36.28 | 14.02 |
| After the search set | 9.71 | 156.13 | 16.32 |
| After 52 seconds idle | 9.71 | 39.58 | 15.09 |
| After tools and filters | 9.75 | 154.42 | 16.29 |

The [previous v0.3.0 run](https://github.com/Zeen1th/needle/blob/v0.3.0/BENCHMARK.md) measured 7.56 MiB private and 154.04 MiB total resident after the same search set. The index and pending live changes differ between runs. These samples do not establish a guaranteed reduction or upper bound.

**Why can two memory numbers look so different?** The private working set counts resident pages unique to the process. The total working set includes the private portion plus resident shareable pages, including memory-mapped index data and libraries. Private commit measures private committed memory, which can include pages outside RAM. These columns overlap. Do not add them.

The process peaked at 156.56 MiB of total working set during the run. A simple name search can touch only a small range of the index. Searches with few results may scan most of the lowercase name stream. The launcher releases the index mapping after about 45–50 seconds without a query. This lowers the resident total at the cost of reopening the mapping next time.

To reproduce, build an index, quit Needle and run `.\tools\Test-Desktop.ps1 -MeasureIdle` from the project folder. The test uses a hidden window, the [24 fixed queries](tools/queries.txt) and two follow-ups after the first search. It samples the launcher, excluding the test harness, indexer and system file cache. The last sample follows typo searches, size and date filters, unit conversion, arithmetic and the tool menu. The 10,393,651-entry index used an additional 118.95 MiB on disk for the size and date table. A rare or absent attribute match can bring more of those pages into memory. The search menu times the engine's last query separately from icon loading and painting.

## Earlier engine comparison with Everything

This historical run measured time from sending a query to receiving up to ten full paths. It used one warm-up round and ten timed rounds of 24 queries per engine. The Python client randomized query and engine order. Needle ran in a persistent child process over standard I/O. Everything 1.4.1.1028 used its local SDK. Both applications were already running for the timed requests.

| Mode | Median | 95th percentile | Working set after queries | Private commit |
| --- | ---: | ---: | ---: | ---: |
| Needle live engine | 0.84 ms | 5.34 ms | 122.00 MiB | 3.25 MiB |
| Everything during live run | 41.35 ms | 49.08 ms | 687.08 MiB | 739.17 MiB |
| Needle snapshot with full counts | 4.66 ms | 6.57 ms | 130.82 MiB | 1.68 MiB |
| Everything during full-count run | 41.40 ms | 49.56 ms | 687.04 MiB | 739.17 MiB |

The live engine can stop at ten valid paths. Everything also supplies a total and sorts by name. Counting every matching entry in Needle's base snapshot reduces this difference. Ranking, index coverage, IPC and query semantics still differ. The table excludes UI rendering, startup, the Python client, the PowerToys host and the Everything service. It describes this specific workload.

### Coverage and indexing

| Measurement | Observed |
| --- | ---: |
| Everything entries during live run | 10,578,430 |
| Needle base entries | 10,375,010 |
| Distinct lowercase names | 3,264,966 |
| Searchable name stream | 113.2 MiB |
| Total on-disk index | 492.9 MiB |
| Warm rebuild time | 106.0 seconds |
| Peak rebuild process working set | 38.8 MiB |

The initial walk took about four minutes. A warm rebuild merged 21 sorted batches. The scanner skipped 142 reads or entries. One inaccessible folder can hide many descendants. The index sizes differed by 203,420 entries. Only six of the 24 queries had equal counts. Index size alone cannot establish recall.

### Run your own comparison

1. Build the release binaries, create an index and close the standalone launcher to isolate the CLI.
2. Start the Everything desktop app and wait for its database to load. The comparison needs 64-bit Python and `Everything2_x64.dll`. The default DLL path is under the per-user Everything plugin for PowerToys Run. The plugin itself does not need to be enabled.
3. Run `.\tools\Compare.ps1 -Rounds 10`. The [Python client](tools/compare.py) also accepts `--sdk`, `--pid`, `--exe` and `--out` for custom locations.

The script writes `bench-results/live.json` and `bench-results/count.json`, replacing previous reports. Reports include the fixed queries, counts, per-query timing summaries and memory samples. Returned paths are checked in memory and omitted from reports. The repository excludes local results.
