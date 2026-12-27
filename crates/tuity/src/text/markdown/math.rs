//! TeX math shown in plain characters, as far as they go: `x^2` as `x²`,
//! `\frac{a}{b}` as `a/b`. What has no such form is shown as written.

use std::iter;

// ========================================================================
// Constants
// ========================================================================

/// The most groups read inside one another; deeper ones are left as written.
const MAX_DEPTH: usize = 24;

/// The characters with a raised form, each before that form.
const SUPERSCRIPTS: &str =
    "0⁰1¹2²3³4⁴5⁵6⁶7⁷8⁸9⁹+⁺-⁻=⁼(⁽)⁾aᵃbᵇcᶜdᵈeᵉfᶠgᵍhʰiⁱjʲkᵏlˡmᵐnⁿoᵒpᵖrʳsˢtᵗuᵘvᵛwʷxˣyʸzᶻTᵀ";

/// The characters with a lowered form, each before that form.
const SUBSCRIPTS: &str = "0₀1₁2₂3₃4₄5₅6₆7₇8₈9₉+₊-₋=₌(₍)₎aₐeₑhₕiᵢjⱼkₖlₗmₘnₙoₒpₚrᵣsₛtₜuᵤvᵥxₓ";

/// The letters `\mathbb` doubles, each before that form.
const DOUBLED: &str = "CℂE𝔼NℕPℙQℚRℝZℤ";

/// The accents, each with the combining character that draws it.
const ACCENTS: [(&str, char); 7] = [
    ("bar", '\u{304}'),
    ("ddot", '\u{308}'),
    ("dot", '\u{307}'),
    ("hat", '\u{302}'),
    ("overline", '\u{305}'),
    ("tilde", '\u{303}'),
    ("vec", '\u{20d7}'),
];

/// The commands that only set the look of what follows, and are dropped.
const UNSHOWN: [&str; 14] = [
    "Big",
    "Bigg",
    "big",
    "bigg",
    "boldsymbol",
    "boxed",
    "displaystyle",
    "limits",
    "mathbf",
    "mathcal",
    "mathit",
    "mathrm",
    "mathsf",
    "nonumber",
];

/// The commands whose argument is text, shown as written.
const TEXT: [&str; 6] = ["mbox", "operatorname", "text", "textbf", "textit", "textrm"];

/// The commands that are the names of functions, shown by name.
const NAMES: [&str; 24] = [
    "arccos", "arcsin", "arctan", "arg", "cos", "cosh", "cot", "deg", "det", "dim", "exp", "gcd",
    "inf", "ker", "lim", "ln", "log", "max", "min", "sin", "sinh", "sup", "tan", "tanh",
];

/// The commands that stand for one character or a few, sorted by name.
const SYMBOLS: [(&str, &str); 139] = [
    ("Delta", "Δ"),
    ("Gamma", "Γ"),
    ("Im", "ℑ"),
    ("Lambda", "Λ"),
    ("Leftarrow", "⇐"),
    ("Leftrightarrow", "⇔"),
    ("Omega", "Ω"),
    ("Phi", "Φ"),
    ("Pi", "Π"),
    ("Psi", "Ψ"),
    ("Re", "ℜ"),
    ("Rightarrow", "⇒"),
    ("Sigma", "Σ"),
    ("Theta", "Θ"),
    ("Upsilon", "Υ"),
    ("Xi", "Ξ"),
    ("aleph", "ℵ"),
    ("alpha", "α"),
    ("angle", "∠"),
    ("approx", "≈"),
    ("ast", "∗"),
    ("beta", "β"),
    ("bigcap", "⋂"),
    ("bigcup", "⋃"),
    ("bot", "⊥"),
    ("bullet", "•"),
    ("cap", "∩"),
    ("cdot", "·"),
    ("cdots", "⋯"),
    ("chi", "χ"),
    ("circ", "∘"),
    ("cong", "≅"),
    ("cup", "∪"),
    ("ddots", "⋱"),
    ("degree", "°"),
    ("delta", "δ"),
    ("div", "÷"),
    ("dots", "…"),
    ("downarrow", "↓"),
    ("ell", "ℓ"),
    ("emptyset", "∅"),
    ("epsilon", "ε"),
    ("equiv", "≡"),
    ("eta", "η"),
    ("exists", "∃"),
    ("forall", "∀"),
    ("gamma", "γ"),
    ("ge", "≥"),
    ("geq", "≥"),
    ("gets", "←"),
    ("gg", "≫"),
    ("gt", ">"),
    ("hbar", "ℏ"),
    ("iff", "⇔"),
    ("iint", "∬"),
    ("implies", "⇒"),
    ("in", "∈"),
    ("infty", "∞"),
    ("int", "∫"),
    ("iota", "ι"),
    ("kappa", "κ"),
    ("lambda", "λ"),
    ("land", "∧"),
    ("langle", "⟨"),
    ("lceil", "⌈"),
    ("ldots", "…"),
    ("le", "≤"),
    ("leftarrow", "←"),
    ("leftrightarrow", "↔"),
    ("leq", "≤"),
    ("lfloor", "⌊"),
    ("ll", "≪"),
    ("lnot", "¬"),
    ("longrightarrow", "→"),
    ("lor", "∨"),
    ("lt", "<"),
    ("mapsto", "↦"),
    ("mid", "∣"),
    ("models", "⊨"),
    ("mp", "∓"),
    ("mu", "μ"),
    ("nabla", "∇"),
    ("ne", "≠"),
    ("neg", "¬"),
    ("neq", "≠"),
    ("nexists", "∄"),
    ("ni", "∋"),
    ("notin", "∉"),
    ("nu", "ν"),
    ("oint", "∮"),
    ("omega", "ω"),
    ("oplus", "⊕"),
    ("otimes", "⊗"),
    ("parallel", "∥"),
    ("partial", "∂"),
    ("perp", "⊥"),
    ("phi", "φ"),
    ("pi", "π"),
    ("pm", "±"),
    ("prime", "′"),
    ("prod", "∏"),
    ("propto", "∝"),
    ("psi", "ψ"),
    ("qquad", "    "),
    ("quad", "  "),
    ("rangle", "⟩"),
    ("rceil", "⌉"),
    ("rfloor", "⌋"),
    ("rho", "ρ"),
    ("rightarrow", "→"),
    ("setminus", "∖"),
    ("sigma", "σ"),
    ("sim", "∼"),
    ("simeq", "≃"),
    ("star", "⋆"),
    ("subset", "⊂"),
    ("subseteq", "⊆"),
    ("sum", "∑"),
    ("supset", "⊃"),
    ("supseteq", "⊇"),
    ("tau", "τ"),
    ("theta", "θ"),
    ("times", "×"),
    ("to", "→"),
    ("top", "⊤"),
    ("triangle", "△"),
    ("uparrow", "↑"),
    ("upsilon", "υ"),
    ("varepsilon", "ε"),
    ("varnothing", "∅"),
    ("varphi", "φ"),
    ("varsigma", "ς"),
    ("vartheta", "ϑ"),
    ("vdash", "⊢"),
    ("vdots", "⋮"),
    ("vee", "∨"),
    ("wedge", "∧"),
    ("xi", "ξ"),
    ("zeta", "ζ"),
];

// ========================================================================
// Data Structures
// ========================================================================

/// What is left of some TeX to read.
struct Reader<'a> {
    /// The groups being read around it.
    depth: usize,
    /// The text left.
    rest: &'a str,
}

// ========================================================================
// Reader Implementations
// ========================================================================

impl<'a> Reader<'a> {
    /// Everything left, in plain characters.
    fn read(mut self) -> String {
        let mut shown = String::new();
        while let Some(c) = self.next_char() {
            match c {
                '\\' => self.read_command(&mut shown),
                '^' => shown.push_str(&self.script(SUPERSCRIPTS, '^')),
                '_' => shown.push_str(&self.script(SUBSCRIPTS, '_')),
                '{' => {
                    let group = self.group();
                    shown.push_str(&self.convert(group));
                }
                '\'' => shown.push('′'),
                '~' => shown.push(' '),
                // `&` lines rows up, and a line break is a space.
                '}' | '&' => {}
                c if c.is_whitespace() => {
                    if !shown.ends_with(char::is_whitespace) {
                        shown.push(' ');
                    }
                }
                c => shown.push(c),
            }
        }
        shown
    }

    /// Reads the command after a `\`, adding what it shows to `shown`.
    fn read_command(&mut self, shown: &mut String) {
        let letters = self.rest.find(|c: char| !c.is_ascii_alphabetic());
        let name = self.take(letters.unwrap_or(self.rest.len()));
        if name.is_empty() {
            match self.next_char() {
                Some('\\') => shown.push('\n'),
                Some('!') | None => {}
                Some(',' | ';' | ':' | ' ') => shown.push(' '),
                Some('|') => shown.push('‖'),
                Some(c) => shown.push(c),
            }
        } else if let Some(symbol) = symbol(name) {
            shown.push_str(symbol);
        } else if let Some((_, accent)) = ACCENTS.iter().find(|(known, _)| *known == name) {
            let under = self.argument();
            shown.extend(under.chars().flat_map(|c| [c, *accent]));
        } else if TEXT.contains(&name) {
            shown.push_str(self.raw_argument());
        } else if NAMES.contains(&name) {
            shown.push_str(name);
        } else if !UNSHOWN.contains(&name) {
            self.read_structure(name, shown);
        }
    }

    /// Reads the command `name` made of parts, or shows it as written.
    fn read_structure(&mut self, name: &str, shown: &mut String) {
        match name {
            "frac" | "dfrac" | "tfrac" => {
                let (over, under) = (self.argument(), self.argument());
                shown.push_str(&format!("{}/{}", enclosed(&over), enclosed(&under)));
            }
            "binom" => {
                let (from, taken) = (self.argument(), self.argument());
                shown.push_str(&format!("C({from}, {taken})"));
            }
            "sqrt" => {
                let degree = self
                    .rest
                    .strip_prefix('[')
                    .and_then(|rest| rest.split_once(']'));
                if let Some((degree, rest)) = degree {
                    self.rest = rest;
                    let raised = mapped(degree, SUPERSCRIPTS);
                    shown.push_str(&raised.unwrap_or_else(|| format!("({degree})")));
                }
                let under = self.argument();
                shown.push('√');
                shown.push_str(&enclosed(&under));
            }
            "mathbb" => {
                let letters = self.argument();
                shown.push_str(&mapped(&letters, DOUBLED).unwrap_or(letters));
            }
            "left" | "right" => {
                // A dot stands for no bracket there.
                self.rest = self.rest.strip_prefix('.').unwrap_or(self.rest);
            }
            "begin" | "end" => {
                self.raw_argument();
            }
            name => {
                shown.push('\\');
                shown.push_str(name);
            }
        }
    }

    /// The next argument raised or lowered by `forms`, or behind `mark` when
    /// some of it has no such form.
    fn script(&mut self, forms: &str, mark: char) -> String {
        let script = self.argument();
        if script.chars().all(|c| c == '′') {
            return script;
        }
        mapped(&script, forms).unwrap_or_else(|| match script.chars().count() {
            1 => format!("{mark}{script}"),
            _ => format!("{mark}({script})"),
        })
    }

    /// The next argument in plain characters: a group, a command, or one
    /// character.
    fn argument(&mut self) -> String {
        self.rest = self.rest.trim_start();
        match self.rest.chars().next() {
            Some('\\') => {
                self.next_char();
                let mut shown = String::new();
                self.read_command_within(&mut shown);
                shown
            }
            _ => {
                let argument = self.raw_argument();
                self.convert(argument)
            }
        }
    }

    /// Reads a command that is an argument, one level deeper, so a run of
    /// commands taking each other as arguments ends.
    fn read_command_within(&mut self, shown: &mut String) {
        if self.depth >= MAX_DEPTH {
            shown.push('\\');
            return;
        }
        self.depth += 1;
        self.read_command(shown);
        self.depth -= 1;
    }

    /// The next argument as written: what a group holds, or one character.
    fn raw_argument(&mut self) -> &'a str {
        self.rest = self.rest.trim_start();
        match self.rest.strip_prefix('{') {
            Some(rest) => {
                self.rest = rest;
                self.group()
            }
            None => self.take(self.rest.chars().next().map_or(0, char::len_utf8)),
        }
    }

    /// What the group just opened holds, to the end when it is not closed.
    fn group(&mut self) -> &'a str {
        let mut open = 1_usize;
        let mut escaped = false;
        for (index, c) in self.rest.char_indices() {
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '{' => open += 1,
                '}' => open -= 1,
                _ => {}
            }
            if open == 0 {
                let group = self.take(index);
                self.next_char();
                return group;
            }
        }
        self.take(self.rest.len())
    }

    /// `tex`, part of what is being read, in plain characters.
    fn convert(&self, tex: &str) -> String {
        match self.depth < MAX_DEPTH {
            true => {
                let reader = Reader {
                    depth: self.depth + 1,
                    rest: tex,
                };
                reader.read()
            }
            false => tex.to_owned(),
        }
    }

    /// Takes the next `length` bytes.
    fn take(&mut self, length: usize) -> &'a str {
        let (taken, rest) = self.rest.split_at(length);
        self.rest = rest;
        taken
    }

    /// Takes the next character.
    fn next_char(&mut self) -> Option<char> {
        let c = self.rest.chars().next()?;
        self.rest = &self.rest[c.len_utf8()..];
        Some(c)
    }
}

// ========================================================================
// Functions
// ========================================================================

/// The lines `tex` shows as in plain characters, blank ones left out.
pub(super) fn math_lines(tex: &str) -> Vec<String> {
    let shown = Reader {
        depth: 0,
        rest: tex,
    }
    .read();
    let lines = shown.split('\n').map(str::trim);
    lines
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect()
}

/// `c` raised, if it has such a form.
pub(super) fn superscript(c: char) -> Option<char> {
    form_of(c, SUPERSCRIPTS)
}

/// What stands after `c` in `forms`, pairs of a character and its form.
fn form_of(c: char, forms: &str) -> Option<char> {
    let mut chars = forms.chars();
    iter::from_fn(|| Some((chars.next()?, chars.next()?)))
        .find_map(|(plain, form)| (plain == c).then_some(form))
}

/// `text` with each character in its form of `forms`, blanks left out;
/// `None` when one has none.
fn mapped(text: &str, forms: &str) -> Option<String> {
    let inked = text.chars().filter(|c| !c.is_whitespace());
    inked.map(|c| form_of(c, forms)).collect()
}

/// `part` in parentheses when it is more than one number or name, so what is
/// beside it does not read as part of it.
fn enclosed(part: &str) -> String {
    let part = part.trim();
    match part.chars().all(|c| c.is_alphanumeric() || c == '.') {
        true => part.to_owned(),
        false => format!("({part})"),
    }
}

/// What the command `name` stands for, if it is a symbol.
fn symbol(name: &str) -> Option<&'static str> {
    let index = SYMBOLS
        .binary_search_by_key(&name, |(known, _)| known)
        .ok()?;
    Some(SYMBOLS[index].1)
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn shown(tex: &str) -> String {
        math_lines(tex).join(" | ")
    }

    #[test]
    fn test_common_math_reads_in_plain_characters() {
        for (tex, expected) in [
            (r"e^{i\pi} + 1 = 0", "e^(iπ) + 1 = 0"),
            (r"x_1^2 + x_{n+1}^{-1}", "x₁² + xₙ₊₁⁻¹"),
            (r"\frac{a+b}{2c} \cdot \frac12", "(a+b)/2c · 1/2"),
            (r"\sum_{i=1}^n i \le \sqrt{n^3}", "∑ᵢ₌₁ⁿ i ≤ √n³"),
            (r"\sqrt[3]{x + 1}", "³√(x + 1)"),
            (r"f'(x) \to \infty,\ x \in \mathbb{R}", "f′(x) → ∞, x ∈ ℝ"),
            (r"\left( \alpha \right.", "( α"),
            (r"\text{if } x_{\max}\% \{y\}", "if xₘₐₓ% {y}"),
            (r"x_{\gamma q}^y^\alpha", "x_(γ q)ʸ^α"),
            (r"\vec{v} \unknown{z}", "v\u{20d7} \\unknownz"),
        ] {
            assert_eq!(shown(tex), expected, "{tex}");
        }
    }

    #[test]
    fn test_rows_of_an_environment_are_lines_without_their_marks() {
        let tex = "\\begin{aligned}\n a &= b \\\\\n &= c\n\\end{aligned}";
        assert_eq!(math_lines(tex), ["a = b", "= c"]);
    }

    #[test]
    fn test_symbols_are_sorted_for_the_search() {
        assert!(SYMBOLS.is_sorted_by_key(|(name, _)| *name));
        assert_eq!(symbol("alpha"), Some("α"));
    }

    #[test]
    fn test_deep_nesting_ends() {
        let deep = "\\frac".repeat(50_000);
        math_lines(&deep);
        math_lines(&"{".repeat(50_000));
        math_lines(&"x^".repeat(50_000));
    }

    proptest! {
        #[test]
        fn test_any_input_reads(tex in r"([\\{}\[\]^_&a-c é.$]|\\frac|\\sqrt|\\left|\\hat){0,40}") {
            math_lines(&tex);
        }
    }
}
