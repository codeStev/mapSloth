//! A stand-in for `rfd` on Android (spike only): no native dialogs there.
//! File pickers answer from the shared folder `Documents/MapSloth`;
//! message dialogs are logged and answered with Yes / Ok.

use std::path::{Path, PathBuf};

/// Where maps and packs are on the device.
pub const SHARED: &str = "/storage/emulated/0/Documents/MapSloth";

#[derive(Debug, Default, Clone)]
pub struct FileDialog {
    title: String,
    file_name: Option<String>,
    extensions: Vec<String>,
    directory: Option<PathBuf>,
}

impl FileDialog {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn set_title(mut self, title: impl Into<String>) -> Self {
        self.title = title.into();
        self
    }
    pub fn set_file_name(mut self, name: impl Into<String>) -> Self {
        self.file_name = Some(name.into());
        self
    }
    pub fn set_directory<P: AsRef<Path>>(mut self, path: P) -> Self {
        self.directory = Some(path.as_ref().to_path_buf());
        self
    }
    pub fn add_filter(mut self, _name: impl Into<String>, extensions: &[impl ToString]) -> Self {
        self.extensions
            .extend(extensions.iter().map(|e| e.to_string().to_lowercase()));
        self
    }

    fn matching(&self, dir: &Path) -> Vec<PathBuf> {
        let mut found: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(dir)
            .map(|d| {
                d.filter_map(Result::ok)
                    .map(|e| e.path())
                    .filter(|p| p.is_file())
                    .filter(|p| {
                        self.extensions.is_empty()
                            || p.extension().is_some_and(|x| {
                                self.extensions
                                    .contains(&x.to_string_lossy().to_lowercase())
                            })
                    })
                    .map(|p| {
                        let t = p
                            .metadata()
                            .and_then(|m| m.modified())
                            .unwrap_or(std::time::UNIX_EPOCH);
                        (t, p)
                    })
                    .collect()
            })
            .unwrap_or_default();
        // Newest first.
        found.sort_by(|a, b| b.0.cmp(&a.0));
        found.into_iter().map(|(_, p)| p).collect()
    }

    /// The newest matching file in the shared folder.
    pub fn pick_file(self) -> Option<PathBuf> {
        let picked = self.matching(Path::new(SHARED)).into_iter().next();
        log::info!("pick_file “{}” {:?} → {picked:?}", self.title, self.extensions);
        picked
    }
    /// Every matching file in `Documents/MapSloth/packs`.
    pub fn pick_files(self) -> Option<Vec<PathBuf>> {
        let picked = self.matching(&Path::new(SHARED).join("packs"));
        log::info!("pick_files “{}” {:?} → {picked:?}", self.title, self.extensions);
        (!picked.is_empty()).then_some(picked)
    }
    /// `Documents/MapSloth/packs`.
    pub fn pick_folder(self) -> Option<PathBuf> {
        let picked = Path::new(SHARED).join("packs");
        log::info!("pick_folder “{}” → {}", self.title, picked.display());
        Some(picked)
    }
    /// The file name asked for, in the shared folder.
    pub fn save_file(self) -> Option<PathBuf> {
        let name = self.file_name.clone().unwrap_or_else(|| "map".into());
        let mut path = Path::new(SHARED).join(name);
        if path.extension().is_none()
            && let Some(ext) = self.extensions.first()
        {
            path.set_extension(ext);
        }
        log::info!("save_file “{}” → {}", self.title, path.display());
        Some(path)
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum MessageLevel {
    #[default]
    Info,
    Warning,
    Error,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub enum MessageButtons {
    #[default]
    Ok,
    OkCancel,
    YesNo,
    YesNoCancel,
    OkCustom(String),
    OkCancelCustom(String, String),
    YesNoCancelCustom(String, String, String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MessageDialogResult {
    Yes,
    No,
    Ok,
    Cancel,
    Custom(String),
}

#[derive(Debug, Default, Clone)]
pub struct MessageDialog {
    level: MessageLevel,
    title: String,
    description: String,
    buttons: MessageButtons,
}

impl MessageDialog {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn set_level(mut self, level: MessageLevel) -> Self {
        self.level = level;
        self
    }
    pub fn set_title(mut self, title: impl Into<String>) -> Self {
        self.title = title.into();
        self
    }
    pub fn set_description(mut self, text: impl Into<String>) -> Self {
        self.description = text.into();
        self
    }
    pub fn set_buttons(mut self, buttons: MessageButtons) -> Self {
        self.buttons = buttons;
        self
    }
    /// Logged, answered with Yes / Ok (the first custom button).
    pub fn show(self) -> MessageDialogResult {
        let answer = match &self.buttons {
            MessageButtons::Ok | MessageButtons::OkCancel => MessageDialogResult::Ok,
            MessageButtons::YesNo | MessageButtons::YesNoCancel => MessageDialogResult::Yes,
            MessageButtons::OkCustom(ok)
            | MessageButtons::OkCancelCustom(ok, _)
            | MessageButtons::YesNoCancelCustom(ok, _, _) => MessageDialogResult::Custom(ok.clone()),
        };
        log::warn!(
            "dialog ({:?}) “{}”: {} → {answer:?}",
            self.level,
            self.title,
            self.description
        );
        answer
    }
}
