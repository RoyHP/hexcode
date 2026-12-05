//! The presents' pictures, drawn as rows of characters in the manner of
//! the sleigh's, and at its size: each is one that could have come off the
//! pile behind the driver. There are six, no two wrapped alike, and the
//! sparkle one opens with.

/// How many presents there are to tell apart.
pub const DESIGNS: usize = 6;
/// The room a present has: every one is drawn in this many art pixels, and
/// stands on the bottom row of them.
pub const BOX_WIDTH: usize = 12;
pub const BOX_HEIGHT: usize = 8;
/// The room its picture has, which is the sparkle's: the present's own
/// stands in the middle of it, at the bottom.
pub const WIDTH: usize = 20;
pub const HEIGHT: usize = 10;
/// Where a present's room starts in its picture.
pub const INSET: (usize, usize) = ((WIDTH - BOX_WIDTH) / 2, HEIGHT - BOX_HEIGHT);
/// How long the flash is shown that a present opens with, and each frame
/// of the sparkle after it, in milliseconds.
pub const FLASH_MS: u64 = 70;
pub const BURST_MS: u64 = 90;

/// What each character means. '.' is always see-through and is not
/// listed. The colours are the sleigh's, with a shade for each wrapping
/// it has none for, and a turquoise, so that each of the six has a
/// ribbon of its own colour.
pub const PALETTE: &[(char, [u8; 3])] = &[
    ('k', [0x3a, 0x2c, 0x3c]), // outline
    ('w', [0xff, 0xff, 0xff]), // white: stripes, checks, a glint, sparks
    ('c', [0xc3, 0xcb, 0xe0]), // white, shade
    ('h', [0xd9, 0x3b, 0x3f]), // red
    ('a', [0x9e, 0x24, 0x33]), // red, shade
    ('y', [0xf3, 0xcb, 0x6b]), // gold
    ('Y', [0xc4, 0x89, 0x3a]), // gold, shade
    ('G', [0x5f, 0xd1, 0x8a]), // green
    ('g', [0x3f, 0xa5, 0x6b]), // green, shade
    ('B', [0x6a, 0xa6, 0xf8]), // blue
    ('b', [0x48, 0x78, 0xc8]), // blue, shade
    ('r', [0xee, 0x6f, 0x8c]), // pink
    ('p', [0xc2, 0x4f, 0x72]), // pink, shade: a knot, and checks low down
    ('V', [0xa9, 0x8b, 0xe0]), // purple
    ('v', [0x7d, 0x62, 0xb8]), // purple, shade
    ('q', [0x45, 0xd0, 0xc8]), // turquoise
    ('Q', [0x2e, 0x9e, 0xa0]), // turquoise, shade
];

/// One present: BOX_HEIGHT rows of exactly BOX_WIDTH characters.
pub type Wrapped = [&'static str; BOX_HEIGHT];

/// The six, in the order they are numbered from one.
pub const PRESENTS: [Wrapped; DESIGNS] = [
    // A red cube, tied in gold.
    [
        "...yy..yy...",
        "....yYYy....",
        "..kkkyykkk..",
        "..khhyyhhk..",
        "..kyyyyyyk..",
        "..khhyyhhk..",
        "..kaaYYaak..",
        "..kkkkkkkk..",
    ],
    // A slim, tall box in blue and white stripes, tied in pink.
    [
        "...rr.rr....",
        "....rpr.....",
        "...kkrkk....",
        "...kBrBk....",
        "...kwrwk....",
        "...kBrBk....",
        "...kcpck....",
        "...kkkkk....",
    ],
    // A wide, flat green box with gold dots, tied in red.
    [
        "............",
        "...hh..hh...",
        "....haah....",
        "kkkkkhhkkkkk",
        "kGyGGhhGGyGk",
        "kGGGGhhGGGGk",
        "kggygaagyggk",
        "kkkkkkkkkkkk",
    ],
    // A round one wrapped in purple, tied in turquoise.
    [
        "...qq..qq...",
        "....qQQq....",
        "...kkqqkk...",
        "..kVwqqVVk..",
        ".kVVVqqVVVk.",
        ".kVVVqqVVVk.",
        "..kvvQQvvk..",
        "...kkkkkk...",
    ],
    // A cube in pink and white checks, tied in blue.
    [
        "...BB.BB....",
        "....BbB.....",
        ".kkkkBkkkk..",
        ".krwrBrwrk..",
        ".kwrwBwrwk..",
        ".krwrBrwrk..",
        ".kcpcbcpck..",
        ".kkkkkkkkk..",
    ],
    // A white box with red stripes down it, tied in green.
    [
        "...GG.GG....",
        "....GgG.....",
        ".kkkkGkkkk..",
        ".kwhwGwhwk..",
        ".kwhwGwhwk..",
        ".kwhwGwhwk..",
        ".kcacgcack..",
        ".kkkkkkkkk..",
    ],
];

/// The colour of each one's ribbon, which its sparkle takes: no two the
/// same.
pub const RIBBONS: [char; DESIGNS] = ['y', 'r', 'h', 'q', 'B', 'G'];

/// One frame of the sparkle: HEIGHT rows of exactly WIDTH characters. 'w'
/// is white and 't' the colour of the ribbon of the present that opened.
pub type Burst = [&'static str; HEIGHT];

/// The sparkle: sparks that fly out from where the present stood, and
/// thin. None of them goes below the edge it stood on.
pub const BURSTS: &[Burst] = &[
    [
        "....................",
        "....................",
        "....................",
        ".........ww.........",
        "......t..ww..t......",
        ".......wwwwww.......",
        "......t..ww..t......",
        ".........ww.........",
        "....................",
        "....................",
    ],
    [
        "....................",
        ".........tt.........",
        ".....w........w.....",
        "....................",
        "...t....w..w....t...",
        "..tt............tt..",
        "...t....w..w....t...",
        "....................",
        ".....w........w.....",
        "....................",
    ],
    [
        ".........t..........",
        "...w............w...",
        "....................",
        ".t................t.",
        "....................",
        "t.......t..t.......t",
        "....................",
        ".t................t.",
        "...w............w...",
        "....................",
    ],
    [
        "....................",
        ".w................w.",
        "....................",
        "....................",
        "t..................t",
        "....................",
        "....................",
        "....................",
        "..t..............t..",
        "....................",
    ],
];
