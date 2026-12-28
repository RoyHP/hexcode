//! The pictures of Valentine's that stand or hang in the window, and what
//! the pet wears: rows of characters, each a pixel. What is made up of many of them
//! (the string of hearts, the climbing rose, the flower box) is put
//! together in the modules beside this one.

/// What each character means. '.' is always see-through and is not
/// listed. (The gifts' own palette, so that all that can be had is of a
/// piece, with a paler pink, two colours of skin and those of the pets
/// more.)
pub const PALETTE: &[(char, [u8; 3])] = &[
    ('k', [0x3a, 0x2c, 0x3c]), // outline
    ('e', [0x1b, 0x17, 0x26]), // eyes, the darkest
    ('w', [0xff, 0xff, 0xff]), // white, lace, glints
    ('c', [0xc3, 0xcb, 0xe0]), // white, shade; glass
    ('s', [0x9a, 0xa3, 0xb8]), // grey
    ('S', [0x6a, 0x70, 0x88]), // grey, shade
    ('X', [0x47, 0x4c, 0x63]), // grey, dark
    ('H', [0xf0, 0x6e, 0x66]), // red, lit
    ('h', [0xd9, 0x3b, 0x3f]), // red
    ('a', [0x9e, 0x24, 0x33]), // red, shade
    ('A', [0x6e, 0x1a, 0x2e]), // red, dark
    ('P', [0xff, 0xb7, 0x65]), // orange, lit; a pale tan
    ('o', [0xf0, 0x8a, 0x3a]), // orange
    ('O', [0xc0, 0x60, 0x2a]), // orange, shade
    ('U', [0xff, 0xf2, 0xa0]), // bright yellow, lit
    ('u', [0xff, 0xdc, 0x3c]), // bright yellow
    ('D', [0xe3, 0xa6, 0x2c]), // bright yellow, shade
    ('Z', [0xff, 0xe9, 0xae]), // gold, lit
    ('y', [0xf3, 0xcb, 0x6b]), // gold
    ('Y', [0xc4, 0x89, 0x3a]), // gold, shade
    ('m', [0x9c, 0xe8, 0xb4]), // green, lit
    ('G', [0x5f, 0xd1, 0x8a]), // green
    ('g', [0x3f, 0xa5, 0x6b]), // green, shade
    ('M', [0x2a, 0x74, 0x50]), // green, dark
    ('C', [0xa9, 0xcc, 0xff]), // blue, lit; water
    ('B', [0x6a, 0xa6, 0xf8]), // blue
    ('b', [0x48, 0x78, 0xc8]), // blue, shade
    ('n', [0x34, 0x4a, 0x8a]), // navy
    ('R', [0xff, 0xa9, 0xb8]), // pink, lit
    ('r', [0xee, 0x6f, 0x8c]), // pink
    ('p', [0xc2, 0x4f, 0x72]), // pink, shade
    ('q', [0xff, 0xd5, 0xdc]), // pink, the palest
    ('W', [0xd0, 0xba, 0xff]), // purple, lit
    ('V', [0xa9, 0x8b, 0xe0]), // purple
    ('v', [0x7d, 0x62, 0xb8]), // purple, shade
    ('N', [0x57, 0x43, 0x8a]), // purple, dark
    ('z', [0xff, 0xf4, 0xde]), // cream, lit; paper
    ('l', [0xf6, 0xd8, 0xb0]), // cream
    ('f', [0xdf, 0xb2, 0x83]), // cream, shade
    ('t', [0xd4, 0x9a, 0x5e]), // tan
    ('T', [0xa8, 0x6e, 0x3c]), // wood, fur
    ('d', [0x6e, 0x48, 0x2c]), // dark brown
    ('E', [0x4b, 0x2f, 0x24]), // brown, the darkest
    ('x', [0xf6, 0xc3, 0x9c]), // skin
    ('i', [0xd8, 0x98, 0x78]), // skin, shade
    ('K', [0x3d, 0x33, 0x58]), // Pixel: its outline
    ('1', [0x6a, 0x5e, 0x98]), // Pixel, in shade
    ('2', [0x97, 0x8d, 0xc6]), // Pixel, half in shade
    ('3', [0xc8, 0xc0, 0xec]), // Pixel
    ('4', [0xeb, 0xe7, 0xff]), // Pixel, lit
    ('5', [0x54, 0x5a, 0x78]), // the shepherd's saddle
    ('6', [0x7d, 0x85, 0xad]), // the same, lit
    ('#', [0x8a, 0x6a, 0x5c]), // the string the hearts hang on
    ('+', [0x66, 0x6c, 0x74]), // what it is fixed with
];

/// A paper heart, folded down the middle: `a` its lit half, `b` the other.
pub const BIG_HEART: &[&str] = &[
    "..aa...bb..",
    ".aaaa.bbbb.",
    "aaaaaabbbbb",
    "aaaaaabbbbb",
    "aaaaaabbbbb",
    ".aaaaabbbb.",
    "..aaaabbb..",
    "...aaabb...",
    "....aab....",
    ".....a.....",
];

/// The same, small.
pub const SMALL_HEART: &[&str] = &[
    ".aa.bb.", "aaaabbb", "aaaabbb", ".aaabb.", "..aab..", "...a...",
];

/// What drifts down: three petals, two small hearts and half a petal.
pub const PETALS: &[&[&str]] = &[
    &[
        "...pp...", "..rrrp..", ".rRrrrp.", "rRrrrrp.", "rrrrrrp.", ".rrrrp..", "..rpp...",
    ],
    &[".rrr....", "rRrrrr..", "rrrrrrrp", ".prrrrpp", "...ppp.."],
    &[".....rr", "..rrrrp", "rRrrrp.", "rrrpp..", ".pp...."],
    &[
        ".rr.rr.", "rRrrrrr", "rrrrrrp", ".rrrrp.", "..rrp..", "...p...",
    ],
    &[
        ".pp.pp.", "prppppp", "ppppppA", ".ppppA.", "..ppA..", "...A...",
    ],
    &["..pp.", ".pppA", "ppppA", ".ppA."],
];

/// An open rose: `1` its petals, `2` where they are lit, `3` where they
/// are folded in: its heart turned in on itself, two petals before it.
pub const ROSE: &[&str] = &[
    "..2222...",
    ".2333322.",
    "223211312",
    "213123312",
    "211331122",
    "321112213",
    ".3222133.",
    "..33113..",
    "...MGM...",
];

/// One not open yet, in the same.
pub const BUD: &[&str] = &["..1..", ".121.", ".1231", "11331", ".M3M.", "..M.."];

/// The colours of the roses, for `1`, `2` and `3`: red, pink, deep red and
/// cream.
pub const TINTS: [[u8; 3]; 4] = [*b"hHa", *b"rRp", *b"ahA", *b"zwl"];

/// The leaves.
pub const LEAVES: &[&[&str]] = &[
    &["..GG.", ".GGgM", "GGgM.", ".MM.."],
    &[".GG..", "MgGG.", ".MgGG", "..MM."],
    &[".G.", "GgM", "gM."],
    &["G..", "gG.", "MgG", ".MM"],
];

/// What is left where a rose was, on the climbing one.
pub const BARE: &[&[&str]] = &[&["..p", "aM.", ".g."], &["g.g", ".M."]];

/// And in the flower box.
pub const BARE_IN_THE_BOX: &[&[&str]] = &[&["..p", "ah.", ".g."], &[".aM", "hM."], &["M.M", ".g."]];

/// Petals where they lie on the ground.
pub const FALLEN: &[&[&str]] = &[
    &["rr.", ".rp"],
    &["hh", "rh"],
    &[".Rr", "rp."],
    &["R.", "rr"],
    &["ha.", ".hh"],
];

/// And those that lie by the flower box.
pub const FALLEN_BY_THE_BOX: &[&[&str]] = &[&[".R", "rh"], &["hr", "a."], &["rr"]];

/// The heart cut in each board of the flower box.
pub const BOX_HEART: &[&str] = &["Hh.hh", "Hhhha", ".hha.", "..a.."];

/// What Pixel wears with the paper hearts: a red band with a heart on a
/// spring at either end. The last rows are the band's.
/// (Drawn for a frame as wide as the pet's.)
pub const SPRINGS: &[&str] = &[
    "...rr.rr........rr.rr...",
    "...rRrrr........rRrrr...",
    "...hrrrh........hrrrh...",
    "....hrh..........hrh....",
    ".....hSS........SSh.....",
    ".......SS......SS.......",
    ".......hhhhhhhhhh.......",
    "......hHHHHHhhhhha......",
];

/// And with the climbing roses: a crown of them, three among their leaves.
pub const CROWN: &[&str] = &[
    "....kk.kkkRRRkkkk.......",
    "...kgGkGGRpprRgGgk......",
    "..kkkHHkgRrpRpMkwwkkk...",
    ".kGGHhaHMrprrRgwzfwgGk..",
    "..kghaHagkrppkMzfwfGgk..",
    "...kMhhGMgMGgGMgzzgGk...",
    "....gMMgMMgMMgMMgMMg....",
];

/// The wings of either, on the day itself: what shows of them is what is not
/// behind the pet, so their feathers are at their outer edges.
pub const WINGS: &[&str] = &[
    "kkk..................kkk",
    "kwwkk..............kkwwk",
    "kwwwwkk..........kkwwwwk",
    ".kwwwwwk........kwwwwwk.",
    "kwwwcwwwk......kwwwcwwwk",
    "kwwwwcwww......wwwcwwwwk",
    ".kcwwwwcw......wcwwwwck.",
    ".kwwwcwww......wwwcwwwk.",
    "..kcwwwcw......wcwwwck..",
    "..kwwwwww......wwwwwwk..",
    "...kccwcw......wcwcck...",
    "....kkkkk......kkkkk....",
];

/// The same for the shepherd: the band goes between his ears.
pub const DOG_SPRINGS: &[&str] = &[
    ".....rr.rr....rr.rr.....",
    ".....rRrrr....rRrrr.....",
    ".....hrrrh....hrrrh.....",
    "......hrh......hrh......",
    ".......hS......Sh.......",
    "........S......S........",
    "........SS....SS........",
    ".........S....S.........",
    ".........SS..SS.........",
    "..........S..S..........",
    "........hhhhhhhh........",
    "........HHHHhhha........",
];

/// His crown, which his ears stand up out of.
pub const DOG_CROWN: &[&str] = &[
    "..........RRR...........",
    "........GRpprRG.........",
    "........GRrpRpgG........",
    ".....HH.grprrRMg.ww.....",
    "...GHhaHM.rpp.GMwzfwG...",
    "...ghaHaMgMGgGMgzfwfg...",
    "....ghhgMMgMMgMMgzzg....",
];
