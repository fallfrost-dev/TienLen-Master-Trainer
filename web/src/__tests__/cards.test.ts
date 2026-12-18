import React from 'react';
import { render, screen, fireEvent } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { OpponentCardStack, PlayingCard } from '../components/PlayingCard.tsx';
import {
  classifySelectedCards,
  formatCardLabel,
  makeCardId,
} from '../utils/cards.ts';

describe('Tactile Card Classification & Component Tests', () => {
  it('classifies all 6 legal TLMN ComboKinds accurately', () => {
    // Single
    expect(classifySelectedCards([makeCardId(0, 0)])?.kind).toEqual({
      type: 'Single',
    });

    // Pair
    expect(
      classifySelectedCards([makeCardId(12, 0), makeCardId(12, 3)])?.kind,
    ).toEqual({ type: 'Pair' });

    // Triple
    expect(
      classifySelectedCards([
        makeCardId(7, 0),
        makeCardId(7, 1),
        makeCardId(7, 2),
      ])?.kind,
    ).toEqual({ type: 'Triple' });

    // Quad
    expect(
      classifySelectedCards([
        makeCardId(5, 0),
        makeCardId(5, 1),
        makeCardId(5, 2),
        makeCardId(5, 3),
      ])?.kind,
    ).toEqual({ type: 'Quad' });

    // Straight (3-4-5-6)
    const straight = classifySelectedCards([
      makeCardId(0, 1),
      makeCardId(1, 3),
      makeCardId(2, 0),
      makeCardId(3, 2),
    ]);
    expect(straight?.kind).toEqual({ type: 'Straight', len: 4 });
    expect(straight?.highCard).toBe(makeCardId(3, 2)); // 6♦

    // ConsecutivePairs (3 pairs: 99-1010-JJ)
    const threePairs = classifySelectedCards([
      makeCardId(6, 0),
      makeCardId(6, 2),
      makeCardId(7, 1),
      makeCardId(7, 3),
      makeCardId(8, 0),
      makeCardId(8, 1),
    ]);
    expect(threePairs?.kind).toEqual({ type: 'ConsecutivePairs', numPairs: 3 });
  });

  it('rejects forbidden TLMN structures (2 in Straight, 2-pairs, disjoint pairs)', () => {
    // A-2-3 forbidden
    expect(
      classifySelectedCards([
        makeCardId(11, 0),
        makeCardId(12, 1),
        makeCardId(0, 2),
      ]),
    ).toBeNull();

    // Q-K-A-2 forbidden
    expect(
      classifySelectedCards([
        makeCardId(9, 0),
        makeCardId(10, 1),
        makeCardId(11, 2),
        makeCardId(12, 3),
      ]),
    ).toBeNull();

    // 22-33-44 forbidden
    expect(
      classifySelectedCards([
        makeCardId(12, 0),
        makeCardId(12, 1),
        makeCardId(0, 0),
        makeCardId(0, 1),
        makeCardId(1, 0),
        makeCardId(1, 1),
      ]),
    ).toBeNull();

    // Only 2 consecutive pairs (33-44) forbidden
    expect(
      classifySelectedCards([
        makeCardId(0, 0),
        makeCardId(0, 1),
        makeCardId(1, 0),
        makeCardId(1, 1),
      ]),
    ).toBeNull();
  });

  it('renders interactive PlayingCard with ivory stock semantics, selection lift, and keyboard nav', () => {
    const onToggle = vi.fn();
    const onKeyNavigate = vi.fn();
    const twoHearts = makeCardId(12, 3); // 2♥

    expect(formatCardLabel(twoHearts)).toBe('2♥');

    render(
      React.createElement(PlayingCard, {
        cardId: twoHearts,
        interactive: true,
        selected: true,
        onToggle,
        onKeyNavigate,
      }),
    );

    const btn = screen.getByRole('button', { name: /2 Cơ, đã chọn/i });
    expect(btn).toHaveAttribute('aria-pressed', 'true');
    expect(btn).toHaveClass('playing-card--red', 'playing-card--selected');

    fireEvent.click(btn);
    expect(onToggle).toHaveBeenCalledWith(twoHearts);

    fireEvent.keyDown(btn, { key: 'ArrowRight' });
    expect(onKeyNavigate).toHaveBeenCalledWith(twoHearts, 1);
  });

  it('renders OpponentCardStack without numeric counter badge in PhysicalStackOnly Combat mode and single blank in BlankHiddenStack', () => {
    const { rerender } = render(
      React.createElement(OpponentCardStack, {
        cardCount: 7,
        displayMode: 'PhysicalStackOnly',
        showNumericCount: false,
        seatName: 'Predator',
      }),
    );

    expect(screen.queryByTestId('hud-card-counter')).toBeNull();

    rerender(
      React.createElement(OpponentCardStack, {
        cardCount: 7,
        displayMode: 'BlankHiddenStack',
        showNumericCount: false,
        seatName: 'Predator',
      }),
    );

    expect(screen.getByLabelText(/bài úp kín/i)).toHaveAttribute(
      'data-display-mode',
      'BlankHiddenStack',
    );
  });
});
