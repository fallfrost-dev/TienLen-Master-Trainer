import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { TableArena } from '../components/TableArena.tsx';
import {
  ComboKind, createCombatHudContract, DEFAULT_RULE_CONFIG, HumanTableSnapshot,
} from '../types/protocol.ts';
import { maskFromCards } from '../utils/cards.ts';
import { smartChoices } from '../utils/smartSelect.ts';

const play = (kind: ComboKind, ids: number[]) => ({
  type: 'Play' as const, combo: { kind, mask: maskFromCards(ids), highCard: Math.max(...ids) },
});
const single = play({ type: 'Single' }, [4]);
const straight = play({ type: 'Straight', len: 3 }, [0, 4, 8]);
const hudContract = createCombatHudContract('CombatStandard');
const snapshot: HumanTableSnapshot = {
  humanSeat: 0, myHand: straight.combo.mask, legalActions: [single, straight],
  engineStatus: 'Active', hudContract, roundScores: null, fullDealHands: null,
  public: {
    config: DEFAULT_RULE_CONFIG, isFirstGame: false, startingPlayer: 0, currentTurn: 0,
    phase: 'Playing', handCounts: [3, 4, 5, 6], finishedOrder: [], playedCardsMask: 0,
    currentTrick: null, publicScoresDelta: [0, 0, 0, 0], eventHistory: [],
  },
};

function setup(smartSelect = true, inputLocked = false) {
  const submit = vi.fn();
  const { container } = render(
    <TableArena isActiveTab snapshot={snapshot} memoryLevel={2} assistanceMode="CombatStandard"
      hudContract={hudContract} probeActive={false} tableWasmStatus="ready" aiWasmStatus="ready"
      wasmError={null} lastError={null} lastProbeAck={null} onStartRound={vi.fn()}
      onSubmitAction={submit} smartSelect={smartSelect} inputLocked={inputLocked} />,
  );
  return {
    submit,
    tap: () => fireEvent.click(screen.getByRole('button', { name: /4 Bích/ })),
    selected: () => container.querySelectorAll('[aria-pressed="true"]').length,
  };
}

describe('Smart Select', () => {
  it('raises the whole 3-4-5 on tap, cycles, clears, undoes and waits for explicit play', () => {
    const { submit, tap, selected } = setup();
    tap();
    expect(selected()).toBe(3);
    fireEvent.click(screen.getByText(/Đổi/));
    expect(selected()).toBe(1);
    fireEvent.click(screen.getByText('Bỏ chọn'));
    expect(selected()).toBe(0);
    fireEvent.click(screen.getByText('Hoàn tác'));
    expect(selected()).toBe(1);
    fireEvent.click(screen.getByText('Hoàn tác'));
    expect(selected()).toBe(3);
    expect(submit).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: /Đánh bài/ }));
    expect(submit.mock.calls[0]?.[0]).toBe(straight);
  });

  it('keeps exact taps manual when disabled', () => {
    const { tap, selected } = setup(false);
    tap();
    expect(selected()).toBe(1);
    tap();
    expect(selected()).toBe(0);
  });

  it('blocks selection and shortcuts during playback', () => {
    const { tap, selected, submit } = setup(true, true);
    tap();
    fireEvent.keyDown(window, { code: 'Space' });
    expect(selected()).toBe(0);
    expect(submit).not.toHaveBeenCalled();
  });

  it('cycles all legal families including high bits and excludes unrelated actions', () => {
    const options = [
      play({ type: 'Pair' }, [44, 45]), play({ type: 'Triple' }, [44, 45, 46]),
      play({ type: 'Quad' }, [44, 45, 46, 47]),
      play({ type: 'ConsecutivePairs', numPairs: 3 }, [36, 37, 40, 41, 44, 45]),
      play({ type: 'ConsecutivePairs', numPairs: 4 }, [32, 33, 36, 37, 40, 41, 44, 45]),
    ];
    const choices = smartChoices([...options, straight, { type: 'Pass' }], 44, false);
    expect(choices.map(c => c.combo)).toEqual(options.map(a => a.combo).reverse());
    expect(smartChoices([options[2]!, options[0]!], 44, true)[0]?.combo).toBe(options[0]!.combo);
    expect(smartChoices([straight], 44, true)).toHaveLength(0);
  });
});
