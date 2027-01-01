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
    /// Of a cell block as a whole, and of each cell in it.
    pub cells: Purpose,
    pub cell: Purpose,
}

/// Words to look for, the best first; the first with results counts.
pub type Words = &'static [&'static str];

/// What a room is for.
pub struct Purpose {
    /// The title of its note.
    pub name: &'static str,
    /// What the GM's note may say, to start from.
    pub notes: &'static [&'static str],
    /// How much of its length and width a pool of water in the middle
    /// takes, 0 (none) to 1.
    pub pool: f64,
    /// The furniture in it.
    pub pieces: &'static [Piece],
}

/// Left as it is.
pub const NOTHING: Purpose = Purpose {
    name: "",
    notes: &[],
    pool: 0.0,
    pieces: &[],
};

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

const TREASURE: &[Piece] = &[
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
    hall: NOTHING,
    rooms: &[],
    secret: NOTHING,
    cells: NOTHING,
    cell: NOTHING,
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
    hall: Purpose {
        name: "Tomb of the founder",
        notes: &[
            "The one this crypt was built for lies here. Who still keeps watch, and what happens if the lid is moved?",
            "Everyone buried here was laid out around this place. The name on the tomb has been scratched out.",
        ],
        pool: 0.0,
        pieces: &[
            piece(&["sarcophagus", "tomb", "coffin"], Middle, 3.0, STONE),
            piece(&["statue", "pillar", "column"], Corners, 1.5, STONE),
            piece(&["urn", "vase"], Wall(4), 1.0, STONE),
        ],
    },
    rooms: &[
        Purpose {
            name: "Burial chamber",
            notes: &[
                "A family rests here. One of the graves was opened not long ago, from the inside.",
                "The dead lie undisturbed. Whoever takes something from them is followed.",
                "The names on the graves are all the same.",
            ],
            pool: 0.0,
            pieces: &[
                piece(&["sarcophagus", "coffin", "tomb"], Rows, 2.0, STONE),
                piece(&["cobweb", "web"], Around(1), 1.0, BONE),
            ],
        },
        Purpose {
            name: "Ossuary",
            notes: &[
                "Bones from older graves, stacked with care. Something rummages in them when nobody looks.",
                "The bones are sorted by kind, not by person. Some of them are fresh.",
                "Whoever speaks aloud in here hears an answer.",
            ],
            pool: 0.0,
            pieces: &[
                piece(&["bones", "bone", "skeleton"], Wall(4), 1.0, BONE),
                piece(&["skull"], Around(3), 0.6, BONE),
                piece(&["urn", "vase"], Wall(3), 1.0, STONE),
            ],
        },
        Purpose {
            name: "Chapel of rest",
            notes: &[
                "The dead were blessed here before the burial. The blessing still holds, as long as nobody sheds blood.",
                "Someone still leaves offerings. The last ones are a day old.",
                "A prayer said here is heard, though not by the one it was meant for.",
            ],
            pool: 0.0,
            pieces: &[
                piece(&["altar", "shrine"], Wall(1), 2.5, STONE),
                piece(&["statue", "pillar", "column"], Corners, 1.0, STONE),
            ],
        },
    ],
    secret: Purpose {
        name: "Hidden grave",
        notes: &[
            "Behind a secret door. Someone was buried here who was not to be found, along with what was theirs.",
        ],
        pool: 0.0,
        pieces: TREASURE,
    },
    cells: NOTHING,
    cell: NOTHING,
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
    hall: Purpose {
        name: "Guard room",
        notes: &[
            "The guards on duty wait here, and whoever wants to get to the cells has to pass them. They change at dusk and at dawn.",
            "The keys are kept here, and the list of the prisoners. One name on it has been crossed out.",
        ],
        pool: 0.0,
        pieces: &[
            piece(&["table"], Middle, 3.0, WOOD),
            piece(&["weapon rack", "armor stand"], Wall(2), 2.0, WOOD),
            piece(&["barrel"], Wall(2), 1.0, WOOD),
            piece(&["bench"], Wall(2), 2.0, WOOD),
        ],
    },
    rooms: &[
        Purpose {
            name: "Warders' quarters",
            notes: &[
                "Off duty, they play cards and talk. One of them can be bribed.",
                "The warders sleep here in turns; a noise wakes them.",
                "One of the warders has not come back from the last round.",
            ],
            pool: 0.0,
            pieces: &[
                piece(&["table"], Middle, 2.0, WOOD),
                piece(&["weapon rack", "shelf"], Wall(1), 2.0, WOOD),
                piece(&["bed", "cot"], Wall(2), 2.0, CLOTH),
            ],
        },
        Purpose {
            name: "Interrogation room",
            notes: &[
                "Confessions are made here. Not all of them are true.",
                "Nobody has used this room for weeks, and nobody cares to say why.",
                "Someone was left here and can hardly speak. They know the way out.",
            ],
            pool: 0.0,
            pieces: &[
                piece(&["torture", "cage", "iron maiden"], Middle, 2.0, IRON),
                piece(&["shackles", "chains", "chain"], Wall(2), 1.0, IRON),
            ],
        },
        Purpose {
            name: "Storeroom",
            notes: &[
                "What was taken from the prisoners is kept here, with their names on it.",
                "Food and blankets, and far too little of both.",
                "Something has been smuggled in with the last delivery.",
            ],
            pool: 0.0,
            pieces: &[
                piece(&["crate"], Wall(4), 1.5, WOOD),
                piece(&["barrel"], Wall(3), 1.0, WOOD),
                piece(&["sack"], Around(2), 1.0, CLOTH),
            ],
        },
    ],
    secret: Purpose {
        name: "Smuggler's store",
        notes: &[
            "Behind a secret door. One of the warders hides here what was taken from the prisoners.",
        ],
        pool: 0.0,
        pieces: TREASURE,
    },
    cells: Purpose {
        name: "Cell block",
        notes: &[
            "Who sits here, and for what? One of them was locked up by mistake, and one of them only says so.",
            "It has gone quiet here since the last one was brought in.",
            "The prisoners know more about the building than the warders do.",
            "One of the cells is empty, and nobody noticed until now.",
        ],
        pool: 0.0,
        pieces: &[],
    },
    cell: Purpose {
        name: "",
        notes: &[],
        pool: 0.0,
        pieces: &[
            piece(&["cot", "bedroll", "straw", "bed"], Wall(1), 1.5, CLOTH),
            piece(&["bucket", "shackles", "bones"], Around(1), 0.6, IRON),
        ],
    },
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
    hall: Purpose {
        name: "Main chamber",
        notes: &[
            "All tunnels meet here. The miners left in a hurry and did not take their things along.",
            "The ceiling creaks. A loud noise brings part of it down.",
        ],
        pool: 0.0,
        pieces: &[
            piece(&["minecart", "mine cart", "cart"], Around(2), 2.0, WOOD),
            piece(&["crate"], Wall(3), 1.5, WOOD),
            piece(&["barrel"], Wall(2), 1.0, WOOD),
            piece(&["rubble", "rocks", "rock"], Around(3), 1.5, STONE),
        ],
    },
    rooms: &[
        Purpose {
            name: "Work face",
            notes: &[
                "The vein goes on into the rock. Something on the other side is digging towards it.",
                "Good ore, and nobody works here any more. The last ones heard knocking.",
                "The air is bad: open flames burn blue here.",
            ],
            pool: 0.0,
            pieces: &[
                piece(&["ore", "crystal", "gem"], Around(3), 1.0, (90, 130, 150)),
                piece(&["rubble", "rocks", "rock"], Around(4), 1.5, STONE),
                piece(&["pickaxe", "shovel"], Around(1), 1.0, IRON),
            ],
        },
        Purpose {
            name: "Camp",
            notes: &[
                "The miners rested here. The ashes are still warm.",
                "Somebody lives here who is no miner.",
                "There is one bed more than there were miners.",
            ],
            pool: 0.0,
            pieces: &[
                piece(&["campfire", "fire pit"], Middle, 1.5, WOOD),
                piece(&["bedroll", "tent"], Around(3), 2.0, CLOTH),
            ],
        },
        Purpose {
            name: "Store",
            notes: &[
                "Tools, timber and provisions. Something has gnawed at the provisions.",
                "The blasting powder is kept here. It has become damp, or has it?",
                "The shift book lies here; the last entry breaks off.",
            ],
            pool: 0.0,
            pieces: &[
                piece(&["crate"], Wall(4), 1.5, WOOD),
                piece(&["barrel"], Wall(3), 1.0, WOOD),
                piece(&["minecart", "mine cart", "cart"], Around(1), 2.0, WOOD),
            ],
        },
    ],
    secret: Purpose {
        name: "Hidden vein",
        notes: &["Behind a secret door. Someone found more here than they told the others."],
        pool: 0.0,
        pieces: TREASURE,
    },
    cells: NOTHING,
    cell: NOTHING,
};

const STRONGHOLD: Theme = Theme {
    name: "Stronghold",
    layout: Layout {
        cut_corners: 0.15,
        round: 0.15,
        crumbled: 0.0,
        niches: 0.0,
        cell_blocks: 0.0,
        tunnels: false,
        doors: Doors {
            arch: 0.2,
            portcullis: 0.08,
            open: 0.12,
            locked: 0.3,
        },
        corridor_lamps: 12,
    },
    floor: &["stone floor", "flagstone", "stone tiles", "stone"],
    wall: &["stone wall", "stone", "brick"],
    lamp: Some(Lamp {
        words: &["torch", "sconce", "candelabra", "lantern"],
        color: (255, 180, 100),
        bright: 2.0,
        dim: 5.0,
    }),
    hall: Purpose {
        name: "Great hall",
        notes: &[
            "The masters of this place receive their guests here. Who sits at the table today?",
            "Everyone comes through here sooner or later. Whoever waits long enough learns a secret.",
        ],
        pool: 0.0,
        pieces: &[
            piece(&["table"], Middle, 3.5, WOOD),
            piece(&["banner", "tapestry"], Wall(2), 1.5, CLOTH),
            piece(&["bench", "chair"], Wall(4), 2.0, WOOD),
            piece(&["statue", "pillar", "column"], Corners, 1.0, STONE),
        ],
    },
    rooms: &[
        Purpose {
            name: "Guard room",
            notes: &[
                "Two or more are always on watch here. A noise from next door brings them.",
                "The guards are bored, and one of them owes the others money.",
                "The watch has fallen asleep, or so it seems.",
            ],
            pool: 0.0,
            pieces: &[
                piece(&["table"], Middle, 2.0, WOOD),
                piece(&["weapon rack", "armor stand"], Wall(2), 2.0, WOOD),
                piece(&["stool", "chair"], Around(2), 1.0, WOOD),
            ],
        },
        Purpose {
            name: "Storage",
            notes: &[
                "Provisions for a few weeks. Somebody has been helping themselves.",
                "Among the usual things is one that does not belong here.",
                "The steward's list does not match what is in here.",
            ],
            pool: 0.0,
            pieces: &[
                piece(&["crate"], Wall(4), 1.5, WOOD),
                piece(&["barrel"], Wall(3), 1.0, WOOD),
                piece(&["sack"], Around(2), 1.0, CLOTH),
            ],
        },
        Purpose {
            name: "Shrine",
            notes: &[
                "Those who live here pray to a power they don't name in front of strangers.",
                "An offering brings a small blessing, a theft a great curse.",
                "The shrine is older than the walls around it.",
            ],
            pool: 0.0,
            pieces: &[
                piece(&["altar", "shrine"], Wall(1), 2.5, STONE),
                piece(&["candle", "candelabra"], Wall(2), 0.8, BONE),
                piece(&["statue"], Corners, 1.0, STONE),
            ],
        },
        Purpose {
            name: "Sleeping quarters",
            notes: &[
                "Half of them sleep while the others are on duty.",
                "Someone hides a letter here that is not meant for the others.",
                "One of the beds has not been slept in for days.",
            ],
            pool: 0.0,
            pieces: &[
                piece(&["bed", "cot", "bunk"], Wall(4), 2.0, CLOTH),
                piece(&["chest", "trunk"], Wall(2), 1.0, WOOD),
            ],
        },
        Purpose {
            name: "Kitchen",
            notes: &[
                "The cook hears everything and talks for a good meal.",
                "The fire never goes out here. Something sweet and wrong is in the smell.",
                "Food is being made for more people than live here.",
            ],
            pool: 0.0,
            pieces: &[
                piece(
                    &["hearth", "oven", "stove", "fireplace"],
                    Wall(1),
                    2.0,
                    STONE,
                ),
                piece(&["table"], Middle, 2.0, WOOD),
                piece(&["barrel"], Wall(2), 1.0, WOOD),
            ],
        },
        Purpose {
            name: "Study",
            notes: &[
                "Maps and letters: whoever reads them knows what is planned.",
                "A book lies open; the page it was opened at is missing.",
                "Someone has been searching here, and was in a hurry.",
            ],
            pool: 0.0,
            pieces: &[
                piece(&["bookshelf", "bookcase", "shelf"], Wall(3), 2.0, WOOD),
                piece(&["desk", "table"], Middle, 2.0, WOOD),
            ],
        },
    ],
    secret: Purpose {
        name: "Hidden treasury",
        notes: &["Behind a secret door. Only the master of this place knows of it, and one other."],
        pool: 0.0,
        pieces: TREASURE,
    },
    cells: NOTHING,
    cell: NOTHING,
};

const TEMPLE: Theme = Theme {
    name: "Temple",
    layout: Layout {
        cut_corners: 0.3,
        round: 0.2,
        crumbled: 0.0,
        niches: 0.4,
        cell_blocks: 0.0,
        tunnels: false,
        doors: Doors {
            arch: 0.5,
            portcullis: 0.0,
            open: 0.15,
            locked: 0.25,
        },
        corridor_lamps: 10,
    },
    floor: &["marble", "tiles", "stone floor", "flagstone", "stone"],
    wall: &["marble", "stone wall", "stone", "brick"],
    lamp: Some(Lamp {
        words: &["brazier", "candelabra", "candle", "torch"],
        color: (255, 205, 130),
        bright: 2.0,
        dim: 5.0,
    }),
    hall: Purpose {
        name: "Sanctuary",
        notes: &[
            "The faithful gather here before the altar. Today one of them only pretends to pray.",
            "The altar is never left alone. What lies under it is known to the high priest only.",
        ],
        pool: 0.0,
        pieces: &[
            piece(&["altar", "shrine"], Middle, 3.0, STONE),
            piece(&["pillar", "column", "statue"], Corners, 1.5, STONE),
            piece(&["pew", "bench"], Rows, 2.0, WOOD),
            piece(&["statue", "idol"], Wall(2), 1.5, STONE),
        ],
    },
    rooms: &[
        Purpose {
            name: "Cleansing pool",
            notes: &[
                "Nobody enters the sanctuary unwashed. The water shows some people a face that is not theirs.",
                "The water closes small wounds, once for each visitor. It burns those who lie.",
                "The pool is deeper than it should be, and something shines on its ground.",
            ],
            pool: 0.55,
            pieces: &[
                piece(&["pillar", "column", "statue"], Corners, 1.0, STONE),
                piece(&["vase", "urn"], Wall(2), 1.0, STONE),
                piece(&["bench"], Wall(2), 2.0, STONE),
            ],
        },
        Purpose {
            name: "Side chapel",
            notes: &[
                "For a saint whom only the older priests still mention.",
                "Candles burn here for the missing. One of them was lit for someone in the party.",
                "An offering is gone from here, and a novice has been blamed for it.",
            ],
            pool: 0.0,
            pieces: &[
                piece(&["altar", "shrine"], Wall(1), 2.5, STONE),
                piece(&["candle", "candelabra"], Wall(3), 0.8, BONE),
                piece(&["statue", "idol"], Corners, 1.0, STONE),
            ],
        },
        Purpose {
            name: "Scriptorium",
            notes: &[
                "The holy texts are copied here. One copy differs from the others, in a single word.",
                "The scribes take a vow of silence. They write down what they want to say.",
                "A book is chained to its shelf, and the chain is new.",
            ],
            pool: 0.0,
            pieces: &[
                piece(&["bookshelf", "bookcase", "shelf"], Wall(3), 2.0, WOOD),
                piece(&["lectern", "desk", "table"], Middle, 2.0, WOOD),
            ],
        },
        Purpose {
            name: "Priests' quarters",
            notes: &[
                "Plain beds and few belongings. One of the priests owns more than they should.",
                "They rise before dawn. Until then a single one keeps watch.",
                "Under one of the beds lies the robe of another faith.",
            ],
            pool: 0.0,
            pieces: &[
                piece(&["bed", "cot", "bunk"], Wall(3), 2.0, CLOTH),
                piece(&["chest", "trunk"], Wall(2), 1.0, WOOD),
            ],
        },
        Purpose {
            name: "Vestry",
            notes: &[
                "Robes and vessels for the service. Whoever wears a robe is not asked any questions.",
                "The sacred oil is kept here. The last jar has been filled up with water.",
                "The priests talk here before the service, and think nobody is listening.",
            ],
            pool: 0.0,
            pieces: &[
                piece(&["wardrobe", "cabinet", "shelf"], Wall(2), 2.0, WOOD),
                piece(&["table"], Middle, 2.0, WOOD),
                piece(&["vase", "urn"], Wall(2), 1.0, STONE),
            ],
        },
    ],
    secret: Purpose {
        name: "Reliquary",
        notes: &[
            "Behind a secret door. The relic is real, and the one shown in the sanctuary is not.",
        ],
        pool: 0.0,
        pieces: &[
            piece(&["pedestal", "reliquary", "altar"], Middle, 1.5, STONE),
            piece(&["candle", "candelabra"], Wall(2), 0.8, BONE),
        ],
    },
    cells: NOTHING,
    cell: NOTHING,
};

pub static THEMES: [Theme; 6] = [PLAIN, CRYPT, PRISON, MINE, STRONGHOLD, TEMPLE];

impl Theme {
    /// All furniture there may be.
    pub fn pieces(&'static self) -> impl Iterator<Item = &'static Piece> {
        let purposes = [&self.hall, &self.secret, &self.cells, &self.cell];
        let purposes = purposes.into_iter().chain(self.rooms);
        purposes.flat_map(|p| p.pieces)
    }
}
