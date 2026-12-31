//! MUI (`.mui` / `.crm`) side of `mikasa format`. The formatter itself lives
//! in [`mui_syntax::format`].

/// True for a path this formatter handles: `.mui`, a `.mika` that is a
/// MocidaUI document, or the retired `.crm`.
pub fn is_formattable(path: &str) -> bool {
    crate::transpiler::ui::is_mui_file(path)
}

/// Format a MUI document, or explain why it must stay untouched.
pub fn format_mui(src: &str) -> Result<String, mui_syntax::format::FormatError> {
    mui_syntax::format::format(src)
}
