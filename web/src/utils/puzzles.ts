import type {Action, ReviewTurn} from '../types/protocol.ts';
import {sanitizeAiView} from '../types/protocol.ts';
import {formatCardLabel, maskToCards} from './cards.ts';

export const topics = [
  'Gác cổng cửa dưới',
  'Đọc 2–3 lá cuối',
  'Né bẫy 3 đôi thông / Tứ quý',
  'Chạy cóng & Đè cóng',
  'Xả bài chốt về nhất',
  'Từ ván của bạn',
];

export interface Puzzle {
  hand: string;
  prompt: string;
  answer: string;
  options: string[];
  explanation: string;
  table?: string;
}

// These are authored choices in a given situation, not a legal-move generator.
function position(hand: string, prompt: string, answer: string, other: string,
                  explanation: string, table?: string): Puzzle {
  return {hand, prompt, answer, options: [answer, ...other.split('|')], explanation, table};
}

export const curated: Puzzle[][] = [
  [
    position('4♠ 6♦ 6♥ J♣', 'Đan ngồi ngay sau bạn và còn một lá. Mở gì để Đan chắc chắn không theo được?',
      '6♦ 6♥', '4♠|J♣', 'Đan không thể đáp đôi bằng một lá. Cả hai nước lẻ đều có thể cho Đan về.'),
    position('5♣ 7♥ 8♠ 9♦ K♣', 'Chương còn hai lá. Chọn nước mở buộc Chương bỏ lượt mà vẫn giữ K.',
      '7♥ 8♠ 9♦', '5♣|K♣', 'Chương cần ba lá để đáp sảnh này. K vẫn còn để tranh cái sau đó.'),
    position('4♥ Q♣ A♥', 'Đan còn một lá. Cả bốn heo đã ra. Chặn thế nào để Đan không thể về ngay?',
      'A♥', 'Q♣|Bỏ lượt', 'Không còn heo nên A cơ là lá lẻ cao nhất. Q chuồn vẫn có thể bị đè.', 'J♦'),
    position('3♦ 8♣ 8♥ J♠ J♦', 'Đan còn một lá. Mở đôi thấp nhất để khóa Đan và giữ đôi mạnh.',
      '8♣ 8♥', 'J♠ J♦|3♦', 'Cả hai đôi đều khóa được Đan. Đôi J còn lại có thể chặn nhiều đôi hơn.'),
    position('6♠ 9♣ 9♦ 9♥ A♠', 'An còn hai lá và chưa bỏ lượt. Mở nước nào khiến An không thể đè?',
      '9♣ 9♦ 9♥', '9♣ 9♦|A♠', 'An có thể có đôi hoặc lá lẻ lớn, nhưng không thể còn sám.'),
    position('5♦ 10♣ K♥ 2♥', 'Đan còn một lá, hai người kia mỗi người còn ba lá và đã bỏ vòng này. Chặn bằng gì để chắc chắn lấy cái?',
      '2♥', 'K♥|Bỏ lượt', 'Heo cơ lớn nhất. Với một lá, Đan cũng không thể có hàng để chặt.', 'Q♠'),
  ],
  [
    position('3♥ 8♠ 8♣ Q♦ 2♦', 'Đan còn hai lá. Nếu đó là đôi K, nước mở nào có thể giúp Đan về ngay?',
      '8♠ 8♣', '3♥|Q♦', 'Đôi K có thể chặn đôi 8 trong một lượt. Theo lá lẻ thì Đan vẫn còn một lá.'),
    position('4♣ 5♥ 6♦ 9♠ 9♥', 'An còn ba lá. Nếu An giữ sảnh 8–9–10, mở gì có thể làm bạn thua ngay?',
      '4♣ 5♥ 6♦', '9♠ 9♥|4♣', 'Sảnh tới 10 đè được sảnh tới 6. Đây chỉ là một giả thiết về ba lá cuối.'),
    position('6♦ 7♣ 8♠ 9♠ 9♦', 'Đan còn ba lá. Nếu cả ba đều là Q, mở gì buộc Đan bỏ lượt?',
      '6♦ 7♣ 8♠', '9♠ 9♦|7♣', 'Ba Q có thể tách lẻ hoặc đôi, nhưng không ghép thành sảnh.'),
    position('5♠ 5♣ 10♦ Q♥ A♦', 'Chương còn hai lá. Nếu đó là A cơ và 2 bích, mở gì để Chương không theo được?',
      '5♠ 5♣', 'Q♥|A♦', 'Hai lá khác hạng không thể tạo đôi. Không cần biết chất của chúng.'),
    position('3♥ 4♣ 5♦ 6♠ A♣', 'Đan còn ba lá. Bạn chưa biết dạng bài. Mở gì để Đan chắc chắn không đáp được?',
      '3♥ 4♣ 5♦ 6♠', '3♥ 4♣ 5♦|A♣', 'Sảnh phải cùng độ dài. Ba lá không đủ chặn sảnh bốn.'),
    position('4♣ 4♦ 7♣ 7♥ K♦', 'An còn hai lá. Nếu An giữ đôi 6, mở đôi nào khiến An phải bỏ?',
      '7♣ 7♥', '4♣ 4♦|K♦', 'Đôi 6 đè được đôi 4 nhưng không thắng đôi 7.'),
  ],
  [
    position('5♣ A♠ 2♣', 'Đan còn sáu lá, chưa loại trừ ba đôi thông. Chặn thấp nhất mà không đưa heo ra?',
      'A♠', '2♣|Bỏ lượt', 'A bích đã vượt K. Ba đôi thông có thể chặt heo lẻ, không chặt được A.', 'K♥'),
    position('6♥ K♣ K♦ 2♠ 2♥', 'An còn bốn lá, có thể là tứ quý. Chặn đôi Q bằng gì để né tứ quý?',
      'K♣ K♦', '2♠ 2♥|Bỏ lượt', 'Đôi K đủ thắng. Tứ quý có thể chặt đôi heo nhưng không chặt đôi K.', 'Q♠ Q♦'),
    position('4♥ J♦ Q♣ K♠ 2♦', 'Chương còn sáu lá. Mở gì để xả nhiều nhất mà tránh đưa heo lẻ cho ba đôi thông?',
      'J♦ Q♣ K♠', '2♦|4♥', 'Sảnh xả ba lá. Đối thủ có thể đáp bằng sảnh cao hơn, nhưng không thể chặt sảnh bằng hàng.'),
    position('7♦ 9♥ A♦ 2♥', 'Mỗi đối thủ còn nhiều nhất ba lá. Nước nào chắc chắn lấy cái?',
      '2♥', 'A♦|9♥', 'Không ai đủ bốn lá cho tứ quý hoặc sáu lá cho ba đôi thông. Heo cơ không bị lá lẻ nào đè.'),
    position('4♦ Q♥ A♣ 2♠', 'An có thể giữ tứ quý. Lá thấp nhất nào vừa đủ chặn, vừa không bị tứ quý chặt?',
      'Q♥', 'A♣|2♠', 'Q cơ thắng Q rô nhờ chất. Bạn giữ cả A và heo để đánh sau.', 'Q♦'),
    position('3♣ 7♠ 7♥ 2♠ 2♣', 'Đan còn sáu lá, Chương và An đều dưới bốn. Giả sử đã loại trừ tứ quý, mở gì để xả cả hai heo an toàn trước ba đôi thông?',
      '2♠ 2♣', '2♣|7♠ 7♥', 'Ba đôi thông chỉ chặt heo lẻ. Không ai đủ tám lá cho bốn đôi thông. Đôi heo đỏ vẫn có thể đè.'),
  ],
  [
    position('3♣ 4♦ 6♠ 6♥ 7♣ 8♥ 9♦ J♠ Q♦ K♣ K♥ A♦ 2♠',
      'Bạn chưa ra lá nào. An còn một lá. Chạy cóng bằng lá thấp nhất có thể.',
      'J♠', 'Q♦|Bỏ lượt', 'J bích đã đủ đè 10. Ra được một lá là hết nguy cơ cóng.', '10♥'),
    position('3♥ 4♣ 4♦ 5♣ 6♣ 7♣ 9♥ 10♠ J♣ Q♥ K♠ A♠ 2♥',
      'Còn nguyên 13 lá, bạn có thể chặn bằng lá nào để chạy cóng ngay?',
      '2♥', 'Bỏ lượt', 'A bích thấp hơn A cơ. Chỉ còn heo cơ đủ lớn để chặn.', 'A♥'),
    position('5♠ 5♦ 10♠ 10♥ 2♥', 'Đan chưa ra lá nào. Mọi heo khác đã ra. Mở gì để Đan không thể chặn bằng lá lẻ lớn hơn?',
      '2♥', '5♦|10♥', 'Heo cơ buộc Đan phải có hàng nếu muốn chặt. Nguy cơ bị chặt vẫn còn.'),
    position('3♦ 4♠ 5♣ 6♥ 7♠ 8♣ 8♦ 9♥ 10♣ J♠ Q♠ A♣ A♥',
      'Bạn chưa đánh lá nào. Chạy cóng bằng đôi nhỏ nhất có thể.',
      '8♣ 8♦', 'A♣ A♥|Bỏ lượt', 'Đôi 8 đè đôi 7 và giữ đôi A để cướp cái về sau.', '7♣ 7♥'),
    position('9♦ 10♣ J♥', 'An còn nguyên 13 lá. Bạn được mở vòng. Chọn nước kết thúc ván Đếm lá ngay.',
      '9♦ 10♣ J♥', '9♦|J♥', 'Hết bài ngay bằng sảnh khiến An cóng. Tách lẻ cho An thêm cơ hội chạy.'),
    position('4♣ 5♠ 6♥ 7♥ 8♣ 9♦ 10♦ J♥ Q♣ K♣ A♦ A♥ 2♦',
      'Bạn còn 13 lá. Chặn sảnh bằng ba lá thấp nhất để chạy cóng.',
      '6♥ 7♥ 8♣', '7♥ 8♣ 9♦|Bỏ lượt', 'Sảnh tới 8 chuồn đè sảnh tới 8 bích nhờ chất. Sảnh tới 7 không đủ.', '6♣ 7♣ 8♠'),
  ],
  [
    position('5♣ 5♥ 7♦ 8♥ 9♠', 'Mở nước nào xả nhiều lá nhất mà vẫn còn một đôi để chốt?',
      '7♦ 8♥ 9♠', '5♣ 5♥|5♣', 'Sau sảnh, bạn chỉ còn đôi 5. Nếu lấy lại cái, có thể về ngay.'),
    position('6♦ 7♥ 8♣ 9♥ 10♣', 'Bạn đang có cái. Chọn nước về ngay.',
      '6♦ 7♥ 8♣ 9♥ 10♣', '6♦ 7♥ 8♣|9♥', 'Cả năm lá tạo thành một sảnh. Không cần tách thành hai lượt.'),
    position('J♠ J♣ J♦ K♥', 'Đã hết A và heo. Chặn bằng gì để giữ nguyên sám làm nước cuối?',
      'K♥', 'J♦|Bỏ lượt', 'K cơ cao nhất còn lại. Bạn lấy cái và có thể về bằng ba J.', '10♠'),
    position('8♠ 8♣ 9♦ 9♥ 10♠ 10♣', 'Bạn được mở vòng. Xả hết sáu lá bằng một nước.',
      '8♠ 8♣ 9♦ 9♥ 10♠ 10♣', '8♠ 9♥ 10♣|10♠ 10♣', 'Ba đôi liên tiếp có thể đánh cùng lúc khi bạn mở vòng.'),
    position('4♣ 5♠ 6♥ A♥', 'Cả bốn heo đã ra. Chặn bằng gì để lấy cái và chốt bằng sảnh?',
      'A♥', '6♥|Bỏ lượt', 'A cơ đứng cao nhất. Tách 6 cơ sẽ phá sảnh 4–5–6.', '5♦'),
    position('Q♣ Q♦ K♣ K♥', 'Còn hai đôi. Chặn bằng đôi nhỏ nhất để giữ đôi mạnh cho lượt cuối.',
      'Q♣ Q♦', 'K♣ K♥|Bỏ lượt', 'Đôi Q thắng đôi J. Đôi K có thể đè nhiều đôi hơn đôi Q khi bạn cần chốt.', 'J♠ J♥'),
  ],
];

export const puzzleKey = 'tienlen.blunders.v1';

function label(a: Action) {
  if (a.type === 'Pass') return 'Bỏ lượt';
  if (a.type === 'DeclineCutWindow') return 'Không chặt';
  return maskToCards(a.combo.mask).map(formatCardLabel).join(' ');
}

function stored(): ReviewTurn[] {
  const data: unknown = JSON.parse(localStorage.getItem(puzzleKey) ?? '[]');
  if (!Array.isArray(data)) throw new Error('Kho thế bài không hợp lệ');
  return data;
}

export function saveBlunders(turns: ReviewTurn[]): boolean {
  const newTurns = turns.filter(t => t.severity === 'Blunder');
  if (!newTurns.length) return true;
  try {
    const unique = new Map<string, ReviewTurn>();
    for (const t of [...newTurns, ...stored()]) {
      const view = sanitizeAiView(t.view);
      const key = JSON.stringify([view, t.playerMove]);
      if (!unique.has(key)) unique.set(key, {...t, view});
    }
    localStorage.setItem(puzzleKey, JSON.stringify([...unique.values()]));
    window.dispatchEvent(new Event(puzzleKey));
    return true;
  } catch {
    return false;
  }
}

export function personalPuzzles(): Puzzle[] {
  try {
    return stored().map(t => {
      const {currentTrick, handCounts} = t.view.public;
      const answer = label(t.bestMove);
      const played = label(t.playerMove);
      const moves = [answer, played, ...t.view.legalActions.map(label)];
      return {
        hand: maskToCards(t.view.myHand).map(formatCardLabel).join(' '),
        prompt: 'Đan còn ' + handCounts[1] + ' lá, Chương ' + handCounts[2] + ', An ' +
          handCounts[3] + '. Theo phân tích sau ván, nước nào có kỳ vọng cao nhất?',
        table: currentTrick && label({type: 'Play', combo: currentTrick.combo}) || undefined,
        options: [...new Set(moves)].slice(0, 4),
        answer,
        explanation: 'Bạn đã chọn “' + played + '”. Máy ước tính “' + answer +
          '” tốt hơn khoảng ' + t.evLoss.toFixed(2).replace('.', ',') + ' điểm.',
      };
    });
  } catch {
    return [];
  }
}
