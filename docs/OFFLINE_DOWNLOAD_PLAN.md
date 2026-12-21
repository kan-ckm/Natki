# Kế hoạch: Tải nhạc Offline (`~/Music/Mochy/Downloads` + Ánh xạ `video_id` & Tự khôi phục)

> **Trạng thái:** Đã triển khai Giai đoạn 1–3, ảnh bìa offline và trang chủ Offline Mode trên nhánh `dev` (chưa cài ra `~/.local/bin/mochy`). Phần còn lại của Giai đoạn 4 là lưu lời bài hát offline (`offline/lyrics/`).

## 1. Mục tiêu & Phạm vi

Mở khóa nút **Download** đang bị chặn (`"Downloads aren't available on desktop yet."` tại `native/src/shell/sheet.rs:400-407`) để tải lẻ hoặc cả danh sách (*Liked songs* / Playlist / Album) theo mô hình **lưu trữ lai (hybrid)** vừa thân thiện cho người dùng tự quản lý, vừa mượt như Spotify Premium offline:

- **File nhạc người dùng quản lý dễ dàng:** lưu trong thư mục riêng `~/Music/Mochy/Downloads/` (tùy chỉnh được trong Settings → Storage), tách gọn với `~/Music/Mochy/` dành cho file chép từ điện thoại qua Mochy Link.
- **Dữ liệu nội bộ tách riêng trong Mochy:** `OfflineIndex.json`, ảnh bìa và lời bài hát offline nằm trong `~/.local/share/Mochy/` (theo từng profile via `library.data_dir()`), không làm rác thư mục Music của bạn.
- **Ánh xạ `video_id → file` & tự khôi phục (self-heal):** phát bất kỳ bài nào từ *Liked songs*, Playlist, Search hay Home đều tự ưu tiên file local, đồng thời xử lý an toàn mọi thao tác đổi tên, di chuyển, sửa tag, re-encode, file hỏng hoặc xóa file.
- **Không thêm crate mới:** tái sử dụng `tokio`, `reqwest`, `serde_json`, `lofty`, `ring::digest::SHA256`, `InnerTube`, và `StreamBuffer::from_file`.

## 2. Cấu trúc lưu trữ & Bảng ánh xạ (`core/src/offline/mod.rs`)

```text
~/Music/Mochy/
├── ... (nhạc chép từ điện thoại qua Mochy Link)
└── Downloads/                         # Thư mục mặc định do người dùng quản lý (đổi được trong Settings)
    └── <Artist> - <Title>.<ext>       # .m4a (audio/mp4) hoặc .webm (audio/webm; codecs="opus")

~/.local/share/Mochy/                  # Theo profile (MOCHY_DATA_DIR / active profile)
├── OfflineIndex.json                  # Bảng ánh xạ video_id -> metadata & vân tay nhận diện
└── offline/
    ├── covers/<safe_video_id>.jpg     # Bìa cache để mất mạng không nháy ô trống
    └── lyrics/<safe_video_id>.json    # (Giai đoạn 4) lời bài hát đồng bộ offline
```

Quy ước kỹ thuật:
- **Ghi atomic:** ghi nhạc ra `.part` rồi `rename` khi đủ byte; `OfflineIndex.json` ghi ra `.tmp` rồi `rename`. Tự động dọn file `.part` mồ côi khi khởi động app.
- **Sanitize ID & tên file:** `video_id` chỉ giữ `[A-Za-z0-9_-]` cho cache nội bộ; tên file `<Artist> - <Title>.<ext>` lọc bỏ ký tự cấm và tự thêm hậu tố ` (2)`, ` (3)` nếu trùng tên.
- **Schema mỗi mục trong `OfflineIndex.json`:**
  - `song: SongItem` (snapshot tên, nghệ sĩ, album, thumbnail, thời lượng để hiển thị cả khi mất mạng)
  - `filePath: String` (ưu tiên đường dẫn **tương đối** theo thư mục `Downloads` để di chuyển nguyên thư mục vẫn chạy; chỉ dùng đường dẫn tuyệt đối nếu nằm ngoài)
  - `coverFile: Option<String>`
  - `mime: String`, `codec: String`, `bytes: u64`, `modifiedMs: i64`, `durationSecs: Option<f64>`
  - `loudnessDb: Option<f64>` (giữ `normalize_volume` đồng đều giữa bản offline & online)
  - `inode: Option<(u64, u64)>` (Unix `(st_dev, st_ino)` — nhận diện tức thì khi đổi tên/di chuyển trong cùng phân vùng)
  - `fingerprint: Option<String>` (hash `SHA-256` nhẹ trên **64 KiB đầu + 64 KiB cuối** file bằng `ring::digest` có sẵn — nhận diện cả khi copy/chuyển phân vùng hoặc định dạng không gắn được tag)
  - `tagEmbedded: bool` (đã nhúng tag `MOCHY_VIDEO_ID` thành công hay chưa)
  - `status`: `Ready` | `Missing` | `Broken`
  - `highQuality: bool`, `downloadedAt: i64`

### Nhúng metadata an toàn với `lofty`
- Với file `.m4a` hỗ trợ tag an toàn, ghi `Title`, `Artist`, `Album`, `Cover` và custom tag `MOCHY_VIDEO_ID=<video_id>` trực tiếp trên file `.part` **trước khi `rename`**.
- **Cổng an toàn bắt buộc:** sau khi ghi tag trên `.part`, verify file vẫn probe/đọc được bằng Symphonia. Nếu định dạng không hỗ trợ ghi tag an toàn (`.webm`/Opus hoặc một số fragmented DASH MP4) hoặc ghi tag lỗi, giữ nguyên file audio gốc (`tagEmbedded = false`) và dựa vào `inode` + `fingerprint` để nhận diện.

## 3. Xử lý khi người dùng tác động vào file trong `~/Music/Mochy/Downloads/`

| Tình huống người dùng làm | Hành vi của Mochy (bám UX-First & Performance) |
|---|---|
| **Đổi tên hoặc di chuyển vào thư mục con trong `Downloads/`** | Phát hiện `!path.exists()` → kích hoạt **self-heal scan** (chạy nền, không chặn UI) theo 3 lớp: **(1)** khớp `(dev, inode)`, **(2)** khớp tag `MOCHY_VIDEO_ID` qua `lofty`, **(3)** khớp `fingerprint` 64 KiB đầu/cuối → tự cập nhật `filePath` mới trong `OfflineIndex.json`, **không tải lại**. |
| **Sửa tag / tên bài / ảnh bìa bằng tool ngoài (Kid3, Mp3tag, Picard...)** | Phát hiện `mtime`/`bytes` đổi nhưng file vẫn phát bình thường → **tôn trọng chỉnh sửa của người dùng**, không ghi đè lại file, chỉ cập nhật `bytes` & `modifiedMs` trong index. |
| **Cắt ghép / re-encode / thay nội dung audio** | Symphonia tự probe lại codec thực tế khi mở; cập nhật lại `durationSecs`, `codec`, `bytes` để thanh seek & thông tin stream không lệch. |
| **File bị hỏng (0 byte, cắt cụt, sai định dạng)** | Không lặp lỗi hay im lặng: đánh dấu `status = Broken`, hiện toast ngắn gọn (`"Local file is damaged — streaming online instead."`), **fallback mượt sang stream mạng**, và đổi nút menu sang **Re-download**. |
| **Xóa hẳn file khỏi `Downloads/`** | Sau khi self-heal không thấy file nào khớp → **tôn trọng ý định xóa của người dùng (không tự tải lại âm thầm)**, xóa entry khỏi `OfflineIndex.json`, gỡ badge đã tải; phát bài sẽ tự chạy online bình thường và nút `Download` sẵn sàng để tải lại khi cần. |
| **Trùng lặp với tab `Local` hoặc xóa/sửa khi đang phát** | Tránh nhân đôi bài nếu thư mục `Downloads` cũng nằm trong `shared_folders` (tùy chọn mặc định ẩn trùng hoặc gắn nhãn thống nhất theo `video_id`). Trên Linux, xóa/đổi tên khi đang phát vẫn chơi hết bài (OS giữ file descriptor); nếu file bị truncate giữa chừng gây lỗi đọc thì `decode.rs` dừng sạch và fallback/retry an toàn. |

### Chiến lược đồng bộ 0% CPU khi rảnh
- **Không dùng file watcher nền** (`notify`) để tránh tốn tài nguyên và thêm crate mới.
- **Lazy `stat()` lúc phát** (chỉ kiểm tra đúng 1 file sắp phát, vài micro giây).
- **Reconcile nhẹ ở background:** chạy 1 lần khi mở app (sau khi UI đã render), tự chạy 1 lần khi phát hiện file thiếu (self-heal), và chạy thủ công khi bấm **Verify / Rescan downloads** trong Settings → Storage.

## 4. Luồng phát ưu tiên Offline (`native/src/backend.rs::Request::Stream`)

Thứ tự giải quyết trong `Request::Stream` (`native/src/backend.rs:605-628`):

1. `linked_or_local(&link, &local, &song)` — giữ nguyên luồng `link:*` và `local`.
2. **`offline_stream(&offline, &song)` (MỚI):**
   - Tra `HashMap<String, OfflineEntry>` trong RAM theo `song.id` (**O(1)**, **0 I/O đĩa** khi cache miss).
   - Lazy `stat()` đường dẫn file; nếu hợp lệ → mở `StreamBuffer::from_file(full_path)` trả `Playable` ngay (`provider: "Offline (Mochy)"`, `loudness_db`, `file_size`, `codec`) → **0 request mạng, 0 giữ toàn bộ file trong RAM, phát tức thì**.
   - Nếu file thiếu hoặc hỏng → kích hoạt self-heal nền (chỉ khi thiếu) và **fallback mượt** xuống bước 3.
3. Các module mở rộng & `start_stream(&innertube, ...)` (như hiện tại).

Nhờ `ReaderSource::File` sẵn có trong `native/src/audio/stream.rs`, bản offline tự động tương thích `seek` và `RepeatMode::One` (đã sửa ở `native/src/audio/decode.rs`).

## 5. Hàng đợi tải & Tối ưu hiệu suất

- **Giới hạn đồng thời:** `MAX_CONCURRENT_DOWNLOADS = 2` bằng `tokio::sync::Semaphore` để không bóp băng thông bài đang nghe và tránh YouTube rate-limit khi tải cả playlist (ví dụ *Liked songs* 232 bài).
- **Chống rate-limit & Circuit breaker:** tải batch tự giãn nhịp `1.6s` giữa các bài (giữ permit trong lúc nghỉ), tự dừng/hủy phần còn lại sau **3 lỗi liên tiếp** từ YouTube, và ghi raw error reason vào `mochy.log`.
- **Ghi trực tiếp theo chunk 1 MiB:** tái sử dụng chiến lược retry/refresh URL của `backend.rs::download`, ghi thẳng ra `tokio::fs::File` (`.part`) — RAM phẳng.
- **Chống trùng & hủy an toàn:** dedup theo `video_id`; hỗ trợ `CancelDownload`, `RemoveOffline` (xóa file hoặc chỉ gỡ ánh xạ theo lựa chọn), `ClearOffline`.
- **Throttle tiến độ về UI:** chỉ gửi cập nhật khi tăng `>= 2%` hoặc sau `~150ms`, giữ trạng thái nghỉ `0 FPS` theo [AGENTS.md](../AGENTS.md) mục 7.

## 6. Trải nghiệm người dùng & UI (bám `AGENTS.md` §1 UX-First & §6 Motion)

- **Menu bài hát (`native/src/shell/sheet.rs`):**
  - `link:*` → giữ `"Copy to this computer"`.
  - `local` → giữ `"This song is already on this computer."`.
  - Bài YouTube / *Liked songs* → đổi nhãn động: `Download` → `Cancel download (xx%)` → `Remove download` (hoặc `Re-download` nếu file ở trạng thái `Broken`).
- **Header Playlist / Liked songs / Album (`native/src/pages/collection.rs`):** nút pill `Download` cạnh `Shuffle` (`hover` `0.16s`, `bounce` `0.3s` `Curve::Ios`), hiện `Downloading (done/total)` / `Downloaded`.
- **Dòng bài hát:** badge icon nhỏ kích thước cố định báo trạng thái đã tải offline (không nhảy layout).
- **Thanh tiến độ tải nổi (`native/src/shell/download_bar.rs`):** thẻ kính mờ gọn ở góc dưới phải vùng nội dung, hiện bài đang tải (tên bài, nghệ sĩ, dung lượng `đã tải / tổng`, `%`), tiến độ tổng cho batch (`x/y`), chế độ mở rộng xem hàng đợi tối đa 6 bài kèm nút hủy từng bài / hủy tất cả, tự ẩn sau `3.5s` khi hoàn tất và giữ `0 FPS` khi rảnh.
- **Trang Library (`native/src/pages/library.rs`):** thêm bộ lọc **Downloaded**, nút **Download all** (tải toàn bộ Liked songs + mọi playlist) ở toolbar, nút **Download all** ở tab **Liked**, và nút **Downloading (n) · Cancel** ở tab **Downloaded**.
- **Settings → Storage (`native/src/shell/settings.rs` & `StorageStats` ở `backend.rs:92, 1768`):**
  - Cho phép xem/đổi thư mục downloads (mặc định `~/Music/Mochy/Downloads`) + nút mở nhanh thư mục.
  - Hiển thị `offline_tracks`, `offline_bytes`, nút **Download All Library** / **Cancel Downloads**, **Verify / Rescan downloads**, và nút **Clear downloads** (có xác nhận tránh bấm nhầm).

## 7. Lộ trình triển khai (4 giai đoạn)

1. **Giai đoạn 1 — Core, Mapping & Playback ưu tiên Offline:** tạo `core/src/offline/mod.rs` (`OfflineStore`, atomic index, `inode` + `fingerprint` SHA-256, cleanup `.part`, self-heal reconcile), tích hợp `offline_stream` vào `backend.rs::Request::Stream`, mở rộng `StorageStats`.
2. **Giai đoạn 2 — Tải đơn lẻ & Gắn tag an toàn:** thêm worker `DownloadSong` / `CancelDownload` / `RemoveOffline` (`Semaphore(2)`, chunked `.part` write, nhúng tag `lofty` kèm verify Symphonia trước khi `rename`), nối nhánh `_` của `Act::Download` trong `sheet.rs`.
3. **Giai đoạn 3 — Tải hàng loạt & Quản lý:** nút tải cả danh sách trên `collection.rs`, badge dòng bài hát, bộ lọc `Downloaded` trên `library.rs`, đổi thư mục / **Verify / Rescan** / **Clear downloads** trong `settings.rs`.
4. **Giai đoạn 4 — Trải nghiệm mất mạng trọn vẹn:** lưu kèm ảnh bìa (`offline/covers/`) và lời bài hát (`offline/lyrics/`), đảm bảo mở app khi mất internet hoàn toàn vẫn duyệt & nghe mượt.

## 8. Tiêu chí kiểm chứng

- Unit tests trong `core/src/offline`:
  - Atomic save/load, đường dẫn tương đối, dọn `.part`, `safe_id`, dedup tải trùng.
  - Self-heal khi đổi tên / di chuyển file qua `(dev, inode)` và `fingerprint` 64 KiB đầu/cuối.
  - Sửa `mtime`/`bytes` vẫn phát bình thường và không ghi đè file người dùng.
  - File 0-byte/hỏng đánh dấu `Broken` và fallback mượt sang stream online.
  - Xóa hẳn file → dọn entry, **không tự tải lại âm thầm**.
  - Ghi tag `lofty` thất bại hoặc không hỗ trợ → giữ nguyên file audio gốc, không làm hỏng file.
- `source "$HOME/.cargo/env" && cargo check --manifest-path native/Cargo.toml`
- `source "$HOME/.cargo/env" && cargo test --manifest-path core/Cargo.toml && cargo test --manifest-path native/Cargo.toml --lib`
- Kiểm thử thực tế trên nhánh `dev`: tải 1 bài trong *Liked songs*, thử (a) đổi tên file trong `~/Music/Mochy/Downloads/`, (b) ngắt mạng phát + seek + `RepeatMode::One`, (c) xóa file và xác nhận app fallback mượt về online.
