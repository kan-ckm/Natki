# Mochy Desktop — Docs Index

Tài liệu ngữ cảnh nội bộ cho bản fork cá nhân `kan-ckm/Mochy-Desktop`.

## Thứ tự đọc dành cho AI Agent

Để hiểu nhanh dự án và tiết kiệm token, đọc theo đúng thứ tự sau:

1. [AGENTS.md](../AGENTS.md) — Quy tắc kiểm soát AI, giới hạn an toàn, cổng kiểm chứng.
2. `graphify-out/GRAPH_REPORT.md` (hoặc chạy `graphify query "<câu hỏi>"`) — Bản đồ phụ thuộc & cụm module (sinh tự động, không commit git).
3. [ARCHITECTURE.md](./ARCHITECTURE.md) — Kiến trúc tổng thể 2 crate (`mochy-core` & `mochy-native`), đường dẫn dữ liệu và bất biến tương thích.
4. [CHECKLIST.md](./CHECKLIST.md) — Checklist trạng thái công việc hiện tại và tiêu chí hoàn thành.
5. [DEVELOPMENT.md](./DEVELOPMENT.md) — Lệnh build/test trên Arch Linux, đồng bộ upstream và bảo trì Graphify.

## Danh mục thư mục

| Đường dẫn | Mục đích |
|---|---|
| [ARCHITECTURE.md](./ARCHITECTURE.md) | Sơ đồ module, luồng dữ liệu, tích hợp OS, biến môi trường |
| [DEVELOPMENT.md](./DEVELOPMENT.md) | Hướng dẫn build/run/test, quản lý fork & Graphify |
| [NATIVE_THEME_PLAN.md](./NATIVE_THEME_PLAN.md) | Thiết kế chế độ Native Theme lấy màu từ Tomato dotfiles (`matugen` / `colors.json`) |
| [OFFLINE_DOWNLOAD_PLAN.md](./OFFLINE_DOWNLOAD_PLAN.md) | Thiết kế tải nhạc offline lưu trong Mochy + ánh xạ `video_id` |
| [SPOTIFY_SYNC_PLAN.md](./SPOTIFY_SYNC_PLAN.md) | Thiết kế tự đồng bộ nhạc lưu trên Spotify (OAuth PKCE + Import CSV/JSON + Matcher) |
| [CHECKLIST.md](./CHECKLIST.md) | Danh sách việc cần làm, đang làm và đã hoàn thành |
| [archive/](./archive/README.md) | Kho lưu trữ tài liệu/kế hoạch cũ đã lỗi thời (agent **không** tự đọc) |

## Quy tắc cập nhật tài liệu

- Giữ tài liệu ngắn gọn, đúng với mã nguồn hiện tại; tránh chép lại code dài.
- Khi có ghi chú, kế hoạch hoặc tài liệu kiến trúc bị thay thế, **không xóa lịch sử** và **không để song song** gây mâu thuẫn: chuyển vào `docs/archive/YYYY-MM-DD-<ten-ngan>.md` kèm 1 dòng ghi chú lý do lưu trữ.
- `docs/CHECKLIST.md` và `docs/archive/` đã được bỏ qua trong `.graphifyignore` để đồ thị tri thức không bị nhiễu bởi nội dung tạm/cũ.
