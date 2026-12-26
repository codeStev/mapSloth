//! Print writers (ADR-0091): write a laid-out print to a file.

use std::path::Path;

use mapsloth_application::{
    print::{bake::PageImages, model::Page},
    progress::Progress,
};

use crate::{ExportError, export::make_folder_of};

/// Writes the pages of a print (from `mapsloth_application::print`) to a
/// file, e.g. a PDF. It draws what the pages hold and decides nothing;
/// map parts are baked on request through `images`, one at a time.
/// Named `*PrintWriter`.
pub trait PrintWriter: Send + Sync {
    /// Display name, e.g. `PDF`.
    fn name(&self) -> &str;

    /// File extension, without the dot.
    fn extension(&self) -> &str;

    /// Writes `pages` to `path`, calling `progress(done, total)` after
    /// each page; stopped by it, `path` stays as it was. The folder is there ([`write_print`] makes it).
    fn write(
        &self,
        pages: &[Page],
        images: &dyn PageImages,
        path: &Path,
        progress: &mut Progress<'_>,
    ) -> Result<(), ExportError>;
}

/// Writes `pages` to `path` with `writer` ([`PrintWriter::write`]), making
/// the folder if it isn't there. Replaces what is there: ask first.
pub fn write_print(
    writer: &dyn PrintWriter,
    pages: &[Page],
    images: &dyn PageImages,
    path: &Path,
    progress: &mut Progress<'_>,
) -> Result<(), ExportError> {
    make_folder_of(path)?;
    writer.write(pages, images, path, progress)
}
