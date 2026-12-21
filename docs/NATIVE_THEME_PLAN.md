# Kế hoạch: Chế độ Native Theme (Tomato Dotfiles / Material You)

> **Trạng thái:** Bản thiết kế (chưa sửa code Rust).

## 1. Mục tiêu

Thêm chế độ bật/tắt **Native Theme** trong `Settings → Appearance` (`["appearance", "nativeTheme"]`, mặc định `false`) để Mochy Desktop tự động lấy bảng màu từ **Tomato dotfiles** đang dùng trên máy. Khi tắt (hoặc khi không đọc được file màu), app giữ nguyên theme tối mặc định của Mochy làm fallback an toàn.

## 2. Nguồn màu thực tế của Tomato Dotfiles

Hệ thống dotfile hiện tại (`illogical-impulse` / `quickshell` + `matugen`, cấu hình tại `~/.config/matugen/config.toml`) sinh bảng màu Material You 3 động mỗi khi đổi hình nền:

- **Nguồn chính:** `~/.local/state/quickshell/user/generated/colors.json` (định dạng JSON phẳng với các khóa hex `#rrggbb` như `background`, `surface_container_*`, `primary`, `on_primary`, `on_surface`, `on_surface_variant`, `outline`, `outline_variant`, `secondary_container`, ...).
- **Nguồn dự phòng / mở rộng sau:** `~/.config/gtk-4.0/gtk.css`, `~/.config/kdeglobals`, hoặc đường dẫn tùy chỉnh (`["appearance", "nativeThemePath"]` / biến môi trường `MOCHY_THEME_JSON`).

## 3. Bảng ánh xạ màu đề xuất (`colors.json` M3 → `native/src/theme.rs`)

| Token Mochy (`theme.rs`) | Khóa M3 (`colors.json`) | Ghi chú / Fallback |
|---|---|---|
| `BG` | `surface_container_lowest` | Fallback `background` |
| `PANEL` | `surface_container_low` | Fallback `surface` |
| `SURFACE` | `surface_container` | Nền thẻ / khu vực phụ |
| `SURFACE_HOVER` | `surface_container_high` | Trạng thái hover |
| `PILL_ACTIVE` / `SWITCH_ON` | `secondary_container` | Hoặc `surface_container_highest` nếu muốn dịu hơn |
| `ACCENT` | `primary` | Màu nhấn chính |
| `ACCENT_INK` | `on_primary` | Chữ/icon trên nền nhấn |
| `TEXT` | `on_surface` | Văn bản chính |
| `TEXT_SECONDARY` | `on_surface_variant` | Hoặc `on_surface` với alpha `~0.72` |
| `TEXT_TERTIARY` | `outline` | Hoặc `on_surface_variant` với alpha `~0.55` |
| `BORDER_SUBTLE` | `outline_variant` | Alpha `0.35` (hoặc `on_surface` alpha `0.08`) |
| `BORDER_GLASS` | `outline_variant` | Alpha `0.45` |
| `GLASS_TINT` | `surface_container_low` | Giữ nguyên alpha `0.80` |

Các hằng số kính mờ & hình khối giữ nguyên theo [AGENTS.md](../AGENTS.md) mục 5 (`GLASS_BLUR = 18.0`, `GLASS_SATURATION = 1.2`, `PANEL_RADIUS = 12.0`).

## 4. Kế hoạch triển khai theo giai đoạn

### Giai đoạn 1 — Runtime Palette (`native/src/theme.rs`)
- Chuyển các hằng màu `pub const` sang struct `Palette` (có `Palette::DEFAULT` giữ nguyên giá trị gốc).
- Cung cấp hàm truy cập gọn (ví dụ `theme::palette()` đọc từ `RwLock` hoặc snapshot mỗi frame) và cập nhật ~38 file trong `native/src/` đang import `crate::theme::*`.
- Giữ các hằng số kích thước/typography/timing (`HOVER`, `PANEL_RADIUS`, `OUTER_GAP`, `font()`, `bold()`) nguyên dạng `const`/hàm thuần.

### Giai đoạn 2 — Bộ nạp Tomato Dotfiles (`native/src/native_theme.rs`)
- Đọc và parse `~/.local/state/quickshell/user/generated/colors.json` bằng `serde_json` (có sẵn trong `native/Cargo.toml`, **không thêm crate mới**).
- Viết hàm parse `#rrggbb` / `#rrggbbaa` thành `gfx::Color`; bất kỳ lỗi IO/JSON/thiếu khóa nào đều fallback an toàn về `Palette::DEFAULT`.
- Ưu tiên dark-first tương thích kính mờ (tùy chọn phát hiện sáng/tối ở bước sau nếu cần).

### Giai đoạn 3 — Cài đặt & Hot-Reload (`settings.rs`, `settings_prefs.rs`, `shell/mod.rs`)
- Thêm `native_theme_enabled(&AppSettings)` trong `native/src/shell/settings_prefs.rs` (khóa `["appearance", "nativeTheme"]`, mặc định `false`).
- Thêm công tắc **Native theme (Tomato dotfiles)** trong `render_appearance` (`native/src/shell/settings.rs`) kèm dòng trạng thái ngắn (đang dùng `colors.json` hay fallback).
- Hot-reload nhẹ không cần crate `notify`: kiểm tra `mtime` của `colors.json` mỗi 1–2 giây hoặc khi cửa sổ nhận lại focus.
- Khi bảng màu đổi, chuyển tiếp mượt bằng primitive sẵn có và **tôn trọng `animations_enabled(&shell.settings)`** (tắt animation → đổi tức thì).

### Giai đoạn 4 — Hài hòa với Full Player & Shader
- Giữ nguyên nền động theo ảnh bìa (`ambient.agsl`, `warp.agsl`) trong Full Player để không làm mất đặc trưng Mochy.
- Áp bảng màu native cho shell, 3-pane bento, left rail, right pane, modals, controls, toast và settings. (Mở rộng sang các phần khác chỉ khi thật sự cần sau khi xem thực tế.)

## 5. Tiêu chí kiểm chứng

- Unit tests trong `native/src/native_theme.rs`: parse `colors.json` đầy đủ, thiếu khóa (fallback đúng), JSON lỗi, chuỗi hex không hợp lệ.
- `source "$HOME/.cargo/env" && cargo check --manifest-path native/Cargo.toml`
- `source "$HOME/.cargo/env" && cargo test --manifest-path native/Cargo.toml --lib`
- Kiểm thử thực tế trên Hyprland/Quickshell: bật toggle, đổi wallpaper để `matugen` cập nhật `colors.json`, xác nhận màu app cập nhật mượt và không giật/tốn GPU khi nghỉ.
