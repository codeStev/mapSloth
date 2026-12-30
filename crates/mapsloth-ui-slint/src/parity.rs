//! UI parity, compile-time half (ADR-0099): every intent, event and
//! view-state field of the session is handled here without wildcards,
//! naming where the desktop does it. A new intent, event or field fails
//! the desktop's test build until the desktop handles it (and the scan in
//! `xtask parity` finds it used). Left out with `MAPSLOTH_PARITY=warn`
//! (`cargo xtask check --parity=warn`, never in CI).

#![allow(dead_code)]

use mapsloth_session::*;

/// Where the desktop sends each intent.
fn intent(intent: &Intent) -> &'static str {
    match intent {
        Intent::NewMap(..) => "files.rs",
        Intent::OpenMap => "files.rs",
        Intent::SaveMap => "files.rs",
        Intent::SaveMapAs => "files.rs",
        Intent::Close => "files.rs",
        Intent::NewCollection => "collection.rs",
        Intent::OpenCollection => "collection.rs",
        Intent::CloseCollection => "collection.rs",
        Intent::PickCollectionRow(..) => "collection.rs",
        Intent::FoldCollectionRow(..) => "collection.rs",
        Intent::NewMapInCollection { .. } => "collection.rs",
        Intent::AddMapsToCollection => "collection.rs",
        Intent::AddOpenMapToCollection => "collection.rs",
        Intent::AddCollectionCategory(..) => "collection.rs",
        Intent::RenameCollectionCategory(..) => "collection.rs",
        Intent::MoveInCollection(..) => "collection.rs",
        Intent::StepInCollection(..) => "collection.rs",
        Intent::RemoveFromCollection => "collection.rs",
        Intent::LocateCollectionMap => "collection.rs",
        Intent::PackCollection => "collection.rs",
        Intent::PackageCollection { .. } => "export.rs",
        Intent::InstallMod => "mods.rs",
        Intent::SwitchMod { .. } => "mods.rs",
        Intent::RemoveMod(..) => "mods.rs",
        Intent::StopActivity(..) => "activity.rs",
        Intent::RetryActivity(..) => "activity.rs",
        Intent::ActivitiesSeen => "activity.rs",
        Intent::ClearActivities => "activity.rs",
        Intent::OpenPackBuilder => "pack.rs",
        Intent::NewPack => "pack.rs",
        Intent::OpenPack => "pack.rs",
        Intent::AddPackImages => "pack.rs",
        Intent::AddPackFolder => "pack.rs",
        Intent::PickPackImage { .. } => "pack.rs",
        Intent::PickPackImages(..) => "pack.rs",
        Intent::SetPackForm(..) => "pack.rs",
        Intent::EditPackImages(..) => "pack.rs",
        Intent::SetPackTagSet { .. } => "pack.rs",
        Intent::SavePack { .. } => "pack.rs",
        Intent::SaveAllMaps => "collection.rs",
        Intent::OfferRecoveries => "autosave.rs",
        Intent::AutosaveTick => "autosave.rs",
        Intent::Answer(..) => "intents.rs",
        Intent::SelectTool(..) => "hosted.rs",
        Intent::ToolShortcut(..) => "hosted.rs",
        Intent::OpenPrefabTool => "hosted.rs",
        Intent::Pointer(..) => "hosted.rs",
        Intent::ToolKey(..) => "hosted.rs",
        Intent::ToolWheel { .. } => "hosted.rs",
        Intent::ToggleToolWheel(..) => "input.rs",
        Intent::Settle => "hosted.rs",
        Intent::PickColor(..) => "edit.rs",
        Intent::RecolorSelection(..) => "edit.rs",
        Intent::PickAsset(..) => "import.rs",
        Intent::SearchAssets(..) => "import.rs",
        Intent::LibraryForTool(..) => "import.rs",
        Intent::LibraryRecent(..) => "import.rs",
        Intent::PickFilter(..) => "browse.rs",
        Intent::ToggleFilter(..) => "browse.rs",
        Intent::ClearFilters => "browse.rs",
        Intent::DragAsset { .. } => "input.rs",
        Intent::DropAsset => "input.rs",
        Intent::RefreshStamps => "stamps.rs",
        Intent::SearchStamps(..) => "stamps.rs",
        Intent::SwitchLevel(..) => "layers.rs",
        Intent::AddLevel { .. } => "layers.rs",
        Intent::RemoveLevel => "layers.rs",
        Intent::RenameLevel(..) => "layers.rs",
        Intent::SetLevelHeights { .. } => "layers.rs",
        Intent::MoveSelectionToLevel(..) => "layers.rs",
        Intent::RemoveTerrain => "layers.rs",
        Intent::ToggleLayerVisible(..) => "layers.rs",
        Intent::ToggleLayerLocked(..) => "layers.rs",
        Intent::AddLayer => "layers.rs",
        Intent::RemoveLayer => "layers.rs",
        Intent::MoveLayer(..) => "layers.rs",
        Intent::RenameLayer(..) => "layers.rs",
        Intent::SetLayerKind(..) => "layers.rs",
        Intent::SetLayerOpacity(..) => "layers.rs",
        Intent::SetLayerTiles(..) => "layers.rs",
        Intent::MoveSelectionToLayer => "layers.rs",
        Intent::TargetLayer(..) => "layers.rs",
        Intent::Export { .. } => "export.rs",
        Intent::ImportPacks => "import.rs",
        Intent::ImportFolder => "import.rs",
        Intent::EnterPrint(..) => "print.rs",
        Intent::LeavePrint => "print.rs",
        Intent::PrintChanged(..) => "print.rs",
        Intent::SetPrintRole { .. } => "print.rs",
        Intent::SetPrintRoof { .. } => "print.rs",
        Intent::MovePrintLevel { .. } => "print.rs",
        Intent::TurnPrintLevel(..) => "print.rs",
        Intent::ArrangePrintLevels => "print.rs",
        Intent::PickPrintMap => "print.rs",
        Intent::DropPrintMap => "print.rs",
        Intent::SavePrint(..) => "print.rs",
        Intent::PrintNow { .. } => "print.rs",
        Intent::VttOpened(..) => "vtt.rs",
        Intent::VttTargetChanged(..) => "vtt.rs",
        Intent::VttRefresh => "vtt.rs",
        Intent::VttWorldPicked(..) => "vtt.rs",
        Intent::VttRowPicked { .. } => "vtt.rs",
        Intent::VttCreateFolder(..) => "vtt.rs",
        Intent::VttSend(..) => "vtt.rs",
        Intent::VttQuickSend { .. } => "vtt.rs",
        Intent::ConnOpened => "vtt.rs",
        Intent::ConnPicked { .. } => "vtt.rs",
        Intent::ConnAdd(..) => "vtt.rs",
        Intent::ConnRemove => "vtt.rs",
        Intent::ConnForgetKey => "vtt.rs",
        Intent::ConnCheck(..) => "vtt.rs",
        Intent::ConnApply(..) => "vtt.rs",
        Intent::Check { .. } => "checklist.rs",
        Intent::CheckAction(..) => "checklist.rs",
        Intent::PaletteOpened { .. } => "commands.rs",
        Intent::PaletteSearch(..) => "commands.rs",
        Intent::RunPaletteRow(..) => "commands.rs",
        Intent::RunCommand(..) => "mods.rs",
        Intent::ToggleService(..) => "services.rs",
        Intent::NextWallIssue => "wall.rs",
        Intent::FixOverlaps => "wall.rs",
        Intent::PortalChooseMap => "portal.rs",
        Intent::PortalLink(..) => "portal.rs",
        Intent::PortalFollow => "portal.rs",
        Intent::Poll => "intents.rs",
        Intent::PickPrefab(..) => "hosted.rs",
        Intent::Panel(..) => "hosted.rs",
        Intent::PanelNumber { .. } => "hosted.rs",
        Intent::Undo => "edit.rs",
        Intent::Redo => "edit.rs",
        Intent::Cancel => "edit.rs",
        Intent::SelectAll => "edit.rs",
        Intent::Delete => "edit.rs",
        Intent::Rotate(..) => "edit.rs",
        Intent::Scale(..) => "edit.rs",
        Intent::Nudge(..) => "edit.rs",
        Intent::Arrange(..) => "edit.rs",
        Intent::Copy { .. } => "edit.rs",
        Intent::Paste(..) => "edit.rs",
        Intent::ToggleSelected => "door.rs",
        Intent::ResizeLight(..) => "light.rs",
        Intent::SetGridKind(..) => "edit.rs",
        Intent::SetDarkness(..) => "edit.rs",
        Intent::ResizeMap { .. } => "edit.rs",
        Intent::FitView => "edit.rs",
        Intent::Pan(..) => "input.rs",
        Intent::Zoom { .. } => "input.rs",
    }
}

/// Where the desktop shows or answers each event.
fn event(event: &Event) -> &'static str {
    match event {
        Event::AskSaveChanges { .. } => "files.rs",
        Event::AskStopWork { .. } => "files.rs",
        Event::AskRemoveMod { .. } => "files.rs",
        Event::AskPath(..) => "files.rs",
        Event::AskRestore { .. } => "files.rs",
        Event::AskShrinkMap { .. } => "files.rs",
        Event::AskMods { .. } => "files.rs",
        Event::AskInstallMod { .. } => "files.rs",
        Event::AskMaps { .. } => "files.rs",
        Event::AskPacks { .. } => "files.rs",
        Event::AskImages { .. } => "files.rs",
        Event::AskImportRestricted { .. } => "files.rs",
        Event::LibraryImported => "files.rs",
        Event::ShowStamps(..) => "intents.rs",
        Event::AskUpdateScene { .. } => "files.rs",
        Event::AskReplaceScene { .. } => "files.rs",
        Event::FillSendFields { .. } => "files.rs",
        Event::CloseSendDialog => "files.rs",
        Event::SendTargetReset => "files.rs",
        Event::OpenVttConnections => "files.rs",
        Event::OpenSendDialog(..) => "files.rs",
        Event::WindowCommand(..) => "files.rs",
        Event::FolderCreated => "files.rs",
        Event::FillConnFields { .. } => "files.rs",
        Event::ConnKeyTaken => "files.rs",
        Event::AskReplaceFiles { .. } => "files.rs",
        Event::AskRemoveTerrain { .. } => "files.rs",
        Event::PreviewSound(..) => "files.rs",
        Event::PrintReady(..) => "intents.rs",
        Event::Error { .. } => "files.rs",
    }
}

/// Every field of [`CheckRow`] the desktop shows.
fn check_row(v: CheckRow) {
    let CheckRow {
        state,
        title,
        detail,
        action,
    } = v;
    let _ = (state, title, detail, action);
}

/// Every field of [`Command`] the desktop shows.
fn command(v: Command) {
    let Command {
        id,
        group,
        label,
        detail,
        enabled,
    } = v;
    let _ = (id, group, label, detail, enabled);
}

/// Every field of [`PaletteRow`] the desktop shows.
fn palette_row(v: PaletteRow) {
    let PaletteRow {
        head,
        group,
        label,
        detail,
    } = v;
    let _ = (head, group, label, detail);
}

/// Every field of [`LayerRow`] the desktop shows.
fn layer_row(v: LayerRow) {
    let LayerRow {
        id,
        name,
        role,
        count,
        visible,
        locked,
        target,
        tiles,
    } = v;
    let _ = (id, name, role, count, visible, locked, target, tiles);
}

/// Every field of [`ModRow`] the desktop shows.
fn mod_row(v: ModRow) {
    let ModRow {
        id,
        name,
        by,
        description,
        may,
        on,
        problem,
        log,
    } = v;
    let _ = (id, name, by, description, may, on, problem, log);
}

/// Every field of [`Activity`] the desktop shows.
fn activity(v: Activity) {
    let Activity {
        id,
        title,
        text,
        share,
        state,
        can_stop,
        can_retry,
        files,
    } = v;
    match state {
        ActivityState::Running
        | ActivityState::Stopping
        | ActivityState::Done
        | ActivityState::Failed
        | ActivityState::Stopped => {}
    }
    let _ = (id, title, text, share, can_stop, can_retry, files);
}

/// Every field of [`ActivitySummary`] the desktop shows.
fn activity_summary(v: ActivitySummary) {
    let ActivitySummary {
        text,
        share,
        state,
        fresh,
    } = v;
    let _ = (text, share, state, fresh);
}

/// Every field of [`PackView`] the desktop shows.
fn pack_view(v: PackView) {
    let PackView {
        form,
        rows,
        picked,
        categories,
        tag_sets,
        note,
        share,
        busy,
        unsaved,
    } = v;
    let _ = (
        form, rows, picked, categories, tag_sets, note, share, busy, unsaved,
    );
}

/// Every field of [`PackForm`] the desktop shows.
fn pack_form(v: PackForm) {
    let PackForm {
        name,
        version,
        author,
        license,
        license_url,
        commercial_maps,
        vtt_export_baked,
        embed_in_shared_files,
        redistribution,
    } = v;
    let _ = (
        name,
        version,
        author,
        license,
        license_url,
        commercial_maps,
        vtt_export_baked,
        embed_in_shared_files,
        redistribution,
    );
}

/// Every field of [`PackRow`] the desktop shows.
fn pack_row(v: PackRow) {
    let PackRow { name, meta, picked } = v;
    let _ = (name, meta, picked);
}

/// Every field of [`PackPicked`] the desktop shows.
fn pack_picked(v: PackPicked) {
    let PackPicked {
        count,
        name,
        category,
        tags,
        colorable,
        wall_mounted,
    } = v;
    let _ = (count, name, category, tags, colorable, wall_mounted);
}

/// Every field of [`PackTagSet`] the desktop shows.
fn pack_tag_set(v: PackTagSet) {
    let PackTagSet { name, tags } = v;
    let _ = (name, tags);
}

/// Every field of [`CollectionView`] the desktop shows.
fn collection_view(v: CollectionView) {
    let CollectionView {
        rows,
        picked,
        category_picked,
        movable,
        missing,
        categories,
        parent,
        unsaved,
    } = v;
    let _ = (
        rows,
        picked,
        category_picked,
        movable,
        missing,
        categories,
        parent,
        unsaved,
    );
}

/// Every field of [`CollectionRow`] the desktop shows.
fn collection_row(v: CollectionRow) {
    let CollectionRow {
        name,
        meta,
        depth,
        category,
        folded,
        current,
        picked,
        missing,
    } = v;
    let _ = (
        name, meta, depth, category, folded, current, picked, missing,
    );
}

/// Every field of [`LevelRow`] the desktop shows.
fn level_row(v: LevelRow) {
    let LevelRow {
        index,
        name,
        meta,
        current,
    } = v;
    let _ = (index, name, meta, current);
}

/// Every field of [`TargetLayer`] the desktop shows.
fn target_layer(v: TargetLayer) {
    let TargetLayer {
        id,
        name,
        locked,
        kind,
        opacity,
        tiles,
        tiles_possible,
        tiles_note,
    } = v;
    let _ = (
        id,
        name,
        locked,
        kind,
        opacity,
        tiles,
        tiles_possible,
        tiles_note,
    );
}

/// Every field of [`LevelFields`] the desktop shows.
fn level_fields(v: LevelFields) {
    let LevelFields {
        name,
        elevation,
        height,
        unit,
    } = v;
    let _ = (name, elevation, height, unit);
}

/// Every field of [`FileFilter`] the desktop shows.
fn file_filter(v: FileFilter) {
    let FileFilter { name, extensions } = v;
    let _ = (name, extensions);
}

/// Every field of [`FilterRow`] the desktop shows.
fn filter_row(v: FilterRow) {
    let FilterRow {
        depth,
        key,
        label,
        count,
        expandable,
        expanded,
        selected,
    } = v;
    let _ = (depth, key, label, count, expandable, expanded, selected);
}

/// Every field of [`NoteMark`] the desktop shows.
fn note_mark(v: NoteMark) {
    let NoteMark { at, key, selected } = v;
    let _ = (at, key, selected);
}

/// Every field of [`PortalMarker`] the desktop shows.
fn portal_marker(v: PortalMarker) {
    let PortalMarker {
        rect,
        label,
        selected,
    } = v;
    let _ = (rect, label, selected);
}

/// Every field of [`PortalView`] the desktop shows.
fn portal_view(v: PortalView) {
    let PortalView {
        markers,
        links,
        selected,
        target,
        link_choices,
    } = v;
    let _ = (markers, links, selected, target, link_choices);
}

/// Every field of [`PrintRow`] the desktop shows.
fn print_row(v: PrintRow) {
    let PrintRow {
        name,
        role,
        roles,
        roof,
        has_roof,
    } = v;
    let _ = (name, role, roles, roof, has_roof);
}

/// Every field of [`PrintFile`] the desktop hands on.
fn print_file(v: PrintFile) {
    let PrintFile {
        file,
        paper,
        two_sided,
        short_edge,
    } = v;
    let _ = (file, paper, two_sided, short_edge);
}

/// Every field of [`PrintPreview`] the desktop shows.
fn print_preview(v: PrintPreview) {
    let PrintPreview {
        summary,
        duplex,
        joined,
        joined_back,
        sheets,
        by_hand,
    } = v;
    let _ = (summary, duplex, joined, joined_back, sheets, by_hand);
}

/// Every field of [`Composed`] the desktop shows.
fn composed(v: Composed) {
    let Composed {
        title,
        paper,
        image,
        strokes,
        texts,
        places,
    } = v;
    let _ = (title, paper, image, strokes, texts, places);
}

/// Every field of [`PagePlace`] the desktop shows.
fn page_place(v: PagePlace) {
    let PagePlace {
        level,
        name,
        corner,
        size,
    } = v;
    let _ = (level, name, corner, size);
}

/// Every field of [`ServiceRow`] the desktop shows.
fn service_row(v: ServiceRow) {
    let ServiceRow { id, name, on } = v;
    let _ = (id, name, on);
}

/// Every field of [`Stamp`] the desktop shows.
fn stamp(v: Stamp) {
    let Stamp {
        key,
        name,
        contents,
    } = v;
    let _ = (key, name, contents);
}

/// Every field of [`ToolInfo`] the desktop shows.
fn tool_info(v: ToolInfo) {
    let ToolInfo {
        id,
        name,
        shortcut,
        group,
        icon,
        hint,
        touch_switch,
        asset_category,
        cursor,
        is_brush,
    } = v;
    let _ = (
        id,
        name,
        shortcut,
        group,
        icon,
        hint,
        touch_switch,
        asset_category,
        cursor,
        is_brush,
    );
}

/// Every field of [`ToolPanel`] the desktop shows.
fn tool_panel(v: ToolPanel) {
    let ToolPanel {
        tool,
        inspects,
        panel,
    } = v;
    let _ = (tool, inspects, panel);
}

/// Every field of [`VttView`] the desktop shows.
fn vtt_view(v: VttView) {
    let VttView {
        targets,
        busy,
        note,
        worlds,
        world,
        rows,
        row,
        plan,
        blocked,
    } = v;
    let _ = (targets, busy, note, worlds, world, rows, row, plan, blocked);
}

/// Every field of [`VttRow`] the desktop shows.
fn vtt_row(v: VttRow) {
    let VttRow {
        label,
        depth,
        folder,
        meta,
    } = v;
    let _ = (label, depth, folder, meta);
}

/// Every field of [`ConnView`] the desktop shows.
fn conn_view(v: ConnView) {
    let ConnView {
        names,
        index,
        kind,
        kept,
        note,
        busy,
    } = v;
    let _ = (names, index, kind, kept, note, busy);
}

/// Every field of [`NarrowDoor`] the desktop shows.
fn narrow_door(v: NarrowDoor) {
    let NarrowDoor {
        from,
        to,
        mid,
        label,
    } = v;
    let _ = (from, to, mid, label);
}

/// Every field of [`WallIssues`] the desktop shows.
fn wall_issues(v: WallIssues) {
    let WallIssues {
        overlaps,
        narrow,
        summary,
        current,
    } = v;
    let _ = (overlaps, narrow, summary, current);
}

/// Every field of [`ToolWheel`] the desktop shows.
fn tool_wheel(v: ToolWheel) {
    let ToolWheel {
        middle,
        radius,
        tool,
        tool_icon,
        entries,
    } = v;
    let _ = (middle, radius, tool, tool_icon, entries);
}

/// Every field of [`WheelEntry`] the desktop shows; `command` is what
/// picking it runs (the scenarios name it).
fn wheel_entry(v: WheelEntry) {
    let WheelEntry {
        command,
        label,
        icon,
        at,
        enabled,
        chosen,
    } = v;
    let _ = (command, label, icon, at, enabled, chosen);
}
