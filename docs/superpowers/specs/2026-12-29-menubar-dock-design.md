# Chế độ "Menubar và dock"

Ngày: 2026-12-29. Trạng thái: chờ duyệt.

## Mục tiêu

Cho phép Smooth hiện giống macOS: một menubar ở cạnh trên và một dock ở cạnh dưới. Tray icon nằm trên menubar.

Đây là một công tắc trong Cài đặt, mặc định **tắt**. Khi tắt, Smooth hoạt động y như trước.

## Người dùng thấy gì

### Menubar (cạnh trên)

Một dải kính suốt chiều ngang, luôn chừa chỗ để cửa sổ phóng to không đè lên. Từ trái sang phải:

| Vị trí | Nội dung |
|---|---|
| Trái | Nút Start, tên app đang dùng |
| Giữa | Pill, nếu công tắc pill đang bật |
| Phải | Tray icon, các chỉ số đang bật (CPU, RAM, mạng...), rồi "Đồng hồ và trạng thái" |

- **Tray icon:** hiện tất cả icon không bị Windows ẩn, không cần ghim. Khi hết chỗ, phần dư gom vào nút `+N`, bấm vào thì mở cài đặt nhanh.
- **Hết chỗ:** tray icon thu vào `+N` trước, sau đó mới bỏ bớt chỉ số. Start và đồng hồ luôn còn.
- **Tên app:** tên của app có cửa sổ đang ở phía trước. Ở desktop thì để trống. Bấm vào không làm gì.

### Dock (cạnh dưới)

Canh giữa, chỉ có các app và nút "Hiện desktop" nếu đang bật. Không còn nút Start. Phóng to icon, chấm báo cửa sổ, số thông báo, kéo thả đổi thứ tự app vẫn như cũ.

### Bảng, menu và phím tắt

- Bảng luôn là bảng nổi: mở **xuống** từ menubar, mở **lên** từ dock.
- Bấm đồng hồ mở bảng chính. Start, `Win+V`, `Win+A`, `Win+N` mở từ menubar.
- `Win+1…9` và xem trước cửa sổ thuộc về dock.
- Alt+Tab, Cài đặt và màn chào vẫn ở giữa màn hình.

### Tự ẩn và toàn màn hình

- Menubar không tự ẩn. Khi có ứng dụng toàn màn hình thì nhường chỗ như hiện nay.
- Dock theo tùy chọn tự ẩn và chừa chỗ đang có.

### Sắp xếp và cài đặt

- Vị trí các đảo trong chế độ này là cố định. Không kéo đảo giữa hai thanh.
- Công tắc bật/tắt từng đảo và cài đặt riêng từng màn hình vẫn áp dụng.
- Sắp xếp người dùng đã lưu cho chế độ thường được giữ nguyên, tắt chế độ này là trở lại.
- Tùy chọn cạnh của bar và "bảng nổi" không có tác dụng, nên được ẩn trong Cài đặt.
- Màn hình nào có bar thì có cả menubar và dock.

## Cách làm

### Hai bar mỗi màn hình

Mỗi màn hình có hai `Overlay` (`crates/shell/src/overlay.rs`), mỗi cái giữ một **vai trò**: `Bar` (chế độ thường), `Menubar`, hoặc `Dock`.

- Vai trò quyết định cạnh, danh sách đảo và việc tự ẩn. Ba thứ này hỏi từ vai trò, không đọc thẳng `cfg.bar.edge` nữa.
- Nơi nào đang tìm bar chỉ bằng `monitor` phải nói rõ cần bar nào. Danh sách đảo của mỗi vai trò cho biết đảo nào nằm ở bar nào, nên tra theo `(monitor, đảo)`.
- Mỗi `Overlay` tự chừa dải app bar của nó, nên `Strip` không cần đổi.

Phần quyết định "vai trò nào có đảo nào, theo thứ tự nào" là logic thuần, đặt trong `core` và có test.

### Đảo mới cho menubar

Nút Start và tên app là một đảo mới, chỉ xuất hiện ở menubar. Nó không được lưu vào `config.toml` và không hiện trong danh sách sắp xếp.

### Cấu hình

`bar.menubar: bool`, mặc định `false`. Công tắc nằm ở đầu trang Cài đặt của thanh ứng dụng, có bản dịch cho mọi ngôn ngữ. Đổi công tắc thì dựng lại các cửa sổ bar.

### Không đổi

Tiến trình guard, việc ẩn và trả taskbar, tray host, hook phím.

## Các bước

Mỗi bước build được, test pass, và commit riêng.

1. Đưa cạnh và danh sách đảo về vai trò của `Overlay`. Chỉ có vai trò `Bar`, hành vi không đổi.
2. Thêm công tắc, hai vai trò mới và hai bar mỗi màn hình. Dock có app; menubar có đồng hồ và pill.
3. Nội dung menubar: Start, tên app, tất cả tray icon, các chỉ số.
4. Tự ẩn dock, toàn màn hình, nhiều màn hình, phím tắt. Cập nhật `CHANGELOG.md` và `docs/DESIGN.md`.

## Kiểm tra

- `cargo test --workspace` và `cargo clippy --workspace --all-targets` sau mỗi bước.
- Test cho: đảo nào thuộc vai trò nào; xếp chỗ ở hai cạnh; tray dư gom vào `+N`; bảng mở đúng hướng.
- `--render` xuất ảnh menubar và dock, sáng và tối, cả tiếng Đức vì chữ dài.
- Thử tay trên máy thật: cửa sổ phóng to không đè lên hai thanh; thoát và kill tiến trình thì taskbar vẫn về; ứng dụng toàn màn hình.
- Đo bộ nhớ và CPU lúc nghỉ, vì số cửa sổ tăng gấp đôi.

## Ngoài phạm vi

- Đưa menu `File / Edit / View` của app lên menubar: Windows không có cách chung.
- Kéo đảo giữa menubar và dock.
- Dock đặt ở cạnh trái hoặc phải.
