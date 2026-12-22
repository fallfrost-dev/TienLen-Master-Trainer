# Grandmaster Trainer 3.0 · Kết quả nghiệm thu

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
