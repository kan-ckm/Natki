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

Cài vào `~/.local/bin` và launcher desktop (chỉ chạy khi bạn muốn):
```bash
./scripts/build-linux.sh --install
```

## 3. Đồng bộ với repo gốc (`upstream`)

Repo gốc: `https://github.com/ryukeicii/Mochy-Desktop.git` (fork của bạn là `origin`: `kan-ckm/Mochy-Desktop`).

```bash
# Thêm remote upstream (chỉ cần chạy 1 lần)
git remote add upstream https://github.com/ryukeicii/Mochy-Desktop.git

# Kéo cập nhật mới
git fetch upstream
git merge upstream/main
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
