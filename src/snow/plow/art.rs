//! The plow's pictures: every frame, drawn as rows of characters. It faces
//! right, the way it drives, its blade before it.

/// Every frame is this many art pixels wide and high: no more than the
/// plow is, for it has to fit under the sessions' windows.
pub const WIDTH: usize = 30;
pub const HEIGHT: usize = 11;
/// How long each frame is shown, in milliseconds.
pub const FRAME_MS: u64 = 160;
/// The first column past the foot of its blade: the snow lies from there
/// on, and is gone behind it.
pub const BLADE: usize = 28;

/// What each character in a frame means. '.' is always see-through and is
/// not listed.
pub const PALETTE: &[(char, [u8; 3])] = &[
    ('k', [0x3a, 0x2c, 0x3c]), // outline
    ('o', [0xf2, 0x9d, 0x3a]), // cab and body
    ('O', [0xc9, 0x74, 0x2f]), // the load, in shade
    ('b', [0xa6, 0xd8, 0xf7]), // glass
    ('g', [0x54, 0x5a, 0x78]), // tyres
    ('c', [0xc3, 0xcb, 0xe0]), // hubs, the blade's steel
    ('y', [0xff, 0xd9, 0x5c]), // the lamp on the roof, lit; the headlamp
    ('Y', [0xc4, 0x89, 0x3a]), // the lamp on the roof, between two flashes
    ('r', [0xd9, 0x3b, 0x3f]), // the tail lamp
    ('w', [0xff, 0xff, 0xff]), // the snow it throws up
];

/// One picture: HEIGHT rows of exactly WIDTH characters (ASCII only).
pub type Frame = [&'static str; HEIGHT];

pub const FRAMES: &[Frame] = &[
    [
        "...............y..............",
        "...........kkkkkkkkk..........",
        "...........koooooook..........",
        "...........kobbbkbbk.....kk...",
        ".kkkkkkkkkkkobbbkbbkkk..kck..w",
        ".kOOOOOOOOOkooookoooook.kck...",
        ".kooooooooooooooooooook.kck.w.",
        ".rooooooooooooooooooykkkkck..w",
        ".kkkgggkkkkkkkkkgggkkkk.kck.w.",
        "...kgcgk.......kgcgk....kcckw.",
        "....kkk.........kkk.....kkkkww",
    ],
    [
        "...............Y..............",
        "...........kkkkkkkkk..........",
        "...........koooooook..........",
        "...........kobbbkbbk.....kk..w",
        ".kkkkkkkkkkkobbbkbbkkk..kck...",
        ".kOOOOOOOOOkooookoooook.kck.w.",
        ".kooooooooooooooooooook.kck..w",
        ".rooooooooooooooooooykkkkck.w.",
        ".kkkgggkkkkkkkkkgggkkkk.kck.ww",
        "...kgggk.......kgggk....kcckww",
        "....kck.........kck.....kkkkww",
    ],
];
