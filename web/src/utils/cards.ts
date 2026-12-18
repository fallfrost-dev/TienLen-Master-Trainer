import {
  CardId,
  CardMask,
  Combo,
  ComboKind,
  FULL_DECK_MASK,
  Rank,
  Suit,
} from '../types/protocol.ts';

export const RANK_LABELS: readonly string[] = [
  '3',
  '4',
  '5',
  '6',
  '7',
  '8',
  '9',
  '10',
  'J',
  'Q',
  'K',
  'A',
  '2',
];

export const SUIT_SYMBOLS: readonly string[] = ['♠', '♣', '♦', '♥'];
export const SUIT_NAMES_VI: readonly string[] = ['Bích', 'Chuồn', 'Rô', 'Cơ'];

export function cardRank(cardId: CardId): Rank {
  return (cardId >> 2) as Rank;
}

export function cardSuit(cardId: CardId): Suit {
  return (cardId & 3) as Suit;
}

export function makeCardId(rank: Rank, suit: Suit): CardId {
  return rank * 4 + suit;
}

export function isRedSuit(suit: Suit): boolean {
  return suit === 2 || suit === 3;
}

export function isRedCard(cardId: CardId): boolean {
  return isRedSuit(cardSuit(cardId));
}

export function formatCardLabel(cardId: CardId): string {
  const rank = RANK_LABELS[cardRank(cardId)] ?? '?';
  const suit = SUIT_SYMBOLS[cardSuit(cardId)] ?? '?';
  return `${rank}${suit}`;
}

export function formatCardAriaLabel(cardId: CardId): string {
  const rank = RANK_LABELS[cardRank(cardId)] ?? '?';
  const suitVi = SUIT_NAMES_VI[cardSuit(cardId)] ?? '?';
  return `${rank} ${suitVi}`;
}

// ----------------------------------------------------------------------------
// 52-bit BigInt-backed Bitmask Operations (lossless across bits 0..51)
// ----------------------------------------------------------------------------

export function maskHasCard(mask: CardMask, cardId: CardId): boolean {
  if (cardId < 0 || cardId >= 52) return false;
  return ((BigInt(mask) >> BigInt(cardId)) & 1n) === 1n;
}

export function maskFromCards(cards: readonly CardId[]): CardMask {
  let acc = 0n;
  for (const id of cards) {
    if (id >= 0 && id < 52) {
      acc |= 1n << BigInt(id);
    }
  }
  return Number(acc & BigInt(FULL_DECK_MASK));
}

export function maskToCards(mask: CardMask): CardId[] {
  const cards: CardId[] = [];
  const big = BigInt(mask);
  for (let id = 0; id < 52; id++) {
    if (((big >> BigInt(id)) & 1n) === 1n) {
      cards.push(id);
    }
  }
  return cards;
}

export function maskCount(mask: CardMask): number {
  let x = BigInt(mask) & BigInt(FULL_DECK_MASK);
  let count = 0;
  while (x > 0n) {
    x &= x - 1n;
    count++;
  }
  return count;
}

export function maskUnion(a: CardMask, b: CardMask): CardMask {
  return Number((BigInt(a) | BigInt(b)) & BigInt(FULL_DECK_MASK));
}

export function maskIntersect(a: CardMask, b: CardMask): CardMask {
  return Number(BigInt(a) & BigInt(b) & BigInt(FULL_DECK_MASK));
}

export function maskDifference(a: CardMask, b: CardMask): CardMask {
  return Number(BigInt(a) & ~BigInt(b) & BigInt(FULL_DECK_MASK));
}

export function maskHighCard(mask: CardMask): CardId {
  const big = BigInt(mask) & BigInt(FULL_DECK_MASK);
  if (big === 0n) return 0;
  for (let id = 51; id >= 0; id--) {
    if (((big >> BigInt(id)) & 1n) === 1n) {
      return id;
    }
  }
  return 0;
}

export function sortCardsAscending(cards: readonly CardId[]): CardId[] {
  return [...cards].sort((a, b) => a - b);
}

export function sortCardsBySuitThenRank(cards: readonly CardId[]): CardId[] {
  return [...cards].sort((a, b) => {
    const suitDiff = cardSuit(a) - cardSuit(b);
    return suitDiff !== 0 ? suitDiff : cardRank(a) - cardRank(b);
  });
}

// ----------------------------------------------------------------------------
// Pure Structural Combo Classifier (Client UI Selection Validation)
// Mirrors RULES_SPEC.md §3.1 exactly.
// ----------------------------------------------------------------------------

export function classifySelectedCards(selected: readonly CardId[]): Combo | null {
  if (selected.length === 0) return null;
  const unique = Array.from(new Set(selected)).sort((a, b) => a - b);
  if (unique.length !== selected.length) return null;
  for (const id of unique) {
    if (!Number.isInteger(id) || id < 0 || id >= 52) return null;
  }

  const count = unique.length;
  const mask = maskFromCards(unique);
  const highCard = unique[count - 1]!;

  if (count === 1) {
    return { kind: { type: 'Single' }, mask, highCard };
  }

  const rankCounts = new Array<number>(13).fill(0);
  for (const id of unique) {
    const r = cardRank(id);
    rankCounts[r] = (rankCounts[r] ?? 0) + 1;
  }

  const activeRanks: number[] = [];
  for (let r = 0; r < 13; r++) {
    if ((rankCounts[r] ?? 0) > 0) activeRanks.push(r);
  }

  // Same-rank combos: Pair, Triple, Quad
  if (activeRanks.length === 1) {
    if (count === 2) return { kind: { type: 'Pair' }, mask, highCard };
    if (count === 3) return { kind: { type: 'Triple' }, mask, highCard };
    if (count === 4) return { kind: { type: 'Quad' }, mask, highCard };
    return null;
  }

  // Rank 2 (12) is forbidden in Straights and ConsecutivePairs
  if ((rankCounts[12] ?? 0) > 0) {
    return null;
  }

  const minRank = activeRanks[0]!;
  const maxRank = activeRanks[activeRanks.length - 1]!;
  if (maxRank - minRank + 1 !== activeRanks.length) {
    return null;
  }

  // Straight: len in 3..=12, every active rank has count === 1
  if (count >= 3 && count <= 12 && activeRanks.length === count) {
    const allOnes = activeRanks.every((r) => rankCounts[r] === 1);
    if (allOnes) {
      return { kind: { type: 'Straight', len: count }, mask, highCard };
    }
  }

  // ConsecutivePairs: numPairs in 3..=6 (6, 8, 10, 12 cards), every active rank has count === 2
  if (count >= 6 && count % 2 === 0 && count <= 12) {
    const numPairs = count / 2;
    if (numPairs >= 3 && numPairs <= 6 && activeRanks.length === numPairs) {
      const allTwos = activeRanks.every((r) => rankCounts[r] === 2);
      if (allTwos) {
        return { kind: { type: 'ConsecutivePairs', numPairs }, mask, highCard };
      }
    }
  }

  return null;
}

export function formatComboKindVi(kind: ComboKind): string {
  switch (kind.type) {
    case 'Single':
      return 'Cóc';
    case 'Pair':
      return 'Đôi';
    case 'Triple':
      return 'Sám cô';
    case 'Quad':
      return 'Tứ quý';
    case 'Straight':
      return `Sảnh ${kind.len}`;
    case 'ConsecutivePairs':
      return `${kind.numPairs} Đôi thông`;
  }
}

export function formatComboLabel(combo: Combo): string {
  const cards = maskToCards(combo.mask).map(formatCardLabel).join(' ');
  return `${formatComboKindVi(combo.kind)} (${cards})`;
}
