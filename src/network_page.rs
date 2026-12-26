//! The Network page: Wi-Fi and Bluetooth tiles, the network / device list, the password row.

use super::*;

impl App {
    /// A tile's icon. Wi-Fi's shows the signal of the network you're on (new look).
    #[allow(clippy::too_many_arguments)]
    pub(crate) unsafe fn draw_net_icon(&self, t: &ID2D1RenderTarget, icon: Icon, on: bool, cx: f32, cy: f32, size: f32, brush: &ID2D1Brush) {
        match self.wifi_state.connected() {
            Some(network) if icon == Icon::Wifi && on && self.fancy() => self.gfx.wifi(t, wifi::arcs(network.signal), cx, cy, size, brush),
            _ => self.gfx.icon(t, icon, cx, cy, size, brush),
        }
    }

    /// Network page: Wi-Fi and Bluetooth tiles; clicking one lists networks / devices below.
    pub(crate) unsafe fn draw_network(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, alpha: f32) -> Vec<(D2D_RECT_F, Action)> {
        let s = self.dpi_scale;
        let cx = self.px_w as f32 / 2.0;
        let w_box = self.w_box();
        let ox = cx - w_box / 2.0 * s;
        let at = |x: f32| ox + x * s;
        let y = |v: f32| v * s;
        let mut hits: Vec<(D2D_RECT_F, Action)> = Vec::new();
        let hovered = |a: &Action| self.hover_action.as_ref() == Some(a);
        let set = |hex: u32, a: f32| {
            self.brush.SetColor(&rgb(hex, 1.0));
            self.brush.SetOpacity(a * alpha);
        };

        // ---- Tiles: side by side, or stacked on the narrow side card.
        let side = self.prefs.edge.sideways();
        let (gap, round, listed) = if self.fancy() { (head::GAP, head::TILE, head::TILE) } else { (12.0, 18.0, 14.0) };
        let tile_w = if side { w_box } else { (w_box - gap) / 2.0 };
        let wifi_on = self.radio_state.wifi.unwrap_or(self.wifi_state.available);
        let bt_on = self.radio_state.bluetooth.unwrap_or(self.bt_state.available);
        let wifi_sub = if !wifi_on || !self.wifi_state.available {
            "Off".to_string()
        } else if let Some(j) = &self.wifi_state.joining {
            format!("Joining {j}…")
        } else {
            self.wifi_state.connected().map_or("Not connected".to_string(), |n| n.ssid.clone())
        };
        let connected_bt: Vec<&bluetooth::Device> = self.bt_state.devices.iter().filter(|d| d.connected).collect();
        let bt_sub = if !bt_on || !self.bt_state.available {
            "Off".to_string()
        } else {
            match connected_bt.len() {
                0 => "Not connected".to_string(),
                1 => connected_bt[0].name.clone(),
                n => format!("{n} devices connected"),
            }
        };
        let (bt_x, bt_dy) = if side { (0.0, 64.0) } else { (tile_w + gap, 0.0) };
        let tiles = [
            (0.0, 0.0, false, Icon::Wifi, "Wi-Fi", wifi_sub, wifi_on, self.radio_state.wifi.is_some()),
            (bt_x, bt_dy, true, Icon::Bluetooth, "Bluetooth", bt_sub, bt_on, self.radio_state.bluetooth.is_some()),
        ];
        let bottom = 70.0 + bt_dy;
        for (x, dy, bt, icon, title, sub, on, switchable) in tiles {
            let (top, bottom) = (14.0 + dy, 70.0 + dy);
            let r = rect(at(x), y(top), at(x + tile_w), y(bottom));
            let action = Action::NetList { bt };
            let open = self.net_list == Some(bt);
            set(if open { 0x2C2C2E } else { look::mix(0x1C1C1E, 0x2C2C2E, self.hot(&action)) }, 1.0);
            t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: y(round), radiusY: y(round) }, brush);
            let mid = (top + bottom) / 2.0;
            set(if on { WIFI_BLUE } else { 0x3A3A3C }, 1.0);
            t.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: at(x + 30.0), Y: y(mid) }, radiusX: y(17.0), radiusY: y(17.0) }, brush);
            set(0xFFFFFF, 1.0);
            self.draw_net_icon(t, icon, on, at(x + 30.0), y(mid), y(18.0), brush);
            let text_right = x + tile_w - if switchable { 60.0 } else { 30.0 };
            self.gfx.text(t, title, &self.gfx.fonts.pill, rect(at(x + 56.0), y(mid - 18.0), at(text_right), y(mid)), brush);
            set(0x98989F, 1.0);
            let sub_right = if side && !self.fancy() { x + tile_w - 12.0 } else { text_right }; // runs under the switch
            self.gfx.text(t, &sub, &self.gfx.fonts.bubble_text, rect(at(x + 56.0), y(mid), at(sub_right), y(mid + 17.0)), brush);
            // On/off switch at the tile's right (its own click target, checked first).
            if switchable {
                let (sw, sh) = (36.0, 22.0);
                let sx = x + tile_w - 14.0 - sw;
                let track = rect(at(sx), y(mid - sh / 2.0), at(sx + sw), y(mid + sh / 2.0));
                let switch = Action::Radio { bt };
                let k = self.slid(("radio", bt), on);
                set(look::mix(0x48484A, CAMERA_GREEN, k), if hovered(&switch) { 0.85 } else { 1.0 });
                t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: track, radiusX: y(sh / 2.0), radiusY: y(sh / 2.0) }, brush);
                let knob_x = sx + sh / 2.0 + (sw - sh) * k;
                set(0xFFFFFF, 1.0);
                // It stretches on its way over.
                t.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: at(knob_x), Y: y(mid) }, radiusX: y(sh / 2.0 - 2.5 + 8.0 * k * (1.0 - k)), radiusY: y(sh / 2.0 - 2.5) }, brush);
                hits.push((rect(at(sx - 6.0), y(top), at(x + tile_w), y(bottom)), switch));
            } else {
                set(0x98989F, 1.0);
                self.gfx.icon(t, Icon::ChevronDown, at(x + tile_w - 18.0), y(mid), y(12.0), brush);
            }
            hits.push((r, action));
        }

        // ---- Open list
        let (Some(bt), Some(list_h)) = (self.net_list, self.net_list_height()) else { return hits };
        let list_top = bottom + 8.0;
        set(0x111113, 1.0);
        let panel = rect(at(0.0), y(list_top), at(w_box), y(list_top + list_h));
        t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: panel, radiusX: y(listed), radiusY: y(listed) }, brush);

        // Header: title, then refresh (Wi-Fi rescans; Bluetooth re-reads).
        set(0x6E6E73, 1.0);
        let (title, font) = match (bt, self.fancy()) {
            (true, true) => ("Paired devices", &self.gfx.fonts.time),
            (false, true) => ("Networks", &self.gfx.fonts.time),
            (true, _) => ("PAIRED DEVICES", &self.gfx.fonts.kind),
            _ => ("NETWORKS", &self.gfx.fonts.kind),
        };
        self.gfx.text(t, title, font, rect(at(16.0), y(list_top + 6.0), at(200.0), y(list_top + LIST_HEADER)), brush);
        let refresh = Action::WifiRefresh;
        let (rx, ry) = (w_box - 22.0, list_top + 4.0 + (LIST_HEADER - 4.0) / 2.0);
        if self.wifi_state.scanning && !bt {
            set(0x98989F, 1.0);
            self.gfx.text(t, "Scanning…", &self.gfx.fonts.time_right, rect(at(w_box - 160.0), y(list_top + 6.0), at(rx - 14.0), y(list_top + LIST_HEADER)), brush);
        }
        if hovered(&refresh) {
            set(0x2C2C2E, 1.0);
            t.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: at(rx), Y: y(ry) }, radiusX: y(13.0), radiusY: y(13.0) }, brush);
        }
        set(0xFFFFFF, if self.wifi_state.scanning && !bt { 0.4 } else { 1.0 });
        self.gfx.icon(t, Icon::Refresh, at(rx), y(ry), y(14.0), brush);
        hits.push((rect(at(rx - 14.0), y(ry - 14.0), at(rx + 14.0), y(ry + 14.0)), refresh));

        let rows_top = list_top + LIST_HEADER;
        // Rows below an open password row move down to make room for it.
        let pw_index = self.pw_ssid.as_ref().and_then(|ssid| self.wifi_state.networks.iter().take(MAX_DEVICES).position(|n| &n.ssid == ssid));
        let row_rect = |i: usize| {
            let extra = if !bt && pw_index.is_some_and(|p| i > p) { PASSWORD_ROW } else { 0.0 };
            let row_y = rows_top + i as f32 * 34.0 + extra;
            (row_y, rect(at(6.0), y(row_y), at(w_box - 6.0), y(row_y + 34.0)))
        };
        let empty = |text: &str| {
            set(0x6E6E73, 1.0);
            self.gfx.text(t, text, &self.gfx.fonts.bubble_text, rect(at(16.0), y(rows_top), at(w_box), y(rows_top + 34.0)), brush);
        };
        if bt {
            if !bt_on || !self.bt_state.available {
                empty("Bluetooth is off");
            } else if self.bt_state.devices.is_empty() {
                empty("No paired devices");
            }
            for (i, device) in self.bt_state.devices.iter().filter(|_| bt_on).take(MAX_DEVICES).enumerate() {
                let (row_y, r) = row_rect(i);
                let was = self.rise(t, i);
                let action = Action::Bt(device.address);
                if device.connected || hovered(&action) {
                    set(look::mix(0x1C1C1E, 0x2C2C2E, self.hot(&action)), 1.0);
                    t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: y(10.0), radiusY: y(10.0) }, brush);
                }
                let mid = row_y + 17.0;
                let icon = match device.kind {
                    bluetooth::Kind::Audio => Icon::Headphones,
                    _ => Icon::Bluetooth,
                };
                set(0xFFFFFF, 1.0);
                self.gfx.icon(t, icon, at(24.0), y(mid), y(14.0), brush);
                let busy = self.bt_state.busy == Some(device.address);
                let battery = device.battery.filter(|_| self.fancy());
                let full = battery.map_or("Connected".to_string(), |b| format!("Connected · {b}%"));
                let (status, colour) = if busy {
                    (if device.connected { "Disconnecting…" } else { "Connecting…" }, 0x98989F)
                } else if let Some(message) = self.bt_state.error(device) {
                    (message, DAY_RED)
                } else if device.connected {
                    (full.as_str(), if battery.is_some_and(|b| b <= 20) { DAY_RED } else { CAMERA_GREEN })
                } else if device.kind != bluetooth::Kind::Audio && hovered(&action) {
                    ("Connects on its own", 0x6E6E73) // mice, keyboards… reconnect by themselves
                } else {
                    ("", 0)
                };
                if side {
                    // Narrow side card: the name gets the row's width, the status a line under it.
                    let name_bottom = if status.is_empty() { row_y + 34.0 } else { row_y + 20.0 };
                    let end = at(w_box - if self.tall() { 20.0 } else { 12.0 });
                    set(0xFFFFFF, 1.0);
                    self.gfx.text(t, &device.name, &self.gfx.fonts.bubble_text, rect(at(42.0), y(row_y), end, y(name_bottom)), brush);
                    set(colour, 1.0);
                    self.gfx.text(t, status, &self.gfx.fonts.time, rect(at(42.0), y(row_y + 18.0), end, y(row_y + 33.0)), brush);
                } else {
                    let status_w = if self.bt_state.error(device).is_some() { 230.0 } else { 120.0 };
                    self.gfx.text(t, &device.name, &self.gfx.fonts.bubble_text, rect(at(42.0), y(row_y), at(w_box - status_w), y(row_y + 34.0)), brush);
                    set(colour, 1.0);
                    self.gfx.text(t, status, &self.gfx.fonts.time_right, rect(at(w_box - status_w - 10.0), y(row_y), at(w_box - 18.0), y(row_y + 34.0)), brush);
                }
                t.SetTransform(&was);
                hits.push((r, action));
            }
        } else {
            if !wifi_on || !self.wifi_state.available {
                empty("Wi-Fi is off");
            } else if self.wifi_state.networks.is_empty() {
                empty(if self.wifi_state.scanning { "Looking for networks…" } else { "No networks found" });
            }
            for (i, network) in self.wifi_state.networks.iter().filter(|_| wifi_on).take(MAX_DEVICES).enumerate() {
                let (row_y, r) = row_rect(i);
                let was = self.rise(t, i);
                let action = Action::Wifi(network.ssid.clone());
                if network.connected || hovered(&action) {
                    set(look::mix(0x1C1C1E, 0x2C2C2E, self.hot(&action)), 1.0);
                    t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: y(10.0), radiusY: y(10.0) }, brush);
                }
                let mid = row_y + 17.0;
                // Weaker signal: fewer arcs lit, or a dimmer icon in Classic.
                let strength = if network.signal >= 70 { 1.0 } else if network.signal >= 40 { 0.7 } else { 0.45 };
                if self.fancy() {
                    set(0xFFFFFF, 1.0);
                    self.gfx.wifi(t, wifi::arcs(network.signal), at(24.0), y(mid), y(16.0), brush);
                } else {
                    set(0xFFFFFF, strength);
                    self.gfx.icon(t, Icon::Wifi, at(24.0), y(mid), y(15.0), brush);
                }
                let joining = self.wifi_state.joining.as_deref() == Some(network.ssid.as_str());
                let failed = self.wifi_state.error.as_ref().filter(|(ssid, _)| ssid == &network.ssid && self.pw_ssid.as_ref() != Some(ssid));
                let sign_in = network.security == wifi::Security::Unsupported && hovered(&action) && !network.connected && network.profile.is_none();
                if side {
                    // Narrow side card: the name gets the row's width (up to the tick and lock),
                    // anything about joining goes on a line under it.
                    let (status, colour) = if joining {
                        ("Joining…".to_string(), 0x98989F)
                    } else if let Some((_, message)) = failed {
                        (message.clone(), DAY_RED)
                    } else if sign_in {
                        ("Needs a work/school sign-in".to_string(), 0x6E6E73)
                    } else {
                        (String::new(), 0)
                    };
                    let name_bottom = if status.is_empty() { row_y + 34.0 } else { row_y + 20.0 };
                    set(0xFFFFFF, 1.0);
                    self.gfx.text(t, &network.ssid, &self.gfx.fonts.bubble_text, rect(at(42.0), y(row_y), at(w_box - 58.0), y(name_bottom)), brush);
                    set(colour, 1.0);
                    self.gfx.text(t, &status, &self.gfx.fonts.time, rect(at(42.0), y(row_y + 18.0), at(w_box - 34.0), y(row_y + 33.0)), brush);
                    if network.connected && status.is_empty() {
                        set(CAMERA_GREEN, 1.0);
                        self.gfx.icon(t, Icon::Check, at(w_box - 46.0), y(mid), y(14.0), brush);
                    }
                } else {
                    set(0xFFFFFF, 1.0);
                    self.gfx.text(t, &network.ssid, &self.gfx.fonts.bubble_text, rect(at(42.0), y(row_y), at(w_box - 120.0), y(row_y + 34.0)), brush);
                    if joining {
                        set(0x98989F, 1.0);
                        self.gfx.text(t, "Joining…", &self.gfx.fonts.time_right, rect(at(w_box - 130.0), y(row_y), at(w_box - 40.0), y(row_y + 34.0)), brush);
                    } else if let Some((_, message)) = failed {
                        set(DAY_RED, 1.0);
                        self.gfx.text(t, message, &self.gfx.fonts.time_right, rect(at(w_box - 250.0), y(row_y), at(w_box - 40.0), y(row_y + 34.0)), brush);
                    } else if sign_in {
                        set(0x6E6E73, 1.0);
                        self.gfx.text(t, "Needs a work/school sign-in", &self.gfx.fonts.time_right, rect(at(w_box - 250.0), y(row_y), at(w_box - 40.0), y(row_y + 34.0)), brush);
                    } else if network.connected {
                        set(CAMERA_GREEN, 1.0);
                        self.gfx.icon(t, Icon::Check, at(w_box - 48.0), y(mid), y(14.0), brush);
                    }
                }
                if network.secured {
                    set(0x98989F, 1.0);
                    self.gfx.icon(t, Icon::Lock, at(w_box - 24.0), y(mid), y(12.0), brush);
                }
                t.SetTransform(&was);
                hits.push((r, action));

                // Password row for a new network: [ field  (Show) ] [Join]
                if self.pw_ssid.as_deref() == Some(network.ssid.as_str()) {
                    let top = row_y + 34.0 + 4.0;
                    let (fx0, fx1, fy0, fy1) = (42.0, w_box - 96.0, top, top + 34.0);
                    let field = rect(at(fx0), y(fy0), at(fx1), y(fy1));
                    set(0x1C1C1E, 1.0);
                    t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: field, radiusX: y(10.0), radiusY: y(10.0) }, brush);
                    set(if self.pw_focus { SHELF_BLUE } else { 0x3A3A3C }, 1.0);
                    t.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: field, radiusX: y(10.0), radiusY: y(10.0) }, brush, y(1.5), None);
                    let error = self.wifi_state.error.as_ref().filter(|(ssid, _)| ssid == &network.ssid).map(|(_, m)| m.clone());
                    let shown = if self.pw_show { self.pw_text.clone() } else { "•".repeat(self.pw_text.chars().count()) };
                    let text_r = rect(at(fx0 + 12.0), y(fy0), at(fx1 - 52.0), y(fy1));
                    if self.pw_text.is_empty() {
                        match &error {
                            Some(_) => set(DAY_RED, 1.0),
                            None => set(0x6E6E73, 1.0),
                        }
                        let placeholder = error.clone().unwrap_or_else(|| "Password".to_string());
                        self.gfx.text(t, &placeholder, &self.gfx.fonts.bubble_text, text_r, brush);
                    } else {
                        set(0xFFFFFF, 1.0);
                        self.gfx.text(t, &shown, &self.gfx.fonts.bubble_text, text_r, brush);
                    }
                    if self.pw_focus && self.caret_on {
                        let caret_x = (fx0 + 12.0 + self.gfx.measure(&shown, &self.gfx.fonts.bubble_text) / s + 1.0).min(fx1 - 54.0);
                        set(SHELF_BLUE, 1.0);
                        t.FillRectangle(&rect(at(caret_x), y(fy0 + 9.0), at(caret_x + 1.5), y(fy1 - 9.0)), brush);
                    }
                    hits.push((field, Action::PwField));
                    // Show / Hide
                    let show = Action::PwShow;
                    set(look::mix(0x98989F, 0xFFFFFF, self.hot(&show)), 1.0);
                    let show_r = rect(at(fx1 - 50.0), y(fy0), at(fx1 - 10.0), y(fy1));
                    self.gfx.text(t, if self.pw_show { "Hide" } else { "Show" }, &self.gfx.fonts.time_right, show_r, brush);
                    hits.insert(hits.len() - 1, (show_r, show));
                    // Join
                    let join = Action::PwJoin;
                    let joining_now = self.wifi_state.joining.as_deref() == Some(network.ssid.as_str());
                    let ready = self.pw_text.chars().count() >= 8 && !joining_now;
                    let jr = rect(at(w_box - 86.0), y(fy0), at(w_box - 6.0), y(fy1));
                    set(if ready { SHELF_BLUE } else { 0x2C2C2E }, if ready && hovered(&join) { 0.85 } else { 1.0 });
                    t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: jr, radiusX: y(17.0), radiusY: y(17.0) }, brush);
                    set(if ready { 0xFFFFFF } else { 0x6E6E73 }, 1.0);
                    self.gfx.text(t, if joining_now { "Joining…" } else { "Join" }, &self.gfx.fonts.ring_value, jr, brush);
                    hits.push((jr, join));
                }
            }
        }
        hits
    }
}
