# Checklist Dự án Mochy Desktop (Fork)

Quy ước trạng thái: `[x]` Đã xong · `[~]` Đang làm · `[ ]` Chưa làm.

> **Dành cho AI Agent:** Cập nhật file này khi hoàn thành hoặc phát sinh đầu việc được theo dõi. Khi một mục hoàn tất dài hạn hoặc không còn phù hợp, tóm tắt lại và chuyển ghi chú chi tiết sang `docs/archive/`.

## 1. Thiết lập fork & hạ tầng AI

- [x] Trỏ `REPO` trong `core/src/updater.rs` về `kan-ckm/Mochy-Desktop`
- [x] Trỏ `GITHUB_URL` trong `native/src/shell/integrations.rs` về `kan-ckm/Mochy-Desktop`
- [x] Cập nhật `.gitignore` để theo dõi `AGENTS.md`, `docs/` và bỏ qua `graphify-out/`
- [x] Tạo `.graphifyignore` loại trừ `native/assets/`, `docs/archive/`, `docs/CHECKLIST.md`
- [x] Tạo hệ thống `docs/` (`README.md`, `ARCHITECTURE.md`, `DEVELOPMENT.md`, `CHECKLIST.md`, `archive/`)
- [x] Tạo quy tắc kiểm soát AI `AGENTS.md`
- [x] Bổ sung quy chuẩn hiệu ứng, chuyển động & shader vào `AGENTS.md`
- [x] Cài Rust toolchain (user-space via `rustup`, `rustc 1.100.1` / `cargo 1.100.1`) và build bản release local (`mochy-native` 78M, `mochy-mcp` 681K)
- [x] Chạy kiểm thử unit tests (`core` và `native --lib` đều pass 0 failed)
- [x] Xây dựng đồ thị Graphify (`graphify-out/graph.json`, `GRAPH_REPORT.md`, `graph.html` — 5,515 nodes, 15,769 edges, 214 communities)
- [x] Giữ auto-update kiểm tra từ repo fork `kan-ckm/Mochy-Desktop`
- [x] Thêm `upstream` remote (`https://github.com/ryukeicii/Mochy-Desktop.git`) để kéo bản vá từ gốc
- [x] Tạo script build & cài local `scripts/install-local.sh`
- [x] Commit nền tảng lên `main` và tách nhánh `dev` để phát triển
- [x] Viết tài liệu thiết kế Native Theme ([NATIVE_THEME_PLAN.md](./NATIVE_THEME_PLAN.md)) cho Tomato dotfiles

## 2. Đang lên kế hoạch / Backlog ưu tiên

- [ ] Chạy `./scripts/install-local.sh --skip-build` để cài bản release hiện tại vào `~/.local/bin/mochy`
- [ ] Duyệt & triển khai **Native Theme (Tomato Dotfiles)** theo [NATIVE_THEME_PLAN.md](./NATIVE_THEME_PLAN.md) (runtime palette → loader `colors.json` → toggle Settings → hot-reload)
- [ ] Thiết lập key Last.fm / Discord (`~/.mochy-keys.env` hoặc Settings) — *để sau, ưu tiên thấp*

- [x] Sửa lỗi lặp lại bài (giữ `current` ở EOF + `finished` guard trong `decode.rs`, tránh race khi `flush()`), nâng cấp `RepeatMode` 3 trạng thái (`Off` → `All` → `One`, dùng icon `repeatOne` có sẵn), tái sử dụng buffer resample và tắt radio autoplay thừa khi đang bật lặp
- [x] Bổ sung quy chuẩn hiệu suất (Audio/GPU/Prefetch/Bench) vào `AGENTS.md`
- [x] Đặt nguyên tắc **Trải nghiệm người dùng là ưu tiên hàng đầu (UX-First)** lên mục 1 trong `AGENTS.md`

## 2b. Đã chốt không làm / tạm hoãn

- Không tách thư mục dữ liệu (`MOCHY_DATA_DIR`) — dùng fork này làm bản chính trên `~/.local/share/Mochy`
- Tạm chưa làm bản dịch tiếng Việt (`native/src/i18n.rs`)

## 3. Checklist trước khi hoàn tất mỗi thay đổi (DoD)

- [ ] Đã kiểm chứng `source "$HOME/.cargo/env" && cargo check` (và `cargo test` với vùng logic bị sửa)
- [ ] Không commit secrets, file build (`target/`, `dist/`), hay `graphify-out/`
- [ ] Không vô tình đổi ngược `updater.rs` / `integrations.rs` về repo gốc hoặc phá vỡ định danh Mochy Link
- [ ] Nếu có thay đổi cấu trúc code (thêm/xóa/di chuyển module hoặc hàm chính), đã chạy `graphify update .`
- [ ] Đã cập nhật `docs/CHECKLIST.md` và chuyển tài liệu cũ (nếu có) vào `docs/archive/`
