<p align="center"><img src="docs/images/banner.webp" width="100%" alt="Thanh ứng dụng trên ba hình nền. Nền kính lấy màu từ hình nền, còn nút trung tâm hiển thị nhạc, tin nhắn và âm lượng"></p>
<h1 align="center">Smooth</h1>
<p align="center">Giao diện thay thế cho Windows 11 với một thanh nổi gồm các tiện ích nền kính và nút trung tâm có thể mở rộng theo nhu cầu.</p>

![Giao diện tối: cài đặt nhanh, bảng chính và Start phía trên thanh ứng dụng](docs/images/dark.jpg)

Smooth thay thế thanh tác vụ, menu Start, Alt+Tab và cài đặt nhanh. Đây là một ứng dụng viết bằng Rust, hiển thị bằng chính trình tổng hợp đồ hoạ của Windows. Ứng dụng không dùng trình duyệt nhúng, dịch vụ chạy nền hay tài khoản.

> **Tình trạng: bản 0.5, giai đoạn đầu.** Ứng dụng đã chạy được và có cơ chế khôi phục thanh tác vụ, nhưng vẫn có thể gặp một số trục trặc. `smooth --try` chạy song song với thanh tác vụ Windows mà không thay đổi gì.

## Tính năng

**Thanh ứng dụng** có các tiện ích riêng cho ứng dụng, ngày và thời tiết, bộ nhớ, bộ xử lý, ổ đĩa, mạng, hạn mức AI, hoạt động GitHub, thời gian sử dụng màn hình và hình nền. Kéo tiện ích và ứng dụng để sắp xếp lại. Biểu tượng phóng to khi rê chuột. Bản xem trước cửa sổ cập nhật theo thời gian thực và có thể kéo đến vị trí muốn đặt cửa sổ. Ứng dụng cần bạn chú ý sẽ chuyển sang màu hổ phách. Thanh có thể nằm ở cạnh trên hoặc dưới của từng màn hình và luôn căn giữa dù có bao nhiêu mục. Bạn có thể đặt thanh tự ẩn luôn hoặc chỉ khi có cửa sổ chạm tới. Đưa con trỏ đến cạnh màn hình để thanh mở rộng từ vị trí con trỏ sang hai bên.

Rê chuột lên trình phát trên thanh để phát, tạm dừng hoặc chuyển bài ngay trong bản xem trước cửa sổ. Smooth hiển thị các nút điều khiển mà trình phát cung cấp cho Windows nếu xác định được một phiên phát tương ứng với ứng dụng đó. Tắt *Cài đặt → Bảng chính → Âm nhạc* để ẩn các nút này.

**Giao diện phản hồi theo thao tác.** Biểu tượng lún xuống khi nhấn và nảy nhẹ trong lúc chờ cửa sổ mở. Nút sáng lên từ điểm bấm và các tiện ích nâng lên khi bạn rê chuột tới. Có một kiểu chuyển động êm dịu không có hiệu ứng nảy và ba mức tốc độ.

**Nút trung tâm** hiển thị nội dung đang cần chú ý: nhạc đang phát với sóng âm trực tiếp, bộ hẹn giờ đang chạy, sự kiện sắp tới, thông báo, thay đổi âm lượng, micrô hoặc camera đang dùng, và mã đăng nhập để sao chép. Bấm nút để mở bảng chính:

- Trình phát có thể tua, bộ hẹn giờ và chế độ tập trung.
- Mục đã lưu gồm nội dung vừa sao chép và các tệp đã thả vào nút trung tâm, sẵn sàng để kéo sang ứng dụng khác.
- Danh sách việc cần làm, thông báo và lịch. Chỉ cần nhập “Dentist at 3 pm tomorrow” (“Khám răng lúc 3 giờ chiều mai”) để thêm sự kiện.

**Bảng tạm** mở bằng <kbd>Win</kbd>+<kbd>V</kbd> và hiển thị văn bản, liên kết, màu sắc, tệp và ảnh có bản xem trước. Gõ để tìm, dùng phím mũi tên để chọn và nhấn <kbd>Enter</kbd> để dán vào vị trí đang nhập. Bạn có thể ghim những mục thường dùng.

**Ảnh chụp màn hình** xuất hiện ở nút trung tâm trong vài giây. Bạn có thể kéo ảnh thẳng vào cuộc trò chuyện hoặc thư mục, hoặc rê chuột lên để xem kỹ và vẽ lên ảnh. Nếu bạn không thao tác, ảnh sẽ tự ẩn và vẫn nằm trong danh sách để dùng sau.

![Danh sách bảng tạm và ảnh chụp màn hình trong nút trung tâm](docs/images/clipboard.jpg)

**Start và tìm kiếm** mở bằng phím Windows. Tại đây bạn có thể tìm ứng dụng, trò chơi Steam, cài đặt, tệp, thực hiện phép tính, dùng các lệnh nhanh (`timer 10`, `yt lo-fi`, `gh rust`) hoặc tìm trên web. Bấm chuột phải vào ứng dụng để ghim, chạy với quyền quản trị viên, mở vị trí tệp hoặc gỡ cài đặt.

**Alt+Tab** hiển thị bản xem trước trực tiếp của các cửa sổ. Gõ để lọc, nhấn phím số để chuyển đến cửa sổ tương ứng hoặc nhấn Delete để đóng.

**Hạn mức AI** của tất cả tài khoản nằm trong một chỉ báo nhỏ trên thanh. Mỗi vòng hiển thị một hạn mức và vơi dần theo mức sử dụng. Chỉ báo chỉ nhắc khi gần hết. Bấm vào để xem từng hạn mức còn bao nhiêu, khi nào được làm mới và có đủ dùng theo tốc độ hiện tại không. Số liệu lấy từ dữ liệu các chương trình khác lưu trên máy: [T3 Code](https://github.com/pingdotgg/t3code) (mọi tài khoản bạn dùng trong đó), Claude Code, Codex hoặc [tệp hay địa chỉ do bạn cung cấp](#limits-from-anywhere).

**Tác nhân AI.** Khi chạy nhiều tác nhân trong T3 Code, nút trung tâm có thể báo khi một tác nhân hoàn thành, có câu hỏi hoặc cần bạn cấp quyền. Bấm thông báo để mở cuộc trò chuyện tương ứng. Tính năng này mặc định tắt và có thể bật trong *Thông báo*.

**Cài đặt nhanh** có Wi-Fi, Bluetooth, thiết bị phát âm thanh, âm lượng từng ứng dụng, độ sáng (kể cả màn hình ngoài), chế độ nguồn, bộ chọn màu, ánh sáng ban đêm và biểu tượng mà các chương trình khác đặt ở vùng thông báo.

![Giao diện sáng: thời tiết, bảng chính và Start](docs/images/light.jpg)

Màu sắc thay đổi theo hình nền. Ứng dụng có giao diện sáng và tối, tiếng Anh và tiếng Ba Lan, điều khiển bằng bàn phím trên toàn bộ giao diện, tên và giá trị cho trình đọc màn hình. Khi tắt hiệu ứng động trong Windows, Smooth cũng tắt chuyển động.

| Phím | |
|---|---|
| <kbd>Win</kbd> | Start và tìm kiếm |
| <kbd>Win</kbd>+<kbd>1</kbd>…<kbd>9</kbd> | Mở hoặc chuyển đến ứng dụng tương ứng trên thanh. Giữ thêm <kbd>Shift</kbd> để mở cửa sổ mới |
| <kbd>Win</kbd>+<kbd>A</kbd> | Cài đặt nhanh |
| <kbd>Win</kbd>+<kbd>B</kbd> | Chọn biểu tượng đầu tiên của vùng thông báo trong Cài đặt nhanh. Dùng các phím mũi tên để chọn và <kbd>Shift</kbd>+<kbd>F10</kbd> hoặc phím Menu để mở menu |
| <kbd>Win</kbd>+<kbd>V</kbd> | Mở bảng tạm. <kbd>Ctrl</kbd>+<kbd>Enter</kbd> chỉ sao chép, <kbd>Ctrl</kbd>+<kbd>P</kbd> ghim mục, <kbd>Ctrl</kbd>+<kbd>Tab</kbd> lọc theo ảnh, văn bản hoặc tệp |
| <kbd>Alt</kbd>+<kbd>Tab</kbd> | Chuyển cửa sổ |
| Bấm chuột giữa vào ứng dụng | Mặc định mở cửa sổ mới. Bật *Cài đặt → Thanh ứng dụng → Ứng dụng → Nhấp chuột giữa để đóng ứng dụng* để đóng toàn bộ cửa sổ ứng dụng |
| Kéo bản xem trước cửa sổ | Chuyển cửa sổ đến vị trí đó, kể cả sang màn hình khác. <kbd>Esc</kbd> đưa cửa sổ về vị trí cũ |
| Bấm chuột phải | Mở menu. Giữ <kbd>Shift</kbd> và bấm chuột phải vào biểu tượng vùng thông báo để ghim, bỏ ghim hoặc kết thúc chương trình |

Bạn có thể trả từng thao tác này về cho Windows trong phần cài đặt.

Bật *Cài đặt → Thanh ứng dụng → Bảng nổi* để mở Start, tìm kiếm, cài đặt nhanh và các bảng khác phía trên thanh mà không di chuyển biểu tượng. Nếu thanh nằm ở trên cùng, các bảng sẽ mở phía dưới. Tắt tuỳ chọn này để các tiện ích mở rộng ngay trên thanh.

Để chỉ hiển thị thanh trên màn hình chính, tắt *Cài đặt → Thanh ứng dụng → Trên mọi màn hình*. Khi mỗi màn hình có một thanh, mục *Ứng dụng đang mở* ngay bên dưới cho phép chọn hiện mọi ứng dụng đang mở hoặc chỉ những ứng dụng có cửa sổ trên màn hình đó.

Để ghim một biểu tượng vùng thông báo vào thanh, mở Cài đặt nhanh và chọn *Ghim biểu tượng* bên cạnh mục *Trong nền*. Bạn cũng có thể dùng *Cài đặt → Thanh ứng dụng → Biểu tượng khay*. Các biểu tượng được ghim sẽ hiện cùng nhau khi ứng dụng tương ứng đang chạy. Kéo để di chuyển cả nhóm. Khi hết chỗ, bấm vào số lượng để xem các biểu tượng còn lại trong Cài đặt nhanh.

## Thanh tác vụ luôn được khôi phục

Việc thay thế một phần của hệ thống chỉ chấp nhận được khi người dùng luôn có thể lấy lại phần đó.

- Trạng thái của thanh tác vụ được lưu **trước khi** ẩn đi.
- Một tiến trình nhỏ thứ hai theo dõi tiến trình chính. Khi Smooth thoát, gặp sự cố hoặc bị buộc dừng, kể cả khi dừng cả cây tiến trình, tiến trình theo dõi sẽ khôi phục thanh tác vụ. Sau sự cố, nó cũng mở lại Smooth, trừ khi Smooth mới chạy chưa đầy một phút.
- Ứng dụng không sửa tệp hệ thống, không chèn mã vào chương trình khác và không cần quyền quản trị viên.
- Nếu các cách trên không hiệu quả, chạy `smooth --restore`.

## Tải và cài đặt

Tải `smooth.exe` từ [bản phát hành mới nhất](https://github.com/fursonek/smooth/releases/latest). Ứng dụng chỉ có một tệp:

```
smooth.exe --try        chạy cùng thanh tác vụ Windows, giữ nguyên các phím tắt
smooth.exe              chạy ở chế độ đầy đủ
smooth.exe --install    cài vào thư mục chương trình và tạo lối tắt
```

Tệp chưa được ký số nên Windows có thể cảnh báo ở lần mở đầu tiên. Để tự biên dịch, cài [Rust](https://rustup.rs) và bộ công cụ biên dịch C++ của Visual Studio, rồi chạy `cargo build --release`. Chương trình sẽ nằm trong `target\release`.

Dùng `--quit` để thoát và `--uninstall` (hoặc *Ứng dụng đã cài đặt* trong Windows) để gỡ. Cài đặt, danh sách việc cần làm và các dữ liệu khác nằm trong `%LOCALAPPDATA%\Smooth`. Bạn có thể sửa `config.toml` bằng tay.

Ứng dụng cần Windows 11 trên x64. Tính đến thời điểm viết, ứng dụng đã chạy trên Windows bản dựng 26300.

**Cập nhật** ngay trong ứng dụng. Khi có phiên bản mới, nút trung tâm sẽ báo. Bấm để xem thay đổi và chọn *Cập nhật ngay bây giờ* để tải bản mới. Smooth mở lại sau một hoặc hai giây và bộ hẹn giờ vẫn tiếp tục chạy. Nếu bản mới không khởi động được, bản cũ sẽ được khôi phục. Bản mới chỉ được cài khi bạn bấm cập nhật. Trong *Cài đặt → Giới thiệu* có tuỳ chọn tắt kiểm tra phiên bản mới.

## Mức sử dụng tài nguyên

Bản phát hành chạy trên Ryzen 7 9800X3D, Radeon RX 7900 XTX, Windows 11 bản dựng 26300, tháng 12 năm 2026:

| | |
|---|---|
| Tệp chương trình | 3,6 MB, không có tệp đi kèm |
| Từ lúc mở đến khi thanh xuất hiện | 120–150 ms |
| Bộ nhớ riêng trên một màn hình 1080p | 25 MB, tăng lên 36 MB sau khi Start hiển thị danh sách ứng dụng |
| Bộ nhớ riêng trên ba màn hình | 37 MB |
| Mức dùng CPU khi không thao tác | 0,4–0,9% của một trong 16 lõi, khi bật các tiện ích bộ nhớ, bộ xử lý và ổ đĩa |
| Tiến trình theo dõi | Dưới 1 MB |

Giao diện nghỉ giữa các sự kiện. Trình tổng hợp đồ hoạ tự chạy hiệu ứng theo tần số quét của từng màn hình trong thời gian đó. CPU ở trạng thái nghỉ chủ yếu dùng để đọc số liệu tải cho các tiện ích mỗi hai giây và tính sóng âm khi phát nhạc.

## Quyền riêng tư

Smooth không thu thập dữ liệu sử dụng và không cần tài khoản. Tính năng duy nhất bật sẵn có thể tắt trong *Cài đặt → Giới thiệu*. Mỗi ngày vài lần, Smooth hỏi GitHub xem có phiên bản mới không. GitHub nhận được thông tin như với mọi lượt truy cập, gồm địa chỉ và tên chương trình. Các tính năng khác chỉ kết nối mạng khi bạn bật:

| | |
|---|---|
| Phiên bản mới | Gửi yêu cầu đến [GitHub](https://github.com/fursonek/smooth/releases), không gửi thông tin về bạn hay máy tính |
| Thời tiết | Gửi nội dung bạn nhập để tìm địa phương, sau đó gửi toạ độ đến [Open-Meteo](https://open-meteo.com) |
| Hoạt động GitHub | Đọc trang đóng góp công khai sau khi bạn nhập tên người dùng |
| Lịch | Truy cập các địa chỉ `.ics` bạn thêm |
| Hạn mức AI | Truy cập các địa chỉ `https://` bạn thêm, nếu có |

Mã đăng nhập được tìm trong thông báo trên máy và được giữ tại đó. Lịch sử bảng tạm, kể cả ảnh, chỉ nằm trong một thư mục trên máy. Bạn có thể tắt tính năng này. Nội dung được trình quản lý mật khẩu đánh dấu là riêng tư sẽ bị bỏ qua. Hạn mức AI lấy từ các tệp mà T3 Code và Codex lưu trên máy, hoặc từ dòng trạng thái Claude Code mà bạn có thể kết nối trong Cài đặt. Smooth không đăng nhập thay các ứng dụng này. Ảnh đại diện trong thông báo lấy từ danh sách thông báo do Windows lưu.

<a id="limits-from-anywhere"></a>

## Dùng hạn mức từ nguồn khác

Mục *Cài đặt → Hạn mức AI → Nguồn khác* nhận đường dẫn tệp JSON hoặc địa chỉ `https://`. Bất kỳ chương trình nào có thể tạo dữ liệu như dưới đây đều có thể hiển thị hạn mức trên thanh:

```json
{
  "name": "Budget",
  "windows": [{ "label": "Tokens", "used": 40, "of": 200, "resets_at": "2027-02-01", "minutes": 43200 }]
}
```

`used` là tỷ lệ phần trăm khi không có `of`. `resets_at` là ngày hoặc thời gian Unix tính bằng giây. `minutes` là thời lượng áp dụng hạn mức. Hai trường cuối có thể bỏ trống. Với nhiều tài khoản, cung cấp một danh sách các đối tượng như trên hoặc `{"accounts": [...]}`. Tệp được đọc lại sau mỗi vài phút.

## Giới hạn đã biết

- Màn hình nền ảo và Win+Tab vẫn do Windows quản lý.
- Ánh sáng ban đêm và truyền màn hình không có giao diện lập trình công khai, nên các nút tương ứng sẽ mở trang cài đặt của Windows.
- Khi ứng dụng đang ở phía trước chạy với quyền quản trị viên, Windows không chuyển phím tắt của ứng dụng đó cho các chương trình thường. Phím Windows và Alt+Tab sẽ hoạt động theo cách mặc định của Windows.
- Một số chức năng chỉ được kiểm thử bằng dữ liệu giả vì máy dùng để phát triển không có phần cứng tương ứng: pin, độ sáng màn hình laptop và kết nối vào mạng Wi-Fi.
- Chưa thử trên màn hình cảm ứng, bộ gõ (IME), trò chơi chạy toàn màn hình độc quyền hoặc ARM64.

## Mã nguồn

| | |
|---|---|
| [`crates/motion`](crates/motion) | Chuyển động kiểu lò xo có thể ngắt bất cứ lúc nào |
| [`crates/shapes`](crates/shapes) | Màu sắc, bảng màu từ hình nền và hình chữ nhật |
| [`crates/compose`](crates/compose) | Kính, bóng đổ, chữ và chuyển động kiểu lò xo trên trình tổng hợp đồ hoạ Windows |
| [`crates/core`](crates/core) | Mọi logic không cần gọi Windows, có kiểm thử đơn vị đầy đủ |
| [`crates/platform`](crates/platform) | Cửa sổ, âm thanh, nội dung đa phương tiện, thông báo, mạng và thanh tác vụ |
| [`crates/shell`](crates/shell) | Ứng dụng |

[docs/DESIGN.md](docs/DESIGN.md) giải thích cách ứng dụng hoạt động và lý do thiết kế. [CONTRIBUTING.md](CONTRIBUTING.md) hướng dẫn cách đóng góp. Video và ảnh bìa phía trên cũng được tạo bằng mã nguồn. Xem thư mục [`film`](film).

## Giấy phép

Ứng dụng là phần mềm tự do theo [GNU GPL phiên bản 3](LICENSE). Bạn có thể dùng `motion`, `shapes` và `compose` trong bất kỳ dự án nào theo giấy phép MIT hoặc Apache 2.0. Dữ liệu thời tiết do [Open-Meteo](https://open-meteo.com) cung cấp theo CC BY 4.0.

Smooth là dự án độc lập, không liên kết với Microsoft và không được Microsoft bảo trợ. Windows là nhãn hiệu của Microsoft.
