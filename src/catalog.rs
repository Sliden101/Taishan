//! Optional bundled catalogue. Taishan ships without seeded books; source plugins provide the
//! library. The empty constant keeps the offline reader code paths compiling for future imports.

pub struct Chapter {
    pub title: &'static str,
    pub body: &'static str,
}

pub struct Novel {
    pub id: &'static str,
    pub title: &'static str,
    pub author: &'static str,
    pub genre: &'static str,
    pub blurb: &'static str,
    pub status: &'static str,
    /// OKLCH hue for the cover gradient.
    pub hue: f32,
    pub updated: &'static str,
    pub chapters: &'static [Chapter],
}

impl Novel {
    pub fn words(&self) -> usize {
        self.chapters
            .iter()
            .map(|c| c.body.split_whitespace().count())
            .sum()
    }

    pub fn chapter_words(&self, chapter: usize) -> usize {
        self.chapters
            .get(chapter)
            .map_or(0, |c| c.body.split_whitespace().count())
    }

    pub fn minutes(&self, chapter: usize) -> usize {
        self.chapter_words(chapter).div_ceil(220).max(1)
    }
}

const LANTERN: &[Chapter] = &[
    Chapter {
        title: "The road at dusk",
        body: "The lantern came up the hill before the girl did. Mira watched its light bend through the pines and pool in the ruts of the old cart road, certain she had seen it before.\n\nYou are late, said the stranger, and held out a key. It was warm, as if it had been carried in a pocket for years.",
    },
    Chapter {
        title: "A door in the rain",
        body: "Rain had been falling for three days. The door in the hillside was dry.\n\nMira put the key in the lock and waited for the lantern to go out. It did not.",
    },
    Chapter {
        title: "What the river kept",
        body: "By morning the river had taken the bridge. The lantern burned on the far bank, small and steady.\n\nMira rolled up her sleeves and went in.",
    },
    Chapter {
        title: "The lantern goes out",
        body: "The house on the far bank had no windows. The lantern hung above its door, and inside someone was setting a table for two.\n\nMira turned the key once and the light went out.",
    },
];
const GLASS: &[Chapter] = &[
    Chapter {
        title: "Glass in winter",
        body: "The city grew from the sea in panes of green glass. Ilya counted the towers from the ferry rail and lost count at forty.\n\nAt the dock, a clerk handed him a map with one district cut away.",
    },
    Chapter {
        title: "The tide office",
        body: "Every door in the tide office smelled of salt. The clerk stamped his papers without looking up.\n\nBelow the last line was a note in his own handwriting: the district is still there.",
    },
    Chapter {
        title: "A district below",
        body: "At low tide the streets came back. Ilya walked between the glass walls with his lamp held high, reading the names of shops that had been underwater for a century.\n\nOne of them was his mother's.",
    },
];
const SALT: &[Chapter] = &[
    Chapter {
        title: "Dead air",
        body: "The studio went quiet at 2:13. June checked the cables, the board, the clock, and then the phone line that had been cut in 1987.\n\nThe line rang.",
    },
    Chapter {
        title: "Caller unknown",
        body: "The voice on the other end gave a street address and a time. It sounded like June, if June had been awake for a week.\n\nDo not go alone, it said. Then the line went dead.",
    },
    Chapter {
        title: "The town that isn't",
        body: "The address was a field. In the field stood a radio tower, and under the tower a town with the lights on.\n\nJune parked at the edge and left the engine running.",
    },
];
const EMBER: &[Chapter] = &[
    Chapter {
        title: "A book that remembers",
        body: "The archive kept books that remembered being read. Most of them dreamed of kitchens, train seats, the edges of baths.\n\nOne of them remembered a reader who had not existed yet.",
    },
    Chapter {
        title: "The last reader",
        body: "The librarian opened the book at midnight. The pages were warm. A sentence appeared under her hand, then another, and she understood that she was not reading it.\n\nIt was reading her.",
    },
];
const WINTER: &[Chapter] = &[
    Chapter {
        title: "The orchard gate",
        body: "The gate had not been opened in eleven years. Nell pushed it with her boot and the hinges gave without a sound.\n\nUnder the snow, the orchard was exactly as they had left it.",
    },
    Chapter {
        title: "Apples under snow",
        body: "They found apples in the grass, red and hard as stones. Their father had planted the trees the year the mill closed.\n\nNo one said his name.",
    },
    Chapter {
        title: "The room upstairs",
        body: "The upstairs room was warm. A lamp burned on the sill, and the bed was made with the sheets their mother had folded the summer she died.\n\nOn the desk, three cups of tea had gone cold.",
    },
    Chapter {
        title: "Thaw",
        body: "By noon the snow was sliding off the roof. Nell stood in the orchard and listened to the water move under the ground.\n\nThe trees were already budding.",
    },
];
const TIDE: &[Chapter] = &[
    Chapter {
        title: "Salt in the lungs",
        body: "Sera woke with the sea in her lungs. She coughed until the sheet was wet, and the water tasted of copper and old rope.\n\nOn the floor beside the bed was a ledger with her name on the cover.",
    },
    Chapter {
        title: "The moon's ledger",
        body: "Every page listed a debt. Ships, harbors, the names of sailors who had not come home. At the bottom of the last page was a line in her own hand.\n\nOne more tide.",
    },
    Chapter {
        title: "Harbor of bones",
        body: "The harbor at the end of the world was built from the ribs of ships. The moon sat low over the water, close enough to touch.\n\nSera opened the ledger and began to pay.",
    },
];
const ASH: &[Chapter] = &[
    Chapter {
        title: "The silent bell",
        body: "The bell in the old chapel had not rung in thirty years. Tam climbed the tower anyway, because the blacksmith had asked him to.\n\nInside the bronze, someone had hammered a name.",
    },
    Chapter {
        title: "Copper and smoke",
        body: "The blacksmith's shop smelled of copper and smoke. Tam set the bell on the bench and watched the old man go pale.\n\nWhere did you find this, he said. His hands were shaking.",
    },
    Chapter {
        title: "A name in the metal",
        body: "The name was Tam's. Under it, smaller, was a date three days from now.\n\nThey worked through the night, and by morning the bell had been melted down to a shapeless sheet of bronze.",
    },
];

pub const NOVELS: &[Novel] = &[
    Novel {
        id: "lantern-road",
        title: "The Lantern Road",
        author: "E. M. Vale",
        genre: "Fantasy",
        blurb: "A courier follows a lantern that only appears after sunset, and a door that should not exist.",
        status: "Ongoing",
        hue: 42.0,
        updated: "2h ago",
        chapters: LANTERN,
    },
    Novel {
        id: "glass-city",
        title: "A City of Glass",
        author: "Ren Ito",
        genre: "Sci-fi",
        blurb: "A tide clerk finds a map to a district that the sea swallowed a century ago.",
        status: "Completed",
        hue: 186.0,
        updated: "1d ago",
        chapters: GLASS,
    },
    Novel {
        id: "salt-static",
        title: "Salt and Static",
        author: "June Park",
        genre: "Mystery",
        blurb: "A late-night radio host starts receiving calls from a town that is not on any map.",
        status: "Ongoing",
        hue: 300.0,
        updated: "3d ago",
        chapters: SALT,
    },
    Novel {
        id: "ember-archive",
        title: "Ember Archive",
        author: "T. R. Quinn",
        genre: "Adventure",
        blurb: "A librarian guards the last books that remember being read.",
        status: "Ongoing",
        hue: 20.0,
        updated: "5d ago",
        chapters: EMBER,
    },
    Novel {
        id: "winter-orchard",
        title: "The Winter Orchard",
        author: "Ada Bell",
        genre: "Literary",
        blurb: "Three siblings return to a frozen orchard and the house they left.",
        status: "Completed",
        hue: 150.0,
        updated: "1w ago",
        chapters: WINTER,
    },
    Novel {
        id: "tidebound",
        title: "Tidebound",
        author: "M. Chen",
        genre: "Fantasy",
        blurb: "A sailor wakes with the sea in her lungs and a debt to the moon.",
        status: "Ongoing",
        hue: 210.0,
        updated: "1w ago",
        chapters: TIDE,
    },
    Novel {
        id: "ash-copper",
        title: "Ash and Copper",
        author: "L. Gray",
        genre: "Mystery",
        blurb: "A blacksmith's apprentice finds a name hammered into a bell that has not rung in years.",
        status: "Ongoing",
        hue: 0.0,
        updated: "2w ago",
        chapters: ASH,
    },
];
