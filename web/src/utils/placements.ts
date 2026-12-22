import type { PlayerId, PublicEvent } from '../types/protocol.ts';

export const places = ['Nhất', 'Nhì', 'Ba', 'Bét'] as const;

// A normal ranked finish emits only three PlayerFinished events. Never
// manufacture runners-up for a count-cards game or an instant win.
export function finishOrder(events: readonly PublicEvent[]): PlayerId[] {
  const order: PlayerId[] = [];
  for (const event of events) {
    if (event.type === 'PlayerFinished' && event.placement === order.length + 1 &&
        !order.includes(event.player)) order.push(event.player);
  }
  if (order.length !== 3) return [];
  return order.concat(([0, 1, 2, 3] as PlayerId[]).filter(id => !order.includes(id)));
}
