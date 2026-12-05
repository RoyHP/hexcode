//! The pictures of what crosses the bottom of the window: every frame of
//! each, drawn as rows of characters. Each faces right; going the other
//! way it is drawn mirrored. Each stands on its last row, which is the
//! outline under its feet, and every frame of one is the same size, so
//! that it does not jump about from one to the next.

/// One figure's frames, and how large every one of them is.
pub struct Sprite {
    pub width: usize,
    pub height: usize,
    pub frames: &'static [&'static [&'static str]],
}

/// What each character in a frame means. '.' is always see-through and is
/// not listed.
pub const PALETTE: &[(char, [u8; 3])] = &[
    ('k', [0x3a, 0x2c, 0x3c]), // outline
    ('o', [0xa8, 0x65, 0x2f]), // the reindeer's coat; the dog's tan, in shade
    ('t', [0xd4, 0x8a, 0x43]), // coat, light; the dog's tan
    ('d', [0x7f, 0x4b, 0x2a]), // the reindeer's far legs and ear
    ('l', [0xf0, 0xbd, 0x78]), // antlers, muzzle, belly; the dog's light tan
    ('e', [0x1b, 0x17, 0x26]), // eyes, the dog's nose
    ('w', [0xff, 0xff, 0xff]), // glints, tails, the penguins' fronts, icing, snow
    ('N', [0xff, 0x4d, 0x4d]), // the red nose (the sleigh's first reindeer has it too)
    ('i', [0xff, 0xa8, 0xa0]), // the glint on it
    ('g', [0x54, 0x5a, 0x78]), // hooves
    ('C', [0x54, 0x5a, 0x78]), // the dog's black coat (a charcoal, as on the pet)
    ('s', [0x7d, 0x85, 0xad]), // sheen on a black coat
    ('b', [0x50, 0x57, 0x7c]), // the penguins' backs
    ('B', [0x3f, 0x44, 0x62]), // their backs, in shade
    ('y', [0xff, 0xc8, 0x3a]), // their feet
    ('Y', [0xe8, 0x8a, 0x2a]), // their beaks
    ('c', [0xc3, 0xcb, 0xe0]), // white in shade; snow
    ('G', [0xb0, 0x6a, 0x32]), // gingerbread
    ('h', [0xd9, 0x3b, 0x3f]), // its buttons; the dog's hat
    ('r', [0xee, 0x6f, 0x8c]), // the dog's tongue
    ('p', [0xe5, 0x9a, 0xb4]), // its blush
    ('a', [0x9e, 0x24, 0x33]), // its hat (the pet's, in the months it snows), in shade
];

/// The reindeer: four frames of a trot, standing, and looking up with its
/// head raised, once with an ear flicked and its tail up. It stands on long
/// legs, its head up on its neck, as a deer does: drawn squat, to fit under
/// the windows, it looked like a dachshund with antlers. Its legs go in
/// diagonal pairs, and while they reach out its body and head are a pixel
/// lower, so that it bobs as it trots. Its feet may stand in deep snow:
/// nothing that tells what it is is in their last few rows.
pub const REINDEER: Sprite = Sprite {
    width: 26,
    height: 22,
    frames: &[
        // 0 trot: near fore leg and far hind leg reaching forward, the others back
        &[
            "..........................",
            "...........k.k.k..k.k.k...",
            "..........klklklkklklklk..",
            "..........klllllkklllllk..",
            "...........kkllk.kkllkk...",
            ".............kllkllkk..kk.",
            "...........kkooooootkkkiNk",
            "..........kddkooeotttttNNk",
            "...........kooootttlleekk.",
            "...........kooootlkkkkk...",
            "..kkkkkkkkkoooootllk......",
            ".kwoooooooooooooottlk.....",
            "kwwoooooooooooooootlk.....",
            ".kooooooooooooooootlk.....",
            ".koottttttttttttttlk......",
            ".kootkkkkkkkklllltk.......",
            "..koodk......kkook........",
            "..kokdk.......kdok........",
            ".kok.kdk.....kdkkok.......",
            ".kok.kdk.....kdkkok.......",
            "kgk...kgk...kgk..kgk......",
            ".k.....k.....k....k.......",
        ],
        // 1 trot: near fore leg and far hind leg under it, the others lifted
        &[
            "...........k.k.k..k.k.k...",
            "..........klklklkklklklk..",
            "..........klllllkklllllk..",
            "...........kkllk.kkllkk...",
            ".............kllkllkk..kk.",
            "...........kkooooootkkkiNk",
            "..........kddkooeotttttNNk",
            "...........kooootttlleekk.",
            "...........kooootlkkkkk...",
            "..kkkkkkkkkoooootllk......",
            ".kwoooooooooooooottlk.....",
            "kwwoooooooooooooootlk.....",
            ".kooooooooooooooootlk.....",
            ".koottttttttttttttlk......",
            ".kootkkkkkkkklllltk.......",
            "..koodk......kkoodk.......",
            "...kodk.......kokkdk......",
            "...kdok.......kokkdk......",
            "...kdkgk......kokgk.......",
            "...kdkk.......kokk........",
            "...kgk........kgk.........",
            "....k..........k..........",
        ],
        // 2 trot: far fore leg and near hind leg reaching forward, the others back
        &[
            "..........................",
            "...........k.k.k..k.k.k...",
            "..........klklklkklklklk..",
            "..........klllllkklllllk..",
            "...........kkllk.kkllkk...",
            ".............kllkllkk..kk.",
            "...........kkooooootkkkiNk",
            "..........kddkooeotttttNNk",
            "...........kooootttlleekk.",
            "...........kooootlkkkkk...",
            "..kkkkkkkkkoooootllk......",
            ".kwoooooooooooooottlk.....",
            "kwwoooooooooooooootlk.....",
            ".kooooooooooooooootlk.....",
            ".koottttttttttttttlk......",
            ".kootkkkkkkkklllltk.......",
            "..koodk......kkoodk.......",
            "...kok........kokdk.......",
            "..kdkok......kok.kdk......",
            "..kdkok......kok.kdk......",
            ".kgk.kgk....kgk...kgk.....",
            "..k...k......k.....k......",
        ],
        // 3 trot: far fore leg and near hind leg under it, the others lifted
        &[
            "...........k.k.k..k.k.k...",
            "..........klklklkklklklk..",
            "..........klllllkklllllk..",
            "...........kkllk.kkllkk...",
            ".............kllkllkk..kk.",
            "...........kkooooootkkkiNk",
            "..........kddkooeotttttNNk",
            "...........kooootttlleekk.",
            "...........kooootlkkkkk...",
            "..kkkkkkkkkoooootllk......",
            ".kwoooooooooooooottlk.....",
            "kwwoooooooooooooootlk.....",
            ".kooooooooooooooootlk.....",
            ".koottttttttttttttlk......",
            ".kootkkkkkkkklllltk.......",
            "..koodk......kkoodk.......",
            "...kodk........kok........",
            "..kokkdk.......kdok.......",
            "..kok.kgk......kgk........",
            "..kok..k.......kdk........",
            "..kgk..........kgk........",
            "...k............k.........",
        ],
        // 4 stand
        &[
            "...........k.k.k..k.k.k...",
            "..........klklklkklklklk..",
            "..........klllllkklllllk..",
            "...........kkllk.kkllkk...",
            ".............kllkllkk..kk.",
            "...........kkooooootkkkiNk",
            "..........kddkooeotttttNNk",
            "...........kooootttlleekk.",
            "...........kooootlkkkkk...",
            "..kkkkkkkkkoooootllk......",
            ".kwoooooooooooooottlk.....",
            "kwwoooooooooooooootlk.....",
            ".kooooooooooooooootlk.....",
            ".koottttttttttttttlk......",
            ".kootkkkkkkkklllltk.......",
            "..koodk......kkoodk.......",
            "...kodk.......kodk........",
            "..kodk........kodk........",
            "..kodk........kodk........",
            "..kodk........kodk........",
            "..kggk........kggk........",
            "...kk..........kk.........",
        ],
        // 5 look: head raised
        &[
            ".........k.k.k............",
            "........klklklk.k.k.k.....",
            "........klllllkklklklkkk..",
            ".........kkllk.klllllkiNk.",
            "...........kllkllkkkttNNk.",
            "..........koooooootttlkk..",
            ".........kddkooeootllek...",
            "..........kkoooottllkk....",
            "...........kooootlkk......",
            "..kkkkkkkkkoooootllk......",
            ".kwoooooooooooooottlk.....",
            "kwwoooooooooooooootlk.....",
            ".kooooooooooooooootlk.....",
            ".koottttttttttttttlk......",
            ".kootkkkkkkkklllltk.......",
            "..koodk......kkoodk.......",
            "...kodk.......kodk........",
            "..kodk........kodk........",
            "..kodk........kodk........",
            "..kodk........kodk........",
            "..kggk........kggk........",
            "...kk..........kk.........",
        ],
        // 6 look: ear flicked, tail up
        &[
            ".........k.k.k............",
            "........klklklk.k.k.k.....",
            "........klllllkklklklkkk..",
            ".........kkllk.klllllkiNk.",
            ".........kdkllkllkkkttNNk.",
            ".........kdkoooooootttlk..",
            "..........kdooeootllekk...",
            "...........koooottllk.....",
            ".kk........kooootlkk......",
            "kwwkkkkkkkkoooootllk......",
            "kwwoooooooooooooottlk.....",
            ".kooooooooooooooootlk.....",
            ".kooooooooooooooootlk.....",
            ".koottttttttttttttlk......",
            ".kootkkkkkkkklllltk.......",
            "..koodk......kkoodk.......",
            "...kodk.......kodk........",
            "..kodk........kodk........",
            "..kodk........kodk........",
            "..kodk........kodk........",
            "..kggk........kggk........",
            "...kk..........kk.........",
        ],
    ],
};

/// A penguin: on its belly, twice (it wobbles as it slides), getting up,
/// standing, and standing looking out of the window.
pub const PENGUIN: Sprite = Sprite {
    width: 17,
    height: 13,
    frames: &[
        // 0 slide
        &[
            ".................",
            ".................",
            ".................",
            ".................",
            ".................",
            ".................",
            ".......kkkkk.....",
            "..k.kkkssssskk...",
            ".kykssbbbbbbssk..",
            "kyybbbbbbbbbbwek.",
            ".kbbbBBbbbbbbwYYk",
            "..kcwwwwwwwwwwwk.",
            "...kkkkkkkkkkkk..",
        ],
        // 1 slide: wobble, flipper up
        &[
            ".................",
            ".................",
            ".................",
            ".................",
            ".................",
            ".................",
            "......kk.kkkk....",
            "...kkksskssssk...",
            ".kkssbbsbbbbbskk.",
            "kyybbbbbbbbbbbwek",
            "kyybbBbbbbbbbbYYk",
            ".kkcwwwwwwwwwwwk.",
            "...kkkkkkkkkkkk..",
        ],
        // 2 rise
        &[
            ".................",
            ".................",
            ".................",
            ".................",
            "........kkk......",
            ".......ksssk.....",
            "......ksbbwek....",
            "......kbbbbYYk...",
            "......kbbwwbk....",
            ".....kbbwwwwbk...",
            "....kBbbwwwwbk...",
            "....kyyccwwwk....",
            ".....kkkkkkk.....",
        ],
        // 3 stand
        &[
            ".......kkk.......",
            "......ksssk......",
            ".....ksbbwekk....",
            ".....kbbbbbYYk...",
            ".....kbbbwwkk....",
            "....kbbbwwwbk....",
            "...kbbBbwwwbk....",
            "....kbBbwwwbk....",
            ".....kbbwwwbk....",
            ".....kbbwwwbk....",
            "......kcwwwk.....",
            "......kyykyyk....",
            ".......kk.kk.....",
        ],
        // 4 stand: looks out
        &[
            "......kkkk.......",
            ".....kssssk......",
            "....ksbbbbsk.....",
            "....kbwebwebk....",
            "....kbbbYbbbk....",
            "...kbbwwwwbbk....",
            "..kbbbwwwwbbbk...",
            "..kbkbwwwwbkbk...",
            "...kkbwwwwbkk....",
            "....kbwwwwbk.....",
            ".....kcwwck......",
            "....kyykkyyk.....",
            ".....kk..kk......",
        ],
    ],
};

/// The snow a penguin throws up behind it where there is snow to slide on:
/// two puffs, shown in turn. Snow, not a figure, so it has no outline.
pub const SPRAY: Sprite = Sprite {
    width: 7,
    height: 3,
    frames: &[
        // 5 spray
        &["...w...", ".c..w.c", "w.cw.wc"],
        // 6 spray
        &["..c.w..", "w..c..w", ".cw.wc."],
    ],
};

/// The gingerbread man, running: four frames of a stride, arms pumping.
pub const GINGERBREAD: Sprite = Sprite {
    width: 12,
    height: 16,
    frames: &[
        // 0 run: stride, near arm forward
        &[
            "....kkkk....",
            "...kGGGGk...",
            "..kGGGGGGk..",
            "..kGGeGeGk..",
            "..kGwGGGwk..",
            "...kGwwwGk..",
            ".kkkkkGGkkk.",
            "kwGGGGGGGGwk",
            "kGkkGGhGGGGk",
            ".k.kGGGGGkk.",
            "...kGGhGGk..",
            "..kGGGGGGGk.",
            ".kGGGkkGGGGk",
            "kwGGk..kkwGk",
            "kwwk.....kwk",
            ".kk.......k.",
        ],
        // 1 run: legs passing, arms passing
        &[
            "....kkkk....",
            "...kGGGGk...",
            "..kGGGGGGk..",
            "..kGGeGeGk..",
            "..kGwGGGwk..",
            "...kGwwwGk..",
            "...kkkGGkk..",
            "..kGGGGGGGk.",
            ".kwGkGhGGwk.",
            "..kkGGGGGk..",
            "...kGGhGGk..",
            "...kGGGGGk..",
            "...kGGkGGk..",
            "..kwGGkGGwk.",
            "..kwwk.kkwk.",
            "...kk....k..",
        ],
        // 2 run: stride, far arm forward
        &[
            "....kkkk....",
            "...kGGGGk...",
            "..kGGGGGGk..",
            "..kGGeGeGk..",
            "..kGwGGGwk..",
            "...kGwwwGk..",
            ".kkkkkGGkkk.",
            "kwGGGGGGGGwk",
            "kGGGGGhGGkGk",
            ".kkkGGGGGkk.",
            "...kGGhGGk..",
            ".kkGGGGGGGk.",
            "kGGGGkkGGGk.",
            "kGwkk..kwGGk",
            "kwk.....kwwk",
            ".k.......kk.",
        ],
        // 3 run: legs passing the other way
        &[
            "....kkkk....",
            "...kGGGGk...",
            "..kGGGGGGk..",
            "..kGGeGeGk..",
            "..kGwGGGwk..",
            "...kGwwwGk..",
            "...kkkGGkk..",
            "..kGGGGGGGk.",
            ".kwGGGhGkwk.",
            "..kkGGGGGk..",
            "...kGGhGGk..",
            "...kGGGGGk..",
            "..kGGkkGGk..",
            ".kwGGkkGGwk.",
            ".kwwk..kwwk.",
            "..kk....kk..",
        ],
    ],
};

/// Cosmo, the pet as a German Shepherd, galloping: four frames seen from
/// the side, at the pet's own size of pixel and in its colours, tongue
/// out, in the red hat the pet wears in the months it snows.
pub const DOG: Sprite = Sprite {
    width: 24,
    height: 17,
    frames: &[
        // 0 gallop: stretched out
        &[
            "..............kkkk......",
            "..........kk.khhaCk.....",
            ".........kwwkhhhhClk....",
            ".........kwwhhhhaCllk...",
            "..........kkwwwwwwwCk...",
            "..kk........kCCCtwettkk.",
            ".kCsk.......ktttptttCeek",
            "kCsCk.......kllttttttkk.",
            "kCCsCkkkkkkkttllttrrk...",
            ".kkCCCCCCCCCCttlllkk....",
            "...kCsssCCCCCCttkk......",
            "...kttCCCCCCCtltk.......",
            "..ktttttttttttllk.kk....",
            ".kttkkllkkkkkkkkkkttk...",
            "kttk..kkllk....klttk....",
            "kok.....kok.....kok.....",
            ".k.......k.......k......",
        ],
        // 1 gallop: gathering
        &[
            "..............kkkk......",
            "..........kk.khhaCk.....",
            ".........kwwkhhhhClk....",
            ".........kwwhhhhaCllk...",
            "..........kkwwwwwwwCk...",
            "...k........kCCCtwettkk.",
            "..ksk.......ktttptttCeek",
            ".kCsCk......kllttttttkk.",
            ".kCCsCkkkkkkttllttrrk...",
            "..kCCCCCCCCCCttlllkk....",
            "...kCsssCCCCCCttkk......",
            "...kttCCCCCCCtltk.......",
            "...kttttttttttllk.......",
            "....ktlkkkklttkk........",
            ".....ktlkkttkltk........",
            "......kokkok.kok........",
            ".......k..k...k.........",
        ],
        // 2 gallop: gathered, all feet under
        &[
            "..............kkkk......",
            "..........kk.khhaCk.....",
            ".........kwwkhhhhClk....",
            ".........kwwhhhhaCllk...",
            "..........kkwwwwwwwCk...",
            "..kk........kCCCtwettkk.",
            ".kCsk.......ktttptttCeek",
            "kCsCk.......kllttttttkk.",
            "kCCsCkkkkkkkttllttrrk...",
            ".kkCCCCCCCCCCttlllkk....",
            "...kCsssCCCCCCttkk......",
            "...kttCCCCCCCtltk.......",
            "...kttttttttttllk.......",
            "....kktlklttkkkk........",
            "......klttklk...........",
            "......kookkok...........",
            ".......kk..k............",
        ],
        // 3 gallop: pushing off
        &[
            "..............kkkk......",
            "..........kk.khhaCk.....",
            ".........kwwkhhhhClk....",
            ".........kwwhhhhaCllk...",
            "..........kkwwwwwwwCk...",
            "...k........kCCCtwettkk.",
            "..ksk.......ktttptttCeek",
            ".kCsCk......kllttttttkk.",
            ".kCCsCkkkkkkttllttrrk...",
            "..kCCCCCCCCCCttlllkk....",
            "...kCsssCCCCCCttkk......",
            "...kttCCCCCCCtltk.......",
            "...kttttttttttllk.......",
            "...ktlkkkkkkklttk.......",
            "..ktlk.......kkltk......",
            ".kokk..........kok......",
            "..k.............k.......",
        ],
    ],
};
