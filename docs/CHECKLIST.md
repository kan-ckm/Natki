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

## 2. Backlog tùy biến cá nhân (bổ sung theo ý bạn)

- [ ] Thêm `upstream` remote (`git remote add upstream https://github.com/ryukeicii/Mochy-Desktop.git`) nếu muốn kéo bản vá từ gốc
- [ ] Quyết định tắt hẳn tự kiểm tra update hay giữ kiểm tra từ fork `kan-ckm/Mochy-Desktop`
- [ ] Quyết định có tách `MOCHY_DATA_DIR` / tên thư mục dữ liệu để chạy song song với Mochy gốc không
- [ ] Cài vào menu ứng dụng bằng `./scripts/build-linux.sh --install` (nếu muốn)
- [ ] Tùy biến giao diện / theme / phím tắt (`native/src/theme.rs`, `native/src/shell/`)
- [ ] Bổ sung dịch tiếng Việt (`native/src/i18n.rs`)
- [ ] Thiết lập key build (`LASTFM_API_KEY`, `LASTFM_SECRET`, `DISCORD_CLIENT_ID`) nếu cần

## 3. Checklist trước khi hoàn tất mỗi thay đổi (DoD)

- [ ] Đã kiểm chứng `source "$HOME/.cargo/env" && cargo check` (và `cargo test` với vùng logic bị sửa)
- [ ] Không commit secrets, file build (`target/`, `dist/`), hay `graphify-out/`
- [ ] Không vô tình đổi ngược `updater.rs` / `integrations.rs` về repo gốc hoặc phá vỡ định danh Mochy Link
- [ ] Nếu có thay đổi cấu trúc code (thêm/xóa/di chuyển module hoặc hàm chính), đã chạy `graphify update .`
- [ ] Đã cập nhật `docs/CHECKLIST.md` và chuyển tài liệu cũ (nếu có) vào `docs/archive/`
