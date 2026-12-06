//! The visitors' pictures, drawn as rows of characters in the manner of the
//! sleigh's and the pet's: two birds, a robin and a cardinal, side on and
//! facing right, and an elf seen from the front from his shoulders up.
//! Facing the other way, each is its own picture turned over.

/// A bird: every frame is this many art pixels wide and high, and those
/// it stands in have its feet on the bottom row.
pub const BIRD_WIDTH: usize = 18;
pub const BIRD_HEIGHT: usize = 14;

/// What each character in a robin's frame means. '.' is always see-through
/// and is not listed.
pub const ROBIN_PALETTE: &[(char, [u8; 3])] = &[
    ('k', [0x3a, 0x2c, 0x3c]), // outline
    ('b', [0x8f, 0x6b, 0x4a]), // brown: crown, back, tail
    ('d', [0x64, 0x46, 0x2f]), // brown, shade: the wing
    ('l', [0xb0, 0x8a, 0x62]), // brown, light: where the light falls
    ('r', [0xe2, 0x58, 0x2a]), // the red of its face and breast
    ('w', [0xf4, 0xf0, 0xe8]), // white belly
    ('c', [0xcd, 0xc6, 0xbc]), // white, shade
    ('e', [0x1b, 0x17, 0x26]), // eye
    ('g', [0x4e, 0x40, 0x40]), // beak and legs
];

/// One picture: so many rows of exactly so many characters (ASCII only).
pub type Bird = [&'static str; BIRD_HEIGHT];

/// Which of a bird's frames is which.
pub const STAND: usize = 0;
pub const PECK: usize = 1;
pub const COCK: usize = 2;
pub const HOP: usize = 3;
pub const WINGS_UP: usize = 4;
pub const WINGS_OUT: usize = 5;
pub const WINGS_DOWN: usize = 6;
pub const FLARE: usize = 7;
pub const FRONT_ON: usize = 8;

pub const ROBIN: [Bird; 9] = [
    // Standing.
    [
        "..................",
        "..................",
        "........kkkk......",
        ".......kblbbk.....",
        "......kblbbbbk....",
        "......kbrrerrkgg..",
        ".....kbrrrrrrk....",
        "....kbbrrrrrrrk...",
        "....kbbrrrrrrrk...",
        "...kbbddbrrrrrk...",
        "..kbbbdddbrrrwwk..",
        ".kbbkkkdddbwwck...",
        ".kkk...kkkkkkk....",
        ".........g..g.....",
    ],
    // Pecking at the snow: tail up, head down, beak to the ground.
    [
        "..................",
        "..................",
        "..................",
        "..................",
        ".kk...............",
        "kbbk..kkkk........",
        ".kbbkkblbbkk......",
        "..kbbbbbbbbbkk....",
        "...kbbddbbbbbbk...",
        "...kbdddbbbbbrrk..",
        "....kbdddbbbrrrrk.",
        ".....kbbddbrrrerk.",
        "......kkwwrrrrrkgg",
        ".......kkkgkkgkkg.",
    ],
    // Its head cocked, beak up.
    [
        "..................",
        "..................",
        "........kkkk..g...",
        ".......kblbbkgg...",
        "......kblbberk....",
        "......kbrrrrrk....",
        ".....kbrrrrrrk....",
        "....kbbrrrrrrrk...",
        "....kbbrrrrrrrk...",
        "...kbbddbrrrrrk...",
        "..kbbbdddbrrrwwk..",
        ".kbbkkkdddbwwck...",
        ".kkk...kkkkkkk....",
        ".........g..g.....",
    ],
    // In a hop: its feet drawn up under it.
    [
        "..................",
        "..................",
        "........kkkk......",
        ".......kblbbk.....",
        "......kblbbbbk....",
        "......kbrrerrkgg..",
        ".....kbrrrrrrk....",
        "....kbbrrrrrrrk...",
        "....kbbrrrrrrrk...",
        "...kbbddbrrrrrk...",
        "..kbbbdddbrrrwwk..",
        ".kbbkkkdddbwwck...",
        ".kkk...kkkkkkk....",
        "..........gg......",
    ],
    // Flying: wings up,
    [
        "....kk............",
        "....kldk..........",
        ".....kldk.........",
        ".....kdddk........",
        "......kdddk.......",
        "......kddddk.kkk..",
        ".......kdddkkblbk.",
        "...kkkkkdddkbrerkg",
        "kkkbbbbbbkkbrrrrkg",
        "kbbbbbbbbbrrrrrrk.",
        ".kkkbbbbbrrrrrrk..",
        "....kkbbbrrrwwk...",
        "......kkkkkkkk....",
        "..................",
    ],
    // out,
    [
        "..................",
        "..................",
        "..................",
        "..................",
        "..................",
        ".............kkk..",
        "............kblbk.",
        "...kkkkkkkkkbrerkg",
        "kkkbldddddddkrrrkg",
        "kbbbkkkkkkkkrrrrk.",
        ".kkkbbbbbrrrrrrk..",
        "....kkbbbrrrwwk...",
        "......kkkkkkkk....",
        "..................",
    ],
    // and down.
    [
        "..................",
        "..................",
        "..................",
        "..................",
        "..................",
        ".............kkk..",
        "............kblbk.",
        "...kkkkkkkkkbrerkg",
        "kkkbbbbbbbbbrrrrkg",
        "kbbbbbkkkkkbrrrrk.",
        ".kkkbkdddddkrrrk..",
        "....kdddddkrwwk...",
        "....kldddkkkkk....",
        ".....kkkk.........",
    ],
    // Coming down to land: its wings up and back, its body tipped back,
    // its feet reaching out.
    [
        "..kk..............",
        ".kldk.............",
        ".kdldk.....kkkk...",
        "..kdddk...kblbbk..",
        "..kddddk..kbrerkgg",
        "...kddddkkbrrrrk..",
        "....kddddkrrrrrrk.",
        ".....kkddbrrrrrrk.",
        "....kbbbbbrrrrrwk.",
        "...kbbbddbrrrwwk..",
        "..kbbkkdddbwwck...",
        ".kbbk..kkkkkkk....",
        ".kbk.......g...g..",
        ".kk........gg..gg.",
    ],
    // Facing out of the window, halfway through turning about.
    [
        "..................",
        "..................",
        "......kkkkkk......",
        ".....kbblbbbk.....",
        "....kbbbbbbbbk....",
        "....kbrerrerbk....",
        "....kbrrggrrbk....",
        "...kbrrrrrrrrbk...",
        "...kbrrrrrrrrbk...",
        "...kdbrrwwrrbdk...",
        "...kddbwwwwbddk...",
        "....kkdwwwwdkk....",
        ".....kkkkkkkk.....",
        ".......g..g.......",
    ],
];

/// The cardinal: a male, red all over, with a crest and a black mask, and
/// a longer tail than the robin's. It has the robin's frames, one for one,
/// at the robin's size, so that either does all the robin does.
pub const CARDINAL_PALETTE: &[(char, [u8; 3])] = &[
    ('k', [0x3a, 0x2c, 0x3c]), // outline
    ('R', [0xd8, 0x26, 0x2c]), // red
    ('a', [0x9a, 0x18, 0x20]), // red, shade: wings and tail
    ('l', [0xf2, 0x64, 0x5c]), // red, light
    ('x', [0x12, 0x0e, 0x12]), // the black mask
    ('w', [0xf4, 0xf0, 0xe8]), // the glint in its eye
    ('o', [0xf0, 0x8a, 0x3c]), // beak
    ('g', [0x4e, 0x40, 0x40]), // legs
];

pub const CARDINAL: [Bird; 9] = [
    // Standing.
    [
        "....kk............",
        "....kRkk..........",
        ".....kRRkkk.......",
        ".....kRRRRRk......",
        "......kRlRRRkk....",
        "......kRRxxwxook..",
        ".....kRRRxxxxoook.",
        "....kaRRRRRxxkkk..",
        "....kaRRRRRRRk....",
        "...kaaaRRRRRRk....",
        "..kaaaaaRRRRRk....",
        ".kaakkaaRRRRk.....",
        "kaak..kkkkkk......",
        "kkk......g..g.....",
    ],
    // Pecking at the snow.
    [
        "..................",
        "..................",
        "..................",
        "..................",
        "..................",
        "...........kk.....",
        "...........kRk....",
        "..kk.kkkkkkkRRk...",
        ".kaakaRRRRRRRRRk..",
        "kaaaaRRlRRRRRxxkk.",
        "kaakaaRRRRRRxwxxk.",
        ".kk..kaRRRRRxxxook",
        "......kkkkkkkkkook",
        ".........g..g...k.",
    ],
    // Its head cocked, beak up.
    [
        "....kk.......kk...",
        "....kRkk....kook..",
        ".....kRRkkkkook...",
        ".....kRRRxxxxok...",
        "......kRlxxwxk....",
        "......kRRxxxxk....",
        ".....kRRRRRxxk....",
        "....kaRRRRRRRk....",
        "....kaRRRRRRRk....",
        "...kaaaRRRRRRk....",
        "..kaaaaaRRRRRk....",
        ".kaakkaaRRRRk.....",
        "kaak..kkkkkk......",
        "kkk......g..g.....",
    ],
    // In a hop.
    [
        "....kk............",
        "....kRkk..........",
        ".....kRRkkk.......",
        ".....kRRRRRk......",
        "......kRlRRRkk....",
        "......kRRxxwxook..",
        ".....kRRRxxxxoook.",
        "....kaRRRRRxxkkk..",
        "....kaRRRRRRRk....",
        "...kaaaRRRRRRk....",
        "..kaaaaaRRRRRk....",
        ".kaakkaaRRRRk.....",
        "kaak..kkkkkk......",
        "kkk.......gg......",
    ],
    // Flying: wings up,
    [
        "....kk............",
        "....klak...kk.....",
        ".....klak..kRk....",
        ".....kaaak..kRkk..",
        "......kaaak.kRRRk.",
        "......kaaaakRxwxok",
        ".......kaaakRxxxoo",
        "kkkk.kkkaaakRRxxkk",
        "kaaakkRRRkkRRRRRk.",
        ".kaaaaRRRRRRRRRk..",
        "..kkkkkRRRRRRRk...",
        "......kkkkkkkk....",
        "..................",
        "..................",
    ],
    // out,
    [
        "..................",
        "..................",
        "...........kk.....",
        "...........kRk....",
        "............kRkk..",
        "............kRRRk.",
        "...........kRxwxok",
        "kkkk.kkkkkkkRxxxoo",
        "kaaakRlaaaaakRxxkk",
        ".kaaaakkkkkkRRRRk.",
        "..kkkkkRRRRRRRRk..",
        "......kkkkkkkk....",
        "..................",
        "..................",
    ],
    // and down.
    [
        "..................",
        "..................",
        "...........kk.....",
        "...........kRk....",
        "............kRkk..",
        "............kRRRk.",
        "...........kRxwxok",
        "kkkk.kkkkkkkRxxxoo",
        "kaaakRRRRRRRRRxxkk",
        ".kaaaaRkkkkkRRRRk.",
        "..kkkkkaaaaakRRk..",
        ".....kaaaaakkkk...",
        ".....klaaakk......",
        "......kkkk........",
    ],
    // Coming down to land.
    [
        "..kk.......kk.....",
        "..kaak.....kRk....",
        "...kaak....kRRkk..",
        "...kaaak..kRRRRRk.",
        "....kaaak.kRxxwxok",
        "....kaaaakRxxxxook",
        ".....kaaakRRxxkkk.",
        ".....kkaaRRRRRRk..",
        "....kaaaRRRRRRRk..",
        "...kaaaaRRRRRRk...",
        "..kaakkaaRRRRk....",
        ".kaak..kkkkkk.....",
        ".kak.......g...g..",
        ".kk........gg..gg.",
    ],
    // Facing out, halfway through turning about.
    [
        ".......kk.........",
        ".......kRk........",
        "........kRkkk.....",
        ".......kRRRRRk....",
        "......kRRRRRRRk...",
        ".....kRxxRRxxRk...",
        "....kRxwxooxwxRk..",
        "....kRRxxooxxRRk..",
        "....kaRRxxxxRRak..",
        "....kaRRRRRRRRak..",
        "....kaaRRRRRRaak..",
        ".....kaaRRRRaak...",
        "......kkkkkkkk....",
        "........g..g......",
    ],
];

/// How long each frame of a bird's wingbeat is shown, in milliseconds,
/// and the beat: up, out, down, out.
pub const BEAT_MS: u64 = 70;
pub const BEAT: [usize; 4] = [WINGS_UP, WINGS_OUT, WINGS_DOWN, WINGS_OUT];

/// The elf: every frame is this many art pixels wide and high.
pub const ELF_WIDTH: usize = 22;
pub const ELF_HEIGHT: usize = 20;
/// How many rows from the top his eyes end: what must show of him, at the
/// least, when he comes up from behind a window's top edge.
pub const ELF_EYES: usize = 14;

pub const ELF_PALETTE: &[(char, [u8; 3])] = &[
    ('k', [0x3a, 0x2c, 0x3c]), // outline
    ('G', [0x4f, 0xb8, 0x6a]), // green: hat, coat
    ('g', [0x2f, 0x80, 0x48]), // green, shade
    ('y', [0xf3, 0xcb, 0x6b]), // gold: the bell on his hat, a button
    ('Y', [0xc4, 0x89, 0x3a]), // gold, shade
    ('h', [0xd9, 0x3b, 0x3f]), // red: hatband, collar
    ('s', [0xf6, 0xc3, 0x9c]), // face, ears, hand
    ('n', [0xdc, 0x9a, 0x78]), // inside his ears
    ('p', [0xee, 0x8f, 0x9a]), // cheeks
    ('H', [0xc9, 0x7a, 0x3a]), // hair
    ('m', [0x9e, 0x24, 0x33]), // mouth
    ('e', [0x1b, 0x17, 0x26]), // eyes
];

pub type Elf = [&'static str; ELF_HEIGHT];

/// Which of the elf's frames is which. He looks to his right as the
/// picture is drawn (`RIGHT`), and so to the left in it turned over.
pub const FRONT: usize = 0;
pub const LEFT: usize = 1;
pub const RIGHT: usize = 2;
pub const BLINK: usize = 3;
pub const WAVE: usize = 4;
pub const WAVE_OVER: usize = 5;

pub const ELF: [Elf; 6] = [
    // Looking straight out.
    [
        "..............kkk.....",
        ".............kyyyk....",
        "............kGkYk.....",
        "...........kGGkk......",
        "..........kGGgk.......",
        ".........kGGGgk.......",
        "........kGGGGGgk......",
        ".......kGGGGGGgk......",
        "......kGGGGGGGgk......",
        "..k..khhhhhhhhhhk..k..",
        "..kk..kHHssssHHk..kk..",
        "..knk.kHssssssHk.knk..",
        "..knnnksessssesknnnk..",
        "...knnksessssesknnk...",
        "....kkkpsssssspkkk....",
        "......ksssmmsssk......",
        ".......kssssssk.......",
        ".....kkkkkkkkkkkk.....",
        "....kGGhhhhhhhhGGk....",
        "...kGGGGGhyyhGGGGGk...",
    ],
    // Looking to the left,
    [
        "..............kkk.....",
        ".............kyyyk....",
        "............kGkYk.....",
        "...........kGGkk......",
        "..........kGGgk.......",
        ".........kGGGgk.......",
        "........kGGGGGgk......",
        ".......kGGGGGGgk......",
        "......kGGGGGGGgk......",
        "..k..khhhhhhhhhhk..k..",
        "..kk..kHHssssHHk..kk..",
        "..knk.kHssssssHk.knk..",
        "..knnnkessssessknnnk..",
        "...knnkessssessknnk...",
        "....kkkpsssssspkkk....",
        "......ksssmmsssk......",
        ".......kssssssk.......",
        ".....kkkkkkkkkkkk.....",
        "....kGGhhhhhhhhGGk....",
        "...kGGGGGhyyhGGGGGk...",
    ],
    // and to the right.
    [
        "..............kkk.....",
        ".............kyyyk....",
        "............kGkYk.....",
        "...........kGGkk......",
        "..........kGGgk.......",
        ".........kGGGgk.......",
        "........kGGGGGgk......",
        ".......kGGGGGGgk......",
        "......kGGGGGGGgk......",
        "..k..khhhhhhhhhhk..k..",
        "..kk..kHHssssHHk..kk..",
        "..knk.kHssssssHk.knk..",
        "..knnnkssesssseknnnk..",
        "...knnkssesssseknnk...",
        "....kkkpsssssspkkk....",
        "......ksssmmsssk......",
        ".......kssssssk.......",
        ".....kkkkkkkkkkkk.....",
        "....kGGhhhhhhhhGGk....",
        "...kGGGGGhyyhGGGGGk...",
    ],
    // Blinking.
    [
        "..............kkk.....",
        ".............kyyyk....",
        "............kGkYk.....",
        "...........kGGkk......",
        "..........kGGgk.......",
        ".........kGGGgk.......",
        "........kGGGGGgk......",
        ".......kGGGGGGgk......",
        "......kGGGGGGGgk......",
        "..k..khhhhhhhhhhk..k..",
        "..kk..kHHssssHHk..kk..",
        "..knk.kHssssssHk.knk..",
        "..knnnkssssssssknnnk..",
        "...knnkkksssskkknnk...",
        "....kkkpsssssspkkk....",
        "......ksssmmsssk......",
        ".......kssssssk.......",
        ".....kkkkkkkkkkkk.....",
        "....kGGhhhhhhhhGGk....",
        "...kGGGGGhyyhGGGGGk...",
    ],
    // Waving, a hand up beside his face.
    [
        "..............kkk.....",
        ".............kyyyk....",
        "............kGkYk.....",
        "...........kGGkk......",
        "..........kGGgk.......",
        ".........kGGGgk.......",
        "........kGGGGGgk......",
        ".......kGGGGGGgk......",
        "......kGGGGGGGgk......",
        "..k..khhhhhhhhhhk..k..",
        "..kk..kHHssssHHk..kk..",
        "..knk.kHssssssHk.knk..",
        "..knnnksessssesknnnk.k",
        "...knnksessssesknnkskk",
        "....kkkpsssssspkkksssk",
        "......ksssmmsssk.ksssk",
        ".......kssssssk...kssk",
        ".....kkkkkkkkkkkk.kGk.",
        "....kGGhhhhhhhhGGkkGk.",
        "...kGGGGGhyyhGGGGGkGk.",
    ],
    // and the hand tipped over, the other way of the wave.
    [
        "..............kkk.....",
        ".............kyyyk....",
        "............kGkYk.....",
        "...........kGGkk......",
        "..........kGGgk.......",
        ".........kGGGgk.......",
        "........kGGGGGgk......",
        ".......kGGGGGGgk......",
        "......kGGGGGGGgk......",
        "..k..khhhhhhhhhhk..k..",
        "..kk..kHHssssHHk..kk..",
        "..knk.kHssssssHk.knk..",
        "..knnnksessssesknnnk..",
        "...knnksessssesknnk.kk",
        "....kkkpsssssspkkk.ksk",
        "......ksssmmsssk..kssk",
        ".......kssssssk...kssk",
        ".....kkkkkkkkkkkk.kGk.",
        "....kGGhhhhhhhhGGkkGk.",
        "...kGGGGGhyyhGGGGGkGk.",
    ],
];

/// The elf lying over on his side, for peeking out past a window's side
/// edge: the upright frames turned a quarter, so that the top of his head
/// and his hat point out to the right, away from the window, his chin and
/// his collar to the left, where the window hides them and the rest of him.
/// His ears lie swept back along his hat, and his waving hand is above his
/// head. Drawn for the right side of a window, and turned over for the
/// left. Every frame is this many art pixels wide and high.
pub const ELF_SIDEWAYS_WIDTH: usize = 20;
pub const ELF_SIDEWAYS_HEIGHT: usize = 20;
/// How many columns from his picture's left his eyes begin when he looks
/// back towards the window, the furthest in they go: what must show of
/// him, at the least, from the right of that, when he comes out from
/// behind a window's side, so that his eyes are whole whichever way he looks.
pub const ELF_SIDEWAYS_EYES: usize = 5;

pub type ElfSideways = [&'static str; ELF_SIDEWAYS_HEIGHT];

/// The sideways frames come after the upright ones, the same poses in the
/// same order: `SIDEWAYS + FRONT` is him looking straight out on his side.
/// Looking `LEFT` he looks back towards the window, and `RIGHT` out, away
/// from it (turned over, the other way about, as the upright ones).
pub const SIDEWAYS: usize = 6;

pub const ELF_SIDEWAYS: [ElfSideways; 6] = [
    // Looking straight out.
    [
        "....................",
        "....................",
        ".............kk.....",
        "k....kkkkkkkknk.....",
        "Gk..knnnnnnnnk....k.",
        "GGk.knnnnnkkk....kyk",
        "GGk.kkkkkkhkkk..kYyk",
        "GhkkspssHHhgggkkkkyk",
        "GhkssseesHhGGGggGGk.",
        "hhkssssssshGGGGGGk..",
        "yhksmssssshGGGGGk...",
        "yhksmssssshGGGGk....",
        "hhkssssssshGGGk.....",
        "GhkssseesHhGGk......",
        "GhkkspssHHhGk.......",
        "GGk.kkkkkkhk........",
        "GGk.knnnnnkkk.......",
        "Gk..knnnnnnnnk......",
        "k....kkkkkkkknk.....",
        ".............kk.....",
    ],
    // Looking back, towards the window (towards his chin),
    [
        "....................",
        "....................",
        ".............kk.....",
        "k....kkkkkkkknk.....",
        "Gk..knnnnnnnnk....k.",
        "GGk.knnnnnkkk....kyk",
        "GGk.kkkkkkhkkk..kYyk",
        "GhkkspssHHhgggkkkkyk",
        "GhksseessHhGGGggGGk.",
        "hhkssssssshGGGGGGk..",
        "yhksmssssshGGGGGk...",
        "yhksmssssshGGGGk....",
        "hhkssssssshGGGk.....",
        "GhksseessHhGGk......",
        "GhkkspssHHhGk.......",
        "GGk.kkkkkkhk........",
        "GGk.knnnnnkkk.......",
        "Gk..knnnnnnnnk......",
        "k....kkkkkkkknk.....",
        ".............kk.....",
    ],
    // and out, away from it (towards his hat).
    [
        "....................",
        "....................",
        ".............kk.....",
        "k....kkkkkkkknk.....",
        "Gk..knnnnnnnnk....k.",
        "GGk.knnnnnkkk....kyk",
        "GGk.kkkkkkhkkk..kYyk",
        "GhkkspssHHhgggkkkkyk",
        "GhksssseeHhGGGggGGk.",
        "hhkssssssshGGGGGGk..",
        "yhksmssssshGGGGGk...",
        "yhksmssssshGGGGk....",
        "hhkssssssshGGGk.....",
        "GhksssseeHhGGk......",
        "GhkkspssHHhGk.......",
        "GGk.kkkkkkhk........",
        "GGk.knnnnnkkk.......",
        "Gk..knnnnnnnnk......",
        "k....kkkkkkkknk.....",
        ".............kk.....",
    ],
    // Blinking.
    [
        "....................",
        "....................",
        ".............kk.....",
        "k....kkkkkkkknk.....",
        "Gk..knnnnnnnnk....k.",
        "GGk.knnnnnkkk....kyk",
        "GGk.kkkkkkhkkk..kYyk",
        "GhkkspksHHhgggkkkkyk",
        "GhkssskssHhGGGggGGk.",
        "hhkssssssshGGGGGGk..",
        "yhksmssssshGGGGGk...",
        "yhksmssssshGGGGk....",
        "hhkssssssshGGGk.....",
        "GhkssskssHhGGk......",
        "GhkkspksHHhGk.......",
        "GGk.kkkkkkhk........",
        "GGk.knnnnnkkk.......",
        "Gk..knnnnnnnnk......",
        "k....kkkkkkkknk.....",
        ".............kk.....",
    ],
    // Waving, his hand above his head,
    [
        "...kkkkk............",
        "kkksssk.............",
        "GGGssssk.....kk.....",
        "kkkksskkkkkkknk.....",
        "Gk..knnnnnnnnk....k.",
        "GGk.knnnnnkkk....kyk",
        "GGk.kkkkkkhkkk..kYyk",
        "GhkkspssHHhgggkkkkyk",
        "GhkssseesHhGGGggGGk.",
        "hhkssssssshGGGGGGk..",
        "yhksmssssshGGGGGk...",
        "yhksmssssshGGGGk....",
        "hhkssssssshGGGk.....",
        "GhkssseesHhGGk......",
        "GhkkspssHHhGk.......",
        "GGk.kkkkkkhk........",
        "GGk.knnnnnkkk.......",
        "Gk..knnnnnnnnk......",
        "k....kkkkkkkknk.....",
        ".............kk.....",
    ],
    // and the hand tipped over, the other way of the wave.
    [
        "...kkkk.............",
        "kkksssk.............",
        "GGGssk.......kk.....",
        "kkkkkkkkkkkkknk.....",
        "Gk..knnnnnnnnk....k.",
        "GGk.knnnnnkkk....kyk",
        "GGk.kkkkkkhkkk..kYyk",
        "GhkkspssHHhgggkkkkyk",
        "GhkssseesHhGGGggGGk.",
        "hhkssssssshGGGGGGk..",
        "yhksmssssshGGGGGk...",
        "yhksmssssshGGGGk....",
        "hhkssssssshGGGk.....",
        "GhkssseesHhGGk......",
        "GhkkspssHHhGk.......",
        "GGk.kkkkkkhk........",
        "GGk.knnnnnkkk.......",
        "Gk..knnnnnnnnk......",
        "k....kkkkkkkknk.....",
        ".............kk.....",
    ],
];
