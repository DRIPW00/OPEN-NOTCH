//! The file shelf in the notch: files dropped on it, thumbnails, dragging files back out.

use super::*;

impl App {
    /// Files were dragged onto the notch (true = we'd accept them).
    pub(crate) unsafe fn on_drop_event(&mut self, event: shelf::DropEvent) -> bool {
        match event {
            shelf::DropEvent::Enter => {
                if self.dragging_out || self.click_through {
                    return false; // our own drag, or the click-through bar
                }
                self.dropping = true;
                self.drop_mix.set_target(1.0, self.coming());
                self.set_expanded(self.hovered);
                true
            }
            shelf::DropEvent::Leave => {
                self.dropping = false;
                self.drop_mix.set_target(0.0, self.going());
                self.set_expanded(self.hovered);
                false
            }
            shelf::DropEvent::Drop(files) => {
                self.dropping = false;
                self.drop_mix.set_target(0.0, self.going());
                let before = self.page_kind();
                for path in files {
                    if !self.shelf.contains(&path) {
                        self.thumbs.request(&path);
                        self.shelf.push(path);
                    }
                }
                self.after_shelf_change(before);
                // Show what was dropped: open on the Shelf page (closes when the pointer leaves).
                if let Some(i) = self.pages().iter().position(|p| *p == Page::Shelf) {
                    self.hovered = true;
                    self.hide_hud();
                    self.page = i;
                    self.page_pos = Ease::new(i as f32);
                    self.shelf_scroll = self.shelf.len().saturating_sub(SHELF_TILES);
                }
                self.set_expanded(true);
                self.update_stats_wanted();
                self.tracking = false;
                self.track_leave(); // if the pointer is already elsewhere, this closes it
                true
            }
        }
    }

    /// Files added/removed: keep showing the same page (indexes shift as Shelf comes and goes).
    pub(crate) unsafe fn after_shelf_change(&mut self, before: Page) {
        self.shelf_scroll = self.shelf_scroll.min(self.shelf.len().saturating_sub(SHELF_TILES));
        match self.pages().iter().position(|p| *p == before) {
            Some(i) => {
                if i != self.page {
                    self.page = i;
                    self.page_pos = Ease::new(i as f32);
                }
                self.set_expanded(self.hovered);
            }
            None => self.switch_page(0),
        }
        self.redraw();
    }

    /// Upload finished thumbnails to Direct2D.
    pub(crate) unsafe fn take_thumbnails(&mut self) {
        let t: ID2D1RenderTarget = self.target.clone().into();
        for (path, pixels) in self.thumbs.take() {
            if pixels.len() == (shelf::THUMB * shelf::THUMB * 4) as usize {
                if let Ok(image) = gfx::bitmap(&t, &pixels, shelf::THUMB) {
                    self.shelf_art.insert(path, image);
                }
            }
        }
        self.redraw();
    }

    /// Pointer moved while pressing a shelf tile: far enough means "drag it out".
    /// Returns the files to drag (the caller starts the drag outside the app borrow).
    pub(crate) fn shelf_drag_start(&mut self, x: f32, y: f32) -> Option<Vec<String>> {
        let (i, x0, y0) = self.shelf_press?;
        if (x - x0).abs() + (y - y0).abs() < 6.0 * self.dpi_scale {
            return None;
        }
        self.shelf_press = None;
        let path = self.shelf.get(i)?.clone();
        self.dragging_out = true;
        Some(vec![path])
    }

    /// After a drag out: forget files that no longer exist (e.g. moved), watch for leaving.
    pub(crate) unsafe fn shelf_drag_done(&mut self) {
        self.dragging_out = false;
        let before = self.page_kind();
        let had = self.shelf.len();
        self.shelf.retain(|p| std::path::Path::new(p).exists());
        let art = &mut self.shelf_art;
        art.retain(|p, _| std::path::Path::new(p).exists());
        if self.shelf.len() != had {
            self.after_shelf_change(before);
        }
        self.tracking = false;
        self.track_leave();
    }
}
