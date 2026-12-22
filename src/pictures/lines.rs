//! The lines of a terminal as the program wrote them: a row, with the rows
//! the terminal wrapped it over. A window made narrower wraps what was
//! written in the wider one, so a line has more rows than it was written
//! with, and its columns are not the terminal's: here every cell is in the
//! column it was written in, and knows where it is on the screen.

use std::collections::VecDeque;

use crate::{
    links::{Row, SPACER, Span},
    session::char_cells,
};

/// How many rows one line is followed over, each way.
const ROWS: usize = 64;

/// One line.
pub(super) struct Line {
    /// What is in each cell; [`SPACER`] in the second of a wide character.
    pub cells: Vec<char>,
    /// The row and the column of the terminal each cell is in.
    at: Vec<(usize, usize)>,
    /// The first of its rows, and the last.
    pub rows: (usize, usize),
}

impl Line {
    /// The line a row is part of. None if it goes on where it cannot be
    /// read: what is seen of it may not be all of it.
    pub(super) fn around(row: usize, read: &mut impl FnMut(usize) -> Option<Row>) -> Option<Self> {
        let here = read(row)?;
        let mut rows = VecDeque::from([(row, here)]);
        while rows.len() < ROWS {
            let first = rows.front()?.0;
            match first.checked_sub(1).and_then(&mut *read) {
                Some(above) if above.wrapped => rows.push_front((first - 1, above)),
                _ => break,
            }
        }
        while rows.back()?.1.wrapped && rows.len() < 2 * ROWS {
            let last = rows.back()?.0;
            let below = read(last + 1)?;
            rows.push_back((last + 1, below));
        }
        let ends = (rows.front()?.0, rows.back()?.0);
        let (mut cells, mut at) = (Vec::new(), Vec::new());
        for (row, text) in &rows {
            let wide = text.cells.len();
            for (col, &c) in text.cells.iter().enumerate() {
                // (Where a wide character did not fit at the end of a row,
                // the cell left over is no part of the line.)
                let left_over = text.wrapped
                    && c == SPACER
                    && col + 1 == wide
                    && !(col > 0 && char_cells(text.cells[col - 1]) == 2);
                if !left_over {
                    cells.push(c);
                    at.push((*row, col));
                }
            }
        }
        Some(Self {
            cells,
            at,
            rows: ends,
        })
    }

    /// The line above this one; nothing where there is none.
    pub(super) fn above(&self, read: &mut impl FnMut(usize) -> Option<Row>) -> Option<Self> {
        Self::around(self.rows.0.checked_sub(1)?, read)
    }

    /// The line after this one.
    pub(super) fn below(&self, read: &mut impl FnMut(usize) -> Option<Row>) -> Option<Self> {
        Self::around(self.rows.1 + 1, read)
    }

    pub(super) fn is_blank(&self) -> bool {
        self.cells.iter().all(|c| *c == ' ')
    }

    /// Which of its cells is at a place in the terminal.
    pub(super) fn cell_at(&self, row: usize, col: usize) -> Option<usize> {
        self.at.iter().position(|at| *at == (row, col))
    }

    /// Its characters, each with the cell it is in.
    pub(super) fn chars(&self) -> (Vec<char>, Vec<usize>) {
        let cells = self.cells.iter().copied().zip(0..);
        cells.filter(|(c, _)| *c != SPACER).unzip()
    }

    /// Where some of its cells are in the terminal, a span to each row.
    pub(super) fn spans(&self, cells: impl Iterator<Item = usize>) -> Vec<Span> {
        let mut spans: Vec<Span> = Vec::new();
        for (row, col) in cells.filter_map(|cell| self.at.get(cell)) {
            let (row, col) = (*row as u16, *col as u16);
            match spans.last_mut() {
                Some(span) if span.row == row => span.end = col + 1,
                _ => spans.push(Span {
                    row,
                    start: col,
                    end: col + 1,
                }),
            }
        }
        spans
    }
}

/// How far up from a row the line it may be part of is looked for: as many
/// lines as it may have been broken over, and no more rows than about these.
const LINES_UP: usize = super::broken::LINES;
const ROWS_UP: usize = 160;
/// More rows than are ever read above one, for whoever numbers them.
pub const ROWS_BACK: usize = ROWS_UP + 2 * ROWS;

/// The lines of a terminal from one on, each read when it is asked for.
pub(super) struct Lines {
    known: Vec<Line>,
}

impl Lines {
    /// From far enough above a row that a line which the program broke over
    /// several of its own, that one among them, begins here or after. (There
    /// is never more than one blank line in such a one.)
    pub(super) fn about(row: usize, read: &mut impl FnMut(usize) -> Option<Row>) -> Self {
        let mut up: Vec<Line> = Line::around(row, read).into_iter().collect();
        // (Nor is there more text in it than a path can be long, with a mark
        // and a size in the margins.)
        let long = |line: &Line| line.cells.iter().filter(|c| **c != ' ').count();
        let mut text = 0;
        while up.len() < LINES_UP
            && text < super::MAX_PATH + 24 * up.len()
            && let Some(line) = up.last().filter(|line| row - line.rows.0 < ROWS_UP)
        {
            let blank = line.is_blank() && up.len() > 1;
            match line.above(read) {
                Some(above) if !(blank && above.is_blank()) => {
                    text += long(&above);
                    up.push(above);
                }
                _ => break,
            }
        }
        up.reverse();
        Self { known: up }
    }

    /// Whether nothing is kept above the first of them.
    pub(super) fn are_from_top(&self) -> bool {
        self.known.first().is_some_and(|line| line.rows.0 == 0)
    }

    /// One of them, by its place.
    pub(super) fn get(
        &mut self,
        n: usize,
        read: &mut impl FnMut(usize) -> Option<Row>,
    ) -> Option<&Line> {
        while self.known.len() <= n {
            let next = self.known.last()?.below(read)?;
            self.known.push(next);
        }
        self.known(n)
    }

    /// The same, if it has been read.
    pub(super) fn known(&self, n: usize) -> Option<&Line> {
        self.known.get(n)
    }
}
