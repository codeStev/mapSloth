//! The map as a poster PDF (ADR-0091, ADR-0128).

use mapsloth_application::print::{
    bake::{PrintBaker, PrintLook},
    job::{self, LevelChoice, Role, Source},
    layout::{Flip, Grouping, LARGEST_CELL, PrintSettings, ResultSize, SMALLEST_CELL, Scale, plan},
    paper::{Orientation, PaperSize},
    sheets::SheetSettings,
    tone::ColourMode,
};

use super::*;

/// What the tool was asked for, read.
struct Asked {
    settings: PrintSettings,
    look: PrintLook,
    grouping: Grouping,
}

fn paper_named(name: &str) -> Result<PaperSize, String> {
    let plain = |s: &str| s.replace(' ', "").to_lowercase();
    PaperSize::PRESETS
        .into_iter()
        .find(|s| plain(&s.name()) == plain(name))
        .ok_or_else(|| {
            let names: Vec<String> = PaperSize::PRESETS.iter().map(|s| s.name()).collect();
            format!("no paper named {name}; use one of {}", names.join(", "))
        })
}

fn within(what: &str, value: Option<f64>, start: f64, min: f64, max: f64) -> Result<f64, String> {
    let value = value.unwrap_or(start);
    if (min..=max).contains(&value) {
        Ok(value)
    } else {
        Err(format!("{what} must be {min} to {max}"))
    }
}

fn asked(p: &PrintMap) -> Result<Asked, String> {
    let start = SheetSettings::default();
    let scale = match (p.fit.unwrap_or(false), p.square_mm) {
        (true, Some(_)) => return Err("give either fit or square_mm".into()),
        (true, None) => Scale::Fit,
        (false, None) => Scale::default(),
        (false, Some(mm)) => Scale::Cell(within(
            "square_mm",
            Some(mm),
            mm,
            SMALLEST_CELL,
            LARGEST_CELL,
        )?),
    };
    let result = match &p.poster {
        None => ResultSize::default(),
        Some(name) => ResultSize::Paper(paper_named(name)?, Orientation::Auto),
    };
    let piece = match &p.paper {
        None => start.piece,
        Some(name) => paper_named(name)?.paper(),
    };
    let colour = match p.colour.as_deref() {
        None | Some("colour" | "color") => ColourMode::Colour,
        Some("greyscale" | "grayscale") => ColourMode::Greyscale,
        Some("ink_saving") => ColourMode::InkSaving,
        Some(_) => return Err("colour is one of colour, greyscale or ink_saving".into()),
    };
    let dpi = p.dpi.unwrap_or(300);
    if ![150, 200, 300].contains(&dpi) {
        return Err("dpi is one of 150, 200 or 300".into());
    }
    Ok(Asked {
        settings: PrintSettings {
            result,
            scale,
            sheets: SheetSettings {
                piece,
                margin: within("margin_mm", p.margin_mm, start.margin, 0.0, 25.0)?,
                overlap: within("glue_mm", p.glue_mm, start.overlap, 3.0, 40.0)?,
                ..start
            },
            flip: if p.flip_short_edge.unwrap_or(false) {
                Flip::ShortEdge
            } else {
                Flip::LongEdge
            },
            names: p.names.unwrap_or(true),
            ..PrintSettings::default()
        },
        look: PrintLook {
            dpi,
            grid: p.grid.unwrap_or(true),
            colour,
            wall_lines: p.wall_lines.unwrap_or(false),
        },
        grouping: if p.separate.unwrap_or(false) {
            Grouping::Separately
        } else {
            Grouping::Together
        },
    })
}

/// The levels asked for in `scene`, each once; without any, the current
/// one on the front.
fn choices(scene: &Scene, levels: Option<&[PrintLevel]>) -> Result<Vec<LevelChoice>, String> {
    let choice = |level, role, roof| LevelChoice {
        source: Source::Open,
        level,
        role,
        roof,
    };
    let Some(levels) = levels.filter(|l| !l.is_empty()) else {
        return Ok(vec![choice(scene.level.id, Role::Front, false)]);
    };
    let mut chosen: Vec<LevelChoice> = Vec::new();
    for l in levels {
        let id =
            level_named(scene, &l.level).ok_or_else(|| format!("no level named {}", l.level))?;
        if chosen.iter().any(|c| c.level == id) {
            return Err(format!("{} is listed twice", l.level));
        }
        let role = match l.side.as_deref() {
            None | Some("front") => Role::Front,
            Some("back") => Role::Back,
            Some("overlay") if job::level_below(scene, id).is_none() => {
                return Err(format!(
                    "{} has no level below it to lie on as an overlay",
                    l.level
                ));
            }
            Some("overlay") => Role::Overlay,
            Some(_) => return Err("side is one of front, back or overlay".into()),
        };
        let roof = l.roof_overlay.unwrap_or(false);
        if roof && !job::has_roof(scene, id) {
            return Err(format!(
                "{} has no roof (nothing on an Overhead layer)",
                l.level
            ));
        }
        chosen.push(choice(id, role, roof));
    }
    Ok(chosen)
}

#[tool_router(router = print_router, vis = "pub(super)")]
impl MapSlothMcp {
    #[tool(
        description = "Write the map as a poster PDF for printing on paper: at one inch a square by default, split into sheets with glue strips and a cover page showing how they go together. A clean player copy: no GM layers, darkness or notes. Writes only the file (absolute path ending in .pdf); the user prints it, at 100 % (actual size). The result says how many sheets it takes: tell the user. Never replaces an existing file unless overwrite is true; ask the user first."
    )]
    pub(super) async fn print_map(&self, Parameters(p): Parameters<PrintMap>) -> CallToolResult {
        let path = match map_file(&p.path, self.ports.printer.extension()) {
            Ok(path) => path,
            Err(e) => return fail(e),
        };
        if path.exists() && !p.overwrite.unwrap_or(false) {
            return fail(format!(
                "{} exists; ask the user, then pass overwrite: true",
                path.display()
            ));
        }
        let asked = match asked(&p) {
            Ok(asked) => asked,
            Err(e) => return fail(e),
        };
        self.on_main_then(
            move |cx| {
                let scene = cx.editor.scene();
                let choices = choices(scene, p.levels.as_deref())?;
                Ok((scene.clone(), AssetFacts::of(scene, cx.assets), choices))
            },
            move |picked: Result<_, String>, ports| {
                let written = picked.and_then(|(scene, facts, choices)| {
                    write(&scene, &facts, &choices, &asked, ports, &path)
                });
                match written {
                    Ok(report) => ok(report),
                    Err(e) => fail(e),
                }
            },
        )
        .await
    }
}

/// Lays the print out and writes it to `path`; says what it takes.
fn write(
    scene: &Scene,
    facts: &AssetFacts,
    choices: &[LevelChoice],
    asked: &Asked,
    ports: &Ports,
    path: &Path,
) -> Result<Value, String> {
    let images = ports.images.as_ref();
    let prepared = job::prepare(scene, None, choices, asked.grouping, facts, images);
    let plan = plan(&prepared.job, &asked.settings).map_err(|e| e.to_string())?;
    let mut baker = PrintBaker::new(facts, images, asked.look);
    for l in prepared.levels {
        if l.overlay {
            baker.add_overlay(l.key, l.scene);
        } else {
            baker.add_level(l.key, l.scene);
        }
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("could not create {}: {e}", dir.display()))?;
    }
    let pages = plan.pages();
    ports
        .printer
        .write(&pages, &baker, path, &mut |_, _| {})
        .map_err(|e| e.to_string())?;
    let posters: Vec<Value> = plan
        .posters
        .iter()
        .map(|p| {
            json!({
                "size": p.result_name,
                "size_mm": [p.result.width.round(), p.result.height.round()],
                "sheets": p.grid.sheets.len(),
                "both_sides": p.duplex(),
                "square_mm": (p.cell() * 100.0).round() / 100.0,
            })
        })
        .collect();
    let missing = baker.missing();
    Ok(json!({
        "file": path,
        "posters": posters,
        "sheets": plan.sheets(),
        "pages": pages.len(),
        "print_both_sides": plan.duplex(),
        "missing_assets": missing.iter().map(ContentHash::as_str).collect::<Vec<_>>(),
    }))
}
