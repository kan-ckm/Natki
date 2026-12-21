# AGENTS.md — Quy tắc Kiểm soát AI (Mochy Desktop Fork)

Repo này là bản fork cá nhân `kan-ckm/Mochy-Desktop` (Rust GPU-native music player: `core/` + `native/`). Luôn tuân thủ các quy tắc dưới đây để làm việc chính xác, an toàn và tiết kiệm token.

## 1. Graphify-First & Tiết kiệm token

- **Trước khi grep diện rộng hoặc đọc nhiều file `.rs`**, hãy kiểm tra `graphify-out/GRAPH_REPORT.md` hoặc chạy:
  - `graphify query "<câu hỏi>" --budget 1500`
  - `graphify explain "<Symbol>"`
  - `graphify path "<A>" "<B>"`
- Chỉ đọc đúng file và khoảng dòng cần thiết sau khi đã khoanh vùng mục tiêu.
- **Không đọc `docs/archive/`** trừ khi người dùng yêu cầu rõ việc tra cứu tài liệu cũ/lịch sử.
- Không đọc `native/assets/` hoặc các file `*.lock` nếu không liên quan trực tiếp đến tác vụ.

## 2. Quản lý Docs & Checklist

- Với thay đổi không tầm thường, đọc [docs/README.md](./docs/README.md) và [docs/CHECKLIST.md](./docs/CHECKLIST.md) trước khi sửa.
- Cập nhật [docs/CHECKLIST.md](./docs/CHECKLIST.md) ngay khi hoàn thành, bắt đầu, hoặc phát sinh đầu việc được theo dõi.
- Khi một tài liệu/kế hoạch trở nên lỗi thời, chuyển nó sang `docs/archive/YYYY-MM-DD-<ten-ngan>.md` (kèm dòng ghi chú lý do lưu trữ ở đầu file) thay vì để song song hai phiên bản mâu thuẫn trong `docs/`.

## 3. Ranh giới Fork & Tương thích

- Giữ nguyên trỏ fork (không revert về `ryukeicii/Mochy-Desktop`):
  - `core/src/updater.rs`: `pub const REPO: &str = "kan-ckm/Mochy-Desktop";`
  - `native/src/shell/integrations.rs`: `pub(crate) const GITHUB_URL: &str = "https://github.com/kan-ckm/Mochy-Desktop";`
- Giữ `LICENSE` (GPL-3.0) và credit cho dự án/tác giả gốc trong `README.md`.
- Không sửa định danh tương thích Mochy Link / cloud backup (`_mochylink._tcp.local.`, `_mochytv._tcp.local.`, `Mochy%20Backups/`, `mochy-seal-v1`) trừ khi người dùng yêu cầu rõ.
- **Không bao giờ commit secrets**: `LASTFM_API_KEY`, `LASTFM_SECRET`, `DISCORD_CLIENT_ID`, `.env`, keystore Android/chứng chỉ ký.

## 4. Kỷ luật kỹ thuật & Cổng kiểm chứng

- Ưu tiên thay đổi nhỏ nhất, bám sát quy ước code hiện có (comment giải thích *tại sao*, không lặp lại *cái gì*).
- Không tự ý thêm crate mới hoặc lớp trừu tượng nặng nếu không thật sự cần.
- Luôn nạp Rust env trong shell mới (`source "$HOME/.cargo/env"`) và kiểm chứng trước khi báo xong:
  - `source "$HOME/.cargo/env" && cargo check --manifest-path native/Cargo.toml`
  - `cargo test --manifest-path core/Cargo.toml` (và `cargo test --manifest-path native/Cargo.toml --lib` khi chạm vào `native/`)
- Sau thay đổi cấu trúc (thêm/xóa/đổi tên module, struct, hàm chính), chạy `graphify update .` để cập nhật đồ thị AST mà không tốn token LLM.

## 5. Quy chuẩn Hiệu ứng, Chuyển động & Shader (Motion & Visual Effects)

Bám sát ngôn ngữ chuyển động và kính mờ hiện có để hiệu ứng mới khớp với toàn app:

- **Dùng đúng primitive có sẵn, không tự chế tween/easing rời rạc**:
  - Mở/đóng panel, sheet, modal, toggle: `ui.flag(id, on, dur)` (`native/src/ui/mod.rs`, mặc định `Curve::Ios` = `cubic-bezier(0.32, 0.72, 0.0, 1.0)`).
  - Hover & fade màu ngắn: `widgets::hover(ui, id)` hoặc `ui.anim(id, target, theme::HOVER, Curve::Ease)` (`HOVER = 0.16s`).
  - Phản hồi nhấn nút: `widgets::bounce(ui, id, hover, press)` (`0.3s`, `Curve::Ios`; `icon_button` dùng `press = 0.88`). Nút phát/chuyển bài dùng `transport::play_glyph` / `skip_glyph`.
  - Vật lý lò xo / theo đuôi mượt: dùng `Spring::step` (bước tích phân `<= 1/240s`, dừng khi `settled`) hoặc `damped_step` (`native/src/ui/anim.rs`) — không tự nhân `dt` thô.
  - Đổi ảnh bìa: dùng `shell/cover_fade.rs` (`FADE_SECS = 0.5s`, `HOLD_SECS = 1.2s`, `Curve::FastOutSlowIn`) để không nháy ô trống.
  - Vẽ chuyển động thủ công phải gọi `ui.keep_moving()` khi đang chạy và **ngừng gọi khi đã `settled`** để tránh tiêu tốn GPU ở trạng thái nghỉ.
- **Giữ đồng bộ nhịp thời gian (Timing Scale) — đóng luôn nhanh hơn mở**:
  - Hover/fade nhẹ: `0.16s` (`Curve::Ease`)
  - Switch / rail / nút: `0.24s–0.30s` (`Curve::Ios`)
  - Sheet / pane / modal: mở `0.32s–0.36s`, đóng `0.22s–0.28s` (`Curve::Ios`)
  - Toast / cover fade / backdrop theme fade: `0.40s–0.60s` (`Curve::Ios` / `Curve::FastOutSlowIn` / `Curve::Ease`)
  - Full player: `OPEN_SECS = 0.62s`, `CLOSE_SECS = 0.48s` (`native/src/shell/player.rs`); lyrics (`native/src/shell/lyrics_anim.rs`): `LOOK_SECS = 0.60s`, `BLUR_SECS = 0.35s`, `RECENTER_SECS = 0.95s` (`Curve::FastOutSlowIn` / `Curve::Recenter`).
- **Tôn trọng cài đặt hiệu năng & token kính mờ (restrained dark glassmorphism)**:
  - Mọi chuyển động mới phải kiểm tra `animations_enabled(&shell.settings)` (`native/src/shell/settings_prefs.rs`) — khi `false` đặt `duration = 0.0` hoặc bỏ hoạt ảnh trang trí.
  - Mọi glass/blur phải kiểm tra `blur_enabled(&shell.settings)` (và `element_blur_enabled` cho blur phần tử như lyrics), dùng đúng hằng số trong `native/src/theme.rs`: `GLASS_BLUR` (`18.0`), `GLASS_SATURATION` (`1.2`), `GLASS_TINT`, `BORDER_GLASS`, `PANEL_RADIUS` (`12.0`). Không hardcode blur/neon gắt lệch tông tối giản.
  - Tôn trọng `high_bloom_enabled` cho bloom lời bài hát và `background_restriction()` / `UNFOCUSED_RESTRICT_AFTER` khi cửa sổ mất focus.
- **Shader (`native/src/shaders/*.agsl`, `native/src/gfx/shaders/*.wgsl`)**:
  - Chỉ mở rộng hoặc tái sử dụng pipeline sẵn có (`ambient.agsl`, `lyrics_bloom.agsl`, `ripple.agsl`, `warp.agsl`) qua `gfx/agsl.rs` & `gfx/runtime.rs`.
  - Sau mọi thay đổi shader, bắt buộc chạy test xác thực downlevel:
    `source "$HOME/.cargo/env" && cargo test --manifest-path native/Cargo.toml --lib all_builtin_wgsl_and_agsl_shaders_validate_with_downlevel_capabilities`

## 6. Ranh giới an toàn

- **Không** xóa hoặc sửa dữ liệu runtime người dùng (`~/.local/share/Mochy`), **không** `git push --force` lên `main`, và **không** cài/ghi file hệ thống ngoài repo (`sudo`, `/usr`, `~/.local/bin`, `.desktop`) nếu người dùng chưa xác nhận rõ.
- Không tự ý báo "đã build/test pass" khi chưa chạy thật; nếu bị chặn hoặc có lỗi, báo nguyên trạng.
