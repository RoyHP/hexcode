//! What can be in a present, drawn as rows of characters in the manner of
//! the presents themselves and of the pet: small and chunky, a dark
//! outline, a handful of colours. Each stands on its last row. On the
//! app's dark background the outline all but vanishes, so every shape is
//! carried by its fill: a thing drawn only in outline would not be seen.

/// What each character means. '.' is always see-through and is not
/// listed. The first ones are the presents' own colours, so that a gift
/// and its wrapping go together.
pub const PALETTE: &[(char, [u8; 3])] = &[
    ('k', [0x3a, 0x2c, 0x3c]), // outline
    ('e', [0x1b, 0x17, 0x26]), // eyes, the darkest
    ('w', [0xff, 0xff, 0xff]), // white, glints
    ('c', [0xc3, 0xcb, 0xe0]), // white, shade
    ('s', [0x9a, 0xa3, 0xb8]), // steel, grey
    ('S', [0x6a, 0x70, 0x88]), // grey, shade
    ('h', [0xd9, 0x3b, 0x3f]), // red
    ('a', [0x9e, 0x24, 0x33]), // red, shade
    ('o', [0xf0, 0x8a, 0x3a]), // orange
    ('O', [0xc0, 0x60, 0x2a]), // orange, shade
    ('u', [0xff, 0xdc, 0x3c]), // bright yellow
    ('y', [0xf3, 0xcb, 0x6b]), // gold
    ('Y', [0xc4, 0x89, 0x3a]), // gold, shade
    ('L', [0xc8, 0xe8, 0x46]), // lime
    ('G', [0x5f, 0xd1, 0x8a]), // green
    ('g', [0x3f, 0xa5, 0x6b]), // green, shade
    ('m', [0x9c, 0xe8, 0xb4]), // green, lit
    ('B', [0x6a, 0xa6, 0xf8]), // blue
    ('b', [0x48, 0x78, 0xc8]), // blue, shade
    ('n', [0x34, 0x4a, 0x8a]), // navy
    ('r', [0xee, 0x6f, 0x8c]), // pink
    ('p', [0xc2, 0x4f, 0x72]), // pink, shade
    ('V', [0xa9, 0x8b, 0xe0]), // purple
    ('v', [0x7d, 0x62, 0xb8]), // purple, shade
    ('q', [0x45, 0xd0, 0xc8]), // turquoise
    ('Q', [0x2e, 0x9e, 0xa0]), // turquoise, shade
    ('l', [0xf6, 0xd8, 0xb0]), // cream, a face
    ('t', [0xd4, 0x9a, 0x5e]), // tan, light wood
    ('T', [0xa8, 0x6e, 0x3c]), // wood, fur
    ('d', [0x6e, 0x48, 0x2c]), // dark brown, chocolate
];

pub const BICYCLE: &[&str] = &[
    "....dddd.....sss....",
    "......s.......s.....",
    "......h.......s.....",
    ".......hhhhhhhs.....",
    "..ssss.h....h.ssss..",
    ".s....sh...h.s.s..s.",
    "s......sh.h.s..s...s",
    "s..cchhshy..s..cc..s",
    "s..cc..s.y..s..cc..s",
    "s......s....s......s",
    ".S....S......S....S.",
    "..SSSS........SSSS..",
];

pub const TEDDY: &[&str] = &[
    "..kkk......kkk..",
    ".kTtTk....kTtTk.",
    ".kTTTkkkkkkTTTk.",
    "..kkTTTTTTTTkk..",
    "...kTTTTTTTTk...",
    "..kTTeTTTTeTTk..",
    "..kTTTTttTTTTk..",
    "..kTTTteetTTTk..",
    "...kTTTttTTTk...",
    "..kkhhkhhkhhkk..",
    ".kTTkahhhhakTTk.",
    ".kTTkTttttTkTTk.",
    "..kkkttttttkkk..",
    "..kTTkttttkTTk..",
    "..kttTkkkkTttk..",
    "..kkkk....kkkk..",
];

pub const TRAIN: &[&str] = &[
    "..kkkk..............",
    "..kSSk......kkkkkkk.",
    "..kssk......khhhhhk.",
    ".kkkkkkkkkkkkhBBBhk.",
    "khhhhhhhhhhhkhBBBhk.",
    "kuhhhhhhhhhhkhhhhhk.",
    "khhhhhhhhhhhkhhhhhk.",
    "kyyyyyyyyyyyyyyyyyk.",
    "kkkkkkkkkkkkkkkkkkkk",
    ".ksssk..ksssk..ksssk",
    ".kscsk..kscsk..kscsk",
    "..kkk....kkk....kkk.",
];

pub const ROCKET: &[&str] = &[
    ".....kk.....",
    "....khhk....",
    "...khhhak...",
    "...kwwwck...",
    "..kwwwwwck..",
    "..kwkkkwck..",
    "..kkBBbkck..",
    "..kkbBbkck..",
    "..kwkkkwck..",
    "..kwwwwwck..",
    ".kkwwwwwckk.",
    "khkwwwwwckhk",
    "khhkwwwckhak",
    "khhkkkkkkhak",
    "kkk.kyyk.kkk",
    "....kuuk....",
    ".....oo.....",
    ".....o......",
];

pub const ROBOT: &[&str] = &[
    "......kk......",
    ".....khhk.....",
    "......kk......",
    "......ks......",
    "...kkkkkkkk...",
    "..kccccccccck.",
    "..kcqqccqqcSk.",
    "..kcqqccqqcSk.",
    "..kcccccccsSk.",
    "..kckekekecSk.",
    "...kkkkkkkkk..",
    ".kkkssssssskk.",
    "kskscyhsBscsk.",
    "kskssssssssksk",
    "kskscccccccksk",
    "kk.kssssssk.kk",
    "...ksk..ksk...",
    "..kkkk..kkkk..",
];

pub const KITE: &[&str] = &[
    "......k......",
    ".....kck.....",
    "....kBchk....",
    "...kBBchhk...",
    "..kBBBchhhk..",
    ".kccccccccck.",
    "..kyyycGGGk..",
    "...kyycGGk...",
    "....kycGk....",
    ".....kck.....",
    "......c......",
    ".......c.....",
    "......hkh....",
    ".......c.....",
    "........c....",
    ".......hkh...",
    "........c....",
    ".........c...",
];

pub const BALL: &[&str] = &[
    "....kkkkkk....",
    "..khwwBBBwwk..",
    ".khwwwBBBwwyk.",
    ".khhwwBBBwwyk.",
    "khhhwwBBBwwyyk",
    "khhhwwBBBwwyyk",
    "khhhwwBBBwwyyk",
    "khhhwwBBBwwyyk",
    "khhhwwBBBwwyyk",
    "khhhwwBBBwwyyk",
    ".kaaccbbbccYk.",
    ".kaaccbbbccYk.",
    "..kaccbbbcck..",
    "....kkkkkk....",
];

pub const SKATEBOARD: &[&str] = &[
    "kk................kk",
    "kVk..............kVk",
    ".kVVVVVVVVVVVVVVVVk.",
    "..kvvvvvvvvvvvvvvk..",
    "....ksk......ksk....",
    "...kqqqk....kqqqk...",
    "...kQQQk....kQQQk...",
    "....kkk......kkk....",
];

pub const GUITAR: &[&str] = &[
    "...kkk....",
    "..ksdsk...",
    "...kdk....",
    "...kTk....",
    "...kTk....",
    "...kTk....",
    "...kTk....",
    "..kkTkk...",
    "..koTok...",
    ".kooToOk..",
    ".kooToOk..",
    "..koTOk...",
    ".kooToOOk.",
    "kooTeTOOk.",
    "koooeoOOk.",
    "koodddOOk.",
    ".kOOOOOk..",
    "..kkkkk...",
];

pub const BOOK: &[&str] = &[
    ".kkkk......kkkk.",
    "kwwwwkk..kkwwwwk",
    "kwccwwwkkwwwccwk",
    "kwwwwccwwccwwwwk",
    "kwccwwwwwwwwccwk",
    "kwwwwccwwccwwwwk",
    "kwccwwwwwwwwccwk",
    "kwwwwwwwwwwwwwwk",
    "khkkkkkkkkkkkkhk",
    "khhhhhhkkhhhhhhk",
    ".kkkkkkkkkkkkkk.",
];

pub const JUMPER: &[&str] = &[
    "......kkkkkk......",
    "....kkkwwwwkkk....",
    "..kkhhhkkkkhhhkk..",
    ".khhhhhhhhhhhhhhk.",
    "khhhhhhhhhhhhhhhhk",
    "khhhkwhwhwhwhkhhhk",
    "khhhkhwhwhwhwkhhhk",
    "khhhkhhhGGhhhkhhhk",
    "khhhkhhGGGGhhkhhhk",
    "khhhkhGGGGGGhkhhhk",
    "khhhkhhhTThhhkhhhk",
    "kwwwkhhhhhhhhkwwwk",
    "kkkkkwwwwwwwwkkkkk",
    "....kkkkkkkkkk....",
];

pub const SOCKS: &[&str] = &[
    ".kkkk..kkkk...",
    ".kwwk..kwwk...",
    ".khhk..khhk...",
    ".kwwk..kwwk...",
    ".khhk..khhk...",
    ".kwwk..kwwk...",
    ".khhk..khhk...",
    ".kwwkk.kwwkk..",
    ".khhhhkkhhhhk.",
    ".kGhhGGkGhhGGk",
    "..kkkkk.kkkkk.",
];

pub const MUG: &[&str] = &[
    "...c...c......",
    "..c...c.......",
    "...c...c......",
    ".kkkkkkkkkk...",
    ".kddddddddk...",
    ".kBBBBBBBBkkk.",
    ".kBhhBhhBBkBBk",
    ".kBhhhhhBBk.Bk",
    ".kBBhhhBBBkBBk",
    ".kBBBhBBBBkkk.",
    ".kbbbbbbbbk...",
    "..kkkkkkkk....",
];

pub const HEADPHONES: &[&str] = &[
    ".....kkkkkk.....",
    "...kksssssskk...",
    "..ksskkkkkkssk..",
    ".ksk........ksk.",
    ".ksk........ksk.",
    "ksk..........ksk",
    "kkkkk......kkkkk",
    "khhhk......khhhk",
    "khhhk......khhhk",
    "kahhk......khhak",
    "kaahk......khaak",
    "kkkkk......kkkkk",
];

pub const CONTROLLER: &[&str] = &[
    "..kkkkkkkkkkkkkk..",
    ".kccccccccccccccck",
    "kcckccccccccccccck",
    "kckkkcccssccchchck",
    "kcckccccccccccccck",
    "kcccccccccccccccck",
    "kcccckkkkkkkkcccck",
    "kcccck......kcccck",
    ".kcck........kcck.",
    "..kk..........kk..",
];

pub const CAMERA: &[&str] = &[
    "..kkkk.....kkk..",
    "..kssk.....khk..",
    "kkkkkkkkkkkkkkkk",
    "kSSSSSkkkkSSSSSk",
    "kSSSSkcccckSSSuk",
    "kssssckBwkcssssk",
    "kssssckbBkcssssk",
    "kSSSSkcccckSSSSk",
    "kSSSSSkkkkSSSSSk",
    "kkkkkkkkkkkkkkkk",
];

pub const SCARF: &[&str] = &[
    "...kkkkkkkkkk...",
    "..kGGGwwwGGGwk..",
    "..kGGGwwwGGGwk..",
    "...kkkGGGkkkk...",
    "....kGGGGGk.....",
    "...kGGGkGGGk....",
    "...kwwwkwwwk....",
    "...kwwwkwwwk....",
    "...kGGGkkGGGk...",
    "...kGGGk.kGGGk..",
    "...kwwwk.kwwwk..",
    "...kwwwk.kwwwk..",
    "...kGGGk.kGGGk..",
    "...kGGGk.kGGGk..",
    "...kwwwk.kwwwk..",
    "...kkkkk.kkkkk..",
    "....c.c...c.c...",
    "....c.c...c.c...",
];

pub const WATCH: &[&str] = &[
    "...kkkk...",
    "...kTTk...",
    "...kTTk...",
    "..kkkkkk..",
    ".kyyyyyyk.",
    "kywwwwwwyk",
    "kywwkwwwyk",
    "kywwkkkwyk",
    "kywwwwwwyk",
    "kywwwwwwyk",
    ".kyyyyyyk.",
    "..kkkkkk..",
    "...kTTk...",
    "...kTTk...",
    "...kkkk...",
];

pub const CHOCOLATES: &[&str] = &[
    ".kkkkkkkkkkkkk.",
    ".khhhhhyhhhhhk.",
    ".khhhhhyhhhhhk.",
    ".khhhhhyhhhhhk.",
    "kkkkkkkkkkkkkkk",
    "kyyyyyyyyyyyyyk",
    "kyTddyTddyTddyk",
    "kydddydddydddyk",
    "kyyyyyyyyyyyyyk",
    "kywwwyrrryTddyk",
    "kycccypppydddyk",
    "kyyyyyyyyyyyyyk",
    "kkkkkkkkkkkkkkk",
];

pub const SNOW_GLOBE: &[&str] = &[
    "....kkkkkk....",
    "..kkbbbbbbkk..",
    ".kbwbbbbbwbbk.",
    ".kwbbbGbbbbbk.",
    "kbbbbGGGbbwbbk",
    "kbwbGGGGGbbbbk",
    "kbbGGGGGGGbwbk",
    "kbbbbbTbbbbbbk",
    ".kwwwwwwwwwwk.",
    "..kkwwwwwwkk..",
    "..kTTTTTTTTk..",
    ".kTTTyyyyTTTk.",
    ".kTTTTTTTTTTk.",
    ".kkkkkkkkkkkk.",
];

pub const JIGSAW: &[&str] = &[
    "......kkkk..........",
    ".....kcccck.........",
    "....kcBBBBck........",
    "....kcBBBBbk........",
    ".....kcBBbk.........",
    ".kkkkkkcbkkkkk......",
    "kccccccBBccccck.....",
    "kcBBBBBBBBBBBbk.kk..",
    "kcBkkBBBBBBBBbkkcck.",
    "kck..kBBBBBBBbkcBBck",
    ".k...kBBBBBBBBcBBBbk",
    ".k...kBBBBBBBBbBBBbk",
    "kck..kBBkkkkBbkcBBbk",
    "kcBkkBBk....kbkkcbk.",
    "kcBBBBBk....kbk.kk..",
    "kcBBBBBBk..kBbk.....",
    "kcbbbbbbbkkbbbk.....",
    ".kkkkkkkk..kkk......",
];

pub const YOYO: &[&str] = &[
    ".....c......",
    ".....c......",
    ".....c......",
    ".....c......",
    "...kkckkk...",
    "..khhhhhhk..",
    ".khwhhhhhhk.",
    ".khhaaaahhk.",
    "khhaayyaahhk",
    "khhaayyaahhk",
    ".khhaaaahhk.",
    ".khhhhhhhhk.",
    "..kaaaaaak..",
    "...kkkkkk...",
];

pub const DUCK: &[&str] = &[
    "......kkkk....",
    ".....kuuuuk...",
    ".....kuueuk...",
    ".....kuuuukook",
    "..k..kuuuukkk.",
    ".kuk.kuuuuk...",
    ".kuukkuuuuuuk.",
    ".kuuuuuuuuuuuk",
    ".kuuuuuuuuuuuk",
    "..kuuuuuuuuuk.",
    "...kYYYYYYYk..",
    "....kkkkkkk...",
];

pub const CAR: &[&str] = &[
    ".....kkkkkkk......",
    "....khBBkBBhk.....",
    "...khhBBkBBhhk....",
    ".kkhhhhhhhhhhhkkk.",
    "khhhhhhhhhhhhhhhuk",
    "khwhhhhhhhhhhhhhhk",
    "kaaakkkkaaaakkkkak",
    ".kkkSSSkkkkkkSSSk.",
    "...kScSk....kScSk.",
    "....kkk......kkk..",
];

pub const SOLDIER: &[&str] = &[
    "...kkkk...",
    "..knnnnk..",
    "..knnnnk..",
    "..knyynk..",
    "..kkkkkk..",
    "..kllllk..",
    "..kellek..",
    "..klrrlk..",
    ".kkhhhhkk.",
    "kyhhwwhhyk",
    "khkhwwhkhk",
    "khkwwwwkhk",
    "klkhhhhklk",
    ".kkbbbbkk.",
    "..kbbkbbk.",
    "..kbbkbbk.",
    "..kekkekk.",
    "..kkkkkkk.",
];

pub const SKATES: &[&str] = &[
    "..kkkkk.........",
    "..kwwwwk........",
    "..kwhwhk........",
    "..kwwhwk........",
    "..kwhwhk........",
    "..kwwwwkkk......",
    "..kwwwwwwwkk....",
    "..kwwwwwwwwwk...",
    "..kccccccccck...",
    "..kkkkkkkkkkk...",
    "...s......s.....",
    ".ssssssssssssk..",
];

pub const SLED: &[&str] = &[
    "................kk",
    ".kkkkkkkkkkkkkkkhk",
    ".kTTTTTTTTTTTTTkhk",
    ".kttttttttttttttk.",
    ".kkkkkkkkkkkkkkk..",
    "..kh....kh...khk..",
    "..kh....kh...kh.hk",
    "khhhhhhhhhhhhhhhhk",
    ".kkkkkkkkkkkkkkkk.",
];

pub const TELESCOPE: &[&str] = &[
    "..............kkk.",
    "............kkBBBk",
    "..........kkBBBBkk",
    "........kkBBBBkk..",
    "......kkbBBBkk....",
    "....kkybbbkk......",
    "...kyyybkk........",
    "..kyykkk..........",
    "...kk.kk..........",
    ".....kTk..........",
    "....kTkTk.........",
    "...kTk.kTk........",
    "..kTk...kTk.......",
    ".kTk.....kTk......",
];

pub const DRUM: &[&str] = &[
    "kk..........kk..",
    ".kTk......kTk...",
    "..kTk....kTk....",
    "...kok..kok.....",
    "..kkkkkkkkkkkk..",
    ".kccccccccccccck",
    ".kwwwwwwwwwwwwk.",
    ".kyyyyyyyyyyyyk.",
    ".khwhhhwhhhwhhk.",
    ".khhwhwhhwhwhhk.",
    ".khhhwhhhhhwhhk.",
    ".kyyyyyyyyyyyyk.",
    "..kkkkkkkkkkkk..",
];

pub const PAINTS: &[&str] = &[
    "....kkkkkkk.....",
    "..kkttttttTkk...",
    ".kthhtttBBttTk..",
    "ktthhttBBtttTk..",
    "kttttttttuutTk..",
    "kGGttkkttuuttk..",
    "kGGttkkttttVVTk.",
    ".kttttttrrtVVTk.",
    "..ktttttrrttTk..",
    "...kkkTTTTTkk...",
    "......kkkkk.....",
];

pub const TOP: &[&str] = &[
    ".....kk.....",
    ".....kk.....",
    "....kssk....",
    "..kkkkkkkk..",
    ".khhhhhhhhk.",
    "kwwwwwwwwwwk",
    "khhhhhhhhhhk",
    "kBBBBBBBBBBk",
    ".kuuuuuuuuk.",
    "..kGGGGGGk..",
    "...kGGGGk...",
    "....kssk....",
    ".....kk.....",
];

pub const HAT: &[&str] = &[
    ".....kkk......",
    "....kwwwk.....",
    "....kwcwk.....",
    "....kkkkk.....",
    "...kBBBBBk....",
    "..kBBBBBBBk...",
    "..kBwBwBwBk...",
    ".kBBBBBBBBBk..",
    ".kwwwwwwwwwk..",
    ".kcwcwcwcwck..",
    ".kkkkkkkkkkk..",
];

pub const HORSE: &[&str] = &[
    "...........kk.....",
    "..........kddk....",
    ".........kdwwk....",
    "........kdwwewk...",
    "........kdwwwwwk..",
    ".kk....kdwwkkwwk..",
    "kddk..kdwwk..kk...",
    ".kdkkkdwwwk.......",
    "..kwwwwwwwk.......",
    "..kwwhhwwwk.......",
    "..kwwwwwwwk.......",
    "..kwk...kwk.......",
    "..kwk...kwk.......",
    "kkkkkkkkkkkkkk....",
    ".khhhhhhhhhhhk....",
    "..kkkkkkkkkkk.....",
];

pub const DINOSAUR: &[&str] = &[
    "..........kkkkk...",
    ".........kGGGGGk..",
    ".........kGeGGGGk.",
    ".........kGGGGGGk.",
    ".........kGGGkkkk.",
    "........kGGGGk....",
    "..kk...kGGGGGkk...",
    ".kGGk.kGGGGGGGk...",
    ".kGGGkGGGGGGGkk...",
    "..kGGGGGGGgGGk....",
    "...kkGGGGGGGk.....",
    ".....kGGkGGk......",
    ".....kGk.kGk......",
    ".....kkk.kkk......",
];

pub const MITTENS: &[&str] = &[
    ".kkkk.......kkkk.",
    "kBBBBk.....kBBBBk",
    "kBwBBk.....kBBwBk",
    "kBBBBkkk.kkkBBBBk",
    "kBBBBkBk.kBkBBBBk",
    "kBBBBBBk.kBBBBBBk",
    "kBBBBBk...kBBBBBk",
    "kBBBBk.....kBBBBk",
    "kwwwwk.....kwwwwk",
    "kcwcwk.....kwcwck",
    "kkkkkk.....kkkkkk",
    "..h...........h..",
    "...hhhhhhhhhhh...",
];

pub const BONE: &[&str] = &[
    ".kk..........kk.",
    "kwwk........kwwk",
    "kwwwkkkkkkkkwwck",
    ".kwwwwwwwwwwwck.",
    "kwwcckkkkkkkkwck",
    "kwck........kcck",
    ".kk..........kk.",
];

pub const TENNIS_BALL: &[&str] = &[
    "...kkkk...",
    ".kkLLLwkk.",
    ".kLLLwLLk.",
    "kLLLLwLLLk",
    "kLLLwLLLLk",
    "kLwwLLLLLk",
    "kwLLLLLLLk",
    ".kLLLLLLk.",
    ".kkLLLLkk.",
    "...kkkk...",
];

pub const ROPE: &[&str] = &[
    "kkk..............kkk",
    "khhkkkkkkkkkkkkkkBBk",
    "khhhwhhwhhwhhwBBBBBk",
    "khhwhhwhhwhhwhhBBBBk",
    "khhkkkkkkkkkkkkkkBBk",
    "kkk..............kkk",
];

pub const CHICKEN: &[&str] = &[
    "...khkhk......",
    "...khhhhk.....",
    "..kuuuuuk.....",
    "..kueuuuk.....",
    "kookuuuuk.....",
    ".kokhuuk......",
    "..kkhuuk......",
    "....kuuk......",
    "....kuuk...k..",
    "...kuuuukkkuk.",
    "...kuuuuuuuuk.",
    "...kuuuuuuuuk.",
    "....kuuuuuuk..",
    ".....kkkkkk...",
    "......o..o....",
    ".....oo.oo....",
];

pub const DISC: &[&str] = &[
    "........kkkkkk......",
    ".....kkkqwwwqqkkk...",
    "cc.kkqqqQQQQQQqqqkk.",
    "..kqqqQQqqqqqqQQqqqk",
    "cc.kkqqqQQQQQQqqqkk.",
    ".....kkkQQQQQQkkk...",
    "........kkkkkk......",
];

pub const CHEW_RING: &[&str] = &[
    "....kkkkkk....",
    "..kkooOooOkk..",
    ".kooOooOooOok.",
    ".koOkkkkkkoOk.",
    "koOk......kOok",
    "kOok......kooO",
    "koOk......kOok",
    "kOok......kooO",
    ".kOokkkkkkOok.",
    ".koOooOooOook.",
    "..kkOooOooOkk.",
    "....kkkkkk....",
];

pub const SQUIRREL: &[&str] = &[
    "..........kkk...",
    "........kkTTTk..",
    ".kk.kk.kTTTTTTk.",
    ".kTkTk.kTTttTTTk",
    "kTTTTTk.kTtTTTTk",
    "kTeTTTk..ktTTTTk",
    "eTTTTTk..kTtTTk.",
    ".kkTTk..kTtTTTk.",
    "..kTltk.kTtTTk..",
    ".kTlltTkTtTTk...",
    ".kTllltTTtTk....",
    ".kTllltTTTk.....",
    "..kTlltTTk......",
    "..kkTkkTk.......",
    "...kk.kk........",
];

pub const PIZZA: &[&str] = &[
    "kkkkkkkkkkkkkk",
    "kTTTTTTTTTTTTk",
    "kuuuuuuuuuuuuk",
    ".kuhuuuuhuuuk.",
    ".kuuuuhuuuuuk.",
    "..kuhuuuuhuk..",
    "..kuuuuuuuuk..",
    "...kuuhuuuk...",
    "...kuuuuuuk...",
    "....kuuhuk....",
    "....kuuuuk....",
    ".....kuuk.....",
    ".....kuuk.....",
    "......kk......",
];

/// The letters a gift's name is written in under it: three pixels wide
/// and five high, capitals and figures only. A character with none is
/// a space.
pub const LETTERS: &[(char, [&str; 5])] = &[
    ('A', [".w.", "w.w", "www", "w.w", "w.w"]),
    ('B', ["ww.", "w.w", "ww.", "w.w", "ww."]),
    ('C', [".ww", "w..", "w..", "w..", ".ww"]),
    ('D', ["ww.", "w.w", "w.w", "w.w", "ww."]),
    ('E', ["www", "w..", "ww.", "w..", "www"]),
    ('F', ["www", "w..", "ww.", "w..", "w.."]),
    ('G', [".ww", "w..", "w.w", "w.w", ".ww"]),
    ('H', ["w.w", "w.w", "www", "w.w", "w.w"]),
    ('I', ["www", ".w.", ".w.", ".w.", "www"]),
    ('J', ["..w", "..w", "..w", "w.w", ".w."]),
    ('K', ["w.w", "w.w", "ww.", "w.w", "w.w"]),
    ('L', ["w..", "w..", "w..", "w..", "www"]),
    ('M', ["w.w", "www", "www", "w.w", "w.w"]),
    ('N', ["ww.", "w.w", "w.w", "w.w", "w.w"]),
    ('O', [".w.", "w.w", "w.w", "w.w", ".w."]),
    ('P', ["ww.", "w.w", "ww.", "w..", "w.."]),
    ('Q', [".w.", "w.w", "w.w", "ww.", ".ww"]),
    ('R', ["ww.", "w.w", "ww.", "w.w", "w.w"]),
    ('S', [".ww", "w..", ".w.", "..w", "ww."]),
    ('T', ["www", ".w.", ".w.", ".w.", ".w."]),
    ('U', ["w.w", "w.w", "w.w", "w.w", "www"]),
    ('V', ["w.w", "w.w", "w.w", "w.w", ".w."]),
    ('W', ["w.w", "w.w", "www", "www", "w.w"]),
    ('X', ["w.w", "w.w", ".w.", "w.w", "w.w"]),
    ('Y', ["w.w", "w.w", ".w.", ".w.", ".w."]),
    ('Z', ["www", "..w", ".w.", "w..", "www"]),
    ('0', [".w.", "w.w", "w.w", "w.w", ".w."]),
    ('1', [".w.", "ww.", ".w.", ".w.", "www"]),
    ('2', ["ww.", "..w", ".w.", "w..", "www"]),
    ('3', ["ww.", "..w", ".w.", "..w", "ww."]),
    ('4', ["w.w", "w.w", "www", "..w", "..w"]),
    ('5', ["www", "w..", "ww.", "..w", "ww."]),
    ('6', [".ww", "w..", "ww.", "w.w", ".w."]),
    ('7', ["www", "..w", ".w.", ".w.", ".w."]),
    ('8', [".w.", "w.w", ".w.", "w.w", ".w."]),
    ('9', [".w.", "w.w", ".ww", "..w", "ww."]),
    ('-', ["...", "...", "www", "...", "..."]),
];
