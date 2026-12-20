pub enum Intent {
    /// Opens it.
    Open(String),
    Pick {
        index: usize,
    },
    Undo,
}

pub struct Row {
    pub label: String,
    pub shown: bool,
}

/// Filled in by the UI, not read.
pub struct SendForm {
    pub name: String,
}
