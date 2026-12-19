# Benchmarks

The replay benchmark (`benches/replay`, package `tuirs-bench`) draws a deterministic generated transcript frame by frame and times one frame per scenario. It compares a ratatui 0.30 path that rebuilds and re-wraps the whole transcript every frame against the tuirs `Transcript` widget. Both paths draw identical screens; the crate's tests check this.

Benchmarks do not run in CI: shared runners are too noisy for the numbers to mean anything.

## Running

```sh
cargo bench -p tuirs-bench --bench replay -- --warm-up-time 1 --measurement-time 3 --noplot
```

To run one scenario, pass a filter after `--`, such as `idle_frame` or `stream_append/tuirs`; ids are `<scenario>/<path>/<items>`.

The scenarios, each timing one frame of a 120 x 40 terminal at 100, 1,000, and 10,000 items:

- `idle_frame`: nothing changed since the last frame.
- `stream_append`: one token appended to the last item.
- `scroll_back`: the viewport moved up into the transcript.
- `resize`: the width changed, so the visible items rewrap.

## Recording a run

Save each phase's numbers as `phase-<n>.md` here, with the machine, OS, toolchain, commit, and exact command, as [`phase-2.md`](phase-2.md) does. Run on an otherwise idle machine, and compare paths within one run rather than across runs.

## Results

- [Phase 1 baseline](phase-1-baseline.md): the hand-written tuirs path against ratatui.
- [Phase 2](phase-2.md): the `Transcript` widget against the same baseline.
