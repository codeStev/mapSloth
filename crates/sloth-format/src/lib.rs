//! Shared kernel of the TTRPG suite: .slothmap/.slothpack DTOs, schema versioning and lossless extensions.
//!
//! The DTOs mirror `TTRPG_FORMAT_SPEC.md` (with `.slothmap` for `.mapx`,
//! ADR-0003). Every struct keeps fields it doesn't know in `extra`, so a
//! read/write round trip loses nothing (ADR-0005, ADR-0020).

pub mod base64;
pub mod collection;
pub mod container;
pub mod error;
pub mod map;
pub mod pack;
pub mod packed;
#[cfg(any(test, feature = "test-support"))]
pub mod testing;
pub mod version;

pub use collection::{
    CategoryDto, CollectionDocument, MapRefDto, read_collection, read_collection_file,
    write_collection, write_collection_file,
};
pub use container::{read_map, read_map_file, write_map, write_map_file};
pub use error::FormatError;
pub use map::{
    BlocksDto, BoundsDto, DoorDto, FillDto, FlowDto, FluidDto, GridDto, LayerDto, LevelDto,
    LightDto, MapDocument, NoteDto, ObjectDto, PaintDto, PathDto, PortalDto, PortalEndDto,
    TerrainDto, WallDto,
};
pub use pack::{
    PackAllowsDto, PackAssetDto, PackAuthorDto, PackDocument, PackEntry, PackLicenseDto,
    PackOriginDto, read_pack, write_pack_file,
};
pub use packed::{pack_collection_file, packed_name, unpack_collection_file};
pub use version::SCHEMA_VERSION;
