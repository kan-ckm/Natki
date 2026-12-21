# Hướng dẫn Phát triển & Bảo trì Fork

## 1. Môi trường trên máy local (Arch Linux)

- Thư viện C/hệ thống đã sẵn sàng (`alsa-lib`, `fontconfig`, `libxkbcommon`, `wayland`, `libx11`, `libxcursor`, `libxrandr`, `libxi`, `vulkan-headers`/`vulkan-loader`, `sqlite`, `ffmpeg`).
- Rust toolchain cài ở user-space (`~/.cargo`, `~/.rustup`). Trong shell mới nhớ nạp biến môi trường trước khi chạy `cargo`:

```bash
source "$HOME/.cargo/env"
```

## 2. Lệnh Build, Run & Test

```bash
# Kiểm tra biên dịch nhanh (từ thư mục gốc)
source "$HOME/.cargo/env" && cargo check --manifest-path native/Cargo.toml

# Chạy bản dev (biên dịch nhanh hơn release nhiều)
source "$HOME/.cargo/env" && cargo run --manifest-path native/Cargo.toml

# Build bản release (đã bật LTO + codegen-units=1 + strip)
source "$HOME/.cargo/env" && cd native && cargo build --release

# Chạy unit tests
source "$HOME/.cargo/env" && cargo test --manifest-path core/Cargo.toml
source "$HOME/.cargo/env" && cargo test --manifest-path native/Cargo.toml --lib
```

Binary sau khi build release:
- `native/target/release/mochy-native` (ứng dụng chính)
- `native/target/release/mochy-mcp` (cầu nối stdio MCP)

Cài bản build cá nhân vào `~/.local/bin` và menu ứng dụng (tách riêng khỏi `scripts/build-linux.sh` để không conflict khi sync `upstream`):
```bash
./scripts/install-local.sh              # Build release và cài
./scripts/install-local.sh --skip-build # Cài ngay binary đã build sẵn
./scripts/install-local.sh --dev        # Build & cài bản debug
```

> Lưu ý: nếu máy có cài gói hệ thống `/usr/bin/mochy` (`pacman`), `~/.local/bin/mochy` sẽ được ưu tiên hơn trong `PATH`. Có thể gỡ gói cũ tùy chọn bằng `sudo pacman -R mochy`.

## 3. Quy trình nhánh & đồng bộ với repo gốc (`upstream`)

- Nhánh `main`: giữ nền tảng sạch (trỏ fork `kan-ckm/Mochy-Desktop`, docs, `AGENTS.md`) để dễ merge từ `upstream`.
- Nhánh `dev`: nhánh chính để phát triển các tùy biến cá nhân.

Repo gốc: `https://github.com/ryukeicii/Mochy-Desktop.git` (remote `upstream` đã cấu hình).

```bash
# Kéo cập nhật mới về main rồi rebase/merge sang dev
git checkout main
git fetch upstream
git merge upstream/main
git checkout dev
git merge main
```

Sau mỗi lần merge từ `upstream`, **kiểm tra lại các file đã trỏ về fork** để tránh bị ghi đè:
- `core/src/updater.rs` (`REPO = "kan-ckm/Mochy-Desktop"`)
- `native/src/shell/integrations.rs` (`GITHUB_URL = "https://github.com/kan-ckm/Mochy-Desktop"`)
- `scripts/nfpm.yaml` (`homepage: https://github.com/kan-ckm/Mochy-Desktop`)
- `.github/workflows/release.yml` (cấu hình tinh gọn chỉ build Windows x64 + Linux phổ biến)

## 4. Sử dụng & cập nhật Graphify

Graphify tạo đồ thị tri thức lưu tại `graphify-out/` (bị bỏ qua bởi git, rebuild cục bộ rất nhanh và không tốn token LLM cho phần code Rust).

```bash
# Cập nhật đồ thị sau khi sửa cấu trúc code (AST, miễn phí token)
graphify update .

# Tra cứu nhanh trước khi đọc nhiều file
graphify query "how does audio playback work" --budget 1500
graphify explain "Backend"
graphify path "Shell" "InnerTube"
```

Lưu ý: `.graphifyignore` đã loại trừ `native/assets/`, `docs/archive/`, `docs/CHECKLIST.md`, `target/`, `dist/`, `graphify-out/` và `*.lock`.

## 5. Quy trình Kiểm thử, Commit/Push & Phát hành (GitHub Actions)

### 5.1. Cổng kiểm thử bắt buộc trước khi commit

Luôn nạp Rust env trong shell mới (`source "$HOME/.cargo/env"`) và chạy đủ các cổng sau:

```bash
# 1. Kiểm tra biên dịch
source "$HOME/.cargo/env" && cargo check --manifest-path native/Cargo.toml

# 2. Chạy unit tests
source "$HOME/.cargo/env" && cargo test --manifest-path core/Cargo.toml
source "$HOME/.cargo/env" && cargo test --manifest-path native/Cargo.toml --lib

# 3. Chỉ khi chạm vào shader (.agsl / .wgsl)
source "$HOME/.cargo/env" && cargo test --manifest-path native/Cargo.toml --lib all_builtin_wgsl_and_agsl_shaders_validate_with_downlevel_capabilities

# 4. Cập nhật đồ thị AST nếu thêm/xóa/đổi tên module hoặc hàm chính
graphify update .
```

Trước khi stage, chạy `git status -s` để chắc chắn:
- Không lẫn secrets (`LASTFM_API_KEY`, `LASTFM_SECRET`, `DISCORD_CLIENT_ID`, `.env`, keystore).
- Không commit `target/`, `dist/`, hay `graphify-out/`.
- Không vô tình revert các file trỏ fork ở Mục 3.

### 5.2. Quy trình commit & push trên nhánh `dev`

- Luôn phát triển và commit trên nhánh `dev`.
- Chia commit gọn theo ngữ cảnh (`feat(...)`, `fix(...)`, `ci(...)`, `docs(...)`).
- Lưu ý: `.gitignore` có rule khớp `core/src/library`, nên khi stage file đã được git theo dõi trong thư mục đó (ví dụ `core/src/library/mod.rs`), dùng `git add -u core/src/library/mod.rs`.
- **Không** chạy `git push --force` lên `main`.

```bash
git push origin dev
```

### 5.3. Kiểm thử thực tế trên máy local

```bash
# Build release và cài vào ~/.local/bin/mochy + menu ứng dụng
./scripts/install-local.sh

# Theo dõi log runtime (lỗi tải offline, lý do gốc từ YouTube, GPU, Mochy Link)
tail -f ~/.local/share/Mochy/mochy.log
```

### 5.4. Nâng phiên bản & phát hành Release mới

1. Đổi `version` trong `native/Cargo.toml` (ví dụ `1.1.0` → `1.1.1`).
2. Chạy `source "$HOME/.cargo/env" && cargo check --manifest-path native/Cargo.toml` để đồng bộ `native/Cargo.lock`.
3. Commit trên `dev`:
   ```bash
   git add native/Cargo.toml native/Cargo.lock
   git commit -m "chore(release): bump version to 1.1.1"
   git push origin dev
   ```
4. Merge fast-forward sang `main`, gắn annotated tag `vX.Y.Z`, push `main` + tag, rồi quay lại `dev`:
   ```bash
   git checkout main
   git merge --ff-only dev
   git tag -a v1.1.1 -m "Release v1.1.1: <tóm tắt ngắn>"
   git push origin main v1.1.1
   git checkout dev
   ```

### 5.5. GitHub Actions (`.github/workflows/release.yml`) & Auto-update

Workflow hiện đã được tinh gọn để **chỉ build Windows x64 và các bản Linux phổ biến**:

| Job | Runner | Sản phẩm tạo ra |
|---|---|---|
| `windows` | `windows-latest` | `Mochy-<ver>-windows-x64.zip` (auto-update) & `Mochy-<ver>-win64.exe` |
| `linux-x64` | `ubuntu-22.04` | `Mochy-<ver>-linux-x64.tar.gz` (auto-update) |
| `linux-packages` | `ubuntu-latest` (`nfpm`) | `.deb` (Debian/Ubuntu), `.rpm` (Fedora/RHEL), `.pkg.tar.zst` (Arch) |
| `linux-packages-check` | Containers | Cài thử & kiểm tra `ldd` trên `debian:12`, `ubuntu:24.04`, `fedora:latest`, `archlinux:latest` |
| `release` | `ubuntu-latest` | Publish (hoặc tạo draft) GitHub Release đính kèm toàn bộ artifacts |

- **Tự động:** push tag `v*` sẽ tự build tất cả và publish Release.
- **Thủ công (`workflow_dispatch`):** vào tab **Actions** → **Release** → **Run workflow**, điền `version` (không có chữ `v`), chọn `platforms` (`all` / `linux` / `windows`), và bật `publish_release: true` (hoặc `draft_release: true`).
- **Lưu ý trên repo fork:** GitHub tắt Actions mặc định ở fork mới — phải mở `https://github.com/kan-ckm/Mochy-Desktop/actions` và bấm **Enable workflows** lần đầu.
- **Thời gian build lần đầu:** thường mất ~8–12 phút (Linux) và ~12–18 phút (Windows) do cache `Swatinem/rust-cache` còn trống, runner miễn phí 4 vCPU, và profile release bật `lto = true` + `codegen-units = 1` + `opt-level = 3`. Các lần sau có cache sẽ nhanh hơn đáng kể.
- **Cách `Check now` hoạt động:** `core/src/updater.rs` gọi `https://api.github.com/repos/kan-ckm/Mochy-Desktop/releases?per_page=15`, bỏ qua bản `draft`, tìm tag mới hơn phiên bản đang chạy và chứa asset có tên `linux-x64` (Linux) hoặc `windows-x64` (Windows) để tự tải về và thay thế binary.
