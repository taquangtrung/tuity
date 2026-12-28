//! A sign-up form on the view tier: text fields, a masked field, a select,
//! a checkbox, and a button, each reporting to the app's state through a
//! callback. Tab moves between them. Run with `cargo run --example form`.

use tuity::backend::TerminalError;
use tuity::key::{Key, KeyCode};
use tuity::runtime::RunOptions;
use tuity::text::Line;
use tuity::ui::EventCx;
use tuity::view::controls::{button, checkbox, rule, select, text_field};
use tuity::view::layout::{Edges, Extent};
use tuity::view::{App, Element, column, row, run_app, text};

// ========================================================================
// Constants
// ========================================================================

/// The roles a user can sign up as, each with its label.
const ROLES: [(Role, &str); 3] = [
    (Role::Developer, "Developer"),
    (Role::Designer, "Designer"),
    (Role::Manager, "Manager"),
];

/// The columns of the label before each field.
const LABEL_WIDTH: u16 = 10;

/// The shortest password the form accepts.
const MIN_PASSWORD: usize = 8;

// ========================================================================
// Data Structures
// ========================================================================

/// What the form holds.
#[derive(Default)]
struct Form {
    email: String,
    name: String,
    newsletter: bool,
    password: String,
    quit: bool,
    role: Role,
    /// What the last press of Sign up said.
    verdict: Option<String>,
}

/// What a user signs up as.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum Role {
    Designer,
    #[default]
    Developer,
    Manager,
}

// ========================================================================
// Form Implementations
// ========================================================================

impl Form {
    /// Checks the fields and says whether the sign-up went through.
    fn sign_up(&mut self) {
        let verdict = if self.name.trim().is_empty() {
            String::from("A name is needed.")
        } else if !self.email.contains('@') {
            String::from("That email has no @.")
        } else if self.password.chars().count() < MIN_PASSWORD {
            format!("The password needs {MIN_PASSWORD} characters.")
        } else {
            format!("Welcome, {} ({:?}).", self.name.trim(), self.role)
        };
        self.verdict = Some(verdict);
    }
}

impl App for Form {
    fn view(&self) -> Element<'_, Self> {
        column([
            text(Line::raw("Create an account")),
            rule(None).into(),
            labelled(
                "Name",
                text_field(&self.name).on_change(|form: &mut Self, name| form.name = name),
            ),
            labelled(
                "Email",
                text_field(&self.email).on_change(|form: &mut Self, email| form.email = email),
            ),
            labelled(
                "Password",
                text_field(&self.password)
                    .masked(true)
                    .on_change(|form: &mut Self, password| form.password = password)
                    .on_submit(Self::sign_up),
            ),
            labelled(
                "Role",
                select(&ROLES, &self.role).on_change(|form: &mut Self, role| form.role = role),
            ),
            checkbox("Send me the newsletter", self.newsletter)
                .on_change(|form: &mut Self, on| form.newsletter = on)
                .into(),
            row([
                button("Sign up").on_press(Self::sign_up).into(),
                button("Quit")
                    .on_press(|form: &mut Self| form.quit = true)
                    .into(),
            ])
            .gap(2),
            text(Line::raw(self.verdict.clone().unwrap_or_default())),
        ])
        .gap(1)
        .padding(Edges::all(1))
    }

    fn key(&mut self, key: Key, _cx: &mut EventCx<'_>) -> bool {
        self.quit |= key.code == KeyCode::Escape;
        self.quit
    }

    fn should_quit(&self) -> bool {
        self.quit
    }
}

// ========================================================================
// Functions
// ========================================================================

/// `control` on a row after `label`.
fn labelled<'a>(label: &'static str, control: impl Into<Element<'a, Form>>) -> Element<'a, Form> {
    row([
        text(Line::raw(label)).width(Extent::Cells(LABEL_WIDTH)),
        control.into().width(Extent::Flex(1)),
    ])
}

fn main() -> Result<(), TerminalError> {
    run_app(RunOptions::default(), |_| Form::default()).map(drop)
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(all(test, feature = "testing"))]
mod tests {
    use tuity::geometry::Size;
    use tuity::testing::TreeWindow;

    use super::*;

    #[test]
    fn test_filled_form_signs_up_and_a_short_password_is_refused() {
        let mut window = TreeWindow::new(Form::default(), Size::new(40, 20));
        window.key("<tab>").type_text("Ada");
        window.key("<tab>").type_text("ada@example.com");
        window.key("<tab>").type_text("short").key("RET");
        assert!(
            window.find("needs 8 characters").is_some(),
            "{:?}",
            window.rows()
        );
        assert!(window.find("short").is_none(), "the password is masked");
        window.type_text("-enough");
        window.click_on("Developer").click_on("Manager");
        window.click_on("newsletter");
        window.click_on("Sign up");
        assert!(
            window.find("Welcome, Ada (Manager).").is_some(),
            "{:?}",
            window.rows()
        );
        assert!(window.app().newsletter);
    }
}
