import type { Action, CardId, Combo } from '../types/protocol.ts';
import { maskHasCard, maskToCards } from './cards.ts';

// The worker already enforces the opening card, response and cut rules.
// Rank only the choices it returned. Surface one of each size/kind before
// cycling through suit variants so even a large straight list stays usable.
export function smartChoices(actions: readonly Action[], anchor: CardId, responding: boolean) {
  const groups = new Map<string, Combo[]>();
  for (const action of actions) {
    if (action.type !== 'Play' || !maskHasCard(action.combo.mask, anchor)) continue;
    const combo = action.combo;
    const key = combo.kind.type + maskToCards(combo.mask).length;
    const group = groups.get(key) ?? [];
    group.push(combo);
    groups.set(key, group);
  }
  return [...groups.values()]
    .flatMap(group => group
      .sort((a, b) => a.highCard - b.highCard || a.mask - b.mask)
      .map((combo, variant) => ({ combo, variant, cards: maskToCards(combo.mask) })))
    .sort((a, b) => a.variant - b.variant ||
      (responding ? a.cards.length - b.cards.length : b.cards.length - a.cards.length) ||
      a.combo.highCard - b.combo.highCard);
}
