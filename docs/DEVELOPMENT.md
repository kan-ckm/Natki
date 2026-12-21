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

Sau mỗi lần merge từ `upstream`, **kiểm tra lại 2 file đã trỏ về fork** để tránh bị ghi đè:
- `core/src/updater.rs` (`REPO = "kan-ckm/Mochy-Desktop"`)
- `native/src/shell/integrations.rs` (`GITHUB_URL = "https://github.com/kan-ckm/Mochy-Desktop"`)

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
