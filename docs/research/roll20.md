# Roll20 export: feasibility (v0.2 research)

Date: 2026-11-10

## Question
Does MapSloth need its own Roll20 exporter, and if so, how would maps with walls, doors and lights get into Roll20?

## Findings
- **Roll20 imports Universal VTT files natively.** In the Page Menu: *Create Page → Upload Background*, then drop a `.uvtt`, `.dd2vtt` or `.df2vtt` file. Roll20 creates a page with the image on the Map layer and walls, doors, windows and lights on the Dynamic Lighting layer, as normal editable Roll20 objects. ([Roll20 help: UVTT support](https://help.roll20.net/hc/en-us/articles/41643201127831-Universal-Virtual-Tabletop-UVTT-Support), [Czepeku: how to use UVTT files in Roll20](https://www.czepeku.com/blog/how-to-use-uvtt-files-in-roll20), [Roll20 blog](https://blog.roll20.net/posts/czepeku-uvtt-maps/))
- Anyone can upload; Dynamic Lighting (walls, doors, lights) needs a Roll20 subscription (Plus or higher). Without one, only the image is shown.
- Before the built-in import, the community API script *UniversalVTTImporter* did the same (Pro only); it is no longer needed. ([Roll20 wiki: UVTT](https://wiki.roll20.net/Uvtt))
- Roll20 has no documented public API for creating pages from outside; a direct exporter would have to target an undocumented format or the API sandbox.

## Conclusion
No separate Roll20 exporter: MapSloth's **Universal VTT export (`.dd2vtt`, M5) is the Roll20 path**. Remaining work is quality, not a new format:
- **File size:** the image is embedded as base64 PNG; large or noisy maps reach 15–20 MB. Roll20's upload limit isn't documented in the sources above, so a smaller encoding (WebP) or a lower default resolution (Roll20 uses 70 px per cell) is worth doing.
- **Windows:** MapSloth exports windows only as gaps in line of sight (UVTT 0.3 has portals for doors, nothing for windows). How Roll20 recognizes windows in UVTT files isn't documented; check with a real import.
- **Check with a real import** once someone with a subscription can test.
