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
- [x] Viết tài liệu thiết kế tải nhạc offline ([OFFLINE_DOWNLOAD_PLAN.md](./OFFLINE_DOWNLOAD_PLAN.md)) theo hướng `~/Music/Mochy/Downloads` + ánh xạ `video_id` & tự khôi phục khi sửa/đổi tên/xóa file
- [x] Viết tài liệu thiết kế tự đồng bộ nhạc Spotify ([SPOTIFY_SYNC_PLAN.md](./SPOTIFY_SYNC_PLAN.md)) theo hướng OAuth 2.0 PKCE + Import CSV/JSON + Matcher & incremental sync

## 2. Đang lên kế hoạch / Backlog ưu tiên

- [ ] Chạy `./scripts/install-local.sh --skip-build` để cài bản release hiện tại vào `~/.local/bin/mochy`
- [ ] Duyệt & triển khai **Native Theme (Tomato Dotfiles)** theo [NATIVE_THEME_PLAN.md](./NATIVE_THEME_PLAN.md) (runtime palette → loader `colors.json` → toggle Settings → hot-reload)
- [x] Triển khai **Offline Downloads Giai đoạn 1–3 (`~/Music/Mochy/Downloads` + ánh xạ `video_id`, self-heal 3 lớp, hàng đợi tải `Semaphore(2)`, gắn tag `lofty` kèm verify Symphonia, UI sheet/collection/library/settings)** theo [OFFLINE_DOWNLOAD_PLAN.md](./OFFLINE_DOWNLOAD_PLAN.md)
- [x] Thêm nút **Download all** (tải toàn bộ thư viện hoặc Liked songs, kèm hủy nhanh) tại Library toolbar, tab **Liked**, tab **Downloaded**, và Settings → Storage
- [x] Thêm thanh tiến độ tải nổi (`native/src/shell/download_bar.rs`) hiện tên bài đang tải, dung lượng, `%`, tiến độ tổng batch, mở rộng hàng đợi và nút hủy từng bài / hủy tất cả
- [x] Offline Downloads ảnh bìa & trang chủ offline: ánh xạ canonical URL bìa → `offline/covers/` / tag `lofty` (0 request mạng khi mất mạng), nâng cấp chất lượng bìa tải lên `544px`, và hiển thị **Offline mode** kèm kệ *Ready offline* / *Downloaded* / *Local music* / *Your playlists* trên Home khi mất mạng
- [x] Sửa lỗi lệch/khựng mép trái khi mở/đóng trang Playlist/Album và Artist trên desktop (`morph_transform` bù `-main.x*scale`, `-main.y*scale` trong `native/src/shell/mod.rs`) kèm unit test
- [x] Tinh gọn CI `.github/workflows/release.yml` chỉ build Windows x64 + Linux phổ biến (`.tar.gz`, `.deb`, `.rpm`, `.pkg.tar.zst`) và trỏ `homepage` trong `scripts/nfpm.yaml` về fork
- [x] Bổ sung quy trình kiểm thử, commit/push, nâng phiên bản và GitHub Actions Release vào [DEVELOPMENT.md](./DEVELOPMENT.md)
- [ ] Offline Downloads Giai đoạn 4 (còn lại): lưu lời bài hát offline (`offline/lyrics/`)
- [x] Triển khai **Spotify Sync** đủ 4 giai đoạn trên `dev` theo [SPOTIFY_SYNC_PLAN.md](./SPOTIFY_SYNC_PLAN.md) (`core/src/integrations/spotify.rs` + `Library::like_songs_batch`/undo + **Embedded WebView subprocess** `native/src/spotify_webview.rs` (`wry`+`tao`, 0 MB RAM khi rảnh, không cần API key/Client ID) + Pathfinder-first & tự dò hash JS bundle + **bộ chọn Playlist & từng bài kèm thanh tìm kiếm** + đồng bộ UI đa chiều tức thì + thanh tìm kiếm bài trong trang Playlist/Album `collection.rs`)
- [x] Bổ sung luật **Đồng bộ trạng thái đa chiều trên toàn UI (Cross-View State Sync)** vào mục 1 `AGENTS.md` (giữ local, không push GitHub)
- [ ] Thiết lập key Last.fm / Discord (`~/.mochy-keys.env` hoặc Settings) — *để sau, ưu tiên thấp*

- [x] Sửa lỗi lặp lại bài (giữ `current` ở EOF + `finished` guard trong `decode.rs`, tránh race khi `flush()`), nâng cấp `RepeatMode` 3 trạng thái (`Off` → `All` → `One`, dùng icon `repeatOne` có sẵn), tái sử dụng buffer resample và tắt radio autoplay thừa khi đang bật lặp
- [x] Bổ sung quy chuẩn hiệu suất (Audio/GPU/Prefetch/Bench) vào `AGENTS.md`
- [x] Đặt nguyên tắc **Trải nghiệm người dùng là ưu tiên hàng đầu (UX-First)** lên mục 1 trong `AGENTS.md`

## 2b. Đã chốt không làm / tạm hoãn

- Không tách thư mục dữ liệu (`MOCHY_DATA_DIR`) — dùng fork này làm bản chính trên `~/.local/share/Mochy`
- Tạm chưa làm bản dịch tiếng Việt (`native/src/i18n.rs`)

## 3. Checklist trước khi hoàn tất mỗi thay đổi (DoD)

- [x] Đã kiểm chứng `source "$HOME/.cargo/env" && cargo check` (và `cargo test` với vùng logic bị sửa)
- [x] Không commit secrets, file build (`target/`, `dist/`), hay `graphify-out/`
- [x] Không vô tình đổi ngược `updater.rs` / `integrations.rs` về repo gốc hoặc phá vỡ định danh Mochy Link
- [x] Nếu có thay đổi cấu trúc code (thêm/xóa/di chuyển module hoặc hàm chính), đã chạy `graphify update .`
- [x] Đã cập nhật `docs/CHECKLIST.md` và chuyển tài liệu cũ (nếu có) vào `docs/archive/`
