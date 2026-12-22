import {afterEach, expect, it} from 'vitest';
import {cleanup, fireEvent, render, screen} from '@testing-library/react';
import {Puzzles} from '../components/Puzzles.tsx';
import {curated, personalPuzzles, puzzleKey, saveBlunders} from '../utils/puzzles.ts';
import {classifySelectedCards, formatCardLabel, maskFromCards} from '../utils/cards.ts';
import {DEFAULT_RULE_CONFIG, type Action, type ReviewTurn} from '../types/protocol.ts';

afterEach(() => { cleanup(); localStorage.clear(); });

const labels = Array.from({length: 52}, (_, i) => formatCardLabel(i));
function ids(text: string) {
  return text.split(' ').map(card => labels.indexOf(card));
}

it('contains six distinct playable situations in each theme with legal same-kind replies', () => {
  expect(curated.map(group => group.length)).toEqual([6,6,6,6,6]);
  expect(new Set(curated.flat().map(p => p.hand)).size).toBe(30);
  for (const p of curated.flat()) {
    const hand = ids(p.hand);
    const table = p.table ? ids(p.table) : [];
    expect(new Set([...hand,...table]).size).toBe(hand.length + table.length);
    expect(hand.length).toBeLessThanOrEqual(13);
    expect([...hand,...table]).not.toContain(-1);
    expect(p.options).toContain(p.answer);
    expect(new Set(p.options).size).toBeGreaterThanOrEqual(2);
    for (const move of p.options) {
      if (move === 'Bỏ lượt') { expect(p.table).toBeTruthy(); continue; }
      expect(hand).toEqual(expect.arrayContaining(ids(move)));
      const combo = classifySelectedCards(ids(move));
      expect(combo).not.toBeNull();
      if (table.length) {
        const previous = classifySelectedCards(table)!;
        expect(combo!.kind).toEqual(previous.kind);
        expect(combo!.highCard).toBeGreaterThan(previous.highCard);
      }
    }
  }
});

it('explains only after choosing and resets on navigation', () => {
  render(<Puzzles/>);
  const first = curated[0]![0]!;
  expect(screen.getByRole('status')).toBeEmptyDOMElement();
  fireEvent.click(screen.getByText(first.answer));
  expect(screen.getByRole('status')).toHaveTextContent(first.explanation);
  fireEvent.click(screen.getByText('Thế tiếp theo'));
  expect(screen.getByRole('status')).toBeEmptyDOMElement();
  expect(screen.getByText(curated[0]![1]!.prompt)).toBeInTheDocument();
});

it('persists only distinct public blunders, then offers a playable comparison', () => {
  const bestMove: Action = {type:'Play', combo: classifySelectedCards([11])!};
  const playerMove: Action = {type:'Play', combo: classifySelectedCards([13])!};
  const turn: ReviewTurn = {
    bestMove, playerMove, turnIndex: 1, evLoss: 2.1, severity:'Blunder', reasons:[],
    deep: true, winProbBefore: 0.4, winProbAfter: 0.2,
    view: {
      viewer:0, myHand:maskFromCards([11,13]), legalActions:[playerMove,bestMove],
      public:{
        config:DEFAULT_RULE_CONFIG, isFirstGame:false, startingPlayer:0,currentTurn:0,
        phase:'Playing',handCounts:[2,4,5,6],finishedOrder:[],playedCardsMask:0,
        currentTrick:null,publicScoresDelta:[0,0,0,0],eventHistory:[]
      }
    }
  };
  Object.assign(turn.view,{hiddenHands:[42]});
  expect(saveBlunders([{...turn,severity:'Mistake'}, turn])).toBe(true);
  saveBlunders([turn]);
  expect(localStorage.getItem(puzzleKey)).not.toContain('hiddenHands');
  expect(personalPuzzles()).toHaveLength(1);
  render(<Puzzles/>);
  fireEvent.change(screen.getByLabelText('Chủ đề thế bài'), {target:{value:'5'}});
  fireEvent.click(screen.getByRole('button',{name:'6♣'}));
  expect(screen.getByRole('status')).toHaveTextContent('Nên chọn 5♥');
  expect(screen.getByRole('status')).toHaveTextContent('2,10 điểm');
  localStorage.setItem(puzzleKey, 'bad json');
  expect(saveBlunders([turn])).toBe(false);
  expect(localStorage.getItem(puzzleKey)).toBe('bad json');
});
