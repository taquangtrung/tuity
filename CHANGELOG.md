# Changelog

## [Unreleased]

- Add `min` and `keep` to elements and `LayoutStyle`, to choose what gives way when room is short.
- Add `List::row_at`, the row at a point of the screen.
- Add `Transcript::scroll_to_block`, and `scroll_to` on the view tier, to jump to any block.
- Add search to `Transcript`: `set_query`, `find_next`, `find_previous`, and `search` on the view tier.
- Add `Transcript::reveal_block`, to scroll no further than a block needs to show.
- Keep a transcript scrolling while a drag is held past its edge.
- Add `ScreenSelection`, and `App::screen_selection`, to select and copy text off the screen.
- Add `EventCx::last_frame`, the cells on screen while an input is handled.
- Add `Driver::push`, to queue an effect from outside a handler.
- Add `Line::with_fill`, to paint a line's rows to the right edge.
- Add `Line::with_prefix` and `Line::decoration`, drawn on each wrapped row but never copied.
- Add `render_diff`, a unified diff on bands with the changed words marked.
- Add framed code blocks to Markdown: `MarkdownOptions`, `render_markdown_with`, and `MarkdownLog::with_framed_code`.
- Add `with_line_breaks` to `MarkdownOptions` and `MarkdownLog`, to keep line breaks in paragraphs.
- Add `MarkdownOptions::without_heading_marks`, to hide the `#` marks, and `MarkdownLog::with_options`.
- Add `MarkdownOptions::with_link_targets`, to show each link's address after its text.
- Add `MarkdownOptions::with_code_label`, to label framed code that names no language.
- Add the `syntax-core` feature and `SyntaxHighlighter::with_grammars`, to bundle only some grammars.
- Add `Transcript::set_covered_rows`, to reveal blocks and matches clear of a line drawn over the view.
- Add `MarkdownOptions::with_square_corners`, for square code frames.
- Add the custom roles `syntax.operator` and `syntax.punctuation`.
- Add `render_diff_highlighted`, and highlight framed `diff` fences that name their files.
- Add `TextArea::highlight`, and `highlight` on the view tier's text area, to highlight what is typed.
- Add `SyntaxHighlighter::render` and `language_of`, to highlight code outside Markdown.
- Style every highlight name with its own custom role, such as `syntax.property` or `syntax.markup.bold`.
- Tell constants, numbers, escapes, and properties apart in highlighted code.
- Add `MarkdownOptions::with_source_spacing`, to space blocks as the source does.
- Add `MarkdownOptions::with_source_numbers`, to show list numbers as written.
- Add `MarkdownOptions::without_indented_code`, to read indented blocks as text.
- Add `MarkdownOptions::with_dashes_as_rules`, to read `---` under text as a rule.
- Fix math between `$$` whose lines start with `-`, `+`, or another list or heading mark.
- Make warnings, strings, and numbers readable in the light theme.
- Give functions a colour other than that of keywords.
- Read math between `\(` and `\)` and between `\[` and `\]`.
- Add `MarkdownBlocks::render`, and link `[docs][1]` in a `MarkdownLog` to an address defined in a later block.
- Speed up searching a transcript for a text it does not hold, most of all while the text is typed.
- Speed up typing into highlighted text and rendering highlighted diffs.
- Add `MarkdownOptions::with_math`, to show TeX math in plain characters.
- Add `MarkdownOptions::chat`, the options that suit what a chat model writes.
- Fix footnotes, whose text was lost or shown as written.
- Add custom roles for each part of rendered Markdown, such as `markdown.heading.1`.
- Add the roles `Added`, `AddedWord`, `CodeBlock`, `Removed`, and `RemovedWord`.
- Fix a wide Markdown table breaking its columns: its cells wrap to fit the width.
- Add `TerminalTraits::probe` and `Theme::for_background`, to match the theme to the terminal.
- Add `Progress`, a progress bar, and `progress` on the view tier.
- Add `Toasts`, notices that leave by themselves, and `toasts` on the view tier.
- Add `Suggest`, suggestions at the caret, and `suggest` on the view tier's text area.
- Add `caret`, `caret_cell`, and `replace` to `TextArea` and `TextField`.
- Add `Sparkline` and `BarChart`, small charts, and `sparkline` and `bar_chart` on the view tier.
- Add the `input` module, home of `Input` and its parts; `backend` still exports them.
- Fix the estimated height of a transcript after a resize, and with gaps between blocks.
- Fix a copied transcript selection holding the old text of a block changed off screen.
- Fix copied Markdown holding quote bars, indents, and the line breaks of wrapped rows.
- Fix a click beside a link counting as a click on it.

## [0.0.1] - 2026-12-22

- Add the `Widget` contract, the focus tree, popups, and the event loop (`run`, `Driver`).
- Add `Transcript`, a virtualized list whose frame cost follows the rows on screen.
- Add the stock widgets: `List`, `Table`, `Tabs`, `Picker`, `Select`, `TextField`, `TextArea`, and more.
- Add rebindable keymaps, with key sequences such as `g g`.
- Add the view tier: `App`, layout, `scroll` containers, layers, and controls.
- Add an inline viewport that commits finished rows to the terminal's scrollback.
- Add OSC 8 hyperlinks in transcripts.
- Add Markdown rendering and `MarkdownLog` behind `markdown`, and highlighted code behind `syntax`.
- Add `TestWindow` and `TreeWindow` for headless tests behind `testing`.
