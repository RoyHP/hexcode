//! The snowman's pictures, drawn as rows of characters: what it is made
//! of so far (a mound, the first ball, two, all three), and what it comes
//! to as it melts (slumped, its head tilting, a heap); and, for each of
//! those that has a head or had one, what it wears, each thing a small
//! picture of its own laid over the snow where that form has it. So the
//! hat can come before the scarf or after it, and what lies on the heap
//! at the end is what it had.
//!
//! It is small: it stands in the strip under the sessions' windows, which
//! is some thirty points high, and is drawn at the size of the pet's
//! pixels like everything else of the winter. Every picture stands on its
//! last row, the outline under it, and is as wide as all of them are:
//! nothing moves sideways from one to the next. The light is from the
//! upper left, as on the drift.

/// How many of its own pixels wide every picture is, and how high the
/// highest (all three balls, and the hat on them).
pub const WIDTH: usize = 17;
pub const HEIGHT: usize = 15;

/// What each character means. '.' is always see-through and is not
/// listed.
pub const PALETTE: &[(char, [u8; 3])] = &[
    ('k', [0x3a, 0x2c, 0x3c]), // outline
    ('w', [0xf6, 0xf3, 0xea]), // snow in the light: the drift's crust
    ('c', [0xbf, 0xcc, 0xe6]), // snow in shade
    ('s', [0x9f, 0xae, 0xd2]), // and at the foot, away from the light
    ('e', [0x1b, 0x17, 0x26]), // coal
    ('o', [0xff, 0x8f, 0x2e]), // the carrot
    ('O', [0xd9, 0x62, 0x1e]), // its tip
    ('b', [0xa8, 0x65, 0x2f]), // sticks
    ('h', [0xd9, 0x3b, 0x3f]), // the scarf, the band of the hat
    ('a', [0x9e, 0x24, 0x33]), // the scarf, in shade
    ('C', [0x54, 0x5a, 0x78]), // the hat: a charcoal, to show on a dark window
    ('S', [0x7d, 0x85, 0xad]), // the sheen on it
];

/// A small picture laid over a form: where its top-left corner goes, and
/// its rows. A '.' in it leaves what is under it.
pub struct Laid {
    pub at: (usize, usize),
    pub rows: &'static [&'static str],
}

/// What a form with a head wears, each thing where that form has it.
pub struct Worn {
    pub arms: &'static [Laid],
    pub coal: &'static [Laid],
    pub scarf: &'static [Laid],
    pub carrot: &'static [Laid],
    pub hat: &'static [Laid],
}

/// A first small mound.
pub const MOUND: &[&str] = &[
    "......kkkkk......",
    "....kkwwwcckk....",
    "....kkkkkkkkk....",
];

/// The bottom ball, rolled.
pub const BALL: &[&str] = &[
    ".....kkkkkkk.....",
    "....kwwwwwwck....",
    "...kwwwwwwwcck...",
    "....kcwwwccsk....",
    ".....kkkkkkk.....",
];

/// The middle on it.
pub const TWO: &[&str] = &[
    "......kkkkk......",
    ".....kwwwwck.....",
    "....kwwwwwcck....",
    ".....kkkkkkk.....",
    "....kwwwwwwck....",
    "...kwwwwwwwcck...",
    "....kcwwwccsk....",
    ".....kkkkkkk.....",
];

/// And the head: all of it.
pub const WHOLE: &[&str] = &[
    "......kkkkk......",
    ".....kwwwwck.....",
    ".....kwwwwck.....",
    ".....kcwwcck.....",
    "......kkkkk......",
    ".....kwwwwck.....",
    "....kwwwwwcck....",
    ".....kkkkkkk.....",
    "....kwwwwwwck....",
    "...kwwwwwwwcck...",
    "....kcwwwccsk....",
    ".....kkkkkkk.....",
];

pub const WHOLE_WORN: Worn = Worn {
    arms: &[
        Laid {
            at: (1, 5),
            rows: &["b...", ".b..", "b.b.", "...b"],
        },
        Laid {
            at: (12, 5),
            rows: &["...b", "..b.", ".b.b", "b..."],
        },
    ],
    coal: &[
        Laid {
            at: (7, 5),
            rows: &["e.e"],
        },
        Laid {
            at: (8, 9),
            rows: &["e", ".", ".", "e"],
        },
    ],
    scarf: &[Laid {
        at: (5, 7),
        rows: &["ahhhhha", "....ha."],
    }],
    carrot: &[Laid {
        at: (8, 6),
        rows: &["oooO"],
    }],
    hat: &[Laid {
        at: (4, 0),
        rows: &["..kkkkk..", "..kSCCk..", "..khhhk..", "kCCCCCCCk"],
    }],
};

/// Melting: lower and wider, its balls running into each other.
pub const SLUMPED: &[&str] = &[
    "......kkkkk......",
    ".....kwwwwck.....",
    ".....kcwwcck.....",
    ".....kkkkkkk.....",
    "....kwwwwwwck....",
    "...kkkkkkkkkkk...",
    "..kwwwwwwwwwcck..",
    "..kwwwwwwwcccsk..",
    "...kccwwwcccsk...",
    "....kkkkkkkkk....",
];

pub const SLUMPED_WORN: Worn = Worn {
    arms: &[
        Laid {
            at: (1, 8),
            rows: &[".bb", "b.."],
        },
        Laid {
            at: (13, 8),
            rows: &["bb.", "..b"],
        },
    ],
    coal: &[
        Laid {
            at: (7, 6),
            rows: &["e.e"],
        },
        Laid {
            at: (8, 9),
            rows: &["e", ".", ".", "e"],
        },
    ],
    scarf: &[Laid {
        at: (5, 8),
        rows: &["ahhhhha", ".....a."],
    }],
    carrot: &[Laid {
        at: (8, 7),
        rows: &["ooo.", "...O"],
    }],
    // (Its hat already a little askew: the top of it a pixel over.)
    hat: &[Laid {
        at: (4, 2),
        rows: &["...kkkkk.", "..kSCCk..", "..khhhk..", "kCCCCCCCk"],
    }],
};

/// Further gone: one heap of what the balls were, and the head leaning
/// over on it.
pub const TILTED: &[&str] = &[
    ".......kkkkk.....",
    "......kwwwwck....",
    ".....kcwwcck.....",
    "....kkkkkkkkk....",
    "..kkwwwwwwwcckk..",
    "..kwwwwwwwcccsk..",
    "...kccwwwcccsk...",
    "....kkkkkkkkk....",
];

pub const TILTED_WORN: Worn = Worn {
    arms: &[
        Laid {
            at: (1, 9),
            rows: &[".bb", "b.."],
        },
        Laid {
            at: (13, 9),
            rows: &["bb.", "..b"],
        },
    ],
    coal: &[
        Laid {
            at: (8, 8),
            rows: &["e.e"],
        },
        Laid {
            at: (7, 11),
            rows: &["e", ".", "e"],
        },
    ],
    scarf: &[Laid {
        at: (5, 10),
        rows: &["ahhhhha", ".....a."],
    }],
    carrot: &[Laid {
        at: (9, 9),
        rows: &["ooo.", "...O"],
    }],
    hat: &[Laid {
        at: (5, 3),
        rows: &[".....kkkkk.", "....kSCCk..", "....khhhk..", ".kCCCCCCCk."],
    }],
};

/// What is left: a small heap, and on it what the snowman had.
pub const HEAP: &[&str] = &[
    "......kkkkk......",
    "....kkwwwwckk....",
    "...kwwwwwcccsk...",
    "...kkkkkkkkkkk...",
];

pub const HEAP_WORN: Worn = Worn {
    arms: &[
        Laid {
            at: (1, 12),
            rows: &[".b", "b."],
        },
        Laid {
            at: (14, 12),
            rows: &["b.", ".b"],
        },
    ],
    coal: &[
        Laid {
            at: (7, 12),
            rows: &["e"],
        },
        Laid {
            at: (5, 13),
            rows: &["e...e.e"],
        },
    ],
    scarf: &[Laid {
        at: (9, 11),
        rows: &["hh..", "..ha"],
    }],
    carrot: &[Laid {
        at: (8, 12),
        rows: &["ooO"],
    }],
    hat: &[Laid {
        at: (2, 7),
        rows: &[".kkkkk...", ".kSCCk...", "..khhhk..", "kCCCCCCCk"],
    }],
};
