// the mini player's own window

use super::*;

impl Running {
    pub(super) fn open_mini_window(&mut self, event_loop: &ActiveEventLoop, req: PendingMiniOpen) {
        if self.mini.is_some() {
            return;
        }
        let attrs = mini_window_attributes(req.width, req.height, req.pinned);
        let window = match event_loop.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                diag::log(&format!("Couldn't open the miniplayer window ({e})."));
                return;
            }
        };
        let surface = match self.gpu.instance.create_surface(window.clone()) {
            Ok(s) => s,
            Err(e) => {
                diag::log(&format!("Couldn't create miniplayer surface ({e})."));
                return;
            }
        };
        let caps = surface.get_capabilities(&self.gpu.adapter);
        let Some(format) = pick_surface_format(&caps) else {
            diag::log("Miniplayer window can't be drawn into.");
            return;
        };
        let color_space = pick_color_space(&caps, format);
        let alpha_mode = pick_mini_alpha_mode(&caps);
        let transparent = alpha_mode == wgpu::CompositeAlphaMode::PreMultiplied;
        let size = surface_size(&window);
        // anchor near the bottom-right corner above the toggle button (ignored harmlessly on wayland)
        if let Some(main_win) = &self.window {
            if let (Ok(main_pos), main_outer) = (main_win.outer_position(), main_win.outer_size()) {
                let s = main_win.scale_factor();
                let mw = (req.width as f64 * s).round() as i32;
                let mh = (req.height as f64 * s).round() as i32;
                let pad_x = (18.0 * s).round() as i32;
                let pad_y = (88.0 * s).round() as i32;
                let x = main_pos.x + main_outer.width as i32 - mw - pad_x;
                let y = main_pos.y + main_outer.height as i32 - mh - pad_y;
                window.set_outer_position(PhysicalPosition::new(x, y));
            }
        }
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            color_space,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: pick_present_mode(&caps),
            desired_maximum_frame_latency: if cfg!(target_os = "macos") { 1 } else { 2 },
            alpha_mode,
            view_formats: vec![],
        };
        configure_surface(&surface, &self.gpu.device, &config);
        let anim = if self.shell.animations_enabled() {
            MiniAnim::Opening { started: Instant::now() }
        } else {
            MiniAnim::None
        };
        let mut mini = MiniWindow {
            window,
            surface,
            config,
            transparent,
            scene: gfx::Scene::new(),
            ui: ui::Ui::new(),
            last_frame: Instant::now(),
            os_occluded: false,
            surface_occluded: false,
            minimized: false,
            focused: true,
            dirty: true,
            next_wake: None,
            redraw_pending_since: None,
            frame_stalled: false,
            edge: None,
            chrome_pressed: None,
            pinned: req.pinned,
            anim,
        };
        mini.queue_redraw();
        self.mini = Some(mini);
        self.shell.mini_open = true;
        self.shell.mini_pinned = req.pinned;
        self.sync_background_state();
        if !self.is_main_hidden() {
            self.dirty = true;
        }
    }

    // drops the miniplayer surface before its window (required on wayland) and frees the spare gpu root target
    pub(super) fn drop_mini_window(&mut self) {
        if let Some(mini) = self.mini.take() {
            drop(mini.surface);
            drop(mini.window);
            self.renderer.drop_spare_root();
        }
    }

    pub(super) fn close_mini_window(&mut self, event_loop: &ActiveEventLoop, focus_main: bool) {
        self.drop_mini_window();
        self.shell.on_mini_closed();
        if focus_main {
            let needs_rebuild = self.window.is_none();
            #[cfg(any(target_os = "linux", windows))]
            let needs_rebuild = needs_rebuild || self.tray.hidden;
            if needs_rebuild {
                #[cfg(any(target_os = "linux", windows))]
                self.show_window(event_loop, None);
            } else if let Some(window) = self.window.clone() {
                if self.minimized || window.is_minimized() == Some(true) {
                    window.set_visible(true);
                    window.set_minimized(false);
                }
                window.focus_window();
                self.minimized = false;
                self.os_occluded = false;
                self.surface_occluded = false;
                self.frame_stalled = false;
                self.redraw_pending_since = None;
            }
            self.dirty = true;
            self.queue_redraw();
        } else if !self.is_main_hidden() {
            self.dirty = true;
        }
        self.sync_background_state();
    }

    pub(super) fn mini_window_event(&mut self, _event_loop: &ActiveEventLoop, event: WindowEvent) {
        let Some(mut mini) = self.mini.take() else { return };
        let scale = mini.window.scale_factor();
        let mut mark_main_dirty = false;
        match event {
            WindowEvent::CloseRequested => {
                if !mini.is_hidden() && self.shell.animations_enabled() {
                    mini.anim = MiniAnim::Closing { started: Instant::now(), focus_main: false };
                    mini.dirty = true;
                } else {
                    self.pending_mini_close = Some(false);
                }
            }
            WindowEvent::Moved(_) => mini.chrome_pressed = None,
            WindowEvent::Resized(size) => {
                if size.width == 0 || size.height == 0 {
                    mini.minimized = true;
                } else {
                    mini.minimized = mini.window.is_minimized().unwrap_or(false);
                    mini.surface_occluded = false;
                    self.shell.remember_mini_size(size.width as f32 / scale as f32, size.height as f32 / scale as f32);
                    mini.config.width = size.width.max(1);
                    mini.config.height = size.height.max(1);
                    configure_surface(&mini.surface, &self.gpu.device, &mini.config);
                    mini.dirty = true;
                    mini.queue_redraw();
                }
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                let size = surface_size(&mini.window);
                if size.width > 0 && size.height > 0 {
                    mini.minimized = mini.window.is_minimized().unwrap_or(false);
                    mini.surface_occluded = false;
                    mini.config.width = size.width.max(1);
                    mini.config.height = size.height.max(1);
                    configure_surface(&mini.surface, &self.gpu.device, &mini.config);
                    mini.dirty = true;
                    mini.queue_redraw();
                }
            }
            WindowEvent::Occluded(hidden) => {
                mini.os_occluded = hidden;
                if !hidden {
                    mini.surface_occluded = false;
                    mini.dirty = true;
                }
            }
            WindowEvent::Focused(focused) => {
                mini.focused = focused;
                if focused {
                    self.unfocused_since = None;
                    mini.surface_occluded = false;
                    mini.os_occluded = false;
                    let size = mini.window.inner_size();
                    if size.width > 0 && size.height > 0 && mini.window.is_minimized() != Some(true) {
                        mini.minimized = false;
                    }
                    mini.dirty = true;
                } else if !self.focused {
                    self.unfocused_since = Some(Instant::now());
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let (x, y) = ((position.x / scale) as f32, (position.y / scale) as f32);
                mini.surface_occluded = false;
                mini.ui.input.moved(x, y);
                mini.update_edge(x, y);
                mini.dirty = true;
            }
            WindowEvent::CursorLeft { .. } => {
                mini.ui.input.left();
                mini.dirty = true;
            }
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => {
                let down = state == ElementState::Pressed;
                let pointer = mini.ui.input.pointer;
                let on_drag = pointer.is_some_and(|(x, y)| !mini.ui.over_interactive_at(x, y));
                let edge = mini.edge.filter(|_| down);
                if let Some(edge) = edge {
                    let _ = mini.window.drag_resize_window(edge);
                } else if down && on_drag {
                    let pos = pointer.unwrap_or((0.0, 0.0));
                    let double = mini.chrome_pressed.is_some_and(|(at, prev)| {
                        at.elapsed() < DOUBLE_CLICK && (pos.0 - prev.0).hypot(pos.1 - prev.1) < 6.0
                    });
                    if double {
                        mini.chrome_pressed = None;
                        self.shell.close_mini_player(true);
                    } else {
                        mini.chrome_pressed = Some((Instant::now(), pos));
                        let _ = mini.window.drag_window();
                    }
                } else {
                    mini.ui.input.button(down);
                }
                mini.dirty = true;
                mark_main_dirty = true;
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let (dx, dy, direct, _) = map_scroll_delta(delta, scale, cfg!(target_os = "linux"));
                mini.ui.input.scrolled(dx, dy, direct);
                mini.dirty = true;
                mark_main_dirty = true;
            }
            WindowEvent::ModifiersChanged(m) => self.modifiers = m.state(),
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                if let Some(media) = media_shortcut(&event.logical_key) {
                    if !event.repeat && self.shell.mini_shortcut(media, false, false) {
                        mini.dirty = true;
                        mark_main_dirty = true;
                    }
                } else if !event.repeat {
                    let (ctrl, alt, super_key) = (self.modifiers.control_key(), self.modifiers.alt_key(), self.modifiers.super_key());
                    let cmd = if cfg!(target_os = "macos") { super_key } else { ctrl };
                    let key = match &event.logical_key {
                        Key::Character(_) => logical_or_physical_shortcut(&event.logical_key, &event.physical_key),
                        Key::Named(NamedKey::Space) => Some(" ".to_string()),
                        Key::Named(NamedKey::ArrowRight) => Some("right".to_string()),
                        Key::Named(NamedKey::ArrowLeft) => Some("left".to_string()),
                        Key::Named(NamedKey::Escape) => Some("escape".to_string()),
                        _ => None,
                    };
                    if let Some(key) = key {
                        if self.shell.mini_shortcut(&key, cmd, alt) {
                            mini.dirty = true;
                            mark_main_dirty = true;
                        }
                    }
                }
            }
            WindowEvent::RedrawRequested => {
                mini.redraw_pending_since = None;
                mini.frame_stalled = false;
                let size = mini.window.inner_size();
                if size.width > 0 && size.height > 0 && mini.window.is_minimized() != Some(true) {
                    mini.minimized = false;
                    if !mini.os_occluded {
                        mini.surface_occluded = false;
                    }
                }
                self.mini = Some(mini);
                self.sync_background_state();
                if self.mini.as_ref().is_some_and(|m| !m.is_hidden()) {
                    self.frame_mini();
                }
                if mark_main_dirty && !self.is_main_hidden() {
                    self.dirty = true;
                }
                return;
            }
            _ => {}
        }
        self.mini = Some(mini);
        self.apply_window_request();
        self.sync_background_state();
        if mark_main_dirty && !self.is_main_hidden() {
            self.dirty = true;
        }
    }

    pub(super) fn frame_mini(&mut self) {
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        objc2::rc::autoreleasepool(|_| self.frame_mini_inner());
        #[cfg(not(any(target_os = "macos", target_os = "ios")))]
        self.frame_mini_inner();
    }

    pub(super) fn frame_mini_inner(&mut self) {
        let Some(mut mini) = self.mini.take() else { return };
        if mini.is_hidden() {
            self.mini = Some(mini);
            return;
        }
        let size = surface_size(&mini.window);
        if size.width == 0 || size.height == 0 || mini.window.is_minimized() == Some(true) {
            mini.minimized = true;
            self.mini = Some(mini);
            self.sync_background_state();
            return;
        }
        if size.width != mini.config.width || size.height != mini.config.height {
            mini.config.width = size.width.max(1);
            mini.config.height = size.height.max(1);
            configure_surface(&mini.surface, &self.gpu.device, &mini.config);
        }
        let (frame, suboptimal) = match mini.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t) => (t, false),
            wgpu::CurrentSurfaceTexture::Suboptimal(t) => (t, true),
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                configure_surface(&mini.surface, &self.gpu.device, &mini.config);
                mini.dirty = true;
                self.mini = Some(mini);
                return;
            }
            wgpu::CurrentSurfaceTexture::Occluded => {
                mini.surface_occluded = true;
                self.mini = Some(mini);
                self.sync_background_state();
                return;
            }
            wgpu::CurrentSurfaceTexture::Timeout => {
                if !mini.focused {
                    mini.surface_occluded = true;
                }
                self.mini = Some(mini);
                self.sync_background_state();
                return;
            }
            wgpu::CurrentSurfaceTexture::Validation => {
                self.mini = Some(mini);
                return;
            }
        };

        let now = Instant::now();
        let dt = (now - mini.last_frame).as_secs_f32().min(0.1);
        mini.last_frame = now;
        let time = self.started.elapsed().as_secs_f32();
        if self.text.poll_fonts() {
            mini.dirty = true;
        }
        self.shell.pump(&self.gpu, &mut self.renderer);
        let scale = mini.window.scale_factor() as f32;
        let (lw, lh) = (size.width as f32 / scale, size.height as f32 / scale);
        mini.scene.begin(lw, lh, scale);
        mini.ui.begin(time, dt);
        let mut anim_moving = false;
        let mut close_after: Option<bool> = None;
        let mut clear_anim = false;
        let anim_pop = match mini.anim {
            MiniAnim::None => false,
            MiniAnim::Opening { started } => {
                let raw = (started.elapsed().as_secs_f32() / MINI_OPEN_SECS).clamp(0.0, 1.0);
                let t = ui::Curve::Ios.at(raw);
                let dx = (lw * 0.05).clamp(6.0, 18.0) * (1.0 - t);
                let dy = (lh * 0.42).clamp(28.0, 84.0) * (1.0 - t);
                let s = 0.86 + 0.14 * t;
                mini.scene.push_transform(s, (lw * 0.85, lh), (dx, dy));
                mini.scene.push_opacity((t * 1.45).min(1.0));
                if raw >= 1.0 {
                    clear_anim = true;
                } else {
                    anim_moving = true;
                }
                true
            }
            MiniAnim::Closing { started, focus_main } => {
                let raw = (started.elapsed().as_secs_f32() / MINI_CLOSE_SECS).clamp(0.0, 1.0);
                let t = ui::Curve::Ios.at(raw);
                let dx = (lw * 0.14).clamp(16.0, 48.0) * t;
                let dy = (lh * 0.42).clamp(28.0, 84.0) * t;
                let s = 1.0 - 0.36 * t;
                mini.scene.push_transform(s, (lw, lh), (dx, dy));
                mini.scene.push_opacity((1.0 - t).max(0.0));
                if raw >= 1.0 {
                    clear_anim = true;
                    close_after = Some(focus_main);
                } else {
                    anim_moving = true;
                }
                true
            }
        };
        self.shell.frame_mini(&mut mini.ui, &mut mini.scene, &mut self.text, time, mini.transparent);
        if anim_pop {
            mini.scene.pop_opacity();
            mini.scene.pop_transform();
        }
        if clear_anim {
            mini.anim = MiniAnim::None;
        }
        let ui_moving = mini.ui.end() || anim_moving;

        let view = frame.texture.create_view(&wgpu::TextureViewDescriptor::default());
        let target = Some((&view, mini.config.format, mini.config.color_space));
        self.renderer.render(&self.gpu, &mut mini.scene, &mut self.text, size.width, size.height, target);
        drop(view);
        mini.window.pre_present_notify();
        self.gpu.queue.present(frame);
        if suboptimal {
            mini.config.width = size.width.max(1);
            mini.config.height = size.height.max(1);
            configure_surface(&mini.surface, &self.gpu.device, &mini.config);
        }
        self.shell.end_frame(&mut self.renderer);
        if let Some(payload) = self.shell.take_pending_external_drag() {
            let wake = self.shell.wake.clone();
            external_drag::schedule_text_drag(payload, self.external_drag_tx.clone(), wake);
        }
        let _ = self.gpu.device.poll(wgpu::PollType::Poll);
        self.post_frame_poll = Some(Instant::now() + POST_FRAME_POLL_DELAY);

        let delay = if ui_moving { Some(Duration::ZERO) } else { self.shell.next_wakeup_mini(time) };
        match delay {
            Some(delay) if delay.is_zero() => match self.frame_cap() {
                Some(cap) => mini.next_wake = Some(now + cap),
                None => {
                    mini.dirty = true;
                    mini.next_wake = None;
                }
            },
            Some(delay) => mini.next_wake = Some(Instant::now() + delay),
            None => mini.next_wake = None,
        }
        self.mini = Some(mini);
        if let Some(restore_main) = close_after {
            self.pending_mini_close = Some(restore_main);
            return;
        }
        self.apply_window_request();
    }
}
