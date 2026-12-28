# Benchmarks

The replay benchmark (`crates/tuity-bench`) draws a deterministic generated transcript frame by frame and times one frame per scenario. It compares a baseline that rebuilds and re-wraps the whole transcript every frame, the pattern an app gets when it caches nothing, against the Tuity `Transcript` widget. It wraps with Tuity's own wrapping and repaints the whole screen each frame, so only the caching differs between the two paths. Both paths draw identical screens; the crate's tests check this.

Two more paths draw the same rows with [ratatui](https://ratatui.rs), as a `Paragraph` per item that ratatui wraps, through its own terminal, which writes only the changed cells. Neither keeps anything else between frames:

- `ratatui_all` builds and measures every item, as an app that shows a scroll position does. Its cost grows with the transcript.
- `ratatui_in_view` builds and measures items from the bottom up and stops at the top of the view, as a careful app that follows the newest rows can. Its cost does not grow with the transcript, but it grows with how far up the view is scrolled.

Benchmarks do not run in CI: shared runners are too noisy for the numbers to mean anything.

## Running

```sh
cargo bench -p tuity-bench --bench replay -- --warm-up-time 1 --measurement-time 3 --noplot
```

Run on an otherwise idle machine, and compare paths within one run rather than across runs. To run one scenario, pass a filter after `--`, such as `idle_frame` or `stream_append/tuity`; ids are `<scenario>/<path>/<items>`. The paths are `rebuild`, `ratatui_all`, `ratatui_in_view`, and `tuity`.

The scenarios, each timing one frame of a 120 x 40 terminal at 100, 1,000, and 10,000 items:

- `idle_frame`: nothing changed since the last frame.
- `stream_append`: one token appended to the last item.
- `scroll_back`: the viewport moved up into the transcript.
- `resize`: the width changed, so the visible items rewrap.

The same package holds six more benches, each run with `--bench <name>`:

- `view_form`: the view tier rebuilding, measuring, and drawing a 9-field form, and routing a key to it.
- `list_table`: one frame of a `List` and of a `Table` lent 100,000 rows, with the cursor on the first row and on the last (`list/top`, `table/end`, and so on).
- `markdown_stream`: one streamed token on a Markdown reply of 2, 8, and 32 KiB, rendered and wrapped at 120 columns: `whole` keeps the reply as one transcript block, `blocks` splits it with `MarkdownBlocks` and rebuilds only the blocks a token may change. `code_block` times one token on a reply that is a single fenced Rust block of 2, 8, and 32 KiB, as `plain` code and `highlighted` through a `SyntaxHighlighter`, each token changing the block's last line, and the one-time `highlighter_new`. `log_lookup` looks up the id and version of a screen of blocks at the end of a `MarkdownLog` of 100 and of 10,000 replies.
- `highlight`: code highlighted outside Markdown. `text_area` draws one key typed at the `end`, at the `start`, or as a `newline` at the top of 10, 200, and 2,000 lines of Rust, against a `plain` area. `diff` renders 100 and 2,000 lines, as `one_hunk` or in `hunks` of 20, `plain` and `highlighted`.
- `screen`: `tree` draws a tree of 100,000 open items, `idle` and after a `toggle` of one. `picture` draws a picture of 256 or 2,048 pixels a side as `cells`, by `kitty`, and by `sixel`, `still` or `moved` by a row since the last frame. `theme` draws a screen of text in a theme without a background and in one with.
- `transcript_search`: one search for a text no reply holds, in a `MarkdownLog` of 100, 1,000, and 10,000 replies: `cold` with only the blocks in view built, `warm` with every block built once, and `typed` after a letter was added to a text already searched for.
- `view_scroll`: the view tier rebuilding and measuring a 200-field form inside a `scroll` container, and one frame of it scrolled to the top and to the end.

`cargo bench -p tuity-bench --no-run` builds them all without running them.
