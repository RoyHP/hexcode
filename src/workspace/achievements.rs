//! The pictures on the settings' page of things had (see
//! `settings::achievements`): the grid of places, and the one pointed at
//! shown larger, each a picture of its own drawn over the panel where the
//! page keeps room for it. They are drawn again only when what they show
//! changes (a place pointed at or had, the focus moved, another size of
//! cell), and are dropped when the page is not shown.

use super::*;

/// A picture over the panel: its tile, what is in it, and where it goes
/// in the panel's cells.
struct Shown {
    tile: TileGpu,
    _pixels: wgpu::Texture,
    spot: settings::Spot,
    size: (u32, u32),
}

/// What is drawn over the page, and what it was drawn from.
#[derive(Default)]
pub(super) struct ShelfView {
    drawn: Option<(settings::Shelf, (u32, u32))>,
    grid: Option<Shown>,
    large: Option<Shown>,
}

impl Workspace {
    /// Bring the pictures over the page up to date, or drop them when it
    /// is not shown.
    pub(super) fn draw_shelf(&mut self) {
        let shelf = self.settings.as_ref().and_then(Settings::shelf);
        let geometry = self.launcher_geometry();
        let (Some(shelf), Some((grid, _, _))) = (shelf, geometry) else {
            self.shelf = ShelfView::default();
            return;
        };
        let cell = (grid.cell_w, grid.cell_h);
        let now = Some((shelf.clone(), cell));
        if self.shelf.drawn == now {
            return;
        }
        let picture = settings::grid_picture(&shelf, cell);
        let make = |workspace: &Workspace, picture: settings::Picture, spot| {
            let (tile, pixels) =
                workspace
                    .scene
                    .create_pixels(&workspace.gpu, picture.wide, picture.high);
            Scene::write_pixels(&workspace.gpu, &pixels, &picture.rgba);
            Shown {
                tile,
                _pixels: pixels,
                spot,
                size: (picture.wide, picture.high),
            }
        };
        let grid_shown = make(self, picture, shelf.grid);
        let large = shelf.large.map(|(spot, had)| {
            let picture = settings::large_picture(spot, had, shelf.dog, cell);
            make(self, picture, spot)
        });
        self.shelf = ShelfView {
            drawn: now,
            grid: Some(grid_shown),
            large,
        };
    }

    /// The pictures over the page, where the panel is.
    pub(super) fn shelf_tiles(&self) -> Vec<(&TileGpu, TileParams)> {
        let Some((grid, origin, fit)) = self.launcher_geometry() else {
            return Vec::new();
        };
        if self.settings.is_none() {
            return Vec::new();
        }
        [&self.shelf.grid, &self.shelf.large]
            .into_iter()
            .flatten()
            .map(|shown| {
                let corner = Vec2::new(
                    (grid.pad + u32::from(shown.spot.col) * grid.cell_w) as f32,
                    (grid.pad + u32::from(shown.spot.row) * grid.cell_h) as f32,
                );
                let size = Vec2::new(shown.size.0 as f32, shown.size.1 as f32) * fit;
                let corner = origin + corner * fit;
                (
                    &shown.tile,
                    TileParams::plain((corner + size / 2.0).extend(0.0), size),
                )
            })
            .collect()
    }

    /// Open the settings at the page of things had.
    pub(super) fn open_achievements(&mut self) {
        self.open_settings();
        if let Some(panel) = &mut self.settings {
            panel.show_gifts();
        }
        self.launcher_dirty = true;
    }

    /// For tests: `settings:achievements` opens the settings at the page
    /// of things had; `settings:point:N` points at the Nth place there
    /// (from one, counted through all the groups). `settings:themes` opens
    /// them at the page of themes, and there `settings:point:N` points at
    /// the Nth row in sight.
    pub fn settings_command(&mut self, arg: &str) -> Result<()> {
        let usage = || {
            anyhow::anyhow!(
                "settings:achievements|themes|point:N|edit:NAME|copy:NAME|row:ROW|panel:#RRGGBB|panel:closed|save|delete:NAME"
            )
        };
        match arg.split_once(':').unwrap_or((arg, "")) {
            (step @ ("edit" | "copy" | "row" | "panel" | "delete"), rest) if !rest.is_empty() => {
                self.theme_editor_command(step, rest)
            }
            ("save", "") => self.theme_editor_command("save", ""),
            ("themes", "") => {
                self.open_themes();
                Ok(())
            }
            ("point", number)
                if self
                    .settings
                    .as_ref()
                    .is_some_and(|panel| panel.describe_themes().is_some()) =>
            {
                let number = number.parse::<usize>().map_err(|_| usage())?;
                self.point_at_theme(number)
            }
            ("achievements", "") => {
                self.open_achievements();
                Ok(())
            }
            ("point", number) => {
                let index = number
                    .parse::<usize>()
                    .ok()
                    .and_then(|number| number.checked_sub(1))
                    .ok_or_else(usage)?;
                let cell = self
                    .settings
                    .as_ref()
                    .and_then(|panel| panel.place_of(index))
                    .ok_or_else(|| {
                        anyhow::anyhow!("settings:point: the page of things had is not shown, or it has no place {number}")
                    })?;
                let (grid, origin, fit) = self.launcher_geometry().ok_or_else(usage)?;
                let at = Vec2::new(
                    grid.pad as f32 + (f32::from(cell.0) + 0.5) * grid.cell_w as f32,
                    grid.pad as f32 + (f32::from(cell.1) + 0.5) * grid.cell_h as f32,
                );
                let point = origin + at * fit;
                self.mouse_move(point.x, point.y);
                self.launcher_dirty = true;
                Ok(())
            }
            _ => Err(usage()),
        }
    }

    /// The things had, for diagnostics (see `settings::describe_gifts`).
    pub(super) fn describe_achievements(&self) -> String {
        match &self.settings {
            Some(panel) => panel.describe_gifts(),
            None => {
                let config = &self.options.config;
                settings::describe_gifts(&config.achievements, config.shepherd)
            }
        }
    }
}
