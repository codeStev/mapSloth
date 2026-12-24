//! Typed identifiers. Values come from the application's `IdGenerator` port,
//! so the domain stays deterministic and free of random number generation.

macro_rules! id_type {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(pub u128);
    };
}

id_type!(
    /// Identifies a scene (a map).
    SceneId
);
id_type!(
    /// Identifies a category within a map collection.
    CategoryId
);
id_type!(
    /// Identifies a layer within a scene.
    LayerId
);
id_type!(
    /// Identifies a placed object within a scene.
    ObjectId
);
id_type!(
    /// Identifies a floor fill within a scene.
    FillId
);
id_type!(
    /// Identifies a paint sheet on a layer (ADR-0056).
    PaintId
);
id_type!(
    /// Identifies a wall within a scene.
    WallId
);
id_type!(
    /// Identifies a door (or window) within a scene.
    DoorId
);
id_type!(
    /// Identifies a light within a scene.
    LightId
);
id_type!(
    /// Identifies a keyed note within a scene.
    NoteId
);
id_type!(
    /// Identifies a fluid area (water, lava, …) within a scene.
    FluidId
);
id_type!(
    /// Identifies a path (road, river bank, trail) within a scene.
    PathId
);
id_type!(
    /// Identifies a portal (stairs, teleporter, map link) within a scene.
    PortalId
);
id_type!(
    /// Identifies a portal's anchor; other maps link to it by this id.
    AnchorId
);
id_type!(
    /// Identifies a level (floor) of a map.
    LevelId
);
