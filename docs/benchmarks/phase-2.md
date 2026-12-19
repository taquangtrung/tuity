# Phase 2: transcript replay through the Transcript widget

Phase 2 replaces the benchmark's hand-written tuirs path with the `Transcript` widget: the fixture is lent to the widget as a `TranscriptSource` each frame, and the widget draws into the same damage-tracked `Screen<Vec<u8>>`. The ratatui baseline is unchanged from [phase 1](phase-1-baseline.md). `tests::test_both_paths_show_the_same_rows` still checks that both paths draw identical screens at scroll offsets 0, 7 and 25.

The widget does more per frame than the phase 1 loop did: it registers with the focus tree, keeps a Fenwick tree of block heights, records the drawn rows for hit-testing, and composites an empty overlay. For `scroll_back`, the bench calls `Transcript::scroll_from_bottom`, which builds the blocks between the bottom and the target row so the distance is exact rather than estimated.

## Setup

| Field | Value |
|-------|-------|
| Machine | Intel Core i7-14700 (28 threads), 60 GiB RAM |
| OS | Linux 6.8.0-147-generic |
| Toolchain | rustc 1.100.0 (0ef1bc386 2026-11-09), `bench` profile |
| Commit | f755809 |
| Terminal size | 120 x 40 cells |
| Fixture | `generate(0x5EED, N)`, as in phase 1 |
| Command | `cargo bench -p tuirs-bench --bench replay -- --warm-up-time 1 --measurement-time 3 --noplot` |

The machine was also compiling and running the test suite during part of this run, so absolute numbers, the ratatui ones especially, are noisier than in phase 1. Compare the two paths within this run, and the growth with N, rather than against phase 1 cell by cell.

## Results

Median time per frame.

| Scenario | N | ratatui | tuirs |
|----------|--:|--------:|------:|
| `idle_frame` | 100 | 548 µs | 52 µs |
| `idle_frame` | 1,000 | 1.52 ms | 49 µs |
| `idle_frame` | 10,000 | 8.32 ms | 60 µs |
| `stream_append` | 100 | 824 µs | 74 µs |
| `stream_append` | 1,000 | 1.05 ms | 61 µs |
| `stream_append` | 10,000 | 8.91 ms | 67 µs |
| `scroll_back` | 100 | 393 µs | 140 µs |
| `scroll_back` | 1,000 | 1.67 ms | 137 µs |
| `scroll_back` | 10,000 | 8.05 ms | 112 µs |
| `resize` | 100 | 373 µs | 298 µs |
| `resize` | 1,000 | 937 µs | 289 µs |
| `resize` | 10,000 | 7.20 ms | 338 µs |

## Reading

The widget keeps the phase 1 result: every tuirs scenario stays flat from 100 to 10,000 items, while ratatui grows with the transcript in all four. At 10,000 items an idle frame costs 60 µs against 8.32 ms.

The widget's bookkeeping costs about 10 to 20 µs per frame over the phase 1 loop (idle 40 µs then, about 50 µs now). `resize` at 10,000 items is the one place where N shows: a width change re-estimates every block's height and rebuilds the Fenwick tree, an O(n) pass of about 40 µs at that size, on top of rewrapping the visible blocks.
