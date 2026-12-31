// draws frames without a window, to look at or to time

use super::*;

// --snapshot out.png saves a frame, --bench n times n, and both take --scale --time --size --scroll --filter (library tab) --open-playlist id --scroll-collection --sidebar --pane --tab --pick --open --full --full-at --queue --pointer x,y, and --fps holds --bench to that rate so its power draw matches real use
pub(super) fn headless(args: &[String], gpu_prefs: &gfx::GpuPrefs) -> Result<(), String> {
    let value = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1));
    let number = |name: &str, default: f32| value(name).and_then(|v| v.parse().ok()).unwrap_or(default);
    let pair = |name: &str| value(name).and_then(|s| s.split_once(['x', ','])).and_then(|(a, b)| Some((a.parse::<f32>().ok()?, b.parse::<f32>().ok()?)));
    let scale = number("--scale", 2.0);
    let time = number("--time", 8.0);
    let (w, h) = pair("--size").unwrap_or((WINDOW_WIDTH, WINDOW_HEIGHT));
    let (pw, ph) = ((w * scale) as u32, (h * scale) as u32);

    let profile = args.iter().any(|a| a == "--profile");
    let t0 = Instant::now();
    let gpu = gfx::Gpu::open_headless(gpu_prefs)?;
    let t_gpu = t0.elapsed();
    let mut text = gfx::TextSystem::new();
    let t_text = t0.elapsed() - t_gpu;
    let mut renderer = gfx::Renderer::new(&gpu, &text);
    let t_ren = t0.elapsed() - t_gpu - t_text;
    let mut shell = shell::Shell::new(&gpu, &mut renderer, Arc::new(|| {}))?;
    let t_shell = t0.elapsed() - t_gpu - t_text - t_ren;
    if profile {
        let info = gpu.adapter.get_info();
        println!("adapter: {} ({:?}, {:?})", info.name, info.device_type, info.backend);
        println!(
            "startup: total={:.1}ms gpu={:.1}ms text={:.1}ms renderer={:.1}ms shell={:.1}ms",
            t0.elapsed().as_secs_f64() * 1000.0,
            t_gpu.as_secs_f64() * 1000.0,
            t_text.as_secs_f64() * 1000.0,
            t_ren.as_secs_f64() * 1000.0,
            t_shell.as_secs_f64() * 1000.0,
        );
    }
    text.poll_fonts();
    shell.launch_splash.skip();
    shell.sidebar_open = args.iter().any(|a| a == "--sidebar");
    shell.pane = match value("--pane").map(String::as_str) {
        Some("queue") => Some(shell::PaneTab::Queue),
        Some("lyrics") => Some(shell::PaneTab::Lyrics),
        _ => None,
    };
    shell.tab = match value("--tab").map(String::as_str) {
        Some("library") => shell::Tab::Library,
        Some("local") => shell::Tab::Local,
        Some("search") => shell::Tab::Search,
        _ => shell::Tab::Home,
    };
    let t_ui0 = Instant::now();
    let mut ui = ui::Ui::new();
    if profile {
        println!("ui/icons startup: {:.1}ms", t_ui0.elapsed().as_secs_f64() * 1000.0);
    }
    ui.input.pointer = pair("--pointer");
    let mut scene = gfx::Scene::new();
    // a stand-in for the window's surface, so headless runs go through the same last copy a real window does
    let surface_format = wgpu::TextureFormat::Bgra8Unorm;
    let stand_in = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("stand-in surface"),
        size: wgpu::Extent3d { width: pw, height: ph, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: surface_format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let stand_in = stand_in.create_view(&wgpu::TextureViewDescriptor::default());

    let pick = args.iter().any(|a| a == "--pick");
    let mut draw = |ui: &mut ui::Ui, shell: &mut shell::Shell, t: f32| {
        shell.pump_all(&gpu, &mut renderer);
        scene.begin(w, h, scale);
        ui.begin(t, 1.0 / 60.0);
        shell.frame(ui, &mut scene, &mut text, t);
        ui.end();
        renderer.render(&gpu, &mut scene, &mut text, pw, ph, Some((&stand_in, surface_format, wgpu::SurfaceColorSpace::Srgb)));
        shell.end_frame(&mut renderer);
    };

    // frames keep coming until the feed, the covers it asked for and any lyrics have landed, or twenty seconds pass
    let deadline = Instant::now() + Duration::from_secs(45);
    draw(&mut ui, &mut shell, time - 2.0);
    let mut picked = false;
    // a home with no songs on it plays the first playlist instead, so a picked song is always there to look at
    let mut borrowed = false;
    while shell.waiting() || shell.route_waiting() || (pick && !picked) {
        if pick && !picked && !shell.waiting() && !shell.route_waiting() {
            if borrowed {
                picked = shell.play_route();
                shell.route = None;
                if !picked {
                    eprintln!("nothing on the home page could be played");
                    break;
                }
            } else if shell.pick_first() {
                picked = true;
            } else {
                borrowed = shell.open_first();
                if !borrowed {
                    break;
                }
            }
        }
        if Instant::now() > deadline {
            eprintln!("still waiting on the network after 45 seconds, saving what's there");
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
        draw(&mut ui, &mut shell, time - 2.0);
    }
    // an album or playlist page, the full player (pinned partway open with --full-at) and its queue, each waiting for what it asks for
    let flag = |name: &str| args.iter().any(|a| a == name);
    if flag("--open") {
        if shell.open_first() {
            shell.route_progress = Some(1.0);
        } else {
            eprintln!("this time youtube's home has no albums or playlists on it to open");
        }
    }
    if let Some(q) = value("--search") {
        shell.snapshot_search(q);
        let deadline = Instant::now() + Duration::from_secs(20);
        while shell.route_waiting() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
            draw(&mut ui, &mut shell, time - 2.0);
        }
        if flag("--open-artist") && !shell.snapshot_open_artist() {
            eprintln!("that search found no artist to open");
        }
        if flag("--play-result") {
            if shell.snapshot_play_result() {
                // the song's stream and lyrics come next, so they're waited for too
                let deadline = Instant::now() + Duration::from_secs(25);
                while (shell.waiting() || !shell.player.has_song()) && Instant::now() < deadline {
                    std::thread::sleep(Duration::from_millis(50));
                    draw(&mut ui, &mut shell, time - 2.0);
                }
            } else {
                eprintln!("that search found no song to play");
            }
        }
    }
    if flag("--fake-words") {
        shell.fake_word_timing();
    }
    // a moment into the song, so the lyrics have a line being sung
    if let Some(at) = value("--seek").and_then(|v| v.parse::<f64>().ok()) {
        shell.player.seek(at);
        std::thread::sleep(Duration::from_millis(400));
    }
    if flag("--full") {
        shell.full_open = true;
        shell.queue_open = flag("--queue");
        shell.lyrics_open = flag("--lyrics");
        if flag("--menu") {
            shell.open_menu_for_current();
        }
        // pinned fully open unless asked otherwise, since the frames here never move the clock and the slide would never finish
        shell.full_progress = Some(value("--full-at").and_then(|v| v.parse().ok()).unwrap_or(1.0));
    }
    if flag("--island") {
        shell.island.expanded = true;
    }
    if flag("--settings") {
        shell.open_settings(value("--settings-cat").map(String::as_str), value("--settings-sub").map(String::as_str));
    }
    if flag("--onboarding") {
        shell.open_onboarding(value("--onboarding-step").map(String::as_str), value("--onboarding-modal").map(String::as_str));
    }
    if flag("--tour") {
        shell.open_tour();
        // --tour-slide opens a later page, counted from 0
        shell.tour.slide = value("--tour-slide").and_then(|v| v.parse().ok()).unwrap_or(0);
    }
    draw(&mut ui, &mut shell, time - 2.0);
    let deadline = Instant::now() + Duration::from_secs(20);
    while (shell.waiting() || shell.route_waiting()) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
        draw(&mut ui, &mut shell, time - 2.0);
    }
    // the next frames see hovers and scrolls and let their animations finish, a second apart
    if let Some(hero_idx) = value("--hero").and_then(|v| v.parse::<usize>().ok()) {
        // --hero-age leaves the slide that many seconds old, so a bench can run through the middle of it
        shell.set_hero(hero_idx, time - number("--hero-age", 3.0));
        draw(&mut ui, &mut shell, time - 1.5);
    }
    if let Some(playlist) = value("--open-playlist") {
        shell.snapshot_open_playlist(playlist);
        let deadline = Instant::now() + Duration::from_secs(10);
        while shell.route_waiting() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
            draw(&mut ui, &mut shell, time - 1.9);
        }
        draw(&mut ui, &mut shell, time - 1.8);
    }
    if let Some(filter) = value("--filter").and_then(|v| v.parse::<usize>().ok()) {
        shell.snapshot_library_filter(filter);
        draw(&mut ui, &mut shell, time - 1.8);
    }
    // --scroll moves the page on the open tab, home or library
    let page = if value("--tab").map(String::as_str) == Some("library") { "library" } else { "home" };
    ui.scroll_to(ui::id(page), number("--scroll", 0.0));
    // --scroll-collection moves the song list of an album or playlist page opened with --open-playlist
    ui.scroll_to(ui::id("island-upnext-scroll"), number("--scroll-island", 0.0));
    ui.scroll_to(ui::id("collection-rows"), number("--scroll-collection", 0.0));
    ui.scroll_to(ui::id_at("sp-pane", shell.settings_ui.category as usize), number("--scroll-settings", 0.0));
    draw(&mut ui, &mut shell, time - 1.0);
    draw(&mut ui, &mut shell, time);

    if let Some(n) = value("--bench").and_then(|v| v.parse::<u32>().ok()) {
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        text.shape_misses = 0;
        text.layout_hits = 0;
        let (start, mut cpu, mut ui_s, mut ren_s) = (Instant::now(), 0.0, 0.0, 0.0);
        let beat = value("--fps").and_then(|v| v.parse::<f64>().ok()).filter(|f| *f > 0.0).map(|f| Duration::from_secs_f64(1.0 / f));
        let mut rested = Duration::ZERO;
        let (mut plan_us, mut encode_us, mut submit_us) = (0u64, 0u64, 0u64);
        for i in 0..n {
            let mut step = || {
                let frame = Instant::now();
                let t = time + i as f32 / 60.0;
                shell.pump(&gpu, &mut renderer);
                scene.begin(w, h, scale);
                ui.begin(t, 1.0 / 60.0);
                shell.frame(&mut ui, &mut scene, &mut text, t);
                ui.end();
                let mid = Instant::now();
                renderer.render(&gpu, &mut scene, &mut text, pw, ph, Some((&stand_in, surface_format, wgpu::SurfaceColorSpace::Srgb)));
                shell.end_frame(&mut renderer);
                let done = Instant::now();
                ui_s += (mid - frame).as_secs_f64();
                ren_s += (done - mid).as_secs_f64();
                cpu += (done - frame).as_secs_f64();
                plan_us += renderer.last_stats.plan_us;
                encode_us += renderer.last_stats.encode_us;
                submit_us += renderer.last_stats.submit_us;
                let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
            };
            #[cfg(target_os = "macos")]
            objc2::rc::autoreleasepool(|_| step());
            #[cfg(not(target_os = "macos"))]
            step();
            // beats are counted from the start, so one late frame doesn't slow the whole run down
            if let Some(left) = beat.and_then(|b| (b * (i + 1)).checked_sub(start.elapsed())) {
                let slept = Instant::now();
                std::thread::sleep(left);
                rested += slept.elapsed();
            }
        }
        let wall = start.elapsed();
        let per = |secs: f64| secs * 1000.0 / n.max(1) as f64;
        let (total, cpu) = (per((wall - rested).as_secs_f64()), per(cpu));
        println!("{n} frames at {pw}x{ph}: {total:.2} ms each, {cpu:.2} ms of it building and submitting, the rest waiting on the gpu");
        if beat.is_some() {
            println!("held to {:.1} frames a second", n as f64 / wall.as_secs_f64());
        }
        if profile {
            let s = renderer.last_stats;
            let nf = n.max(1) as f64;
            println!(
                "profile: ui={:.2}ms ren={:.2}ms (plan={:.2}ms enc={:.2}ms sub={:.2}ms) gpu_wait={:.2}ms | passes={} rpasses={} draws={} quads={} layers={} backdrops={} fills={} pool={} kept={} | text: cached={} misses={:.1}/f hits={:.1}/f",
                per(ui_s),
                per(ren_s),
                plan_us as f64 / 1000.0 / nf,
                encode_us as f64 / 1000.0 / nf,
                submit_us as f64 / 1000.0 / nf,
                total - cpu,
                s.passes,
                s.render_passes,
                s.draws,
                s.quads,
                s.layers,
                s.backdrops,
                s.fills,
                s.pool_items,
                s.kept,
                text.cached_layouts(),
                text.shape_misses as f64 / nf,
                text.layout_hits as f64 / nf,
            );
        }
    }

    if let Some(path) = value("--snapshot") {
        let (width, height, pixels) = renderer.read_pixels(&gpu).ok_or("The frame couldn't be read back.")?;
        image::save_buffer(path, &pixels, width, height, image::ColorType::Rgba8).map_err(|e| format!("Couldn't save {path} ({e})."))?;
        println!("saved {path} ({width}x{height})");
    }
    Ok(())
}
