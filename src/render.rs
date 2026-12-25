//! Drawing a frame: the notch's shape (clipped content, shadow, privacy bubble) and handing the pixels to Windows.

use super::*;

impl App {
    /// Draw the notch and push the pixels to the screen.
    pub(crate) unsafe fn render(&mut self) -> Result<()> {
        if self.fullscreen {
            return Ok(()); // hidden behind a full-screen app, nothing to draw into
        }
        rest::drew();
        self.keep_size();
        self.bring_art();
        self.render_shadow();
        let rect_px = RECT { left: 0, top: 0, right: self.px_w, bottom: self.px_h };
        self.target.BindDC(self.mem_dc, &rect_px)?;

        let notch = self.notch_geometry()?;
        let t: ID2D1RenderTarget = self.target.clone().into();
        let brush: ID2D1Brush = self.brush.clone().into();

        t.BeginDraw();
        t.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }));
        self.brush.SetColor(&rgb(0x000000, 1.0));
        self.brush.SetOpacity(glass::tint(false));
        let (canvas_w, canvas_h) = (self.px_w as f32, self.px_h as f32);
        let (along, depth, gap) = self.shape_now();
        let mid = self.prefs.edge.along_depth(canvas_w, canvas_h).0 / 2.0;
        if gap > 0.0 {
            // Between a pill and the screen's edge: too faint to see, but the pointer finds it.
            t.SetTransform(&self.prefs.edge.shape_transform(canvas_w, canvas_h));
            self.brush.SetOpacity(1.0 / 255.0);
            t.FillRectangle(&rect(mid - along / 2.0, 0.0, mid + along / 2.0, gap + depth / 2.0), &brush);
            self.brush.SetOpacity(glass::tint(false));
        }
        t.SetTransform(&self.shape_at());
        t.FillGeometry(&notch, &brush, None);
        glass::take();
        let outline = shadow::Outline { cx: mid, w: along, h: depth, r: self.corner_radius(), shoulder: (self.shoulder() * self.dpi_scale).min(depth / 2.0), top: self.pill().then_some(0.0) };
        glass::drawn(&t, &notch.clone().into(), glass::Cut { outline, up: None }, [self.width.value, self.height.value, self.dpi_scale, self.prefs.edge as u8 as f32, depth, gap, mid], 1.0);
        let behind = glass::take();

        // Content, clipped to the notch's own shape so it's revealed as the notch grows, and
        // nothing shows past its round corners or curves while it morphs.
        let mask: ID2D1Geometry = notch.clone().into();
        let layer = D2D1_LAYER_PARAMETERS {
            contentBounds: self.shape_bounds(),
            geometricMask: std::mem::ManuallyDrop::new(Some(mask)),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: self.shape_at(),
            opacity: 1.0,
            opacityBrush: std::mem::ManuallyDrop::new(None),
            layerOptions: D2D1_LAYER_OPTIONS_NONE,
        };
        t.SetTransform(&Matrix3x2::identity());
        t.PushLayer(&layer, None::<&ID2D1Layer>);
        drop(std::mem::ManuallyDrop::into_inner(layer.geometricMask));
        let open = self.openness().clamp(0.0, 1.0);
        // The closed content fades out as the notch shrinks to the thin bar.
        let shown = self.off_bar();
        let closed_alpha = (1.0 - open / 0.35).clamp(0.0, 1.0) * shown;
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

        if let Err(error) = t.EndDraw(None, None) {
            // Rare, but if the drawing surface is lost, rebuild it and draw next frame.
            if error.code() == D2DERR_RECREATE_TARGET {
                self.drop_drawing();
            }
            return Err(error);
        }

        self.aim_glide();
        self.fx_wake();

        // Hand the finished bitmap to Windows.
        let size = SIZE { cx: self.px_w, cy: self.px_h };
        let src = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        glass::follow(self.hwnd, &behind, 1.0, None, (self.px_w, self.px_h), || {
            UpdateLayeredWindow(self.hwnd, None, None, Some(&size), Some(self.mem_dc), Some(&src), COLORREF(0), Some(&blend), ULW_ALPHA)
        })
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
            Edge::Bottom => rect(w / 2.0 - half, h - depth, w / 2.0 + half, h),
            Edge::Left => rect(0.0, h / 2.0 - half, depth, h / 2.0 + half),
            Edge::Right => rect(w - depth, h / 2.0 - half, w, h / 2.0 + half),
        }
    }

    /// The notch's bottom corner radius in pixels: grows as the notch opens.
    pub(crate) fn corner_radius(&self) -> f32 {
        let s = self.dpi_scale;
        let (w, h, _) = self.shape_now(); // along, depth
        let most = if self.staged() { head::ROUND } else { MAX_CORNER };
        if self.pill() {
            return (most * s).min(h / 2.0).min(w / 2.0);
        }
        let shoulder = (self.shoulder() * s).min(h / 2.0);
        // Rounder the further it's out: in the new look by its size alone, whatever is in it.
        let t = if self.staged() { (h / s - CLOSED.1) / (most * 2.0 - CLOSED.1) } else { self.openness() }.clamp(0.0, 1.0);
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
        let cx = self.prefs.edge.along_depth(self.px_w as f32, self.px_h as f32).0 / 2.0;
        let (left, right) = (cx - w / 2.0, cx + w / 2.0);

        if self.pill() {
            return sheet::pill(&self.factory, rect(left, 0.0, right, h), self.corner_radius());
        }
        let shoulder = (self.shoulder() * s).min(h / 2.0); // smaller on the thin bar
        let r = self.corner_radius();
        let (ks, kr) = (BEZIER_CIRCLE * shoulder, BEZIER_CIRCLE * r);

        let pt = |x: f32, y: f32| Vector2 { X: x, Y: y };
        let curve = |p1, p2, p3| D2D1_BEZIER_SEGMENT { point1: p1, point2: p2, point3: p3 };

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
    }
}
