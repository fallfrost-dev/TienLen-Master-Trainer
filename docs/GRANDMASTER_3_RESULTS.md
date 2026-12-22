# Grandmaster Trainer 3.0 · Kết quả nghiệm thu

## Bản chốt cục bộ · grandmaster-3

Chủ dự án đã chọn P + R vòng 2 sau khi xem các giới hạn của phép đối đầu. Đã chuyển sang Phase 3 và 4. Các mục cũ bên dưới lưu lại kết quả tại thời điểm từng thử nghiệm. Chưa push, chưa deploy GitHub Pages.

### Phase 2 · P + R vòng 2

**VERIFIED** — Merge 5686a0d bao gồm 566cb0a. Mặc định mask 5, trọng số thắng của Chương 0,25. Không chạy phân loại dạng bài ngắn, điều chỉnh theo dạng bài hay tăng 40% số vòng của T. Vẫn lấy mẫu nguy cơ hàng cho R và kiểm tra số lá cho P. Không thay đổi luật.

**SIMULATED** — 125 bộ chia × 4 ghế, Chương mới gặp ba Chương 129adb1, luật Đếm lá, mỗi bên 900 vòng và 24 mẫu cuối ván. Thắng 125/500 (25%), Net EV −0,2420 so với +0,0807 mỗi đối thủ. Khoảng 95% của chênh lệch là [−1,208, +0,563]. Cóng 1,60%, thối 18,80%. Ghi nhận ở 3ca35ce. Chưa đủ bằng chứng để kết luận ngang sức hoặc suy giảm. Mốc 29% trước đây chưa đạt.

### Phase 3 · Cách sử dụng và phạm vi

- Vào **Luyện Tập → Grandmaster Arena**, chọn Master 450 hoặc Deep 1000. Cả hai tắt câu hỏi giữa ván. Khi phát xong lượt cuối, **Giải Phẫu** hiển thị đề xuất, điểm ước tính, khả năng về nhất và lý do.
- Worker lưu bản sao trạng thái engine tại mỗi quyết định của người chơi cùng belief, giữ bài ẩn trong phiên. Chỉ dùng AiView trước nước đi và mẫu từ belief để đánh giá. Tầng Fast 150 chạy 350 vòng, 12 mẫu cuối ván. Từ 6fe3284, worker tính trước sau khi gửi trạng thái nước đi cho UI. Lượt chưa tính được quét bù khi hết ván.
- Chọn tối đa ba lượt có mức mất điểm Fast cao nhất từ 0,4 để đánh giá lại ở Master 450 (900 vòng, 24 mẫu cuối ván). So sánh nước đã đánh với đề xuất trên cùng các thế bài mô phỏng, dùng 64 mẫu ở tầng nhanh và 384 ở tầng sâu. Chỉ tầng sâu gắn nhãn từ 0,4 / 0,8 / 1,4 điểm. Điểm số phụ thuộc chính sách mô phỏng. Có thể bỏ sót lỗi ngoài ba ứng viên.
- Có thể chọn bất kỳ lượt nào của người chơi để đánh lại. Mặc định giữ bài thật, tùy chọn lấy mẫu bài ẩn mới. Điểm nhánh được so với gốc. Nhánh không ghi thêm lịch sử, thống kê rèn luyện hoặc hành vi. Phiên gốc hết hạn khi tải lại hoặc bắt đầu ván mới.
- 30 thế biên soạn sẵn, sáu thế mỗi chủ đề. Lỗi Blunder đã xác nhận tự lưu vào `tienlen.blunders.v1` để luyện lại. Chỉ lưu góc nhìn người chơi và phân tích. Hai nhóm có số lần sai cao nhất được nhân trọng số từ 1 đến 2 theo số lỗi tương đối. Không tăng khi chưa có lỗi.
- Mốc mã nguồn 7fb5b24, 1753f87, 9dd7fa1 và 9d9c6d6. Tối ưu quét lượt và kết nối worker ở 6fe3284, 7a08248.

### Phase 4 · Hành vi và hiệu năng

**VERIFIED** — Sáu tỷ lệ trong `tienlen.behavior.v1` gồm giữ heo, giữ hàng khi bỏ lượt, tách nhóm cùng hạng, dùng bài lớn đầu ván, giữ đôi cuối ván và bỏ khi có thể chặn. Mỗi ván cập nhật EMA 0,15 cho chỉ số có cơ hội quan sát. Mặc định 0,5. Bắt đầu dùng sau năm ván. Chỉ Chương và An nhận điều chỉnh, mỗi hệ số nhân trước chuẩn hóa nằm trong [0,75, 1,25]. Hồ sơ và thế bài cá nhân ở localStorage, chưa nằm trong tệp sao lưu lịch sử.

**SIMULATED** — Bộ kiểm tra hành vi dùng các bộ chia có heo ở tay người và hàng ở tay An. Đây là mẫu tập trung vào cơ hội chặt, không đại diện cho phân bố mọi ván.

| Kiểm tra | Tắt hồ sơ | Bật hồ sơ |
|---|---:|---:|
| Số heo trung bình Chương gán cho người chơi, 17.152 mẫu trong 15 ván | 0,655 | 0,726 |
| Lượt thăm trong top 5 cho giữ hàng hoặc chặt, 31 quyết định × 8 seed | 185.458 | 189.184 |
| Chọn giữ hàng hoặc chặt trên cùng mẫu | 240/248 | 240/248 |
| 15 bộ chia bổ sung với ba Master, chặt khi có cơ hội | 7/7 | 7/7 |
| Còn hàng sau quyết định trong các diễn biến riêng | 15/17 | 14/16 |
| Cùng 18 trạng thái có lựa chọn trái chiều trong bộ bổ sung | 16/18 | 16/18 |

**UNKNOWN** — Chương tăng dự đoán giữ heo. An tăng ưu tiên trong tìm kiếm, nhưng chưa quan sát được tăng tỷ lệ chọn cuối. Không dùng kết quả này để kết luận An chặt nhiều hơn.

**VERIFIED** — Hai bảng tra cứu được cấp phát cố định, tổng 4.194.304 byte mỗi solver trên native, có kiểm tra khi biên dịch chặn vượt 16 MiB. Mốc 600 ms trên mobile là giới hạn mềm kiểm tra giữa các vòng và trong solver, có thể vượt nhẹ. Giữ nguyên ngân sách vòng cho Master và Deep. LTO đầy đủ, một đơn vị sinh mã, wasm-opt -O3. WASM 391.708 byte, trước nâng cấp 414.806 byte. SHA-256 `9aa5ae858e3005c5312ec9aba1410453d0ce8b240773f04463859c9f51997288`.

### Nghiệm thu cục bộ

**VERIFIED** — 54 kiểm thử Rust, 47 kiểm thử web, build TypeScript/Vite và build WASM đạt. Mốc kiểm thử a74f747, 80214be và 2e0f5c7.

**SIMULATED** — 30/30 bài Playwright tổng hợp trên Chromium và WebKit, thiết bị giả lập iPhone 13. Bao gồm bài qua nhiều lượt, chặt sáu lá, Smart Select, tạm dừng, Arena Master, khởi động Deep 1000 với hồ sơ đã lưu, lưu lỗi, đánh lại, xáo lại và không ghi trùng hồ sơ. Ván seed 15 có bảy lượt, thời gian worker từ khi nhận trạng thái kết thúc đến khi có báo cáo là 61 ms Chromium, 63 ms WebKit. Thời gian này không bao gồm phần Fast đã tính trong lúc chơi. Trong lần chạy 28 bài, 27 đạt và một bài WebKit đọc localStorage trước khi React ghi xong. Sau khi sửa điều kiện chờ trong test ở b766ad8, chạy lại riêng hai bài Review đều đạt. Hai bài Deep đạt riêng trên cùng bản build. Không thay đổi mã ứng dụng sau phép đo.

**SIMULATED** — Chạy lại 800 ván trên WASM mới. T09 chiếm 55/320 câu L5 (17,19%). Đoán mù 95/170 (55,88%). Tỷ lệ cơ bản L3–L5 lần lượt 5,64%, 4,08%, 1,56% khi chưa cộng trọng số lỗi cá nhân.

**SIMULATED** — Chromium cập nhật PWA cục bộ từ bản dựng c144758 (`ba4bd52ce4b9`) lên `e7d5c24dc405`. Giữ nguyên một bản ghi lịch sử, bộ đếm 173 ván giả lập, L4, 1.800 ms và tắt Smart Select. Nạp lại ngoại tuyến và chia đủ 13 lá.

**SIMULATED** — Chạy liên tục 50 ván Nhất Nhì Ba Bét trên WebKit Windows với cấu hình iPhone 13, từ seed 9001, bỏ qua tới trắng. Kịch bản gọi trực tiếp hai instance WASM của bản build, ba bot Master 450, ghế người lấy nước hợp lệ đầu tiên. Mỗi ván thử khôi phục chính xác và lấy mẫu ở lượt người chơi cuối nếu có. Phép đo này tách riêng engine, không dựng lại UI React 50 lần.

| Đo trên WebKit | Kết quả |
|---|---:|
| Lượt bot | 1.999 |
| Lượt chậm nhất | 600 ms |
| Lần đồng hồ trả về hết giờ | 42 |
| Từ kết thúc tới có báo cáo, trung vị | 656 ms |
| Phân vị 95 | 1.234 ms |
| Chậm nhất | 1.411 ms |
| Dưới 1,5 giây | 50/50 |
| Bộ nhớ tuyến tính WASM tại ván 20, 30, 40 và 50 | 8.192.000 + 6.422.528 byte |

Bản thử trước khi tính Fast trong lúc chơi có 32/50 ván Node vượt 1,5 giây. Sau khi chuyển Fast, loạt Node bổ sung trên bản trung gian còn 1/50 vượt ngưỡng, tối đa 1.552 ms. Khác môi trường và cấu hình chạy nên các số này chỉ dùng chẩn đoán. 600 ms là mốc kiểm tra mềm trong quá trình tìm kiếm, chưa bảo đảm kết quả tương đương chạy đủ vòng.

**NOT TESTED** — iPhone hoặc iPad vật lý, RSS của tiến trình Safari, giới hạn bộ nhớ khi hệ thống thiếu RAM, tiêu thụ pin, toàn bộ trận Deep 1000 và bản phát hành thật. Hai vùng bộ nhớ WASM ổn định chỉ là bằng chứng trong giới hạn phép đo. Chưa thể khẳng định không rò rỉ heap JS hay không bị iOS tải lại tab.

### Tái lập

Trên grandmaster-3, cài Rust target wasm32-unknown-unknown và phụ thuộc bằng npm ci trong web, có trình duyệt Playwright Chromium và WebKit. Các lệnh dưới chạy từ thư mục gốc. Kịch bản update dùng thư mục dist cũ dựng riêng từ c144758.

```
python crates/tienlen-cli/paired.py duel 500 900 5
cargo test --workspace
cargo test --release -p tienlen-ai --test model -- --nocapture
npm --prefix web run build:wasm
npm --prefix web run build
npm --prefix web test
npm --prefix web run e2e -- --workers=2
node web/e2e/tactical-gate.mjs
node web/e2e/stability.mjs webkit
cd web
node e2e/update.mjs ../target/before3/web/dist
```

---

# Nhật ký các lần đo trước khi chốt P + R

## Cập nhật nghiệm thu · ưu tiên các tiêu chí này thay cho mốc 75% và 68% cũ

**VERIFIED** — grandmaster-3 ở c144758 có WASM Phase 1 mới. Nhánh grandmaster-3-ai-lab có hai vòng thử 1c04143 và 566cb0a. 7 kiểm thử tienlen-ai đạt ở vòng 2. Không merge AI, chưa bắt đầu Phase 3, chưa phát hành Pages.

**SIMULATED** — Phase 1 chạy lại 800 ván với node web/e2e/tactical-gate.mjs. T09 đạt 52/320 câu L5 (16,25%). Đoán theo đa số từng dạng nhị phân đạt 97/173 (56,07%). T01–T02 tại L3, L4, L5 lần lượt là 18/319, 13/319 và 5/320.

### Phase 2 · Đối chứng và phương pháp

**VERIFIED** — Không có diff AI, core hoặc CLI từ 7aa910d đến 129adb1. Bộ tham số Chương trong BENCHMARK_REPORT trùng cấu hình đối chứng. Luật Đếm lá và ngân sách 160 vòng, 10 mẫu cuối ván khớp cấu hình kiểm định trong mã.
**UNKNOWN** — Không có log từng ván của lần báo cáo 53,0% để đối chiếu. Đối chứng tái lập 36,65% trước heuristic. Kết quả 53,25% trước bot đánh thấp thuộc trận khác.

**SIMULATED** — Tất cả phép đo bên dưới dùng Rust native. Mỗi bộ chia xoay đủ bốn ghế, seed đầu 110009, bước 10. Chương gặp ba phong cách HeuristicDecomp hoặc ba Chương bản 129adb1. EV là điểm ròng trung bình mỗi ván theo engine. Cóng và thối tính theo % tổng ván, tới trắng không tính là cóng hay thối. Thối gồm heo hoặc hàng chịu phạt. Hạng chỉ đo riêng với Nhất Nhì Ba Bét trên 968/1.000 ván có đủ thứ hạng. Đếm lá kết thúc khi có người về nhất.

P = Move Pruning, T = Threat Solver (ưu tiên theo dạng bài ngắn và thêm 40% vòng khi có nguy cơ), R = RealTableFeatures. Tắt T vẫn tính tín hiệu chung về số lá và nguy cơ hàng cho P/R. Giữ nguyên chính sách bot và thăm dò của bản C giữa các cấu hình. Tập 250 bộ chia ablation trùng nửa đầu tập 500 bộ chia nghiệm thu heuristic, nên khoảng tin cậy chỉ mang tính mô tả.

### Ablation · 1.000 ván mỗi cấu hình và mỗi luật

| Cấu hình | Nhất % | Net EV | Cóng % | Thối % | Hạng riêng |
|---|---:|---:|---:|---:|---:|
| 129adb1 | 37,1 | 9,111 | 0,7 | 8,2 | 2,246 |
| Tắt cả ba | 37,5 | 9,184 | 0,5 | 7,1 | 2,215 |
| P | 37,7 | 9,266 | 0,5 | 6,8 | 2,221 |
| T | 37,5 | 9,214 | 0,5 | 7,0 | 2,191 |
| R | 38,3 | 9,696 | 0,6 | 6,3 | 2,232 |
| P+T | 37,6 | 9,265 | 0,5 | 6,7 | 2,211 |
| P+R | 38,6 | 9,844 | 0,6 | 6,4 | 2,235 |
| T+R | 37,9 | 9,556 | 0,6 | 6,1 | 2,216 |
| P+T+R | 38,2 | 9,712 | 0,6 | 6,2 | 2,213 |

Trung bình bốn cặp bật/tắt, R tăng 0,675 điểm % thắng và 0,470 EV. P tăng 0,225 điểm % và 0,109 EV. T giảm 0,225 điểm % và 0,061 EV. Khi có R, thêm T làm giảm 0,4 điểm % ở cả hai cặp. Chọn P+R cho hai vòng thử. Chưa chứng minh T gây nhiễu ISMCTS nói chung. Khoảng 95% của chênh EV P+R với bản gốc trong 1.000 ván là [−0,150, +1,616].

### Nghiệm thu · 2.000 ván mỗi dòng

| Đối thủ | Chương | Nhất % | Net EV | Cóng % | Thối % |
|---|---|---:|---:|---:|---:|
| Heuristic | 129adb1 | 36,65 | 8,9410 | 0,50 | 8,55 |
| Heuristic | P+R | 37,55 | 9,4610 | 0,45 | 7,35 |
| Heuristic | P+R, trọng số thắng 0,25 | 38,50 | 9,8560 | 0,45 | 8,10 |
| 3 AI cũ | P+R | 24,25 | −0,1385 | 1,35 | 13,15 |
| 3 AI cũ | P+R, trọng số thắng 0,25 | 26,05 | 0,1900 | 1,35 | 14,15 |

- 1v3 **chưa đạt**. Cần ≥29% và EV vượt rõ đối thủ. Vòng 2 đạt 521/2.000, đối thủ trung bình −0,0633 EV. Chênh +0,2533 có khoảng 95% [−0,266, +0,772]. Dừng sau hai vòng.
- Heuristic **đạt theo nhánh EV**. Chưa đạt 42% nhưng chênh EV ghép cặp +0,915 [0,242, 1,588], cả hai tỷ lệ phạt giảm nhẹ về số đo. Chưa chứng minh mức giảm phạt có ý nghĩa thống kê. Hạng vòng 2 là 2,243 theo phép đo riêng.
- Vòng 2 đạt đồng thuận 58/100 (45–62%) và thắng ngay 300/300 (>95%) ở bộ divergence. Khoảng 95% tính theo xấp xỉ chuẩn trên chênh lệch trung bình mỗi bộ chia.
- **NOT TESTED** — 1v3 ở 900 vòng và bộ chia độc lập mới.

Tái lập trên 566cb0a bằng Python, Git và Cargo. Mask 8 là AI cũ, các bit 1/2/4 là P/T/R. Bỏ tham số round1 để dùng vòng 2. Cột diff95 so với ba đối thủ cùng bàn. Dòng vs control so với mask 8 trên cùng bộ chia.

```
python crates/tienlen-cli/paired.py heuristic 1000 160 8,0,1,2,3,4,5,6,7 round1
python crates/tienlen-cli/paired.py rank 1000 160 8,0,1,2,3,4,5,6,7 round1
python crates/tienlen-cli/paired.py rank 1000 160 5
python crates/tienlen-cli/paired.py heuristic 2000 160 8,5 round1
python crates/tienlen-cli/paired.py heuristic 2000 160 8,5
python crates/tienlen-cli/paired.py duel 2000 160 5 round1
python crates/tienlen-cli/paired.py duel 2000 160 5
cargo run --release -p tienlen-cli -- --divergence
```

## Số liệu lịch sử trước khi thay tiêu chí

## Phase 1 · e864542

**VERIFIED** — Đã biên dịch WASM và web. 21 kiểm thử Rust memory/WASM và 43 kiểm thử web đạt. Bộ lọc chỉ nhận câu T07 khi xác suất từ 10%. T06 so sánh hai mô hình có và không có lượt bỏ gần nhất. Mỗi mô hình dùng 100 mẫu. Cả hai dạng đều sử dụng lịch sử công khai qua BeliefModel.

**SIMULATED** — 8 bài Playwright Chromium/WebKit di động đạt, bao gồm ván xếp hạng L2 và ngân hàng 52 lá. Kiểm thử giao diện chưa bao phủ đủ 9 dạng trên iPhone thật.

| Chỉ số | Bản cũ | Phase 1 | Mục tiêu |
|---|---:|---:|---:|
| Đoán mù theo đa số từng dạng nhị phân | 549/628 | 116/207 | <58% |
| T01–T02 tại L3 | — | 18/319 | ≤30% |
| T01–T02 tại L4 | — | 13/319 | ≤30% |
| T01–T02 tại L5 | — | 5/319 | ≤30% |

800 ván mỗi bản, cùng seed và hai chính sách đi bài. T05 là dạng nhị phân duy nhất ở bản mới. Tỷ lệ Có 56,04% đạt ngưỡng 58% nhưng còn cao hơn vùng mong muốn 45–55%. T09 chỉ xuất hiện 3 lần tại L5. Kiểm thử riêng kiểm tra mức chấp nhận 80%.

## Phase 2 · nhánh grandmaster-3-ai-lab

**SIMULATED** — Từng ô tỷ lệ thắng dùng 500 bộ chia × 4 vị trí, luật Đếm lá. Cùng mã đối thủ và seed. A thêm đánh giá nguy cơ và chính sách, B mở rộng thăm dò, C điều chỉnh bỏ đôi và gác cổng trong mô phỏng. Đơn vị phần trăm.

| Bản | Vòng cơ sở | Chương vs đánh thấp | Chương vs heuristic | Cóng Đan / Chương / An trước heuristic |
|---|---:|---:|---:|---|
| Đối chứng | 160 | 53,25 | 36,65 | 3,45 / 3,50 / 3,80 |
| A | 160 | 53,25 | 35,85 | 3,45 / 3,40 / 3,65 |
| B | 160 | 55,70 | 36,10 | 3,45 / 3,50 / 3,65 |
| C | 160 | 53,90 | 37,15 | 3,40 / 3,45 / 3,70 |
| B | 900 | 56,15 | 38,20 | 3,40 / 3,45 / 3,70 |
| Đối chứng | 900 | 56,15 | 36,65 | 3,50 / 3,45 / 3,70 |
| C | 900 | 56,85 | 38,65 | 3,45 / 3,50 / 3,70 |

**Kết quả** — Chưa đạt hai mốc >75% và >68%. Không tái hiện được tỷ lệ 53% heuristic trong tài liệu cũ. Các số liệu cóng là tỷ lệ trên toàn bộ ván trước nhóm heuristic, chưa có định nghĩa chuẩn cho tập bài xấu và chưa chứng minh mức giảm rõ rệt.

| Phép đo ở 900 vòng | A | B | C | Yêu cầu |
|---|---:|---:|---:|---:|
| Cả ba chọn giống nhau | 59/100 | 56/100 | 52/100 | 45–62% |
| Đánh hết tay ngay khi có thể | 300/300 | 300/300 | 300/300 | >95% |

Bộ phân hóa lấy thế có người còn 1–5 lá, ít nhất hai nước có từ 5 lần thăm, hai giá trị EV cao nhất lệch dưới 0,6 theo Chương. Mẫu được chọn lại theo mỗi phiên bản nên chỉ so từng phiên bản với ngưỡng. Nhóm thắng ngay gồm 100 tình huống × ba bot, chưa bao phủ mọi chuỗi ép thắng nhiều lượt.

**NOT TESTED** — Độ sâu tăng 3–4 lần, khả năng bảo toàn toàn bộ nước thắng nhiều bước và hiệu năng trên iPhone thật. Mức thưởng/phạt ở mô phỏng vẫn có thể làm thay đổi nước đi khi EV cách xa nhau. Không phát hành AI thử nghiệm. Không chạy Phase 3–4 khi chưa đạt điều kiện Phase 2.

## Tái lập

- Nhánh grandmaster-3 tại e864542 chứa Phase 1 và WASM tương ứng. Chạy node web/e2e/tactical-gate.mjs từ gốc dự án.
- Nhánh grandmaster-3-ai-lab tại ee39d5a là đối chứng có CLI kiểm định. Bản C ở 308dcd5 chỉ dùng để kiểm thử native, chưa thay thế WASM.
- Dùng cargo run --release -p tienlen-cli -- --strength cho cấu hình cũ và thêm --master cho 900 vòng. Thay --strength bằng --divergence để đo độ phân hóa.
