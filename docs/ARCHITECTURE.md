# Kiến trúc Mochy Desktop (Fork `kan-ckm/Mochy-Desktop`)

Mochy Desktop là trình phát nhạc GPU-native viết bằng Rust (~139 file `.rs`, ~68.3k dòng code), tách thành **2 Cargo package độc lập** (`native` phụ thuộc `mochy-core` qua `path = "../core"`).

## 1. `core/` (`mochy-core`) — Logic nghiệp vụ & mạng (không vẽ UI)

| Module | Vai trò |
|---|---|
| `youtube/` | InnerTube client (`innertube.rs`, `client.rs`), zero-copy JSON view (`json.rs`), renderers, tìm kiếm/xếp hạng (`search.rs`), proxy, models |
| `lyrics/` | Lấy & parse lời bài hát (TTML/LRC) từ Better Lyrics, Unison, lrc.red, LyricsPlus, SimpMusic, LRCLIB, Deezer, NetEase, QQ, Kugou |
| `library/` | Quản lý thư viện, playlist, lịch sử nghe (`PendingListen.json`, cover cache) |
| `local/` | Quét & lập chỉ mục nhạc local tại chỗ (`LocalIndex.json`) bằng `lofty` |
| `link/` | Giao thức Mochy Link Wi-Fi tương thích app Android: HTTP/1.1 (`http.rs`), xác thực HMAC/ECDH (`auth.rs`), mDNS (`mdns.rs`), đồng bộ Room SQLite snapshot (`snapshot.rs`), sao lưu cloud Dropbox/WebDAV (`cloud.rs`), follow settings (`follow.rs`) |
| `integrations/` | Discord Rich Presence qua local socket (`discord.rs`), scrobble Last.fm & ListenBrainz (`scrobble.rs`) |
| `recommend/` | Đề xuất hàng bài hát trang chủ và tra cứu thể loại (`genres.rs`) |
| `song_about.rs` | Thông tin bài hát, ảnh nghệ sĩ, mô tả từ Genius/Wikipedia/Musixmatch/YouTube |
| `profiles.rs` | Đa hồ sơ trên một máy (`registry.json`, passcode PBKDF2, thư mục dữ liệu theo profile) |
| `modules.rs` | Hệ thống module mở rộng dạng web URL hoặc `.zip` |
| `palette.rs` | Trích bảng màu từ ảnh bìa cho nền player & tint |
| `mcp/` | Máy chủ Model Context Protocol (JSON-RPC 2.0) nội bộ (`protocol.rs`, `tools.rs`, `transport.rs`, `tests.rs`) |
| `updater.rs` | Tự kiểm tra & cập nhật từ GitHub Releases — **đã trỏ về `kan-ckm/Mochy-Desktop`** |

## 2. `native/` (`mochy-native` & binary phụ `mochy-mcp`)

| Nhóm / File | Vai trò |
|---|---|
| `main.rs`, `lib.rs` | Điểm vào desktop, vòng lặp sự kiện `winit`, quản lý cửa sổ/input, hỗ trợ chạy headless (`--snapshot`, `--bench`) |
| `bin/mochy_mcp.rs`, `mcp.rs` | Cầu nối stdio MCP (`mochy-mcp`) giao tiếp với instance desktop đang chạy |
| `instance.rs` | Khóa single-instance (`instance.lock`, `instance.addr`) và gửi tín hiệu đưa cửa sổ cũ lên trước |
| `backend.rs` | Thread Tokio chạy `mochy-core`, nhận `Request` từ UI và trả `Reply` không chặn frame |
| `gfx/` | Renderer `wgpu` (Vulkan/Metal/DX12), pipeline `quad`/`blur`/`progressive`/`composite`, định hình chữ `cosmic-text`, runtime shader `agsl.rs` (dùng file trong `src/shaders/*.agsl`) |
| `ui/` | Toolkit layout `taffy` (flexbox/grid), atlas icon SVG (`resvg`), hoạt ảnh, drag-drop, input |
| `theme.rs`, `widgets.rs`, `transport.rs`, `canvas.rs`, `images.rs` | Bảng màu/kích thước, control dùng chung, hiệu ứng transport, cache ảnh |
| `shell/` | Khung ứng dụng: `player.rs`, `player_square.rs`, `queue.rs`, `rail.rs`, `pill.rs`, `lyrics*.rs` + `romanize.rs` (Lindera IPADIC tiếng Nhật, Pinyin, Hangul offline), `settings*.rs`, `integrations.rs` (`GITHUB_URL` trỏ về fork), `devices.rs`, `remote.rs`, `steer.rs`, `profiles.rs`, `onboarding*.rs`, `update.rs`, `toast.rs`, `sheet.rs`, `sleep_timer.rs`, `song_details.rs`, `volume.rs`, `window_controls.rs`, bridges (`tray_bridge.rs`, `mpris_bridge.rs`, `smtc_bridge.rs`) |
| `pages/` | Các trang: `home.rs`, `search.rs`, `library.rs`, `local.rs`, `artist.rs`, `collection.rs`, `hero.rs`, `shelves.rs`, `sections.rs`, `artwork.rs` |
| `audio/` | Giải mã bằng `symphonia` + `symphonia-opus`, resample `rubato`, EQ RBJ biquad (`eq.rs`), xuất âm `cpal` qua ring buffer |
| `video.rs` | Giải mã H.264/MP4/HLS thuần Rust cho bìa động/banner/MV (hỗ trợ thêm `ffmpeg` hệ thống nếu có) |
| `mpris/` | Linux D-Bus (`org.mpris.MediaPlayer2.mochy`) và macOS AppleEvents |
| `smtc.rs`, `firewall.rs`, `tray_windows.rs` | Tích hợp hệ thống trên Windows |
| `tray.rs`, `gnome_panel.rs` | Khay hệ thống D-Bus (`ksni`) và tiện ích thanh trên GNOME trên Linux |
| `system.rs`, `i18n.rs` | Clipboard/file picker theo OS và bảng dịch giao diện |

## 3. Đường dẫn dữ liệu & biến môi trường

- **Dữ liệu runtime (Linux)**: `~/.local/share/Mochy` (hoặc `Mochy-tour` khi đặt `MOCHY_TOUR_DIR`).
- **Ghi đè thư mục dữ liệu**: biến môi trường `MOCHY_DATA_DIR`.
- **MCP socket (Unix)**: `$XDG_RUNTIME_DIR/mochy-mcp-<uid>/control.sock` (fallback `/tmp`).
- **Key tùy chọn lúc build** (qua env hoặc GitHub Secrets, không bắt buộc và **không commit**):
  - `LASTFM_API_KEY`, `LASTFM_SECRET`, `DISCORD_CLIENT_ID`

## 4. Các định danh tương thích cần giữ nguyên

Trừ khi người dùng yêu cầu ngắt tương thích rõ ràng với app Mochy trên điện thoại:

- mDNS service types (`core/src/link/mdns.rs`, `native/ios/Info.plist`): `_mochylink._tcp.local.`, `_mochytv._tcp.local.`
- Cloud backup (`core/src/link/cloud.rs`): `FOLDER = "Mochy%20Backups/"`, `SEAL_LABEL = b"mochy-seal-v1"`
- Giấy phép gốc: `LICENSE` (GPL-3.0) và credit dự án gốc trong `README.md`.
