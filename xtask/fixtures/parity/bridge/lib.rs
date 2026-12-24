//! A bridge that offers more than Kotlin uses.

pub struct View {
    pub top: u64,
    pub is_open: bool,
}

pub struct Dirs {
    pub data: String,
}

#[uniffi::export]
impl MapSloth {
    pub fn note_marks(&self) -> u32 {
        0
    }

    pub fn file_view(&self) -> View {
        View::default()
    }
}
