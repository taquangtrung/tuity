# Phase 1 baseline: transcript replay

The replay benchmark (`benches/replay`, package `tuirs-bench`) draws a deterministic generated transcript frame by frame through two render paths and times one frame per scenario. Both paths draw identical screens; `tests::test_both_paths_show_the_same_rows` checks this at three scroll offsets.

- **ratatui:** what summer-code does per frame today, on ratatui 0.30. It rebuilds a `Line` for every row of every item, measures rows up from the bottom with `Paragraph::line_count` until the viewport is full, and renders the visible lines as a wrapped `Paragraph` into a `TestBackend`.
- **tuirs:** the phase 1 path. It keeps each item's wrapped layout in a `LayoutCache` keyed by item id and version, walks items up from the bottom only as far as the viewport reaches, and draws the visible rows into a `Screen<Vec<u8>>` that writes only the changed cells. Phase 2 replaces it with the `Transcript` widget.

## Setup

| Field | Value |
|-------|-------|
| Machine | Intel Core i7-14700 (28 threads), 60 GiB RAM |
| OS | Linux 6.8.0-147-generic |
| Toolchain | rustc 1.100.0 (0ef1bc386 2026-11-09), `bench` profile |
| Commit | none yet: run on the uncommitted phase 1 working tree |
| Terminal size | 120 x 40 cells |
| Fixture | `generate(0x5EED, N)`: user turns, markdown replies with code fences, diffs, tool output with wide characters |
| Command | `cargo bench -p tuirs-bench --bench replay -- --warm-up-time 1 --measurement-time 3` |

The scenarios, each timing one frame:

- `idle_frame`: nothing changed since the last frame.
- `stream_append`: one token appended to the last item. The streamed text resets after 200 tokens, so the reply stays the size of a real one however many iterations criterion runs.
- `scroll_back`: the viewport moves one page up, then back, on alternate frames.
- `resize`: the width shrinks by one column, then grows back, on alternate frames.

## Results

Median time per frame.

| Scenario | N | ratatui | tuirs |
|----------|--:|--------:|------:|
| `idle_frame` | 100 | 311 µs | 41 µs |
| `idle_frame` | 1,000 | 876 µs | 33 µs |
| `idle_frame` | 10,000 | 8.47 ms | 40 µs |
| `stream_append` | 100 | 332 µs | 58 µs |
| `stream_append` | 1,000 | 956 µs | 50 µs |
| `stream_append` | 10,000 | 7.16 ms | 57 µs |
| `scroll_back` | 100 | 375 µs | 118 µs |
| `scroll_back` | 1,000 | 965 µs | 98 µs |
| `scroll_back` | 10,000 | 7.06 ms | 101 µs |
| `resize` | 100 | 351 µs | 252 µs |
| `resize` | 1,000 | 923 µs | 248 µs |
| `resize` | 10,000 | 7.12 ms | 253 µs |

## Reading

The ratatui path's `idle_frame` grows with transcript length: from 311 µs at 100 items to 8.47 ms at 10,000, about 27 times, because it rebuilds every line of the transcript on every frame even when nothing changed. At 10,000 items it spends half of a 60 Hz frame budget on a frame that shows nothing new. The other three scenarios grow the same way.

The tuirs path is flat from 100 to 10,000 items in every scenario, since it touches only the items that reach the viewport and rebuilds only the ones whose version or width changed. `resize` is its most expensive scenario because every visible item is wrapped again at the new width.

`stream_append` was measured in a second run, after the 200-token reset was added; the first run let the streamed reply grow without limit and timed the length of one block instead of the transcript. The other scenarios come from the first run and do not use the streamed text.
