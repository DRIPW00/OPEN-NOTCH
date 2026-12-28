//! Drawing a frame: the notch's shape (clipped content, shadow, privacy bubble) and handing the pixels to Windows.

use super::*;

impl App {
    /// Draw the notch and push the pixels to the screen.
    pub(crate) unsafe fn render(&mut self) -> Result<()> {
        if self.fullscreen {
            return Ok(()); // hidden behind a full-screen app, nothing to draw into
        }
        rest::drew();
        (self.painted, self.under) = (None, None);
        self.keep_size();
        self.by_hand = self.wave_rests() && self.fancy() && self.prefs.eq == 0;
        self.bring_art();
        let rect_px = RECT { left: 0, top: 0, right: self.px_w, bottom: self.rows() };
        let notch = self.notch_geometry()?;
        let t = Canvas::noting(&self.target, (rect_px.right, rect_px.bottom));
        let brush: ID2D1Brush = self.brush.clone().into();
        // Its end of the dock is drawn by the dock; here there's only what comes up out of that.
        let on_dock = self.on_dock();

        let (along, depth, gap) = self.shape_now();
        let mid = self.middle();
        let shape = !on_dock || depth > 0.5;
        if shape {
            self.draw_back(&t, &brush, &notch);
        }
        glass::take();
        let outline = shadow::Outline { cx: mid, w: along, h: depth, r: self.corner_radius(), shoulder: (self.shoulder() * self.dpi_scale).min(depth / 2.0), top: self.pill().then_some(0.0) };
        if shape {
            t.SetTransform(&self.shape_at());
            glass::drawn(&t, glass::Cut { outline, up: None, ends: self.prefs.edge == Edge::Bottom }, [self.width.value, self.height.value, self.dpi_scale, self.prefs.edge as u8 as f32, depth, gap, mid], false);
        }
        let behind = glass::take();

        // Content, clipped to the notch's own shape so it's revealed as the notch grows, and
        // nothing shows past its round corners or curves while it morphs.
        self.push_shape(&t, &notch);
        let open = self.openness().clamp(0.0, 1.0);
        // The closed content fades out as the notch shrinks to the thin bar.
        let shown = self.off_bar();
        let closed_alpha = if on_dock && !self.raised() { 0.0 } else { (1.0 - open / 0.35).clamp(0.0, 1.0) * shown };
        let open_alpha = ((open - 0.55) / 0.45).clamp(0.0, 1.0);
        self.hits.clear();
        let drop = self.drop_mix.value.clamp(0.0, 1.0);
        let (closed_alpha, open_alpha) = (closed_alpha * (1.0 - drop), open_alpha * (1.0 - drop));
        // Laid out for the notch's current size and moved with it: a drawer sliding out of
        // its edge, never cut off or jumping when the next page is taller.
        self.layout = (self.width.value.max(1.0), self.height.value.max(1.0));
        self.view = self.view_for(self.layout);
        t.SetTransform(&self.view);
        self.draw_glide(&t, &brush, open_alpha);
        if closed_alpha > 0.0 {
            let hits = self.draw_closed(&t, &brush, closed_alpha);
            if self.pop_closed() && self.hud_mix.value > 0.6 {
                self.hits = hits;
            }
        }
        if open_alpha > 0.0 {
            self.draw_pages(&t, &brush, open_alpha);
        }
        let off: Vec<Part> = self.prefs.off.iter().copied().filter(|p| !self.prefs.has(*p)).collect();
        self.hits.retain(|(_, a)| a.part().is_none_or(|p| !off.contains(&p)));
        if let Some(k) = self.hero() {
            self.draw_hero(&t, &brush, k);
        }
        if drop > 0.01 {
            self.draw_drop_zone(&t, &brush, drop);
        }
        t.PopLayer();
        t.SetTransform(&self.view);

        // Camera/mic bubble (below the card), animated by its own spring.
        let pop = self.bubble.value;
        if pop > 0.01 && open_alpha > 0.0 {
            if let Some(flag) = self.bubble_flag {
                let anchor = self.bubble_anchor;
                self.draw_privacy_bubble(&t, &brush, flag, &anchor, pop, open_alpha);
            }
        }

        if on_dock {
            let hits = self.draw_end(&t, &brush);
            if self.in_end() && self.pop_closed() && self.hud_mix.value > 0.6 {
                self.hits = hits;
            }
        }

        // Only what's another than it was is drawn, and what was put there without this.
        let frame = t.done();
        let parts = frame.changes(self.hwnd, self.spoiled.take().as_slice());
        if let Err(error) = frame.draw(self.hwnd, &self.target, (self.bits, self.px_w), &parts) {
            // Rare, but if the drawing surface is lost, rebuild it and draw next frame.
            if error.code() == D2DERR_RECREATE_TARGET {
                self.drop_drawing();
            }
            return Err(error);
        }

        #[cfg(any(test, debug_assertions))]
        canvas::check::compare(self.hwnd, &self.target, &parts, (rect_px.right, rect_px.bottom), self.bits, |_| {});
        self.aim_glide();
        self.fx_wake();
        self.painted = Some((self.px_w, self.px_h, self.line_up()));
        if self.by_hand {
            self.under = Some(waveform::Under::of(self.bits, self.px_w, self.wave_part()));
            self.put_bars();
        }

        self.render_shadow(glass::grows(self.hwnd, &behind));
        // Hand what's new to Windows.
        let new = parts.iter().chain(&self.spoiled).fold(RECT::default(), |all, part| canvas::around(&all, part));
        let pixels = (new != RECT::default()).then_some((self.mem_dc, SIZE { cx: self.px_w, cy: self.px_h }, new));
        glass::layer(self.hwnd, &behind, 1.0, glass::Layer { to: None, pixels, alpha: 255 }, (self.px_w, self.px_h))
    }

    /// The notch's shape without anything in it.
    unsafe fn draw_back(&self, t: &Canvas, brush: &ID2D1Brush, notch: &ID2D1PathGeometry) {
        let (canvas_w, canvas_h) = (self.px_w as f32, self.px_h as f32);
        let (along, depth, gap) = self.shape_now();
        let mid = self.middle();
        // Between a pill and the screen's edge, or the dock: too faint to see, but the pointer finds it.
        let from = self.deck();
        if gap > from {
            t.SetTransform(&self.prefs.edge.shape_transform(canvas_w, canvas_h));
            self.ink(0x000000, 1.0 / 255.0);
            t.FillRectangle(&rect(mid - along / 2.0, from, mid + along / 2.0, gap + depth / 2.0), brush);
        }
        t.SetTransform(&self.shape_at());
        // Round below, and above flared out into the edge, or as round.
        let flare = if self.pill() { 0.0 } else { (self.shoulder() * self.dpi_scale).min(depth / 2.0) };
        let round = ground::End { deep: self.corner_radius(), round: true };
        let above = if self.pill() { round } else { ground::End { deep: flare, round: false } };
        self.fill_shape(t, brush, &notch.clone().into(), ground::Box_ { r: rect(mid - along / 2.0, 0.0, mid + along / 2.0, depth), ends: [above, round] });
    }

    /// What's drawn from here to PopLayer is cut to it.
    unsafe fn push_shape(&self, t: &Canvas, notch: &ID2D1PathGeometry) {
        let layer = D2D1_LAYER_PARAMETERS {
            contentBounds: self.shape_bounds(),
            geometricMask: std::mem::ManuallyDrop::new(Some(notch.clone().into())),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: self.shape_at(),
            opacity: 1.0,
            opacityBrush: std::mem::ManuallyDrop::new(None),
            layerOptions: D2D1_LAYER_OPTIONS_NONE,
        };
        t.SetTransform(&Matrix3x2::identity());
        t.PushLayer(&layer, None::<&ID2D1Layer>);
        drop(std::mem::ManuallyDrop::into_inner(layer.geometricMask));
    }

    /// The music timer fired. On the closed notch only the waveform has moved, as a rule: then
    /// that's all that is drawn, and handed to Windows.
    pub(crate) unsafe fn tick_music(&mut self) -> Result<()> {
        let plays = self.current().is_some_and(|s| s.status == Status::Playing);
        if self.card_out && plays && glass::liquid() && theme::flow(self.tick_ms as f32 / 1000.0) {
            glass::flow();
        }
        if self.wave_alone() {
            self.keep_size(); // it may have waited for lyrics long enough
            if !self.animating {
                return self.render_wave();
            }
        }
        self.render()
    }

    /// Is the closed notch at rest with a song on it, just as it was drawn last? Whatever else
    /// changes draws all of it (`redraw`); the line being sung goes by the song's position.
    pub(crate) fn wave_alone(&self) -> bool {
        !self.animating && self.wave_rests() && self.line_up().is_some_and(|line| self.painted == Some((self.px_w, self.px_h, Some(line))))
    }

    /// The closed notch is at rest with a song on it: its waveform is where it stays.
    fn wave_rests(&self) -> bool {
        let rests = |s: &Spring, at: f32| s.is_settled() && s.value == at;
        !self.fullscreen && !self.hovered && !self.dropping && self.quitting.is_none() && self.prefs.has(Part::Wave)
            && !self.prefs.edge.sideways()
            && self.width.is_settled() && self.height.is_settled()
            && self.hud.is_none() && rests(&self.hud_mix, 0.0) && rests(&self.music_mix, 1.0) && rests(&self.song_in, 100.0)
            && rests(&self.bubble, 0.0) && self.drop_mix.value <= 0.0
            && self.openness() <= 0.0 && self.off_bar() >= 1.0 && self.hero().is_none() && !self.ai_shown_closed()
    }

    /// The line on the closed notch, once it's in its place. (0: none; None: it still moves.)
    fn line_up(&self) -> Option<u64> {
        if !self.fancy() {
            return Some(0);
        }
        let Some(current) = self.closed_lyric() else {
            return Some(0);
        };
        if current.up_for < 0.32 {
            return None;
        }
        if self.closed_karaoke() {
            if current.line.is_break() {
                return None;
            }
            let end = if !current.line.words.is_empty() {
                current.line.end
                    .or(current.next_start)
                    .or_else(|| current.line.words.last().map(|(t, _)| *t + 0.6))
                    .unwrap_or(current.line.start)
            } else {
                let span = current.next_start.map(|n| n - current.line.start).unwrap_or_else(|| {
                    self.current().filter(|s| s.duration > current.line.start).map_or(4.5, |s| s.duration - current.line.start)
                });
                lyrics_view::estimated_word_at(&lyrics_view::closed_text(current.line), current.line.start, span, current.position).1
            };
            if current.position <= end + 0.05 {
                return None;
            }
        }
        Some(look::fx_id((current.line.start.to_bits(), current.line.text.trim(), self.closed_karaoke())) | 1)
    }

    /// The part of the canvas it's on, with room for soft edges, in whole pixels.
    fn wave_part(&self) -> RECT {
        let (right, cy, wide, tall) = self.closed_wave();
        let (right, cy) = (right + self.view.M31, cy + self.view.M32);
        RECT { left: ((right - wide) as i32 - 2).max(0), top: ((cy - tall / 2.0) as i32 - 2).max(0), right: (right as i32 + 4).min(self.px_w), bottom: ((cy + tall / 2.0) as i32 + 4).min(self.px_h) }
    }

    unsafe fn render_wave(&mut self) -> Result<()> {
        if self.under.is_none() {
            return self.render();
        }
        // Only the bars are worked out, without Direct2D.
        let part = self.wave_part();
        if self.put_bars() { self.hand_over(&part) } else { Ok(()) }
    }

    /// Give Windows this part of the canvas.
    pub(crate) unsafe fn hand_over(&self, part: &RECT) -> Result<()> {
        let size = SIZE { cx: self.px_w, cy: self.px_h };
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
        let how = UPDATELAYEREDWINDOWINFO { cbSize: std::mem::size_of::<UPDATELAYEREDWINDOWINFO>() as u32, psize: &size, hdcSrc: self.mem_dc, pptSrc: &POINT::default(), pblend: &blend, dwFlags: ULW_ALPHA, prcDirty: part, ..Default::default() };
        UpdateLayeredWindowIndirect(self.hwnd, &how).ok()
    }

    /// How many rows of the canvas to draw on: at the top edge those further down than the shape is,
    /// and was, are empty and stay so.
    fn rows(&mut self) -> i32 {
        /// In steps, or Direct2D would make room anew in every frame of an animation.
        const STEP: i32 = 64;
        let (_, depth, gap) = self.shape_now();
        let (w, h) = (self.px_w, self.px_h);
        let all = self.prefs.edge != Edge::Top || self.bubble.value > 0.0 || (self.drawn.0, self.drawn.1) != (w, h);
        let now = if all { h } else { (((gap + depth) as i32 + 3 + STEP) / STEP * STEP).min(h) };
        let rows = now.max(self.drawn.2.min(h));
        self.drawn = (w, h, now);
        rows
    }

    /// Let go of all that's drawn with, and of what was handed to it. The next drawing makes it anew.
    pub(crate) unsafe fn drop_drawing(&mut self) {
        self.art.clear();
        self.pics.get_mut().clear();
        self.lyric_layouts.get_mut().clear();
        if let Some(mirror) = &self.mirror {
            mirror.forget();
        }
        (self.factory, self.target, self.brush, self.gfx) = frame::drawing(self.dpi_scale);
    }

    /// Make it now rather than within an animation: it takes longer than a frame.
    pub(crate) fn ready_drawing(&self) {
        let _ = (&*self.brush, &*self.gfx);
    }

    /// Hand the shown song's album art to Direct2D, and forget art no longer needed.
    unsafe fn bring_art(&mut self) {
        let wanted = self.current().and_then(|s| s.art.clone());
        self.art.retain(|key, _| wanted.as_ref().is_some_and(|a| a.key == *key));
        let Some(art) = wanted.filter(|a| !self.art.contains_key(&a.key)) else { return };
        let t: ID2D1RenderTarget = self.target.clone().into();
        if let (Ok(big), Ok(small)) = (gfx::bitmap(&t, &art.big, art.big_size), gfx::bitmap(&t, &art.small, art.small_size)) {
            self.art.insert(art.key, (big, small));
        }
    }

    /// The box around the notch's shape, in window pixels: the only part of the canvas the
    /// content layer has to cover.
    fn shape_bounds(&self) -> D2D_RECT_F {
        let (along, depth, gap) = self.shape_now();
        let half = along / 2.0 + self.shoulder() * self.dpi_scale + 2.0;
        let (w, h) = (self.px_w as f32, self.px_h as f32);
        let depth = gap + depth + 2.0;
        match self.prefs.edge {
            Edge::Top => rect(w / 2.0 - half, 0.0, w / 2.0 + half, depth),
            Edge::Bottom => rect(self.middle() - half, h - depth, self.middle() + half, h),
            Edge::Left => rect(0.0, h / 2.0 - half, depth, h / 2.0 + half),
            Edge::Right => rect(w - depth, h / 2.0 - half, w, h / 2.0 + half),
        }
    }

    /// The notch's bottom corner radius in pixels: grows as the notch opens.
    pub(crate) fn corner_radius(&self) -> f32 {
        let s = self.dpi_scale;
        let (w, h, _) = self.shape_now(); // along, depth
        let most = if self.fancy() { head::ROUND } else { MAX_CORNER };
        if self.pill() {
            return (most * s).min(h / 2.0).min(w / 2.0);
        }
        let shoulder = (self.shoulder() * s).min(h / 2.0);
        // Rounder the further it's out: in the new look by its size alone, whatever is in it.
        let closed = if self.tall() { SIDE_CLOSED.0 } else { CLOSED.1 };
        let t = if self.fancy() { (h / s - closed) / (most * 2.0 - closed) } else { self.openness() }.clamp(0.0, 1.0);
        ((MIN_CORNER + (most - MIN_CORNER) * t) * s).min((h - shoulder).max(0.0)).min(w / 2.0)
    }

    /// Build the notch outline at its current size:
    ///
    ///  ‾‾\              /‾‾   <- shoulders curve out into the top edge of the screen
    ///     |            |
    ///      \__________/       <- rounded bottom corners
    ///
    /// or all round, as a pill. Built hanging from the top of an (along × depth) canvas; edge.rs turns it into place.
    pub(crate) unsafe fn notch_geometry(&self) -> Result<ID2D1PathGeometry> {
        let s = self.dpi_scale;
        let (w, h, _) = self.shape_now(); // along, depth
        let cx = self.middle();
        let (left, right) = (cx - w / 2.0, cx + w / 2.0);

        if self.pill() {
            return sheet::pill(&self.factory, rect(left, 0.0, right, h), self.corner_radius());
        }
        let shoulder = (self.shoulder() * s).min(h / 2.0); // smaller on the thin bar
        let r = self.corner_radius();
        let (ks, kr) = (BEZIER_CIRCLE * shoulder, BEZIER_CIRCLE * r);

        let pt = |x: f32, y: f32| Vector2 { X: x, Y: y };
        let curve = |p1, p2, p3| D2D1_BEZIER_SEGMENT { point1: p1, point2: p2, point3: p3 };

        canvas::path(Key::new(43).f(&[left, right, h, shoulder, r]), || {
        let geometry = self.factory.CreatePathGeometry()?;
        let sink = geometry.Open()?;
        sink.BeginFigure(pt(left - shoulder, 0.0), D2D1_FIGURE_BEGIN_FILLED);
        // Left shoulder
        sink.AddBezier(&curve(
            pt(left - shoulder + ks, 0.0),
            pt(left, shoulder - ks),
            pt(left, shoulder),
        ));
        // Left side, bottom-left corner
        sink.AddLine(pt(left, h - r));
        sink.AddBezier(&curve(pt(left, h - r + kr), pt(left + r - kr, h), pt(left + r, h)));
        // Bottom, bottom-right corner
        sink.AddLine(pt(right - r, h));
        sink.AddBezier(&curve(pt(right - r + kr, h), pt(right, h - r + kr), pt(right, h - r)));
        // Right side, right shoulder
        sink.AddLine(pt(right, shoulder));
        sink.AddBezier(&curve(
            pt(right, shoulder - ks),
            pt(right + shoulder - ks, 0.0),
            pt(right + shoulder, 0.0),
        ));
        sink.EndFigure(D2D1_FIGURE_END_CLOSED); // closes along the top edge
        sink.Close()?;
        Ok(geometry)
        })
    }
}
