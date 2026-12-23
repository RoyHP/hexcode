//! A picture put together from rows of characters, each a pixel of its own
//! (see `art`): for what is made up of many small pictures.

use std::sync::LazyLock;

use super::art::PALETTE;

/// The palette, by the character.
static COLOURS: LazyLock<[Option<[u8; 3]>; 128]> = LazyLock::new(|| {
    let mut colours = [None; 128];
    for (name, colour) in PALETTE {
        colours[*name as usize] = Some(*colour);
    }
    colours
});

/// The colour a character stands for; none for what is see-through.
pub fn colour(cell: u8) -> Option<[u8; 3]> {
    COLOURS.get(usize::from(cell)).copied().flatten()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Canvas {
    pub width: usize,
    pub height: usize,
    cells: Vec<u8>,
}

impl Canvas {
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            cells: vec![b'.'; width * height],
        }
    }

    fn index(&self, x: i32, y: i32) -> Option<usize> {
        let (x, y) = (usize::try_from(x).ok()?, usize::try_from(y).ok()?);
        (x < self.width && y < self.height).then_some(y * self.width + x)
    }

    /// What is at a pixel: nothing (`.`) outside it.
    #[cfg(test)]
    pub fn get(&self, x: i32, y: i32) -> u8 {
        self.index(x, y).map_or(b'.', |at| self.cells[at])
    }

    /// What is outside it is left out.
    pub fn set(&mut self, x: i32, y: i32, cell: u8) {
        if let Some(at) = self.index(x, y) {
            self.cells[at] = cell;
        }
    }

    /// Put a picture over what there is, its top-left corner there.
    pub fn put(&mut self, x: i32, y: i32, rows: &[&str]) {
        self.put_in(x, y, rows, |cell| cell);
    }

    /// The same, each of its characters made another.
    pub fn put_in(&mut self, x: i32, y: i32, rows: &[&str], paint: impl Fn(u8) -> u8) {
        for (row, line) in rows.iter().enumerate() {
            for (across, cell) in line.bytes().enumerate() {
                if cell != b'.' {
                    self.set(x + across as i32, y + row as i32, paint(cell));
                }
            }
        }
    }

    /// As RGBA, a pixel each.
    pub fn rgba(&self) -> Vec<u8> {
        self.cells
            .iter()
            .flat_map(|cell| match colour(*cell) {
                Some([r, g, b]) => [r, g, b, 0xff],
                None => [0; 4],
            })
            .collect()
    }

    /// The rows it has something on, from the first to the last, and the
    /// columns: none if it is empty.
    #[cfg(test)]
    pub fn drawn(&self) -> Option<((usize, usize), (usize, usize))> {
        let on = |at: usize| self.cells[at] != b'.';
        let places = (0..self.cells.len()).filter(|at| on(*at));
        places.map(|at| (at % self.width, at / self.width)).fold(
            None,
            |drawn, (x, y)| match drawn {
                None => Some(((x, y), (x, y))),
                Some((from, to)) => {
                    Some(((from.0.min(x), from.1.min(y)), (to.0.max(x), to.1.max(y))))
                }
            },
        )
    }

    /// How many of its pixels are one of these.
    #[cfg(test)]
    pub fn count(&self, cells: &[u8]) -> usize {
        self.cells
            .iter()
            .filter(|cell| cells.contains(cell))
            .count()
    }
}

#[cfg(test)]
mod tests {
    use super::super::art;
    use super::*;

    #[test]
    fn every_character_of_the_art_has_a_colour_and_every_row_of_a_picture_is_as_long() {
        let templates: [&[&str]; 4] = [art::BIG_HEART, art::SMALL_HEART, art::ROSE, art::BUD];
        for rows in templates {
            assert!(rows.iter().all(|row| row.len() == rows[0].len()));
        }
        let pictures = [
            art::SPRINGS,
            art::CROWN,
            art::WINGS,
            art::DOG_SPRINGS,
            art::DOG_CROWN,
            art::BOX_HEART,
        ];
        let many = [
            art::PETALS,
            art::LEAVES,
            art::BARE,
            art::BARE_IN_THE_BOX,
            art::FALLEN,
        ];
        for rows in pictures
            .into_iter()
            .chain(many.into_iter().flatten().copied())
        {
            for row in rows {
                assert_eq!(row.len(), rows[0].len(), "{rows:?}");
                for cell in row.bytes().filter(|cell| *cell != b'.') {
                    assert!(colour(cell).is_some(), "{} in {rows:?}", char::from(cell));
                }
            }
        }
        for cell in art::TINTS.into_iter().flatten() {
            assert!(colour(cell).is_some());
        }
        assert_eq!(colour(b'.'), None);
    }

    #[test]
    fn a_picture_is_put_over_what_is_there_and_cut_at_the_edges() {
        let mut canvas = Canvas::new(4, 3);
        canvas.put(0, 0, &["wwww", "wwww", "wwww"]);
        canvas.put(-1, -1, &["hh.", "hhh", ".h."]);
        canvas.put_in(3, 2, &["1."], |_| b'G');
        assert_eq!(canvas.cells, b"hhwwhwwwwwwG");
        assert_eq!((canvas.get(-1, 0), canvas.get(0, 3)), (b'.', b'.'));
        assert_eq!(canvas.count(b"h"), 3);
    }
}
