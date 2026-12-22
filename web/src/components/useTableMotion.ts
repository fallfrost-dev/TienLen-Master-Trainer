import { useCallback, useLayoutEffect, useRef } from 'react';
import type { MotionPhase, TurnEvent } from '../workers/useEngineBridge.ts';
import type { Cue } from '../utils/useFeedback.ts';

export interface TableMotion {
  motion?: boolean;
  phase?: MotionPhase;
  visible?: boolean;
  finishMotion?: () => void;
  cue?: (kind: Cue) => void;
}

const easing = 'cubic-bezier(.2,.74,.23,1)';
function offset(from: DOMRect, to: DOMRect, scale: number, tilt: number) {
  const x = from.left - to.left + (from.width - to.width) / 2;
  const y = from.top - to.top + (from.height - to.height) / 2;
  return `translate3d(${x}px,${y}px,0) rotate(${tilt}deg) scale(${scale})`;
}

export function useTableMotion(
  { motion, phase, visible, finishMotion, cue }: TableMotion,
  event: TurnEvent | null | undefined, handKey: string, mask?: number,
) {
  const stage = useRef<HTMLDivElement>(null);
  const sources = useRef(new Map<string, DOMRect>());
  const oldHand = useRef(new Map<string, DOMRect>());
  const previous = useRef<{ node: HTMLElement; box: DOMRect; mask: number } | null>(null);
  const sounded = useRef<TurnEvent | null>(null);

  const captureHand = useCallback(() => {
    sources.current.clear();
    stage.current?.querySelectorAll<HTMLElement>('.human-hand button').forEach(card => {
      sources.current.set(card.dataset.cardId!, card.getBoundingClientRect());
    });
  }, []);

  // Batch layout reads before starting compositor-only animations.
  useLayoutEffect(() => {
    const slots = stage.current?.querySelectorAll<HTMLElement>('.human-hand__slot');
    if (!slots || !motion) return;
    const before = oldHand.current;
    const next = new Map<string, DOMRect>();
    const moves = Array.from(slots, slot => {
      const key = slot.firstElementChild!.getAttribute('data-card-id')!;
      const box = slot.getBoundingClientRect();
      next.set(key, box);
      return { slot, box, old: before.get(key), transform: getComputedStyle(slot).transform };
    });
    oldHand.current = next;
    const animations: Animation[] = [];
    for (const { slot, box, old, transform } of moves) {
      if (!old || !slot.animate || Math.abs(old.x - box.x) + Math.abs(old.y - box.y) < 1) continue;
      const end = transform === 'none' ? '' : transform;
      animations.push(slot.animate([
        { transform: offset(old, box, 1, 0) + ' ' + end }, { transform: end || 'none' },
      ], { duration: 270, easing }));
    }
    return () => animations.forEach(anim => anim.cancel());
  }, [handKey, motion]);

  useLayoutEffect(() => {
    const root = stage.current;
    if (!root || !visible) return;
    const pile = root.querySelector<HTMLElement>('.center-trick__cards');
    const prior = previous.current;
    const old = prior && mask !== prior.mask ? prior : null;
    if (pile && mask && motion && (old || !prior)) previous.current = { node: pile.cloneNode(true) as HTMLElement,
      box: pile.getBoundingClientRect(), mask };
    else if (!mask || !motion || phase === 'collect') previous.current = null;

    if (event?.type === 'ComboPlayed' && sounded.current !== event) {
      sounded.current = event;
      cue?.('play');
    }
    if (!motion || !phase || phase === 'hold') return;
    if (!root.animate) { finishMotion?.(); return; }
    const center = root.querySelector<HTMLElement>('.center-trick')!;
    const box = center.getBoundingClientRect();
    const cards = Array.from(pile?.children ?? []) as HTMLElement[];
    const targets = cards.map(card => card.getBoundingClientRect());
    const animations: Animation[] = [];
    const ghosts: HTMLElement[] = [];
    const run = (node: HTMLElement, frames: Keyframe[], duration: number, delay = 0) => {
      animations.push(node.animate(frames, { duration, delay, easing, fill: 'both' }));
    };
    const ghost = (node: HTMLElement, rect: DOMRect) => {
      node.setAttribute('aria-hidden', 'true');
      node.classList.add('table-ghost');
      Object.assign(node.style, { left: rect.x+'px', top: rect.y+'px',
        width: rect.width+'px', height: rect.height+'px' });
      root.appendChild(node);
      ghosts.push(node);
    };

    if (phase === 'deal') {
      const hands = Array.from(root.querySelectorAll<HTMLElement>('.human-hand button'));
      const handsAt = hands.map(c => c.getBoundingClientRect());
      const seats = Array.from(root.querySelectorAll<HTMLElement>('.card-back-stack'));
      const stacks = seats.map(el => el.getBoundingClientRect());
      const back = root.querySelector<HTMLElement>('.card-back');
      if (back) {
        // Send backs in small packets, without any private hand data.
        const passes = root.closest('.app-shell--battery-saver') ? 1 : 3;
        for (let i = 0; i < passes * 4; i++) {
          const seat = i % 4;
          const to = seat < 3 ? stacks[seat] : handsAt[passes === 1 ? 6 : Math.floor(i / 4) * 5 + 1];
          if (!to) continue;
          const tile = document.createElement('div');
          tile.className = 'card-back card-back--stacked deal-back';
          const origin = new DOMRect(box.x + box.width/2 - 20, box.y + box.height/2 - 28, 40, 56);
          ghost(tile, origin);
          run(tile, [{ opacity: 1, transform: 'rotate(-9deg)' },
            { opacity: 1, offset: .75 }, { opacity: 0, transform: offset(to, origin, .68, 13) }],
            235, i * 31);
        }
      }
      hands.forEach((card, i) => run(card, [
        { opacity: 0, transform: 'translateY(-12px) scale(.94)' },
        { opacity: 1, transform: 'none' },
      ], 160, 195 + i * 19));
      seats.forEach((seat, i) => run(seat, [{ opacity: 0 }, { opacity: 1 }], 240, 120 + i * 32));
    } else if (phase === 'collect') {
      const winner = root.querySelector<HTMLElement>('[data-winner="true"]');
      const dest = (winner ?? root.querySelector('.opponent-seat--top')!).getBoundingClientRect();
      cards.forEach((card, i) => run(card, [{ opacity: 1, transform: 'none' },
        { opacity: 0, transform: offset(dest, targets[i]!, .42, 9) }], 235));
      if (root.dataset.terminal === 'true') {
        const hands = root.querySelectorAll<HTMLElement>('.human-hand, .card-back-stack');
        hands.forEach(el => run(el, [{opacity: 1}, {opacity: 0, transform:'translateY(-12px)'}], 245));
      }
    } else if (event?.type === 'ComboPlayed') {
      const seat = root.querySelector<HTMLElement>(`[data-seat="${event.player}"]`);
      const start = (seat?.querySelector('.card-back-stack') ?? seat ??
        root.querySelector('.human-hand')!).getBoundingClientRect();
      const tilt = [0, -13, 4, 13][event.player]!;
      if (old) {
        ghost(old.node, old.box);
        run(old.node, [{opacity: 1}, {opacity: 0, transform: 'translateY(-16px) scale(.89)'}], 205);
      }
      cards.forEach((card, i) => {
        const origin = event.player === 0 ? sources.current.get(card.dataset.cardId!) ?? start : start;
        run(card, [
          { transform: offset(origin, targets[i]!, event.player === 0 ? 1 : .58, tilt), opacity: .75 },
          { opacity: 1, offset: .3 }, { transform: 'none', opacity: 1 },
        ], 320, cards.length <= 3 ? i * 34 : 0);
      });
    } else {
      const label = center.querySelector<HTMLElement>('.center-trick__caption');
      if (label) run(label, [{ opacity: .2, transform: 'translateY(5px)' }, { opacity: 1 }], 150);
    }
    let cancelled = false;
    void Promise.allSettled(animations.map(a => a.finished)).then(() => {
      if (!cancelled) finishMotion?.();
    });
    return () => {
      cancelled = true;
      animations.forEach(a => a.cancel());
      ghosts.forEach(el => el.remove());
    };
  }, [event, phase, visible, motion, finishMotion, mask, cue]);
  return { stage, captureHand };
}
