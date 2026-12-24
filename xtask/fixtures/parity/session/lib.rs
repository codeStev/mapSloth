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

pub enum Event {
    /// The map was saved.
    Saved(String),
}

impl Session {
    pub fn new() -> Self {
        Self::default()
    }

    /// Asks for the marks itself.
    pub fn everything(&self) -> Vec<Mark> {
        self.marks()
    }

    pub fn marks(&self) -> Vec<Mark> {
        Vec::new()
    }

    pub fn title(&self) -> String {
        String::new()
    }
}
