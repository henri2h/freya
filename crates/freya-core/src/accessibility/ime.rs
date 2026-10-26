use crate::accessibility::id::AccessibilityRole;

/// Returns `true` for accessibility roles that require IME input (text fields, terminals, etc.).
pub fn is_ime_role(role: AccessibilityRole) -> bool {
    matches!(
        role,
        AccessibilityRole::TextInput
            | AccessibilityRole::MultilineTextInput
            | AccessibilityRole::PasswordInput
            | AccessibilityRole::SearchInput
            | AccessibilityRole::DateInput
            | AccessibilityRole::DateTimeInput
            | AccessibilityRole::WeekInput
            | AccessibilityRole::MonthInput
            | AccessibilityRole::TimeInput
            | AccessibilityRole::EmailInput
            | AccessibilityRole::NumberInput
            | AccessibilityRole::PhoneNumberInput
            | AccessibilityRole::UrlInput
            | AccessibilityRole::Terminal
    )
}

/// Class name of a text field whose app shows the soft keyboard itself (see
/// `AccessibilityExt::a11y_app_keyboard`).
pub const APP_KEYBOARD_CLASS: &str = "freya:app-keyboard";

/// Whether the platform keyboard should show for `node`: a text field that
/// doesn't show its own.
pub fn wants_platform_keyboard(node: &accesskit::Node) -> bool {
    is_ime_role(node.role()) && node.class_name() != Some(APP_KEYBOARD_CLASS)
}
