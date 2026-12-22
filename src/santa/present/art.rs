//! The presents' pictures, drawn as rows of characters in the manner of
//! the pet and of all that comes by in the winter, at their size of pixel
//! (two points: see `present::pixel`), with their dark outline and the
//! light from the upper left. There are six, no two wrapped alike, each
//! with a lid that comes off and a bow on it. They could have come off the
//! pile on the sleigh, which is drawn smaller, being further off.

/// How many presents there are to tell apart.
pub const DESIGNS: usize = 6;
/// The room a present has: every one is drawn in this many art pixels, in
/// the middle of them, and stands on the bottom row.
pub const BOX_WIDTH: usize = 30;
pub const BOX_HEIGHT: usize = 20;
/// The room its picture has: the present's own stands in the middle of it,
/// at the bottom, with room about it for its glow and above it to hop.
pub const WIDTH: usize = 44;
pub const HEIGHT: usize = 28;
/// Where a present's room starts in its picture.
pub const INSET: (usize, usize) = ((WIDTH - BOX_WIDTH) / 2, HEIGHT - BOX_HEIGHT);

/// What each character means. '.' is always see-through and is not
/// listed. The colours are the sleigh's, each with a light and a shade,
/// and a turquoise, so that each of the six has a ribbon of its own
/// colour.
pub const PALETTE: &[(char, [u8; 3])] = &[
    ('k', [0x3a, 0x2c, 0x3c]), // outline
    ('w', [0xff, 0xff, 0xff]), // white: stripes, checks, a glint, sparks
    ('c', [0xc3, 0xcb, 0xe0]), // white, shade
    ('H', [0xf0, 0x6e, 0x66]), // red, lit
    ('h', [0xd9, 0x3b, 0x3f]), // red
    ('a', [0x9e, 0x24, 0x33]), // red, shade
    ('Z', [0xff, 0xe9, 0xae]), // gold, lit
    ('y', [0xf3, 0xcb, 0x6b]), // gold
    ('Y', [0xc4, 0x89, 0x3a]), // gold, shade
    ('m', [0x9c, 0xe8, 0xb4]), // green, lit
    ('G', [0x5f, 0xd1, 0x8a]), // green
    ('g', [0x3f, 0xa5, 0x6b]), // green, shade
    ('C', [0xa9, 0xcc, 0xff]), // blue, lit
    ('B', [0x6a, 0xa6, 0xf8]), // blue
    ('b', [0x48, 0x78, 0xc8]), // blue, shade
    ('R', [0xff, 0xa9, 0xb8]), // pink, lit
    ('r', [0xee, 0x6f, 0x8c]), // pink
    ('p', [0xc2, 0x4f, 0x72]), // pink, shade
    ('U', [0xd0, 0xba, 0xff]), // purple, lit
    ('V', [0xa9, 0x8b, 0xe0]), // purple
    ('v', [0x7d, 0x62, 0xb8]), // purple, shade
    ('T', [0x9a, 0xee, 0xe6]), // turquoise, lit
    ('q', [0x45, 0xd0, 0xc8]), // turquoise
    ('Q', [0x2e, 0x9e, 0xa0]), // turquoise, shade
];

/// One present: BOX_HEIGHT rows of exactly BOX_WIDTH characters.
pub type Wrapped = [&'static str; BOX_HEIGHT];

/// The six, in the order they are numbered from one.
pub const PRESENTS: [Wrapped; DESIGNS] = [
    // A red box, tied in gold.
    [
        "........kkkk......kkkk........",
        ".......kZZyyk....kZZyyk.......",
        "......kZykkyyk..kyykkyYk......",
        "......kZykYyykkkkyyYkyYk......",
        "......kZyyyyYYZZyYYyyyYk......",
        ".......kYYYykkZyYkyYYYk.......",
        "....kkkkkkkkkkyykkkkkkkkkk....",
        "....kHHHHHHHHZyyyHHHHHHaak....",
        "....kHhhhhhhhZyyyhhhhhhaak....",
        "....kaaaaaaaayYYYaaaaaaaak....",
        "....kkkkkkkkkkkkkkkkkkkkkk....",
        ".....kHhhhhhhZyyYhhhhhaak.....",
        ".....kHhhhhhhZyyYhhhhhaak.....",
        ".....kHhhhhhhZyyYhhhhhaak.....",
        ".....kHhhhhhhZyyYhhhhhaak.....",
        ".....kHhhhhhhZyyYhhhhhaak.....",
        ".....kHhhhhhhZyyYhhhhhaak.....",
        ".....khhhhhhhZyyYhhhhhaak.....",
        ".....kaaaaaaaYYYYaaaaaaak.....",
        ".....kkkkkkkkkkkkkkkkkkkk.....",
    ],
    // A slim, tall one in blue and white stripes, tied in pink.
    [
        "..........kkk....kkk..........",
        ".........kRRrk..kRrrk.........",
        "........kRrkrrkkrrkrpk........",
        "........kRrkrrRRrrpkpk........",
        ".........krrrpRrprrrk.........",
        "........kkkkkkrrkkkkkk........",
        "........kCCCCRrrpCCbbk........",
        "........kCBBBRrrpBBbbk........",
        "........kbbbbrpppbbbbk........",
        "........kkkkkkkkkkkkkk........",
        ".........kwwwRrrpwwck.........",
        ".........kCBBRrrpBBbk.........",
        ".........kCBBRrrpBBbk.........",
        ".........kwwwRrrpwwck.........",
        ".........kwwwRrrpwwck.........",
        ".........kCBBRrrpBBbk.........",
        ".........kCBBRrrpBBbk.........",
        ".........kwwwRrrpwwck.........",
        ".........kwwwRrrpwwck.........",
        ".........kkkkkkkkkkkk.........",
    ],
    // A wide, flat green one with gold dots, tied in red.
    [
        "..............................",
        "..............................",
        "..............................",
        ".......kkkkk......kkkkk.......",
        "......kHHhhhkk..kkHHhhak......",
        ".....kHhhkkhhhkkhhhkkhhak.....",
        ".....kHhhhhhhHHhhhhhhhhak.....",
        "......kaaaaakkhakkaaaaak......",
        "kkkkkkkkkkkkkkkkkkkkkkkkkkkkkk",
        "kmmmmmmmmmmmHhhhhammmmmmmmgggk",
        "kmGGGGGGGGGGHhhhhaGGGGGGGGgggk",
        "kggggggggggghaaaaagggggggggggk",
        "kkkkkkkkkkkkkkkkkkkkkkkkkkkkkk",
        ".kmGyGGGGyGGHhhhhaGyGGGGyGggk.",
        ".kmGGGGGGGGGHhhhhaGGGGGGGGggk.",
        ".kmGGGyGGGGyHhhhhaGGGyGGGGygk.",
        ".kmGGGGGGGGGHhhhhaGGGGGGGGggk.",
        ".kmyGGGGyGGGHhhhhayGGGGyGGggk.",
        ".kggggggggggaaaaaaggggggggggk.",
        ".kkkkkkkkkkkkkkkkkkkkkkkkkkkk.",
    ],
    // A round one in purple, tied in turquoise.
    [
        "..........kkk....kkk..........",
        ".........kTTqk..kTqqk.........",
        "........kTqkqqkkqqkqQk........",
        "........kTqkqqTTqqQkQk........",
        ".........kqqqQTqQqqqk.........",
        "..........kkkkqqkkkk..........",
        "...........kkTqqQkk...........",
        ".........kkUUTqqQVVkk.........",
        "........kUUUUTqqQVVVVk........",
        ".......kUUUUVTqqQVVVVVk.......",
        "......kUUUUVVTqqQVVVVVVk......",
        "......kqqqqqqTqqQqqqqqqk......",
        ".....kqqqqqqqTqqQqqqqQQQk.....",
        ".....kVVVVVVVTqqQVVVvvvvk.....",
        "......kVVVVVVTqqQVvvvvvk......",
        "......kVVVVVVTqqQvvvvvvk......",
        ".......kVVVVVTqqQvvvvvk.......",
        "........kVVVVTqqQvvvvk........",
        ".........kkVvTqqQvvkk.........",
        "...........kkkkkkkk...........",
    ],
    // A box in pink and white checks, tied in blue.
    [
        "..............................",
        "........kkkk......kkkk........",
        ".......kCCBBk....kCCBBk.......",
        "......kCBkkBBk..kBBkkBbk......",
        "......kCBkbBBkkkkBBbkBbk......",
        "......kCBBBBbbCCBbbBBBbk......",
        ".......kbbbBkkCBbkBbbbk.......",
        "....kkkkkkkkkkBBkkkkkkkkkk....",
        "....kRRRRRRRRCBBbRRRRRRppk....",
        "....kRrrrrrrrCBBbrrrrrrppk....",
        "....kppppppppBbbbppppppppk....",
        "....kkkkkkkkkkkkkkkkkkkkkk....",
        ".....krrrwwwrCBBbwrrrwcck.....",
        ".....krrrwwwrCBBbwrrrwcck.....",
        ".....kwwwrrrwCBBbrwwwrppk.....",
        ".....kwwwrrrwCBBbrwwwrppk.....",
        ".....krrrwwwrCBBbwrrrwcck.....",
        ".....krrrwwwrCBBbwrrrwcck.....",
        ".....kwwwrrrwCBBbrwwwrppk.....",
        ".....kkkkkkkkkkkkkkkkkkkk.....",
    ],
    // A white box with red stripes down it, tied in green.
    [
        "..............................",
        ".......kkkkk......kkkkk.......",
        "......kmmGGGkk..kkmmGGgk......",
        ".....kmGGkkGGGkkGGGkkGGgk.....",
        ".....kmGGGGGGmmGGGGGGGGgk.....",
        "......kgggggkkGgkkgggggk......",
        "......kkkkkkkkkkkkkkkkkk......",
        "......kwwhhwwmGGghhwwhhk......",
        "......kwwhhwwmGGghhwwhhk......",
        "......kccaaccGgggaaccaak......",
        "......kkkkkkkkkkkkkkkkkk......",
        ".......kwwhhwmGGgwhhcck.......",
        ".......kwwhhwmGGgwhhcck.......",
        ".......kwwhhwmGGgwhhcck.......",
        ".......kwwhhwmGGgwhhcck.......",
        ".......kwwhhwmGGgwhhcck.......",
        ".......kwwhhwmGGgwhhcck.......",
        ".......kwwhhwmGGgwhhcck.......",
        ".......kwwhhwmGGgwhhcck.......",
        ".......kkkkkkkkkkkkkkkk.......",
    ],
];

/// Where each one's lid is: its first row, over which is the bow, and the
/// first row of the box under it. The lid with its bow moves on its own
/// (see `wiggle`), and comes off when the present is opened.
pub const LIDS: [(usize, usize); DESIGNS] = [(6, 11), (5, 10), (8, 13), (5, 10), (7, 12), (6, 11)];

/// The colour of each one's ribbon, which its glow has and the burst it
/// opens with takes: no two the same.
pub const RIBBONS: [char; DESIGNS] = ['y', 'r', 'h', 'q', 'B', 'G'];
