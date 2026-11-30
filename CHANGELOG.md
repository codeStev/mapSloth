# Changelog

All notable changes to MapSloth. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/); versions follow [Semantic Versioning](https://semver.org/). Details on every feature are in the [user guide](docs/user-guide.md).

## [Unreleased]
The first version (v0.1.0, internal).

### Added
- **Asset library:** Dungeondraft packs and folders of images are indexed in place (nothing copied), with full-text search ranked by relevance and browsing by category, pack, tag set and tag. Pack authors' reading wishes are shown before importing. Missing assets show as placeholders.
- **Maps:** the `.slothmap` format (assets referenced, never bundled), levels with their own art, free layers with roles (Floor, Objects, Overhead, GM), square and hex grids, map resizing, undo and redo for every change, copy and paste between maps, autosave with recovery after a crash.
- **Tools:** Select, Pan, Place, Scatter, Stamp (prefabs), Break, Fill, Terrain (splat painting with texture or colour slots, paint sheets on layers), Liquid, Path, Wall (textured walls, Wall check), Door, Portal (stairs between levels, links to other maps), Light and Note.
- **View:** light and vision previews, the levels below the current one, editor marks that can be hidden.
- **Dungeondraft maps:** open `.dungeondraft_map` files with their levels, layers, objects, floors, walls, doors, roofs, terrain, water and lights.
- **Export:** Foundry VTT v14 scenes with Scene Levels, Universal VTT (`.dd2vtt`, also for Roll20) and PNG, baked at 50 to 256 px per cell; exports ask before replacing any file they write.
- **AI assistants:** an MCP server (opt-in, local only) that lets assistants read and edit the whole map, with guided prompts, and a stdio bridge (`--mcp-stdio`).
- **Packages:** Linux AppImage and Windows zip.
