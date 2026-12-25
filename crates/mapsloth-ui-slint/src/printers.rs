//! Handing a print to a printer (ADR-0127): on Linux through CUPS'
//! commands (`lpstat`, `lp`), at its actual size and on the right paper;
//! or everywhere by opening the PDF in the system's viewer.

use std::{
    env, io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
};

use mapsloth_session::{PrintFile, app::Paper};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::{MainWindow, generated::PrintState};

/// The first entry of the printers' menu.
const VIEWER: &str = "PDF viewer";

/// Where prints wait for the printer: a folder of the user's own.
pub fn folder() -> PathBuf {
    let set = |name: &str| {
        env::var_os(name)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let cache = if cfg!(windows) {
        None
    } else {
        set("XDG_CACHE_HOME").or_else(|| set("HOME").map(|h| h.join(".cache")))
    };
    cache
        .unwrap_or_else(env::temp_dir)
        .join("mapsloth")
        .join("print")
}

/// Looks for printers in the background (network printers may take a
/// moment) and puts them into the panel's menu, the default one chosen.
pub fn look_up(ui: &MainWindow) {
    let weak = ui.as_weak();
    thread::spawn(move || {
        let (printers, default) = system_printers();
        let _ = weak.upgrade_in_event_loop(move |ui| {
            let p = ui.global::<PrintState>();
            let first = p.get_printers().row_count() <= 1;
            let chosen = default
                .and_then(|d| printers.iter().position(|p| *p == d))
                .map_or(usize::from(!printers.is_empty()), |i| i + 1);
            let rows: Vec<SharedString> = std::iter::once(VIEWER.into())
                .chain(printers.into_iter().map(SharedString::from))
                .collect();
            let count = rows.len();
            p.set_printers(ModelRc::new(VecModel::from(rows)));
            let kept = usize::try_from(p.get_printer()).is_ok_and(|i| i < count);
            if first || !kept {
                p.set_printer(i32::try_from(chosen).unwrap_or(0));
            }
        });
    });
}

/// Hands `print` to the printer chosen in the panel; says in the status
/// line how that went.
pub fn print(ui: &MainWindow, print: PrintFile) {
    let p = ui.global::<PrintState>();
    let printer = usize::try_from(p.get_printer())
        .ok()
        .filter(|i| *i > 0)
        .and_then(|i| p.get_printers().row_data(i));
    let weak = ui.as_weak();
    thread::spawn(move || {
        let message = match printer {
            Some(printer) => match submit(&print, &printer) {
                Ok(()) => format!("Sent to {printer}"),
                Err(e) => format!("Could not print on {printer}: {e}"),
            },
            None => match open(&print.file) {
                Ok(()) => "Opened in the PDF viewer: print it at 100 % (actual size)".into(),
                Err(e) => format!("Could not open {}: {e}", print.file.display()),
            },
        };
        let _ = weak.upgrade_in_event_loop(move |ui| {
            ui.global::<PrintState>().invoke_told(message.into());
        });
    });
}

/// The system's printers and the default one, as CUPS knows them; none
/// without CUPS.
fn system_printers() -> (Vec<String>, Option<String>) {
    if cfg!(windows) {
        return (Vec::new(), None);
    }
    let ask = |what: &str| {
        let answer = Command::new("lpstat")
            .arg(what)
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .output()
            .ok()
            .filter(|o| o.status.success())?;
        String::from_utf8(answer.stdout).ok()
    };
    let printers = ask("-e").map(|t| lines(&t)).unwrap_or_default();
    (printers, ask("-d").and_then(|t| default_of(&t)))
}

fn lines(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(String::from)
        .collect()
}

/// The printer named in `lpstat -d`'s answer.
fn default_of(answer: &str) -> Option<String> {
    let (_, name) = answer.trim().rsplit_once(": ")?;
    Some(name.to_string())
}

/// What `lp` is asked for: the PDF as it is, on its paper.
fn options(print: &PrintFile, printer: &str) -> Vec<String> {
    let sides = match (print.two_sided, print.short_edge) {
        (false, _) => "one-sided",
        (true, false) => "two-sided-long-edge",
        (true, true) => "two-sided-short-edge",
    };
    let title = print
        .file
        .file_stem()
        .map_or_else(|| "MapSloth".into(), |n| n.to_string_lossy());
    [
        "-d",
        printer,
        "-t",
        &title,
        "-o",
        "print-scaling=none",
        "-o",
        &format!("media={}", media(print.paper)),
        "-o",
        &format!("sides={sides}"),
        "--",
    ]
    .map(String::from)
    .to_vec()
}

/// `paper`'s name in CUPS.
fn media(paper: Paper) -> String {
    let known = [
        ("A3", 297.0, 420.0),
        ("A4", 210.0, 297.0),
        ("A5", 148.0, 210.0),
        ("Letter", 215.9, 279.4),
        ("Legal", 215.9, 355.6),
        ("Tabloid", 279.4, 431.8),
    ];
    known
        .iter()
        .find(|(_, w, h)| (paper.width - w).abs() < 1.0 && (paper.height - h).abs() < 1.0)
        .map_or_else(
            || format!("Custom.{:.0}x{:.0}mm", paper.width, paper.height),
            |(name, ..)| (*name).into(),
        )
}

fn submit(print: &PrintFile, printer: &str) -> Result<(), String> {
    let answer = Command::new("lp")
        .args(options(print, printer))
        .arg(&print.file)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    if answer.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&answer.stderr);
    Err(match said.trim() {
        "" => answer.status.to_string(),
        said => said.to_string(),
    })
}

/// Opens `file` with the system's application for it.
fn open(file: &Path) -> io::Result<()> {
    let opener = if cfg!(windows) {
        "explorer"
    } else {
        "xdg-open"
    };
    let status = Command::new(opener)
        .arg(file)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    // Explorer's exit code means nothing.
    if status.success() || cfg!(windows) {
        Ok(())
    } else {
        Err(io::Error::other("no application opens PDFs"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(paper: Paper, two_sided: bool, short_edge: bool) -> PrintFile {
        PrintFile {
            file: PathBuf::from("print").join("The Crypt.pdf"),
            paper,
            two_sided,
            short_edge,
        }
    }

    #[test]
    fn prints_go_out_at_their_actual_size_on_their_paper() {
        let a4 = file(Paper::new(210.0, 297.0), false, true);
        assert_eq!(
            options(&a4, "Office").join(" "),
            "-d Office -t The Crypt -o print-scaling=none -o media=A4 -o sides=one-sided --"
        );
        let own = file(Paper::new(200.0, 300.0), true, false);
        let own = options(&own, "Office").join(" ");
        assert!(own.contains("media=Custom.200x300mm"), "{own}");
        assert!(own.contains("sides=two-sided-long-edge"), "{own}");
        let short = options(&file(Paper::new(215.9, 279.4), true, true), "Office").join(" ");
        assert!(short.contains("media=Letter"), "{short}");
        assert!(short.contains("sides=two-sided-short-edge"), "{short}");
    }

    #[test]
    fn printers_are_read_from_cups_answers() {
        assert_eq!(
            lines("Office\nHall_Printer\n\n"),
            ["Office", "Hall_Printer"]
        );
        assert_eq!(
            default_of("system default destination: Office\n").as_deref(),
            Some("Office")
        );
        assert_eq!(default_of("no system default destination\n"), None);
    }

    /// Prints on the default CUPS printer, with `--ignored`: set one up
    /// that prints nowhere (`lpadmin -p Null -E -v file:///dev/null`).
    #[cfg(not(windows))]
    #[test]
    #[ignore = "prints"]
    fn cups_takes_a_print() {
        let (printers, default) = system_printers();
        let printer = default.unwrap();
        assert!(printers.contains(&printer));
        let dir = std::env::temp_dir().join("mapsloth-cups-test");
        std::fs::create_dir_all(&dir).unwrap();
        let mut print = file(Paper::new(210.0, 297.0), true, false);
        print.file = dir.join("Test print.pdf");
        std::fs::write(&print.file, b"%PDF-1.7\n").unwrap();
        submit(&print, &printer).unwrap();
        assert!(submit(&print, "no-such-printer").is_err());
    }
}
