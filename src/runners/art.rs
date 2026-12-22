//! The pictures of what crosses the bottom of the window: every frame of
//! each, drawn as rows of characters. Each faces right; going the other
//! way it is drawn mirrored. Each stands on its last row, which is the
//! outline under its feet, and every frame of one is the same size, so
//! that it does not jump about from one to the next. (Only the reindeer is
//! off the ground now and then, in the middle of a stride: nothing of it is
//! in its last row then.) (What goes with a figure and is none itself has
//! no outline: the reindeer's breath and the snow it kicks up, the snow a
//! penguin throws up, the carol singers' notes, the light of their lantern,
//! the snow the fox dives into and shakes off.) The snowball alone is not drawn letter by
//! letter here but worked out, size by size and turn by turn, in the same
//! letters (see `SNOWBALL`): it has more frames than are worth drawing.

use std::sync::LazyLock;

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
    ('o', [0xa8, 0x65, 0x2f]), // the dog's tan, in shade
    ('t', [0xd4, 0x8a, 0x43]), // the reindeer's far antler; the dog's tan
    ('d', [0x7f, 0x4b, 0x2a]), // the staff the lantern hangs from
    ('l', [0xf0, 0xbd, 0x78]), // antlers, the reindeer's muzzle; the dog's light tan
    ('e', [0x1b, 0x17, 0x26]), // eyes, the dog's nose
    ('w', [0xff, 0xff, 0xff]), // glints, tails, the reindeer's mane, the penguins' fronts, icing, snow
    ('N', [0xff, 0x4d, 0x4d]), // the red nose (the sleigh's first reindeer has it too)
    ('i', [0xff, 0xa8, 0xa0]), // the glint on it
    ('g', [0x54, 0x5a, 0x78]), // hooves
    ('C', [0x54, 0x5a, 0x78]), // the dog's black coat (a charcoal, as on the pet)
    ('s', [0x7d, 0x85, 0xad]), // sheen on a black coat
    ('b', [0x50, 0x57, 0x7c]), // the penguins' backs
    ('B', [0x3f, 0x44, 0x62]), // their backs, in shade
    ('y', [0xff, 0xc8, 0x3a]), // their feet; the reindeer's bells
    ('Y', [0xe8, 0x8a, 0x2a]), // their beaks
    ('c', [0xc3, 0xcb, 0xe0]), // white in shade; snow
    ('G', [0xb0, 0x6a, 0x32]), // gingerbread
    ('h', [0xd9, 0x3b, 0x3f]), // its buttons; the dog's hat; the reindeer's harness
    ('r', [0xee, 0x6f, 0x8c]), // the dog's tongue
    ('p', [0xe5, 0x9a, 0xb4]), // its blush
    ('a', [0x9e, 0x24, 0x33]), // its hat (the pet's, in the months it snows), in shade
    ('n', [0x3f, 0xa0, 0x66]), // a singer's green coat, a green hat
    ('m', [0x2b, 0x74, 0x4c]), // green, in shade
    ('v', [0x9b, 0x6b, 0xc4]), // a singer's plum coat
    ('u', [0x6e, 0x47, 0x96]), // plum, in shade
    ('q', [0x9f, 0xae, 0xd2]), // snow in deep shade: the snowball's
    ('D', [0x84, 0x50, 0x38]), // the reindeer's coat
    ('E', [0xb3, 0x78, 0x4e]), // its coat, light
    ('F', [0x5c, 0x38, 0x2e]), // its coat, in shade; its far legs
];

/// What each character in the lantern's light means: a warm colour, and
/// how much of it there is, out of 255. What is behind it shows through.
pub const LIGHT: &[(char, [u8; 4])] = &[
    ('1', [0xff, 0xb4, 0x4a, 26]),
    ('2', [0xff, 0xb4, 0x4a, 54]),
    ('3', [0xff, 0xc8, 0x6a, 88]),
];

/// Where the middle of the lantern's glass is in every frame of the one
/// who carries it: the column and the row.
pub const LANTERN: (usize, usize) = (12, 3);

/// The reindeer: large and dark, with a white mane under its throat, white
/// socks, a great head of antlers and a red nose, in the red harness of the
/// sleigh's reindeer, a girth and a strap to the chest with gold bells
/// along it. Eight frames of a trot, stepping high, its legs in diagonal
/// pairs; eight of a gallop, rocking, its back arched as its feet come
/// together under it and stretched as they part; and then standing, looking
/// up with its nose raised, the same with an ear flicked and its tail up,
/// and with its eye shut, and gathering itself to be off. A foot that is
/// down is, in each frame of a stride, as much further back than in the one
/// before as the reindeer goes on in a frame (see `runners::Gait`), and in
/// some all four are off the ground: then its last row is empty. Its feet
/// may stand in deep snow: nothing that tells what it is is in their last
/// few rows.
pub const REINDEER: Sprite = Sprite {
    width: 34,
    height: 22,
    frames: &[
        // 0 trot, stepping high: a near fore foot and a far hind one come down
        &[
            "..................................",
            "...........k..k...k.......k..k....",
            "..........klkklk.klk.k...ktkktk...",
            "..........klkllkklk.klk.kttktk....",
            "...........klklkllkkllkk.ktttk....",
            "...........klllklkkllkklkttkk.....",
            "............kkllllllkkllktk.......",
            "............kkkkFFlllDDkkk........",
            ".....kkkkkkkhEDDDFFFDDDDEk........",
            "....kEEEEEEEhhDDDDDDDDeDEEkkk.....",
            "...kEDDDDDDDhDhDDDDDDDDEEEEiNk....",
            "..kEDEEDDFDDhDyhDDDDDDElllNNNk....",
            ".kwwDDDDDFDDhDDDhDDDDwwwwkNNk.....",
            ".kwwDDFFFFFFaDDDyhDwwwwwwckk......",
            "..kFFFkkkkkkkFFFFDhwwwwwwck.......",
            "..kDkkkFFFk..kkkkDywcwwwck........",
            ".kwk...kFFkkkkFFkkDDwcwck.........",
            ".kgk....kFkggckk..kDDcck..........",
            ".kgk.....kFkkk.....kkDk...........",
            "..k......kckk........kwkk.........",
            "..........kggk........kggk........",
            "...........kk..........kk.........",
        ],
        // 1 trot, stepping high: they bear it, the others folded under
        &[
            "..................................",
            "...........k..k...k.......k..k....",
            "..........klkklk.klk.k...ktkktk...",
            "..........klkllkklk.klk.kttktk....",
            "...........klklkllkkllkk.ktttk....",
            "...........klllklkkllkklkttkk.....",
            "............kkllllllkkllktk.......",
            "............kkkkFFlllDDkkk........",
            ".....kkkkkkkhEDDDFFFDDDDEk........",
            "....kEEEEEEEhhDDDDDDDDeDEEkkk.....",
            "...kEDDDDDDDhDhDDDDDDDDEEEEiNk....",
            "..kEDEEDDFDDhDyhDDDDDDElllNNNk....",
            ".kwwDDDDDFDDhDDDhDDDDwwwwkNNk.....",
            ".kwwDDFFFFFFaDDDyhDwwwwwwckk......",
            "..kFFFkkkkkkkFFFFDhwwwwwwck.......",
            "...kkwkFFk...kkkkkywcwwwck........",
            "....kgkFk......kggkDwcwck.........",
            "....kgkFk.......kkkDkcck..........",
            ".....k.kFk........kDkkk...........",
            ".......kck........kwk.............",
            ".......kggk.......kggk............",
            "........kk.........kk.............",
        ],
        // 2 trot, stepping high: they push, the others swing on
        &[
            "..................................",
            "...........k..k...k.......k..k....",
            "..........klkklk.klk.k...ktkktk...",
            "..........klkllkklk.klk.kttktk....",
            "...........klklkllkkllkk.ktttk....",
            "...........klllklkkllkklkttkk.....",
            "............kkllllllkkllktk.......",
            "............kkkkFFlllDDkkk........",
            ".....kkkkkkkhEDDDFFFDDDDEk........",
            "....kEEEEEEEhhDDDDDDDDeDEEkkk.....",
            "...kEDDDDDDDhDhDDDDDDDDEEEEiNk....",
            "..kEDEEDDFDDhDyhDDDDDDElllNNNk....",
            ".kwwDDDDDFDDhDDDhDDDDwwwwkNNk.....",
            ".kwwDDFFFFFFaDDDyhkwwwwwwckk......",
            "..kFFFDkkkkkkFFFFDhwwwwwwck.......",
            "..kDDDkkFk...kkDDDywcwwwck........",
            "..kDDDDDkkk...kDDDDkwcwck.........",
            "...kkkkkwggk...kkDDkkcck..........",
            "....kFk.kkk.....kDk..kk...........",
            "....kck........kwk................",
            "...kggk.......kggk................",
            "....kk.........kk.................",
        ],
        // 3 trot, stepping high: and off the ground, the others reaching
        &[
            "...........k..k...k.......k..k....",
            "..........klkklk.klk.k...ktkktk...",
            "..........klkllkklk.klk.kttktk....",
            "...........klklkllkkllkk.ktttk....",
            "...........klllklkkllkklkttkk.....",
            "............kkllllllkkllktk.......",
            "............kkkkFFlllDDkkk........",
            ".....kkkkkkkhEDDDFFFDDDDEk........",
            "....kEEEEEEEhhDDDDDDDDeDEEkkk.....",
            "..kkEDDDDDDDhDhDDDDDDDDEEEEiNk....",
            ".kwEDEEDDFDDhDyhDDDDDDElllNNNk....",
            ".kwwDDDDDFDDhDDDhDDDDwwwwkNNk.....",
            "..kDDDFFFFFFaDDDyhkwwwwwwckk......",
            "..kFFFDDkkkkkFFFFDhwwwwwwck.......",
            "...kDDDDDk...kDDDDywcwwwck........",
            "....kkDDDk....kDDkkkwcwck.........",
            "...kFFkkkDk..kDDk...kcckFk........",
            ".kkckk..kDwkkwDk.....kkkgk........",
            "kggk.....kkggkk........kgk........",
            ".kk........kk...........k.........",
            "..................................",
            "..................................",
        ],
        // 4 trot, stepping high: the far fore foot and the near hind one come down
        &[
            "..................................",
            "...........k..k...k.......k..k....",
            "..........klkklk.klk.k...ktkktk...",
            "..........klkllkklk.klk.kttktk....",
            "...........klklkllkkllkk.ktttk....",
            "...........klllklkkllkklkttkk.....",
            "............kkllllllkkllktk.......",
            "............kkkkFFlllDDkkk........",
            ".....kkkkkkkhEDDDFFFDDDDEk........",
            "....kEEEEEEEhhDDDDDDDDeDEEkkk.....",
            "...kEDDDDDDDhDhDDDDDDDDEEEEiNk....",
            "..kEDEEDDFDDhDyhDDDDDDElllNNNk....",
            ".kwwDDDDDFDDhDDDhDDDDwwwwkNNk.....",
            ".kwwDDFFFFFFaDDDyhkwwwwwwckk......",
            "..kFFFDDkkkkkFFFFDhwwwwwwck.......",
            "...kkDDDDk...kkDDDywcwwwck........",
            ".kkcFkkDDDkkkkDDDkkkwcwck.........",
            "kggkk..kkDkggwDDDk.kkcck..........",
            ".kk......kDkkkkkk...kkkk..........",
            ".........kwkk........kckk.........",
            "..........kggk........kggk........",
            "...........kk..........kk.........",
        ],
        // 5 trot, stepping high: they bear it, the others folded under
        &[
            "..................................",
            "...........k..k...k.......k..k....",
            "..........klkklk.klk.k...ktkktk...",
            "..........klkllkklk.klk.kttktk....",
            "...........klklkllkkllkk.ktttk....",
            "...........klllklkkllkklkttkk.....",
            "............kkllllllkkllktk.......",
            "............kkkkFFlllDDkkk........",
            ".....kkkkkkkhEDDDFFFDDDDEk........",
            "....kEEEEEEEhhDDDDDDDDeDEEkkk.....",
            "...kEDDDDDDDhDhDDDDDDDDEEEEiNk....",
            "..kEDEEDDFDDhDyhDDDDDDElllNNNk....",
            ".kwwDDDDDFDDhDDDhDDDDwwwwkNNk.....",
            ".kwwDDFFFFFFaDDDyhDwwwwwwckk......",
            "..kFFFDDkkkkkFFFFDhwwwwwwck.......",
            "...kDDDDk....kkkkkywcwwwck........",
            "...kDDDk.......kggkkwcwck.........",
            "....kkkDk.......kk.kkcck..........",
            ".....kkDk..........kFkk...........",
            "......kwDk........kFck............",
            ".......kggk.......kggk............",
            "........kk.........kk.............",
        ],
        // 6 trot, stepping high: they push, the others swing on
        &[
            "..................................",
            "...........k..k...k.......k..k....",
            "..........klkklk.klk.k...ktkktk...",
            "..........klkllkklk.klk.kttktk....",
            "...........klklkllkkllkk.ktttk....",
            "...........klllklkkllkklkttkk.....",
            "............kkllllllkkllktk.......",
            "............kkkkFFlllDDkkk........",
            ".....kkkkkkkhEDDDFFFDDDDEk........",
            "....kEEEEEEEhhDDDDDDDDeDEEkkk.....",
            "...kEDDDDDDDhDhDDDDDDDDEEEEiNk....",
            "..kEDEEDDFDDhDyhDDDDDDElllNNNk....",
            ".kwwDDDDDFDDhDDDhDDDDwwwwkNNk.....",
            ".kwwDDFFFFFFaDDDyhDwwwwwwckk......",
            "..kFFFDDkkkkkFFFFDhwwwwwwck.......",
            "..kDDDDkk....kkkkkywcwwwck........",
            "...kDDDkckk.....kFkkwcwck.........",
            "....kDkkkggk...kFFk.kcck..........",
            "....kDk..kk....kFFk..kk...........",
            "...kwk.........kck................",
            "...kggk.......kggk................",
            "....kk.........kk.................",
        ],
        // 7 trot, stepping high: and off the ground, the others reaching
        &[
            "...........k..k...k.......k..k....",
            "..........klkklk.klk.k...ktkktk...",
            "..........klkllkklk.klk.kttktk....",
            "...........klklkllkkllkk.ktttk....",
            "...........klllklkkllkklkttkk.....",
            "............kkllllllkkllktk.......",
            "............kkkkFFlllDDkkk........",
            ".....kkkkkkkhEDDDFFFDDDDEk........",
            "....kEEEEEEEhhDDDDDDDDeDEEkkk.....",
            "..kkEDDDDDDDhDhDDDDDDDDEEEEiNk....",
            ".kwEDEEDDFDDhDyhDDDDDDElllNNNk....",
            ".kwwDDDDDFDDhDDDhDDDDwwwwkNNk.....",
            "..kDDDFFFFFFaDDDyhDwwwwwwckk......",
            "..kFFFDkkkkkkFFFFDhwwwwwwck.......",
            "..kDDDkFFk...kkkkkywcwwwck........",
            "..kDDDkFFk.....kFFkkwcwck.........",
            "..kDDk.kkFk..kkFkk..kccwkk........",
            "..kwk...kFckkcFk.....kkkggk.......",
            ".kgk.....kkggkk.........kk........",
            ".kgk.......kk.....................",
            "..k...............................",
            "..................................",
        ],
        // 8 gallop: gathered under its arched back, the hind feet come down
        &[
            "..................................",
            "............k..k...k.......k..k...",
            "...........klkklk.klk.k...ktkktk..",
            "...........klkllkklk.klk.kttktk...",
            "............klklkllkkllkk.ktttk...",
            "............klllklkkllkklkttkk....",
            ".............kkllllllkkllktk......",
            ".........kkkkkkkkFFlllDDkkk.......",
            ".......kkEEEhhEEEEFFFDDDDEk.......",
            "......kEEDDDhDhDDDDDDDDeDEEkkk....",
            ".....kEDDFDDhDyhDDDDDDDDEEEEiNk...",
            "....kEDDDFFDhDDDhDDDDDDElllNNNk...",
            "...kEDDDFkkFhDDDyhDDDwwwwwkNNk....",
            "..kEDDDFkkkkaDDDFDhwwwwwwckkk.....",
            ".kwwDDFDkFFkkFFFkkywwwwwck........",
            ".kwwDFDDDkFFkkkk.kcwwcwck.........",
            "..kkFkkDDDkFFk.kkwDccwck..........",
            "....k.kDDDkkFkkggDkkkkk...........",
            ".......kkkDDkFkkkk..kgk...........",
            "..........kwkkckk....k............",
            "...........kggkggk................",
            "............kk.kk.................",
        ],
        // 9 gallop: its weight over them, its front rising
        &[
            "............k..k...k.......k..k...",
            "...........klkklk.klk.k...ktkktk..",
            "...........klkllkklk.klk.kttktk...",
            "............klklkllkkllkk.ktttk...",
            "............klllklkkllkklkttkk....",
            ".............kkllllllkkllktk......",
            ".............kkkkFFlllDDkkk.......",
            "..........kkkEEEEEFFFDDDDEk.......",
            ".......kkkEEhhDDDDDDDDDeDEEkkk....",
            ".....kkEEEDDhDhDDDDDDDDDEEEEiNk...",
            "....kEEDDDDDhDyhDDDDDDDElllNNNk...",
            "...kEDDDDFDDhDDDhDDDDwwwwwkNNk....",
            "..kEDDDDFFFFhDDDyhDwwwwwwckkk.....",
            ".kwwDDDFkkkkaFFFkkhwwwwwck........",
            ".kwwDDFDkFk.kkkk.kywwcwck.........",
            "..kFDFDkFk........kccwckkk........",
            "...kFDkFk..........kkDwkkckk......",
            "....kDkFk............kkggkggk.....",
            "....kDkkFk.............kk.kk......",
            ".....kwkckk.......................",
            ".....kggkggk......................",
            "......kk.kk.......................",
        ],
        // 10 gallop: they push off, the fore legs thrown forward
        &[
            "............k..k...k.......k..k...",
            "...........klkklk.klk.k...ktkktk..",
            "...........klkllkklk.klk.kttktk...",
            "............klklkllkkllkk.ktttk...",
            "............klllklkkllkklkttkk....",
            ".............kkllllllkkllktk......",
            "............kkEEEFFlllDDkkk.......",
            "........kkkkhhDDDDFFFDDDDEk.......",
            "......kkEEEEhDhDDDDDDDDeDEEkkk....",
            ".....kEEDDDDhDyhDDDDDDDDEEEEiNk...",
            "....kEDDDFDDhDDDhDDDDDDElllNNNk...",
            "..kkEDDDDFFFhDDDyhDDDwwwwwkNNk....",
            ".kwEDDDFFkkkaFFFkDhwwwwwwckkk.....",
            ".kwwDDFDkFk.kkkk.kywwwwwckFFkkkk..",
            "..kFDFDkFk.......kcwwcwcDkkFFcggk.",
            "..kDFDDkFk........kccwckkDDkkkkk..",
            ".kDDDkkFk..........kkkk..kkwggk...",
            "..kDkkFk...................kkk....",
            "..kDkFk...........................",
            ".kwkkck...........................",
            "kggkggk...........................",
            ".kk.kk............................",
        ],
        // 11 gallop: stretched out, off the ground
        &[
            "............k..k...k.......k..k...",
            "...........klkklk.klk.k...ktkktk..",
            "...........klkllkklk.klk.kttktk...",
            "............klklkllkkllkk.ktttk...",
            "............klllklkkllkklkttkk....",
            ".............kkllllllkkllktk......",
            ".............kkkkFFlllDDkkk.......",
            ".......kkkkkkEDDDDFFFDDDDEk.......",
            ".....kkEEEEEhhDDDDDDDDDeDEEkkk....",
            "....kEEDDDDDhDhDDDDDDDDDEEEEiNk...",
            "..kkEDDDDFDDhDyhDDDDDDDElllNNNk...",
            ".kwEDDDDFFFFhDDDhDDDDwwwwwkNNk....",
            ".kwwDDFFkkkkaFDDyhDwwwwwwckkk.....",
            "..kFDFkkkk..kkFFkkhwwwwwwckkk.....",
            "..kDFk........kk.kycwwcwckFFFkkkk.",
            "..kDkk............kkccwcDDkkkFcggk",
            ".kwkgk..............kcckkkDDkkkkk.",
            ".kgkk................kk...kkwggk..",
            ".kgk........................kkk...",
            "..k...............................",
            "..................................",
            "..................................",
        ],
        // 12 gallop: still off it, the hind legs folding, its front coming down
        &[
            "..................................",
            "............k..k...k.......k..k...",
            "...........klkklk.klk.k...ktkktk..",
            "...........klkllkklk.klk.kttktk...",
            "............klklkllkkllkk.ktttk...",
            "............klllklkkllkklkttkk....",
            ".............kkllllllkkllktk......",
            "....kkkkk....kkkkFFlllDDkkk.......",
            "..kkEEEEEkkkkEDDDDFFFDDDDEk.......",
            ".kwEDDDDDEEEhhDDDDDDDDDeDEEkkk....",
            ".kwwDEEDDDDDhDhDDDDDDDDDEEEEiNk...",
            "..kDDDDFFFDDhDyhDDDDDDDElllNNNk...",
            "..kDDFFkkkFFhDDDhDDDDwwwwwkNNk....",
            "..kFFkk...kkaFFFyhDwwwwwwckkk.....",
            ".kwkkk......kkkkkkhwwwwwwck.......",
            ".kgkgk...........kycwwcwck........",
            ".kgkk.............kkccwckFkk......",
            "..k.................kccDDkkFkkk...",
            ".....................kkkkDwkkggk..",
            ".........................kkggkk...",
            "...........................kk.....",
            "..................................",
        ],
        // 13 gallop: the first fore foot comes down
        &[
            "..................................",
            "..................................",
            "............k..k...k.......k..k...",
            "...........klkklk.klk.k...ktkktk..",
            "...........klkllkklk.klk.kttktk...",
            "............klklkllkkllkk.ktttk...",
            "....kkk.....klllklkkllkklkttkk....",
            "..kkEEEkk....kkllllllkkllktk......",
            ".kwEDDDEEkkk..kkkFFlllDDkkk.......",
            ".kwwDEEDDEEEkkDDDDFFFDDDDEk.......",
            "..kDDDDDDDDDhhDDDDDDDDDeDEEkkk....",
            "..kDDDDFFFDDhDhDDDDDDDDDEEEEiNk...",
            "..kFDFFkkFFDhDyhDDDDDDDElllNNNk...",
            "...kFkkk.kkFhDDDhDDDDwwwwwkNNk....",
            "...kDkkck..kaFFFyhDwwwwwwckkk.....",
            "...kwkkgk...kkkkkkhwwwwwck........",
            "...kgkkgk........kywwcwck.........",
            "...kgk.k..........kccwcDkk........",
            "....k..............kkkkkDwkk......",
            ".....................kckkkggk.....",
            "......................kggkkk......",
            ".......................kk.........",
        ],
        // 14 gallop: its weight over both, its hind end high, the hind legs swinging under
        &[
            "..................................",
            "..................................",
            "..................................",
            "............k..k...k.......k..k...",
            "...........klkklk.klk.k...ktkktk..",
            "...........klkllkklk.klk.kttktk...",
            "............klklkllkkllkk.ktttk...",
            ".....kkkk...klllklkkllkklkttkk....",
            "....kEEEEkkk.kkllllllkkllktk......",
            "...kEDDDDEEEkkDDDFFlllDDkkk.......",
            "..kEDEEDDDDDhhDDDDFFFDDDDEk.......",
            ".kwwDDDDDFDDhDhDDDDDDDDeDEEkkk....",
            ".kwwDDFFFFFDhDyhDDDDDDDDEEEEiNk...",
            "..kFDFDkkkkFhDDDhDDDDDDElllNNNk...",
            "..kDFDkFFk.kaFFFyhDDDwwwwlkNNk....",
            "...kkDkkFkk.kkkDDDhwwwwwwckkk.....",
            ".....kDwkkckk..kkDywwwwwwck.......",
            "......kkggkggk...kDwcwwwck........",
            "........kk.kk.....kDwcwck.........",
            ".................kckwcck..........",
            "................kggkkggk..........",
            ".................kk..kk...........",
        ],
        // 15 gallop: off the ground again, all four under it
        &[
            "..................................",
            "..................................",
            "............k..k...k.......k..k...",
            "...........klkklk.klk.k...ktkktk..",
            "...........klkllkklk.klk.kttktk...",
            "............klklkllkkllkk.ktttk...",
            "............klllklkkllkklkttkk....",
            ".......kkkkkkkkllllllkkllktk......",
            "......kEEEEEhhEEEFFlllDDkkk.......",
            ".....kEDDDDDhDhDDDFFFDDDDEk.......",
            "....kEDDDFDDhDyhDDDDDDDeDEEkkk....",
            "...kEDDDFFFDhDDDhDDDDDDDEEEEiNk...",
            "..kEDDDFkkkFhDDDyhDDDDDElllNNNk...",
            ".kwwDDFDkFFkaFDDFDhkDwwwwlkNNk....",
            ".kwwDFDDkkFFkkFFDDywwwwwwckkk.....",
            "..kkFDDDDkkFFkkkkDwwwwwwwck.......",
            "....kkDDDkkkkFcFkDDwcwwwck........",
            "......kkkDDkkkkkwDkkwcwck.........",
            ".........kkwggggkk..kcck..........",
            "...........kkkkkk....kk...........",
            "..................................",
            "..................................",
        ],
        // 16 stand
        &[
            "...........k..k...k.......k..k....",
            "..........klkklk.klk.k...ktkktk...",
            "..........klkllkklk.klk.kttktk....",
            "...........klklkllkkllkk.ktttk....",
            "...........klllklkkllkklkttkk.....",
            "............kkllllllkkllktk.......",
            "..............kkFFlllDDkkk........",
            "............kkkkkFFFDDDDEk........",
            ".....kkkkkkkhEDDDDDDDDeDEEkkk.....",
            "....kEEEEEEEhhDDDDDDDDDEEEEiNk....",
            "...kEDDDDDDDhDhDDDDDDDElllNNNk....",
            "..kEDEEDDFDDhDyhDDDDDwwwwkNNk.....",
            ".kwwDDDDDFDDhDDDhDDwwwwwwckk......",
            ".kwwDDFFFFFFaDDDyhwwwwwwwck.......",
            "..kFFFDkkkkkkFFFFDhwcwwwck........",
            "..kDDDDkFFk..kkkkkyDwcwck.........",
            "..kDDDkFFk........kDkcck..........",
            ".kDDDkkFFk........kDkkk...........",
            "..kkDk.kFk........kDkFk...........",
            "....kwk.kck......kwkkck...........",
            "....kggkkggk.....kggkggk..........",
            ".....kk..kk.......kk.kk...........",
        ],
        // 17 look: its nose up
        &[
            "...........k..k..k......k..k......",
            "..........klkklkklkk...ktkktk.....",
            "..........klkllkklklk.kttktk......",
            "..........kllklkllklkkkttttkkk....",
            "...........klllklkllklktkkkkiNk...",
            "............kklllllkllkk.ktNNNk...",
            "..............kFFlllDDkkkEENNk....",
            "............kkkkFFFDDDDEEElllk....",
            ".....kkkkkkkhEDDDDDDDeDEEllkk.....",
            "....kEEEEEEEhhDDDDDDDDEEllk.......",
            "...kEDDDDDDDhDhDDDDDDElllk........",
            "..kEDEEDDFDDhDyhDDDDDwwwwk........",
            ".kwwDDDDDFDDhDDDhDDwwwwwwck.......",
            ".kwwDDFFFFFFaDDDyhwwwwwwwck.......",
            "..kFFFDkkkkkkFFFFDhwcwwwck........",
            "..kDDDDkFFk..kkkkkyDwcwck.........",
            "..kDDDkFFk........kDkcck..........",
            ".kDDDkkFFk........kDkkk...........",
            "..kkDk.kFk........kDkFk...........",
            "....kwk.kck......kwkkck...........",
            "....kggkkggk.....kggkggk..........",
            ".....kk..kk.......kk.kk...........",
        ],
        // 18 look: an ear flicked, its tail up
        &[
            "...........k..k..k......k..k......",
            "..........klkklkklkk...ktkktk.....",
            "..........klkllkklklk.kttktk......",
            "..........kllklkllklkkkttttkkk....",
            "...........klllklkllklktkkkkiNk...",
            "...........kFFlllllkllkk.ktNNNk...",
            "............kFFFklllDDkkkEENNk....",
            "............kkkkkFFDDDDEEElllk....",
            ".....kkkkkkkhEDDDDDDDeDEEllkk.....",
            "....kEEEEEEEhhDDDDDDDDEEllk.......",
            "..kkEDDDDDDDhDhDDDDDDElllk........",
            ".kwEDEEDDFDDhDyhDDDDDwwwwk........",
            ".kwwDDDDDFDDhDDDhDDwwwwwwck.......",
            "..kDDDFFFFFFaDDDyhwwwwwwwck.......",
            "..kFFFDkkkkkkFFFFDhwcwwwck........",
            "..kDDDDkFFk..kkkkkyDwcwck.........",
            "..kDDDkFFk........kDkcck..........",
            ".kDDDkkFFk........kDkkk...........",
            "..kkDk.kFk........kDkFk...........",
            "....kwk.kck......kwkkck...........",
            "....kggkkggk.....kggkggk..........",
            ".....kk..kk.......kk.kk...........",
        ],
        // 19 look: its eye shut
        &[
            "...........k..k..k......k..k......",
            "..........klkklkklkk...ktkktk.....",
            "..........klkllkklklk.kttktk......",
            "..........kllklkllklkkkttttkkk....",
            "...........klllklkllklktkkkkiNk...",
            "............kklllllkllkk.ktNNNk...",
            "..............kFFlllDDkkkEENNk....",
            "............kkkkFFFDDDDEEElllk....",
            ".....kkkkkkkhEDDDDDDDkDEEllkk.....",
            "....kEEEEEEEhhDDDDDDDDEEllk.......",
            "...kEDDDDDDDhDhDDDDDDElllk........",
            "..kEDEEDDFDDhDyhDDDDDwwwwk........",
            ".kwwDDDDDFDDhDDDhDDwwwwwwck.......",
            ".kwwDDFFFFFFaDDDyhwwwwwwwck.......",
            "..kFFFDkkkkkkFFFFDhwcwwwck........",
            "..kDDDDkFFk..kkkkkyDwcwck.........",
            "..kDDDkFFk........kDkcck..........",
            ".kDDDkkFFk........kDkkk...........",
            "..kkDk.kFk........kDkFk...........",
            "....kwk.kck......kwkkck...........",
            "....kggkkggk.....kggkggk..........",
            ".....kk..kk.......kk.kk...........",
        ],
        // 20 gathering itself, to be off
        &[
            "...........k..k...k.......k..k....",
            "..........klkklk.klk.k...ktkktk...",
            "..........klkllkklk.klk.kttktk....",
            "...........klklkllkkllkk.ktttk....",
            "...........klllklkkllkklkttkk.....",
            "............kkllllllkkllktk.......",
            "..............kkFFlllDDkkk........",
            "................kFFFDDDDEk........",
            ".........kkkkkkkkkDDDDeDEEkkk.....",
            "......kkkEEEhhDDDDDDDDDEEEEiNk....",
            ".....kEEEDDDhDhDDDDDDDElllNNNk....",
            "....kEDDDDDDhDyhDDDDDwwwwkNNk.....",
            "...kEDDDDFDDhDDDhDDwwwwwwckk......",
            "..kEDDDDDFDDhDDDyhwwwwwwwck.......",
            ".kwwDDDDFFFFhDDDDDhwcwwwck........",
            ".kwwDDFFkkkkaFDDDFyDwcwck.........",
            "..kDFFDkFFk.kkFFFkkDkcck..........",
            "...kDDDkFFk...kkk.kDkkk...........",
            "..kDDDkkFFk.......kDkFk...........",
            "...kkkDwkkckk....kwkkck...........",
            "......kkggkggk...kggkggk..........",
            "........kk.kk.....kk.kk...........",
        ],
    ],
};

/// Where its breath begins while it looks up, facing right: the first
/// column and the last row of `BREATH`, a pixel before its nose.
pub const BREATH_FROM: (usize, usize) = (31, 6);

/// Its breath in the cold: it swells, rises and comes apart. Breath, not a
/// figure, so it has no outline.
pub const BREATH: Sprite = Sprite {
    width: 8,
    height: 7,
    frames: &[
        &[
            "........", "........", "........", "........", "........", "ww......", "w.......",
        ],
        &[
            "........", "........", "........", "..ww....", ".wwww...", "cwwc....", "........",
        ],
        &[
            "........", "...ww...", "..wwwwc.", ".wwwwww.", ".cwwwc..", "...c....", "........",
        ],
        &[
            "...ww...", "..www.w.", "....wwww", ".cw..wc.", "...cc...", "........", "........",
        ],
        &[
            "....w..c", ".w......", ".....w..", "...c...w", "........", "........", "........",
        ],
    ],
};

/// The snow its hooves throw up as it gallops, a frame for each of the
/// gallop's: it flies up where a foot pushed off, and stays behind as the
/// reindeer goes on. Snow, so it has no outline.
pub const KICK: Sprite = Sprite {
    width: 46,
    height: 6,
    frames: &[
        &[
            "..............................................",
            "..............................................",
            ".........................w.w..................",
            ".........................w...c.w..............",
            "...............................wc.............",
            "..............................................",
        ],
        &[
            "..............................................",
            "..............................................",
            "...................c..c.......................",
            "........................w.....................",
            "...................w..........................",
            "............................wc................",
        ],
        &[
            "..............................................",
            "..............................................",
            "..............................................",
            "..............................................",
            "......................ww......................",
            ".....................cwwccww..................",
        ],
        &[
            "..............................................",
            "..............................................",
            "..............................................",
            "...............wwwc...........................",
            "................ww.wcc........................",
            "..............................................",
        ],
        &[
            "..............................................",
            ".........w.c..................................",
            ".........w....................................",
            ".........w..c.................................",
            ".............cw...............................",
            "..............................................",
        ],
        &[
            "...c.w........................................",
            "...w..........................................",
            "..............................................",
            "..c...w.......................................",
            ".......w......................................",
            "......w.c...................................wc",
        ],
        &[
            "..............................................",
            "w.............................................",
            "..............................................",
            "..............................................",
            ".w.....................................ww.....",
            ".....................................cww.cww..",
        ],
        &[
            "..............................................",
            "..............................................",
            "..............................................",
            "...............................www............",
            "................................ccw.cc........",
            "..............................................",
        ],
    ],
};

/// How many columns behind the reindeer's tail that begins, and how many
/// of its pixels above the ground its last row is.
pub const KICK_BEHIND: usize = 21;
pub const KICK_ABOVE: usize = 1;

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

/// The carol singers, three of them. Each has two frames of a walk, seen
/// from the side (a stride, and its feet together), and six of standing
/// to sing, turned to whoever is watching: its mouth shut and open, with
/// its head upright, to the left and to the right, so that it sways as it
/// sings.
///
/// The first carries the lantern on a staff, in a top hat and a green
/// coat. In a stride he and the one behind him are a pixel lower, so that
/// they bob as they walk, but the lantern and the staff are in the same
/// place in every frame (`LANTERN` is the middle of its glass), so that
/// its light does not jump, and his head sways beside it.
pub const BEARER: Sprite = Sprite {
    width: 15,
    height: 22,
    frames: &[
        // 0 walk: a stride
        &[
            "...........kkk.",
            "..........kYYYk",
            "..........kyyyk",
            "..........kywyk",
            "..kkkkkk..kyyyk",
            "..kbbbsk..kYYYk",
            "..khhhhk...kkk.",
            ".kkbbbbkk..kdk.",
            ".kbbbbbbk..kdk.",
            ".kllllelk..kdk.",
            ".klllllpk..kdk.",
            "..kllllk...kdk.",
            ".kkhhhhk...kdk.",
            "khhnnnnnkkkkdk.",
            ".knnnnnnnnnllk.",
            ".knnnnnnkkkkdk.",
            ".knnnnnnk..kdk.",
            ".knnnnnnk..kdk.",
            ".kmnnnnmk..kdk.",
            "kbbbkkbbbk.kdk.",
            "kBBk..kBBk.kdk.",
            ".kk....kk...k..",
        ],
        // 1 walk: feet together
        &[
            "...........kkk.",
            "..........kYYYk",
            "..........kyyyk",
            "..kkkkkk..kywyk",
            "..kbbbsk..kyyyk",
            "..khhhhk..kYYYk",
            ".kkbbbbkk..kkk.",
            ".kbbbbbbk..kdk.",
            ".kllllelk..kdk.",
            ".klllllpk..kdk.",
            "..kllllk...kdk.",
            ".kkhhhhk...kdk.",
            "khhnnnnnkkkkdk.",
            ".knnnnnnnnnllk.",
            ".knnnnnnkkkkdk.",
            ".knnnnnnk..kdk.",
            ".knnnnnnk..kdk.",
            ".kmnnnnmk..kdk.",
            "..kkbbkk...kdk.",
            "...kbbk....kdk.",
            "...kBBBk...kdk.",
            "....kkk.....k..",
        ],
        // 2 mouth shut
        &[
            "...........kkk.",
            "..........kYYYk",
            "..........kyyyk",
            "..kkkkkk..kywyk",
            "..kbbbsk..kyyyk",
            "..khhhhk..kYYYk",
            ".kkbbbbkk..kkk.",
            ".kbbbbbbk..kdk.",
            ".klellelk..kdk.",
            ".kpllllpk..kdk.",
            "..kllllk...kdk.",
            "..khhhhk...kdk.",
            ".knhhnnnkkkkdk.",
            "knnnhnnnnnnllk.",
            "knnnnnnnkkkkdk.",
            "klnnnnnnk..kdk.",
            ".kknnnnnk..kdk.",
            ".kmnnnnmk..kdk.",
            "..kbkkbk...kdk.",
            "..kbkkbk...kdk.",
            ".kBBkkBBk..kdk.",
            "..kk..kk....k..",
        ],
        // 3 mouth open
        &[
            "...........kkk.",
            "..........kYYYk",
            "..........kyyyk",
            "..kkkkkk..kywyk",
            "..kbbbsk..kyyyk",
            "..khhhhk..kYYYk",
            ".kkbbbbkk..kkk.",
            ".kbbbbbbk..kdk.",
            ".klellelk..kdk.",
            ".kpleelpk..kdk.",
            "..klaalk...kdk.",
            "..khhhhk...kdk.",
            ".knhhnnnkkkkdk.",
            "knnnhnnnnnnllk.",
            "knnnnnnnkkkkdk.",
            "klnnnnnnk..kdk.",
            ".kknnnnnk..kdk.",
            ".kmnnnnmk..kdk.",
            "..kbkkbk...kdk.",
            "..kbkkbk...kdk.",
            ".kBBkkBBk..kdk.",
            "..kk..kk....k..",
        ],
        // 4 shut, head to the left
        &[
            "...........kkk.",
            "..........kYYYk",
            "..........kyyyk",
            ".kkkkkk...kywyk",
            ".kbbbsk...kyyyk",
            ".khhhhk...kYYYk",
            "kkbbbbkk...kkk.",
            "kbbbbbbk...kdk.",
            "klellelk...kdk.",
            "kpllllpk...kdk.",
            ".kllllk....kdk.",
            "..khhhhk...kdk.",
            ".knhhnnnkkkkdk.",
            "knnnhnnnnnnllk.",
            "knnnnnnnkkkkdk.",
            "klnnnnnnk..kdk.",
            ".kknnnnnk..kdk.",
            ".kmnnnnmk..kdk.",
            "..kbkkbk...kdk.",
            "..kbkkbk...kdk.",
            ".kBBkkBBk..kdk.",
            "..kk..kk....k..",
        ],
        // 5 open, head to the left
        &[
            "...........kkk.",
            "..........kYYYk",
            "..........kyyyk",
            ".kkkkkk...kywyk",
            ".kbbbsk...kyyyk",
            ".khhhhk...kYYYk",
            "kkbbbbkk...kkk.",
            "kbbbbbbk...kdk.",
            "klellelk...kdk.",
            "kpleelpk...kdk.",
            ".klaalk....kdk.",
            "..khhhhk...kdk.",
            ".knhhnnnkkkkdk.",
            "knnnhnnnnnnllk.",
            "knnnnnnnkkkkdk.",
            "klnnnnnnk..kdk.",
            ".kknnnnnk..kdk.",
            ".kmnnnnmk..kdk.",
            "..kbkkbk...kdk.",
            "..kbkkbk...kdk.",
            ".kBBkkBBk..kdk.",
            "..kk..kk....k..",
        ],
        // 6 shut, head to the right
        &[
            "...........kkk.",
            "..........kYYYk",
            "..........kyyyk",
            "...kkkkkk.kywyk",
            "...kbbbsk.kyyyk",
            "...khhhhk.kYYYk",
            "..kkbbbbkk.kkk.",
            "..kbbbbbbk.kdk.",
            "..klellelk.kdk.",
            "..kpllllpk.kdk.",
            "...kllllk..kdk.",
            "..khhhhk...kdk.",
            ".knhhnnnkkkkdk.",
            "knnnhnnnnnnllk.",
            "knnnnnnnkkkkdk.",
            "klnnnnnnk..kdk.",
            ".kknnnnnk..kdk.",
            ".kmnnnnmk..kdk.",
            "..kbkkbk...kdk.",
            "..kbkkbk...kdk.",
            ".kBBkkBBk..kdk.",
            "..kk..kk....k..",
        ],
        // 7 open, head to the right
        &[
            "...........kkk.",
            "..........kYYYk",
            "..........kyyyk",
            "...kkkkkk.kywyk",
            "...kbbbsk.kyyyk",
            "...khhhhk.kYYYk",
            "..kkbbbbkk.kkk.",
            "..kbbbbbbk.kdk.",
            "..klellelk.kdk.",
            "..kpleelpk.kdk.",
            "...klaalk..kdk.",
            "..khhhhk...kdk.",
            ".knhhnnnkkkkdk.",
            "knnnhnnnnnnllk.",
            "knnnnnnnkkkkdk.",
            "klnnnnnnk..kdk.",
            ".kknnnnnk..kdk.",
            ".kmnnnnmk..kdk.",
            "..kbkkbk...kdk.",
            "..kbkkbk...kdk.",
            ".kBBkkBBk..kdk.",
            "..kk..kk....k..",
        ],
    ],
};

/// The second, in a red hat and a plum coat, with the words on a sheet.
pub const SINGER: Sprite = Sprite {
    width: 10,
    height: 17,
    frames: &[
        // 0 walk: a stride
        &[
            "..........",
            "....kk....",
            "..kkwwkk..",
            ".khhhhhhk.",
            ".kwwwwwwk.",
            ".kllllelk.",
            ".klllllpk.",
            "..kllllk..",
            ".kkyyyyk..",
            "kyyvvvvvkk",
            ".kvvvvlwwk",
            ".kvvvvkwwk",
            ".kvvvvvkk.",
            ".kvvvvvvk.",
            ".kuvvvvuk.",
            "kBBkkkkBBk",
            ".kk....kk.",
        ],
        // 1 walk: feet together
        &[
            "....kk....",
            "..kkwwkk..",
            ".khhhhhhk.",
            ".kwwwwwwk.",
            ".kllllelk.",
            ".klllllpk.",
            "..kllllk..",
            ".kkyyyyk..",
            "kyyvvvvvkk",
            ".kvvvvlwwk",
            ".kvvvvkwwk",
            ".kvvvvvkk.",
            ".kvvvvvvk.",
            ".kuvvvvuk.",
            "..kkBBkk..",
            "...kBBBk..",
            "....kkk...",
        ],
        // 2 mouth shut
        &[
            "....kk....",
            "..kkwwkk..",
            ".khhhhhhk.",
            ".kwwwwwwk.",
            ".klellelk.",
            ".kpllllpk.",
            "..kllllk..",
            "..kyyyyk..",
            ".kvyyvvvk.",
            "kvvwwwwvvk",
            "kvlwccwlvk",
            ".kvwwwwvk.",
            ".kvvvvvvk.",
            ".kuvvvvuk.",
            "..kBkkBk..",
            ".kBBkkBBk.",
            "..kk..kk..",
        ],
        // 3 mouth open
        &[
            "....kk....",
            "..kkwwkk..",
            ".khhhhhhk.",
            ".kwwwwwwk.",
            ".klellelk.",
            ".kpleelpk.",
            "..klaalk..",
            "..kyyyyk..",
            ".kvyyvvvk.",
            "kvvwwwwvvk",
            "kvlwccwlvk",
            ".kvwwwwvk.",
            ".kvvvvvvk.",
            ".kuvvvvuk.",
            "..kBkkBk..",
            ".kBBkkBBk.",
            "..kk..kk..",
        ],
        // 4 shut, head to the left
        &[
            "...kk.....",
            ".kkwwkk...",
            "khhhhhhk..",
            "kwwwwwwk..",
            "klellelk..",
            "kpllllpk..",
            ".kllllk...",
            "..kyyyyk..",
            ".kvyyvvvk.",
            "kvvwwwwvvk",
            "kvlwccwlvk",
            ".kvwwwwvk.",
            ".kvvvvvvk.",
            ".kuvvvvuk.",
            "..kBkkBk..",
            ".kBBkkBBk.",
            "..kk..kk..",
        ],
        // 5 open, head to the left
        &[
            "...kk.....",
            ".kkwwkk...",
            "khhhhhhk..",
            "kwwwwwwk..",
            "klellelk..",
            "kpleelpk..",
            ".klaalk...",
            "..kyyyyk..",
            ".kvyyvvvk.",
            "kvvwwwwvvk",
            "kvlwccwlvk",
            ".kvwwwwvk.",
            ".kvvvvvvk.",
            ".kuvvvvuk.",
            "..kBkkBk..",
            ".kBBkkBBk.",
            "..kk..kk..",
        ],
        // 6 shut, head to the right
        &[
            ".....kk...",
            "...kkwwkk.",
            "..khhhhhhk",
            "..kwwwwwwk",
            "..klellelk",
            "..kpllllpk",
            "...kllllk.",
            "..kyyyyk..",
            ".kvyyvvvk.",
            "kvvwwwwvvk",
            "kvlwccwlvk",
            ".kvwwwwvk.",
            ".kvvvvvvk.",
            ".kuvvvvuk.",
            "..kBkkBk..",
            ".kBBkkBBk.",
            "..kk..kk..",
        ],
        // 7 open, head to the right
        &[
            ".....kk...",
            "...kkwwkk.",
            "..khhhhhhk",
            "..kwwwwwwk",
            "..klellelk",
            "..kpleelpk",
            "...klaalk.",
            "..kyyyyk..",
            ".kvyyvvvk.",
            "kvvwwwwvvk",
            "kvlwccwlvk",
            ".kvwwwwvk.",
            ".kvvvvvvk.",
            ".kuvvvvuk.",
            "..kBkkBk..",
            ".kBBkkBBk.",
            "..kk..kk..",
        ],
    ],
};

/// The third, the small one, in a green hat and a red coat, with a sheet
/// of its own.
pub const CHILD: Sprite = Sprite {
    width: 9,
    height: 14,
    frames: &[
        // 0 walk: a stride
        &[
            "....k....",
            "..kkwkk..",
            ".knnnnnk.",
            ".kwwwwwk.",
            ".klllelk.",
            ".kllllpk.",
            ".kyyyyyk.",
            "kyyhhhhkk",
            ".khhhlwwk",
            ".khhhkwwk",
            ".khhhhkk.",
            ".kahhhak.",
            ".kBkkkBk.",
            "..k...k..",
        ],
        // 1 walk: feet together
        &[
            "....k....",
            "..kkwkk..",
            ".knnnnnk.",
            ".kwwwwwk.",
            ".klllelk.",
            ".kllllpk.",
            ".kyyyyyk.",
            "kyyhhhhkk",
            ".khhhlwwk",
            ".khhhkwwk",
            ".khhhhkk.",
            ".kahhhak.",
            "..kkBBk..",
            "....kk...",
        ],
        // 2 mouth shut
        &[
            "....k....",
            "..kkwkk..",
            ".knnnnnk.",
            ".kwwwwwk.",
            ".klelelk.",
            ".kplllpk.",
            ".kyyyyyk.",
            ".khhyyhk.",
            "khhwwwhhk",
            "khlwcwlhk",
            ".khhhhhk.",
            ".kahhhak.",
            "..kBkBk..",
            "...k.k...",
        ],
        // 3 mouth open
        &[
            "....k....",
            "..kkwkk..",
            ".knnnnnk.",
            ".kwwwwwk.",
            ".klelelk.",
            ".kplelpk.",
            ".kyyyyyk.",
            ".khhyyhk.",
            "khhwwwhhk",
            "khlwcwlhk",
            ".khhhhhk.",
            ".kahhhak.",
            "..kBkBk..",
            "...k.k...",
        ],
        // 4 shut, head to the left
        &[
            "...k.....",
            ".kkwkk...",
            "knnnnnk..",
            "kwwwwwk..",
            "klelelk..",
            "kplllpk..",
            ".kyyyyyk.",
            ".khhyyhk.",
            "khhwwwhhk",
            "khlwcwlhk",
            ".khhhhhk.",
            ".kahhhak.",
            "..kBkBk..",
            "...k.k...",
        ],
        // 5 open, head to the left
        &[
            "...k.....",
            ".kkwkk...",
            "knnnnnk..",
            "kwwwwwk..",
            "klelelk..",
            "kplelpk..",
            ".kyyyyyk.",
            ".khhyyhk.",
            "khhwwwhhk",
            "khlwcwlhk",
            ".khhhhhk.",
            ".kahhhak.",
            "..kBkBk..",
            "...k.k...",
        ],
        // 6 shut, head to the right
        &[
            ".....k...",
            "...kkwkk.",
            "..knnnnnk",
            "..kwwwwwk",
            "..klelelk",
            "..kplllpk",
            ".kyyyyyk.",
            ".khhyyhk.",
            "khhwwwhhk",
            "khlwcwlhk",
            ".khhhhhk.",
            ".kahhhak.",
            "..kBkBk..",
            "...k.k...",
        ],
        // 7 open, head to the right
        &[
            ".....k...",
            "...kkwkk.",
            "..knnnnnk",
            "..kwwwwwk",
            "..klelelk",
            "..kplelpk",
            ".kyyyyyk.",
            ".khhyyhk.",
            "khhwwwhhk",
            "khlwcwlhk",
            ".khhhhhk.",
            ".kahhhak.",
            "..kBkBk..",
            "...k.k...",
        ],
    ],
};

/// The notes that rise from the singers: a quaver and two joined, in gold
/// and in white. They are not figures, and have no outline.
pub const NOTE: Sprite = Sprite {
    width: 6,
    height: 6,
    frames: &[
        // 0 a quaver
        &["...y..", "...yy.", "...y.y", "...y..", ".yyy..", ".yy..."],
        // 1 two quavers
        &[".yyyyy", ".y...y", ".y...y", ".y...y", "yy..yy", "yy..yy"],
        // 2 a quaver, white
        &["...w..", "...ww.", "...w.w", "...w..", ".www..", ".ww..."],
        // 3 two quavers, white
        &[".wwwww", ".w...w", ".w...w", ".w...w", "ww..ww", "ww..ww"],
    ],
};

/// The light of the lantern, drawn behind the one who carries it, with
/// the middle of the lantern's glass at its middle: the letters of
/// `LIGHT`, brighter towards the middle. Twice: now and then it flickers,
/// and is smaller for a moment.
pub const GLOW: Sprite = Sprite {
    width: 13,
    height: 13,
    frames: &[
        // 0 the light
        &[
            "....11111....",
            "..111111111..",
            ".11122222111.",
            ".11222222211.",
            "1122233322211",
            "1122333332211",
            "1122333332211",
            "1122333332211",
            "1122233322211",
            ".11222222211.",
            ".11122222111.",
            "..111111111..",
            "....11111....",
        ],
        // 1 the light, lower
        &[
            ".............",
            "....11111....",
            "..111222111..",
            ".11222222211.",
            ".11223332211.",
            ".12233333221.",
            ".12233333221.",
            ".12233333221.",
            ".11223332211.",
            ".11222222211.",
            "..111222111..",
            "....11111....",
            ".............",
        ],
    ],
};

/// The arctic fox: low and round on short legs, white, with pointed
/// dark-tipped ears, a snout that narrows to a black nose, one dark eye,
/// and a bushy tail as long as its body, held low behind it and curling up
/// at the tip; blue-grey underneath, on its far legs and under its tail,
/// so that it does not vanish against the snow. Four frames of a trot
/// (its legs in diagonal pairs, its body a pixel lower while they reach
/// out, as the reindeer's), standing, listening to the snow with its head
/// down and cocked one way and the other, crouching to spring, stretched
/// out in its leap, and the pounce: arched high, forelegs tucked, nose
/// straight down. Then in the snow, only its hind legs and tail out of it,
/// kicking (twice), and shaking the snow off with its fur on end (twice).
/// What it dived into is drawn over where it went in (`PLUNGE`).
pub const FOX: Sprite = Sprite {
    width: 28,
    height: 16,
    frames: &[
        // 0 trot: the near legs reaching back, the far ones forward, a pixel lower
        &[
            "............................",
            "............................",
            "....................k...k...",
            "...................kek.kek..",
            "..................kwwwkwwwk.",
            ".kk..............kwwwwwwwk..",
            "kwwk.............kwwwwewwwk.",
            "kwwwk......kkkkkkwwwwwwwwwek",
            "kwwwwkkk..kwwwwwwwwwwwwkkkk.",
            "kwwwwwwwkkkwwwwwwwwwwwwk....",
            "kcwwwwwwwwwkwwwwwwwwwwwk....",
            ".kcwwwwwwwwkwwwwwwwwwwck....",
            "..kccwwwwwkccccccccccck.....",
            "...kkccccckwckkkkkkkwckk....",
            ".....kkkkkwkkck....kwkkck...",
            ".........kk..kk....kk..kk...",
        ],
        // 1 trot: legs under it, a far one lifted
        &[
            "............................",
            "....................k...k...",
            "...................kek.kek..",
            "..................kwwwkwwwk.",
            ".kk..............kwwwwwwwk..",
            "kwwk.............kwwwwewwwk.",
            "kwwwk......kkkkkkwwwwwwwwwek",
            "kwwwwkkk..kwwwwwwwwwwwwkkkk.",
            "kwwwwwwwkkkwwwwwwwwwwwwk....",
            "kcwwwwwwwwwkwwwwwwwwwwwk....",
            ".kcwwwwwwwwkwwwwwwwwwwck....",
            "..kccwwwwwkccccccccccck.....",
            "...kkccccckwckkkkkkkwck.....",
            ".....kkkkkkwck......kwck....",
            "..........kwkk......kkck....",
            "..........kkk........kkk....",
        ],
        // 2 trot: the far legs reaching back, the near ones forward, a pixel lower
        &[
            "............................",
            "............................",
            "....................k...k...",
            "...................kek.kek..",
            "..................kwwwkwwwk.",
            ".kk..............kwwwwwwwk..",
            "kwwk.............kwwwwewwwk.",
            "kwwwk......kkkkkkwwwwwwwwwek",
            "kwwwwkkk..kwwwwwwwwwwwwkkkk.",
            "kwwwwwwwkkkwwwwwwwwwwwwk....",
            "kcwwwwwwwwwkwwwwwwwwwwwk....",
            ".kcwwwwwwwwkwwwwwwwwwwck....",
            "..kccwwwwwkccccccccccck.....",
            "...kkccccckwckkkkkkkwckk....",
            ".....kkkkkckkwk....kckkwk...",
            ".........kk..kk....kk..kk...",
        ],
        // 3 trot: legs under it, a near one lifted
        &[
            "............................",
            "....................k...k...",
            "...................kek.kek..",
            "..................kwwwkwwwk.",
            ".kk..............kwwwwwwwk..",
            "kwwk.............kwwwwewwwk.",
            "kwwwk......kkkkkkwwwwwwwwwek",
            "kwwwwkkk..kwwwwwwwwwwwwkkkk.",
            "kwwwwwwwkkkwwwwwwwwwwwwk....",
            "kcwwwwwwwwwkwwwwwwwwwwwk....",
            ".kcwwwwwwwwkwwwwwwwwwwck....",
            "..kccwwwwwkccccccccccck.....",
            "...kkccccckwckkkkkkkwck.....",
            ".....kkkkkkwck......kwck....",
            "..........kkck......kwkk....",
            "...........kkk......kkk.....",
        ],
        // 4 stand
        &[
            "............................",
            "....................k...k...",
            "...................kek.kek..",
            "..................kwwwkwwwk.",
            ".kk..............kwwwwwwwk..",
            "kwwk.............kwwwwewwwk.",
            "kwwwk......kkkkkkwwwwwwwwwek",
            "kwwwwkkk..kwwwwwwwwwwwwkkkk.",
            "kwwwwwwwkkkwwwwwwwwwwwwk....",
            "kcwwwwwwwwwkwwwwwwwwwwwk....",
            ".kcwwwwwwwwkwwwwwwwwwwck....",
            "..kccwwwwwkccccccccccck.....",
            "...kkccccckwckkkkkkkwck.....",
            ".....kkkkkkwck......kwck....",
            "..........kwck......kwck....",
            "..........kkkk......kkkk....",
        ],
        // 5 listen: head down to the snow ahead, cocked one way (the near ear up)
        &[
            "............................",
            "............................",
            "............................",
            ".........................k..",
            ".kk..................k..kek.",
            "kwwk................kek.kwwk",
            "kwwwk......kkkkkkkkkwwwkwwwk",
            "kwwwwkkk..kwwwwwwwwwwwwwwwwk",
            "kwwwwwwwkkkwwwwwwwwwwwwewwwk",
            "kcwwwwwwwwwkwwwwwwwwwwwwwwek",
            ".kcwwwwwwwwkwwwwwwwwwwkkkkk.",
            "..kccwwwwwkccccccccccck.....",
            "...kkccccckwckkkkkkkwck.....",
            ".....kkkkkkwck......kwck....",
            "..........kwck......kwck....",
            "..........kkkk......kkkk....",
        ],
        // 6 listen: cocked the other way (the far ear up)
        &[
            "............................",
            "............................",
            "............................",
            ".....................k......",
            ".kk.................kek.....",
            "kwwk................kwwk.kk.",
            "kwwwk......kkkkkkkkkwwwkkwwk",
            "kwwwwkkk..kwwwwwwwwwwwwwwwwk",
            "kwwwwwwwkkkwwwwwwwwwwwwewwwk",
            "kcwwwwwwwwwkwwwwwwwwwwwwwwek",
            ".kcwwwwwwwwkwwwwwwwwwwkkkkk.",
            "..kccwwwwwkccccccccccck.....",
            "...kkccccckwckkkkkkkwck.....",
            ".....kkkkkkwck......kwck....",
            "..........kwck......kwck....",
            "..........kkkk......kkkk....",
        ],
        // 7 crouch, to spring
        &[
            "............................",
            "............................",
            "............................",
            "............................",
            "............................",
            "............................",
            ".kk......................k..",
            "kwwk.................k..kek.",
            "kwwwk...............kek.kwwk",
            "kwwwwkkk...kkkkkkkkkwwwkwwwk",
            "kwwwwwwwkkkwwwwwwwwwwwwwwwwk",
            "kcwwwwwwwwwkwwwwwwwwwwwewwwk",
            ".kcwwwwwwwwkwwwwwwwwwwwwwwek",
            "..kccwwwwwkwwwwwwwwwwwkkkkk.",
            "...kkccccckccccccccccckk....",
            ".....kkkkkkkkkkkkkkkkkkk....",
        ],
        // 8 leap: stretched out
        &[
            "............................",
            "....................k...k...",
            "...................kek.kek..",
            ".kk...............kwwwkwwwk.",
            "kwwk.............kwwwwwwwk..",
            "kwwwk............kwwwwewwwk.",
            "kwwwwkkk...kkkkkkwwwwwwwwwek",
            "kwwwwwwwkkkwwwwwwwwwwwwkkkk.",
            "kcwwwwwwwwwkwwwwwwwwwwwk....",
            ".kcwwwwwwwwkwwwwwwwwwwwk....",
            "..kccwwwwwkwwwwwwwwwwwck....",
            "...kkccccckccccccccccck.....",
            ".....kkkkkkwckkkkkkkwckk....",
            ".......kkwckk.......kkwck...",
            "......kwckk...........kwck..",
            "......kkk..............kkk..",
        ],
        // 9 the pounce: arched high, forelegs tucked, nose straight down
        &[
            "............kkkkkk..........",
            "..........kkwwwwwwkk........",
            ".........kwwwwwwwwwwkk......",
            "........kwwwwwwwwwwwwwk.....",
            ".......kwwwwwwwwwwwwwwk.....",
            ".......kwwwwwwcccwwwwwwkkk..",
            ".....kkwwwwwcckkkcwwwwwkek..",
            "...kkwwwwwwckk...kwwwwwwk...",
            "..kwwwwwwwwk.....kwcwwwwk...",
            ".kwwwwwwwwck....kcckwwwwk...",
            ".kwwwwwwcwk......kkkwwwek...",
            "kwwwwcwckwk........kcwwck...",
            "kcccckwkwck.........kwwk....",
            ".kkkkcckck..........kcck....",
            ".....kk.k............kek....",
            "......................k.....",
        ],
        // 10 dive: in the snow, hind legs kicking and tail up
        &[
            "......k.....................",
            ".....kwk....................",
            "....kwwwk...................",
            "....kwwwk......k............",
            "....kwwwwk....kwk...........",
            ".....kwwwwk...kwk..kk.......",
            ".....kwwwwk..kwwk.kwwk......",
            ".....kwwwwwk.kwk.kwwk.......",
            "......kwwwwkkkwkkwwk........",
            ".......kwwwwwwwwwwk.........",
            "........kwwwwwwwwwk.........",
            ".........kwwwwwwwwk.........",
            "..........kkwwwwwk..........",
            "...........kwwwwwk..........",
            "............kwwwk...........",
            ".............kkk............",
        ],
        // 11 dive: kicking the other way, tail swung over
        &[
            "..........k.................",
            ".........kwk................",
            "........kwwwk.k.............",
            "........kwwwkkwk............",
            ".......kwwwwkkwk............",
            ".......kwwwwkwwk............",
            ".......kwwwwkwk.............",
            ".......kwwwwkwk....k........",
            "........kwwwkwwkkkkwkk......",
            "........kwwwwwwwwwwwwwk.....",
            "........kwwwwwwwwwkkkk......",
            ".........kwwwwwwwwk.........",
            "..........kkwwwwwk..........",
            "...........kwwwwwk..........",
            "............kwwwk...........",
            ".............kkk............",
        ],
        // 12 shake: fur on end
        &[
            "............................",
            "....................k...k...",
            "...................kek.kek..",
            ".k................kwwwkwwwk.",
            "kwk..............kwwwwwwwk..",
            "kwwk.......k.k.k.kwwwwewwwk.",
            "kwwwkk....kwkwkwkwwwwwwwwwek",
            "kwwwwwkk..kwwwwwwwwwwwwkkkk.",
            "kwwwwwwwkkkwwwwwwwwwwwwk....",
            "kcwwwwwwwwwkwwwwwwwwwwwk....",
            ".kcwwwwwwwwkwwwwwwwwwwck....",
            "..kccwwwwwkckcckcckccck.....",
            "...kkccccckwckkkkkkkwck.....",
            ".....kkkkkkwck......kwck....",
            "..........kwck......kwck....",
            "..........kkkk......kkkk....",
        ],
        // 13 shake: the other way
        &[
            "............................",
            "...................k...k....",
            "..................kek.kek...",
            "..k..............kwwwkwwwk..",
            ".kwk............kwwwwwwwk...",
            "kwwk........k.k.kwwwwewwwk..",
            "kwwwk......kwkwkwwwwwwwwwek.",
            "kwwwwkkkk.kwwwwwwwwwwwwkkkk.",
            "kwwwwwwwwkkwwwwwwwwwwwwk....",
            "kcwwwwwwwwwkwwwwwwwwwwwk....",
            ".kcwwwwwwwwkwwwwwwwwwwck....",
            "..kccwwwwwkcckcckcckcck.....",
            "...kkccccckwckkkkkkkwck.....",
            ".....kkkkkkwck......kwck....",
            "..........kwck......kwck....",
            "..........kkkk......kkkk....",
        ],
    ],
};

/// The snow the fox throws up where it dives, drawn on the bank in front
/// of it while it is in it, as wide as its front half; as large as the
/// fox and placed as it is, its foot on the bank's top. Snow, not a
/// figure, so it has no outline. In a bank as deep as it goes in (see
/// `runners::dive`) only a rim about the hole and a flake or two; in a
/// shallower one a heap over the rest of it, low or up to its middle.
pub const PLUNGE: Sprite = Sprite {
    width: 28,
    height: 16,
    frames: &[
        // 0 a heap up to its middle, where little of it is in the bank
        &[
            "............................",
            "............................",
            "............................",
            "............................",
            "............................",
            "............................",
            "............................",
            "............................",
            ".........c.......w..........",
            "............w.......c.......",
            "..........wwwwwwww..........",
            ".........wwwwwwwwwwww.......",
            "........wwwwwwwwwwwwww......",
            ".......cwwwwwwwwwwwwwwc.....",
            "......ccwwwwwwwwwwwwwwcc....",
            ".....ccccccwwwwwwwwwcccccc..",
        ],
        // 1 a rim about the hole, where all of it is in the bank
        &[
            "............................",
            "............................",
            "............................",
            "............................",
            "............................",
            "............................",
            "............................",
            "............................",
            "............................",
            "............................",
            "............................",
            "............................",
            "........w.........c.........",
            "...........c....w...........",
            "..........wwwwwwwww.........",
            "........cwwwwwwwwwwwc.......",
        ],
        // 2 a low heap, where a row or two of it is not
        &[
            "............................",
            "............................",
            "............................",
            "............................",
            "............................",
            "............................",
            "............................",
            "............................",
            "............................",
            "............................",
            "............................",
            ".........c.......w..........",
            "...........wwwwwww..........",
            ".........wwwwwwwwwwww.......",
            "........cwwwwwwwwwwwwc......",
            "......ccwwwwwwwwwwwwwwcc....",
        ],
    ],
};

/// The snow the fox throws up as it dives and shakes off when it is out:
/// a few flakes about it, nearer and further. As large as the fox, and
/// placed as it is; no outline.
pub const PUFF: Sprite = Sprite {
    width: 28,
    height: 16,
    frames: &[
        &[
            "............c.........w.....",
            "........w...................",
            "....c.........w......c......",
            "............................",
            ".........c..............w...",
            "w...........................",
            "........................c...",
            "...c........................",
            "..........................w.",
            "............................",
            "............................",
            "............................",
            "............................",
            "............................",
            "............................",
            "............................",
        ],
        &[
            "......w.........c.......c...",
            "............................",
            "..........c.................",
            "c.......................w...",
            ".............w..............",
            "............................",
            "...........................c",
            ".w..........................",
            "........................w...",
            "............................",
            "c...........................",
            "............................",
            "............................",
            "............................",
            "............................",
            "............................",
        ],
    ],
};

/// The snowball's sizes, from the first, about as large as the pet's eye,
/// to the last, about as high as the reindeer: how many of its pixels
/// across it is. Each is shown in `BALL_TURNS` frames, a turn apart.
pub const BALL_SIZES: [usize; 9] = [5, 7, 9, 11, 13, 15, 17, 19, 21];
pub const BALL_TURNS: usize = 8;
/// How large every frame of it is: as large as it grows. It stands on
/// the last row in the middle of the frame, whatever its size.
pub const BALL_BOX: usize = 21;

/// The snowball, rolling: at each of its sizes, a frame for each eighth of
/// a turn (the first of them at its smallest size, turned not at all; then
/// the rest of that size, then the next size). It is lit from the upper
/// left, as the snow is, and darker toward the lower right, and on it are
/// a speck and two lumps of darker snow that go round with it, so that it
/// can be seen to turn (the smallest has no room for them). Worked out the
/// first time it is asked for, in the letters of `PALETTE`.
pub static SNOWBALL: LazyLock<Sprite> = LazyLock::new(|| {
    let frames: Vec<&'static [&'static str]> = BALL_SIZES
        .iter()
        .flat_map(|across| (0..BALL_TURNS).map(move |turn| ball(*across, turn)))
        .map(|rows| {
            let rows: Vec<&'static str> = rows
                .into_iter()
                .map(|row| &*Box::leak(row.into_boxed_str()))
                .collect();
            &*Box::leak(rows.into_boxed_slice())
        })
        .collect();
    Sprite {
        width: BALL_BOX,
        height: BALL_BOX,
        frames: Box::leak(frames.into_boxed_slice()),
    }
});

/// One frame of the snowball: so many pixels across, turned so many
/// eighths. Its outline is the outer ring of it; inside, how much light
/// falls on each pixel goes by where on a ball it would be.
fn ball(across: usize, turn: usize) -> Vec<String> {
    let size = BALL_BOX as f64;
    let radius = across as f64 / 2.0;
    let (cx, cy) = (size / 2.0, size - radius);
    let inside = |x: i64, y: i64| {
        let (dx, dy) = (x as f64 + 0.5 - cx, y as f64 + 0.5 - cy);
        (0..BALL_BOX as i64).contains(&x)
            && (0..BALL_BOX as i64).contains(&y)
            && dx * dx + dy * dy <= (radius - 0.05).powi(2) + 0.3
    };
    // The speck and the lumps: where each is as it has turned, its colour
    // and how large it is.
    let angle = turn as f64 * std::f64::consts::TAU / BALL_TURNS as f64;
    let marks: Vec<(f64, f64, char, f64)> = ['g', 'q', 'q']
        .into_iter()
        .enumerate()
        .map(|(index, colour)| {
            let at = angle + index as f64 * std::f64::consts::TAU / 3.0;
            let large = if index == 0 {
                0.5
            } else {
                (0.17 * radius).max(0.6)
            };
            let far = 0.52 * radius;
            (cx + far * at.cos(), cy + far * at.sin(), colour, large)
        })
        .collect();
    // (Toward the viewer and up to the left.)
    let light = [-0.55f64, -0.65, 0.52];
    let length = light.iter().map(|part| part * part).sum::<f64>().sqrt();
    (0..BALL_BOX as i64)
        .map(|y| {
            (0..BALL_BOX as i64)
                .map(|x| {
                    if !inside(x, y) {
                        return '.';
                    }
                    let edge = [(1, 0), (-1, 0), (0, 1), (0, -1)]
                        .iter()
                        .any(|(dx, dy)| !inside(x + dx, y + dy));
                    if edge {
                        return 'k';
                    }
                    let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
                    let (nx, ny) = ((px - cx) / radius, (py - cy) / radius);
                    let nz = (1.0 - nx * nx - ny * ny).max(0.0).sqrt();
                    let lit = (nx * light[0] + ny * light[1] + nz * light[2]) / length;
                    let mut shade = if lit < -0.05 {
                        'q'
                    } else if lit < 0.32 {
                        'c'
                    } else {
                        'w'
                    };
                    if across >= 7 {
                        for (mx, my, colour, large) in &marks {
                            if (px - mx).powi(2) + (py - my).powi(2) <= large * large {
                                // A lump is a shade darker than the snow
                                // it is on; the speck is the speck.
                                shade = match (colour, shade) {
                                    ('g', _) => 'g',
                                    (_, 'w') => 'c',
                                    _ => 'q',
                                };
                            }
                        }
                    }
                    shade
                })
                .collect()
        })
        .collect()
}
