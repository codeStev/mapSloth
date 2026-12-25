//! Finding and previewing assets.

use super::*;

#[tool_router(router = assets_router, vis = "pub(super)")]
impl MapSlothMcp {
    #[tool(
        description = "Search the asset library by name, tag or folder. Returns hashes to place, names, categories, packs, size in cells and whether the asset is colorable or hangs on walls."
    )]
    pub(super) async fn search_assets(
        &self,
        Parameters(p): Parameters<SearchAssets>,
    ) -> CallToolResult {
        self.on_main(move |cx| {
            let query = AssetQuery {
                text: p.query,
                category: p.category,
                pack: p.pack,
                tags: p.tags.unwrap_or_default(),
                offset: p.offset.unwrap_or(0),
                limit: p.limit.unwrap_or(20).min(100),
            };
            match cx.library.search(&query) {
                Ok(found) => ok(json!(
                    found
                        .iter()
                        .map(|a| {
                            let size = cx.assets.base_size(&a.hash);
                            json!({
                                "hash": a.hash.as_str(),
                                "name": a.name,
                                "category": a.category,
                                "pack": a.pack,
                                "size_cells": [size.x, size.y],
                                "colorable": a.colorable,
                                "tintable": a.tintable,
                                "wall_mounted": a.wall_mounted,
                            })
                        })
                        .collect::<Vec<_>>()
                )),
                Err(e) => fail(e.to_string()),
            }
        })
        .await
    }

    #[tool(
        description = "Where an asset is stored on disk: per pack it is in, the pack (id and name), the file and, for an asset inside a pack file (e.g. a .dungeondraft_pack), its path in there."
    )]
    pub(super) async fn asset_location(
        &self,
        Parameters(p): Parameters<LocateAsset>,
    ) -> CallToolResult {
        let Some(hash) = ContentHash::parse(&p.asset) else {
            return fail(format!("not an asset hash: {}", p.asset));
        };
        self.on_main(move |cx| match cx.library.locations(&hash) {
            Ok(places) if places.is_empty() => {
                fail(format!("{} isn't in the asset library", hash.as_str()))
            }
            Ok(places) => ok(json!(
                places
                    .iter()
                    .map(|l| json!({
                        "pack": l.pack,
                        "pack_name": l.pack_name,
                        "file": l.file.to_string_lossy(),
                        "inside": l.inside,
                    }))
                    .collect::<Vec<_>>()
            )),
            Err(e) => fail(e.to_string()),
        })
        .await
    }

    #[tool(
        description = "Look at assets before using them: a small thumbnail per asset hash (at most 12), each after a line with its name."
    )]
    pub(super) async fn preview_assets(
        &self,
        Parameters(p): Parameters<PreviewAssets>,
    ) -> CallToolResult {
        const MAX_ASSETS: usize = 12;
        if p.assets.is_empty() || p.assets.len() > MAX_ASSETS {
            return fail(format!("give 1 to {MAX_ASSETS} asset hashes"));
        }
        let mut hashes = Vec::new();
        for text in &p.assets {
            match ContentHash::parse(text) {
                Some(h) => hashes.push(h),
                None => return fail(format!("not an asset hash: {text}")),
            }
        }
        let side = p.size.unwrap_or(128).clamp(16, 256);
        // Names come from the app's library; decoding happens off its thread.
        self.on_main_then(
            move |cx| {
                hashes
                    .into_iter()
                    .map(|h| (format!("{} ({})", asset_name(cx, &h), h.as_str()), h))
                    .collect::<Vec<_>>()
            },
            move |named, ports| {
                let images = ports.images.as_ref();
                let content = named
                    .into_iter()
                    .flat_map(|(label, hash)| {
                        let encoded = images
                            .decode(&hash, side)
                            .map_err(|e| e.to_string())
                            .and_then(|i| encode(&i, ImageFormat::Png).map_err(|e| e.to_string()));
                        match encoded {
                            Ok(bytes) => vec![
                                Content::text(label),
                                Content::image(base64(&bytes), "image/png"),
                            ],
                            Err(e) => vec![Content::text(format!("{label}: no image ({e})"))],
                        }
                    })
                    .collect();
                CallToolResult::success(content)
            },
        )
        .await
    }

    #[tool(
        description = "What the asset library holds: categories, packs and tag sets (e.g. furniture, flora) with counts, optionally for some search words. Give tag_set to list that set's tags. Use it before search_assets to learn which words, categories, packs and tags exist."
    )]
    pub(super) async fn asset_overview(
        &self,
        Parameters(p): Parameters<AssetOverview>,
    ) -> CallToolResult {
        self.on_main(move |cx| {
            let query = AssetQuery {
                text: p.query.unwrap_or_default(),
                category: p.category,
                ..AssetQuery::default()
            };
            let (facets, total) = match (cx.library.facets(&query), cx.library.count(&query)) {
                (Ok(f), Ok(n)) => (f, n),
                (Err(e), _) | (_, Err(e)) => return fail(e.to_string()),
            };
            if let Some(name) = p.tag_set {
                let Some(set) = facets
                    .tag_sets
                    .iter()
                    .find(|s| s.name.eq_ignore_ascii_case(name.trim()))
                else {
                    return fail(format!("no tag set named {name}"));
                };
                let mut tags: Vec<&FacetCount> = set.tags.iter().collect();
                tags.sort_by_key(|t| Reverse(t.count));
                let tags: Map<String, Value> = tags
                    .iter()
                    .map(|t| (t.value.clone(), json!(t.count)))
                    .collect();
                return ok(json!({ "tag_set": set.name, "tags": tags }));
            }
            let packs: Vec<Value> = facets
                .packs
                .iter()
                .map(|f| json!({ "id": f.value, "name": f.label, "count": f.count }))
                .collect();
            let categories: Map<String, Value> = facets
                .categories
                .iter()
                .map(|f| (f.value.clone(), json!(f.count)))
                .collect();
            let tag_sets: Map<String, Value> = facets
                .tag_sets
                .iter()
                .map(|set| (set.name.clone(), json!(set.count)))
                .collect();
            ok(json!({
                "assets": total,
                "categories": categories,
                "packs": packs,
                "tag_sets": tag_sets,
            }))
        })
        .await
    }
}
