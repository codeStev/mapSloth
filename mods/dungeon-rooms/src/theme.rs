//! What kind of place a dungeon is: its rooms, doors, lights and furniture.
//! Furniture and textures are looked up by name in the user's library.

/// A dungeon's kind.
pub struct Theme {
    pub name: &'static str,
    pub layout: Layout,
    /// Looked for if the user chose no texture.
    pub floor: Words,
    pub wall: Words,
    pub lamp: Option<Lamp>,
    pub hall: Purpose,
    pub rooms: &'static [Purpose],
    pub secret: Purpose,
    /// Of the cells in a cell block.
    pub cell: Purpose,
}

/// Words to look for, the best first; the first with results counts.
pub type Words = &'static [&'static str];

/// What a room is for: the furniture in it.
pub type Purpose = &'static [Piece];

#[derive(Clone, Copy)]
pub struct Layout {
    /// The shares of rooms with cut corners and of round ones, 0 to 1.
    pub cut_corners: f64,
    pub round: f64,
    /// At least this share has fallen in.
    pub crumbled: f64,
    /// The share of square rooms with niches along their walls.
    pub niches: f64,
    /// The share of rooms that are blocks of cells.
    pub cell_blocks: f64,
    /// Corridors wind and have rough walls: tunnels.
    pub tunnels: bool,
    pub doors: Doors,
    /// A lamp in the corridors every so many cells; 0: none.
    pub corridor_lamps: usize,
}

/// The shares of openings, 0 to 1; the rest are closed doors.
#[derive(Clone, Copy)]
pub struct Doors {
    pub arch: f64,
    pub portcullis: f64,
    pub open: f64,
    /// Of the doors to rooms at the end of a way.
    pub locked: f64,
}

pub struct Lamp {
    pub words: Words,
    pub color: Rgb,
    /// Radius in cells.
    pub bright: f64,
    pub dim: f64,
}

pub type Rgb = (u8, u8, u8);

pub struct Piece {
    pub words: Words,
    pub place: Place,
    /// Larger ones are made smaller, in cells.
    pub largest: f64,
    /// For assets with parts that take a colour.
    pub color: Rgb,
}

#[derive(Clone, Copy)]
pub enum Place {
    Middle,
    /// In rows that fill the room.
    Rows,
    /// In all four corners.
    Corners,
    /// This many, with their backs to a wall.
    Wall(u32),
    /// This many, lying about.
    Around(u32),
}

use Place::{Around, Corners, Middle, Rows, Wall};

const STONE: Rgb = (134, 130, 124);
const WOOD: Rgb = (112, 78, 48);
const IRON: Rgb = (92, 94, 100);
const BONE: Rgb = (214, 204, 180);
const CLOTH: Rgb = (120, 60, 50);

const fn piece(words: Words, place: Place, largest: f64, color: Rgb) -> Piece {
    Piece {
        words,
        place,
        largest,
        color,
    }
}

const TREASURE: Purpose = &[
    piece(&["chest", "coffer"], Middle, 1.5, WOOD),
    piece(&["coins", "coin", "gold"], Around(2), 1.0, (214, 170, 60)),
];

const PLAIN: Theme = Theme {
    name: "Plain",
    layout: Layout {
        cut_corners: 0.2,
        round: 0.2,
        crumbled: 0.0,
        niches: 0.0,
        cell_blocks: 0.0,
        tunnels: false,
        doors: Doors {
            arch: 0.36,
            portcullis: 0.08,
            open: 0.1,
            locked: 0.3,
        },
        corridor_lamps: 0,
    },
    floor: &[],
    wall: &[],
    lamp: None,
    hall: &[],
    rooms: &[],
    secret: &[],
    cell: &[],
};

const CRYPT: Theme = Theme {
    name: "Crypt",
    layout: Layout {
        cut_corners: 0.3,
        round: 0.05,
        crumbled: 0.0,
        niches: 0.6,
        cell_blocks: 0.0,
        tunnels: false,
        doors: Doors {
            arch: 0.45,
            portcullis: 0.05,
            open: 0.05,
            locked: 0.35,
        },
        corridor_lamps: 0,
    },
    floor: &["stone floor", "flagstone", "stone tiles", "stone"],
    wall: &["stone wall", "stone", "brick"],
    lamp: Some(Lamp {
        words: &["candelabra", "candle", "brazier"],
        color: (150, 185, 235),
        bright: 1.5,
        dim: 4.0,
    }),
    hall: &[
        piece(&["sarcophagus", "tomb", "coffin"], Middle, 3.0, STONE),
        piece(&["statue", "pillar", "column"], Corners, 1.5, STONE),
        piece(&["urn", "vase"], Wall(4), 1.0, STONE),
    ],
    rooms: &[
        &[
            piece(&["sarcophagus", "coffin", "tomb"], Rows, 2.0, STONE),
            piece(&["cobweb", "web"], Around(1), 1.0, BONE),
        ],
        &[
            piece(&["bones", "bone", "skeleton"], Wall(4), 1.0, BONE),
            piece(&["skull"], Around(3), 0.6, BONE),
            piece(&["urn", "vase"], Wall(3), 1.0, STONE),
        ],
        &[
            piece(&["altar", "shrine"], Wall(1), 2.5, STONE),
            piece(&["statue", "pillar", "column"], Corners, 1.0, STONE),
        ],
    ],
    secret: TREASURE,
    cell: &[],
};

const PRISON: Theme = Theme {
    name: "Prison",
    layout: Layout {
        cut_corners: 0.05,
        round: 0.0,
        crumbled: 0.0,
        niches: 0.0,
        cell_blocks: 0.35,
        tunnels: false,
        doors: Doors {
            arch: 0.1,
            portcullis: 0.3,
            open: 0.05,
            locked: 0.6,
        },
        corridor_lamps: 12,
    },
    floor: &["stone floor", "cobblestone", "flagstone", "stone"],
    wall: &["brick", "stone wall", "stone"],
    lamp: Some(Lamp {
        words: &["torch", "sconce", "lantern"],
        color: (255, 170, 90),
        bright: 2.0,
        dim: 5.0,
    }),
    hall: &[
        piece(&["table"], Middle, 3.0, WOOD),
        piece(&["weapon rack", "armor stand"], Wall(2), 2.0, WOOD),
        piece(&["barrel"], Wall(2), 1.0, WOOD),
        piece(&["bench"], Wall(2), 2.0, WOOD),
    ],
    rooms: &[
        &[
            piece(&["table"], Middle, 2.0, WOOD),
            piece(&["weapon rack", "shelf"], Wall(1), 2.0, WOOD),
            piece(&["bed", "cot"], Wall(2), 2.0, CLOTH),
        ],
        &[
            piece(&["torture", "cage", "iron maiden"], Middle, 2.0, IRON),
            piece(&["shackles", "chains", "chain"], Wall(2), 1.0, IRON),
        ],
        &[
            piece(&["crate"], Wall(4), 1.5, WOOD),
            piece(&["barrel"], Wall(3), 1.0, WOOD),
            piece(&["sack"], Around(2), 1.0, CLOTH),
        ],
    ],
    secret: TREASURE,
    cell: &[
        piece(&["cot", "bedroll", "straw", "bed"], Wall(1), 1.5, CLOTH),
        piece(&["bucket", "shackles", "bones"], Around(1), 0.6, IRON),
    ],
};

const MINE: Theme = Theme {
    name: "Mine",
    layout: Layout {
        cut_corners: 0.0,
        round: 0.0,
        crumbled: 1.0,
        niches: 0.0,
        cell_blocks: 0.0,
        tunnels: true,
        doors: Doors {
            arch: 0.9,
            portcullis: 0.0,
            open: 0.0,
            locked: 0.1,
        },
        corridor_lamps: 8,
    },
    floor: &["dirt", "gravel", "rock", "earth"],
    wall: &["cave", "rock", "stone"],
    lamp: Some(Lamp {
        words: &["lantern", "torch"],
        color: (255, 200, 120),
        bright: 2.0,
        dim: 5.0,
    }),
    hall: &[
        piece(&["minecart", "mine cart", "cart"], Around(2), 2.0, WOOD),
        piece(&["crate"], Wall(3), 1.5, WOOD),
        piece(&["barrel"], Wall(2), 1.0, WOOD),
        piece(&["rubble", "rocks", "rock"], Around(3), 1.5, STONE),
    ],
    rooms: &[
        &[
            piece(&["ore", "crystal", "gem"], Around(3), 1.0, (90, 130, 150)),
            piece(&["rubble", "rocks", "rock"], Around(4), 1.5, STONE),
            piece(&["pickaxe", "shovel"], Around(1), 1.0, IRON),
        ],
        &[
            piece(&["campfire", "fire pit"], Middle, 1.5, WOOD),
            piece(&["bedroll", "tent"], Around(3), 2.0, CLOTH),
        ],
        &[
            piece(&["crate"], Wall(4), 1.5, WOOD),
            piece(&["barrel"], Wall(3), 1.0, WOOD),
            piece(&["minecart", "mine cart", "cart"], Around(1), 2.0, WOOD),
        ],
    ],
    secret: TREASURE,
    cell: &[],
};

pub static THEMES: [Theme; 4] = [PLAIN, CRYPT, PRISON, MINE];

impl Theme {
    /// All furniture there may be.
    pub fn pieces(&self) -> impl Iterator<Item = &'static Piece> {
        let purposes = [self.hall, self.secret, self.cell];
        let purposes = purposes.into_iter().chain(self.rooms.iter().copied());
        purposes.flat_map(|p: Purpose| p.iter())
    }
}
