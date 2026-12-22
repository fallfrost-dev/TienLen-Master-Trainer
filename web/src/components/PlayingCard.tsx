import React from 'react';
import './deck.css';
import {
  CardId,
  OpponentCardDisplay,
  Suit,
} from '../types/protocol.ts';
import {
  cardRank,
  cardSuit,
  formatCardAriaLabel,
  isRedSuit,
  RANK_LABELS,
} from '../utils/cards.ts';

export interface SuitIconProps {
  suit: Suit;
  size?: number;
  className?: string;
}

/**
 * Crisp inline vector pips for ♠ ♣ ♦ ♥ (zero font-glyph fallback drift across OSes).
 */
export const SuitIcon: React.FC<SuitIconProps> = ({
  suit,
  size = 12,
  className,
}) => {
  switch (suit) {
    case 0: // ♠ Spades
      return (
        <svg
          width={size}
          height={size}
          viewBox="0 0 24 24"
          fill="currentColor"
          aria-hidden="true"
          className={className}
        >
          <path d="M12 2C9 6.5 4 10 4 14.2a4.5 4.5 0 0 0 7.1 3.6c-.2 1.6-.9 3-2.1 4.2h6c-1.2-1.2-1.9-2.6-2.1-4.2A4.5 4.5 0 0 0 20 14.2C20 10 15 6.5 12 2z" />
        </svg>
      );
    case 1: // ♣ Clubs
      return (
        <svg
          width={size}
          height={size}
          viewBox="0 0 24 24"
          fill="currentColor"
          aria-hidden="true"
          className={className}
        >
          <path d="M12 2.5a4.2 4.2 0 0 0-3.7 6.2 4.3 4.3 0 1 0 2.3 7.7c-.2 1.8-.9 3.4-2.1 4.6h7c-1.2-1.2-1.9-2.8-2.1-4.6a4.3 4.3 0 1 0 2.3-7.7A4.2 4.2 0 0 0 12 2.5z" />
        </svg>
      );
    case 2: // ♦ Diamonds
      return (
        <svg
          width={size}
          height={size}
          viewBox="0 0 24 24"
          fill="currentColor"
          aria-hidden="true"
          className={className}
        >
          <path d="M12 2.5L20 12l-8 9.5L4 12 12 2.5z" />
        </svg>
      );
    case 3: // ♥ Hearts
      return (
        <svg
          width={size}
          height={size}
          viewBox="0 0 24 24"
          fill="currentColor"
          aria-hidden="true"
          className={className}
        >
          <path d="M12 21.2l-1.3-1.2C5.4 15.2 2.5 12.4 2.5 8.6A5.1 5.1 0 0 1 7.6 3.5c1.8 0 3.4.9 4.4 2.3 1-1.4 2.6-2.3 4.4-2.3a5.1 5.1 0 0 1 5.1 5.1c0 3.8-2.9 6.6-8.2 11.4L12 21.2z" />
        </svg>
      );
  }
};

// Coordinates in a 100 x 140 card. Keep the upper left and lower right
// lanes free for the indexes, including the two-digit ten.
type Point = [number, number];
const pair = (y: number): Point[] => [[39, y], [61, y]];
const ends = [...pair(24), ...pair(116)];
const six = [...ends, ...pair(70)];
const eight = [...ends, ...pair(55), ...pair(85)];
const pips: Record<string, Point[]> = {
  A: [[50, 70]],
  2: [[50, 30], [50, 110]],
  3: [[50, 26], [50, 70], [50, 114]],
  4: ends,
  5: [...ends, [50, 70]],
  6: six,
  7: [...six, [50, 47]],
  8: [...six, [50, 47], [50, 93]],
  9: [...eight, [50, 70]],
  10: [...eight, [50, 39], [50, 101]],
};

function Court({ rank }: { rank: string }) {
  return <g fill="currentColor">
    <path d="M50 16L70 49V91L50 124 30 91V49Z" fill="none" stroke="#b48b4d" strokeWidth="2"/>
    <path d="M50 27L65 51V89L50 113 35 89V51Z" opacity=".08"/>
    {rank === 'J' ? (
      <g transform="rotate(26 50 70)">
        <path d="M50 35L56 49 53 82H47L44 49ZM47 85H53V99H47Z"/>
        <path stroke="#b48b4d" strokeWidth="5" d="M36 82H64M45 100H55"/>
      </g>
    ) : rank === 'Q' ? (
      <g>
        {[0, 60, 120].map(angle =>
          <ellipse key={angle} cx="50" cy="70" rx="10" ry="25" transform={`rotate(${angle} 50 70)`}/>
        )}
        <circle cx="50" cy="70" r="10" fill="#c99b4f"/>
        <circle cx="50" cy="70" r="5" fill="#fff4d6"/>
      </g>
    ) : (
      <g>
        <path d="M30 81L21 50 40 65 50 42 60 65 79 50 70 81Z"/>
        <path d="M29 85H71V92H29ZM45 71L50 64 55 71 50 78Z" fill="#bd914b"/>
      </g>
    )}
  </g>;
}

const CardFace = React.memo(function CardFace({ rank, suit }: { rank: string; suit: Suit }) {
  const size = rank === 'A' ? 52 : Number(rank) <= 3 ? 30 : 21;
  return (
    <svg className={pips[rank] ? 'number-face' : 'court-face'} width="100%" height="100%" viewBox="0 0 100 140" aria-hidden="true">
      {pips[rank]?.map(([x, y]) => (
        <g key={x + '-' + y} transform={`translate(${x} ${y}) rotate(${y > 70 ? 180 : 0}) translate(${-size/2} ${-size/2})`}>
          <SuitIcon suit={suit} size={size}/>
        </g>
      )) ?? <Court rank={rank}/>}
    </svg>
  );
});

export interface PlayingCardProps {
  cardId: CardId;
  selected?: boolean;
  interactive?: boolean;
  dimmed?: boolean;
  compact?: boolean;
  disabled?: boolean;
  onToggle?: (cardId: CardId) => void;
  onKeyNavigate?: (cardId: CardId, direction: -1 | 1) => void;
  className?: string;
}

export const PlayingCard: React.FC<PlayingCardProps> = ({
  cardId,
  selected = false,
  interactive = false,
  dimmed = false,
  compact = false,
  disabled = false,
  onToggle,
  onKeyNavigate,
  className = '',
}) => {
  const rank = cardRank(cardId);
  const suit = cardSuit(cardId);
  const red = isRedSuit(suit);
  const rankLabel = RANK_LABELS[rank] ?? '?';

  const classes = [
    'playing-card',
    red ? 'playing-card--red' : '',
    compact ? 'playing-card--compact' : '',
    interactive ? 'playing-card--interactive' : '',
    selected ? 'playing-card--selected' : '',
    dimmed ? 'playing-card--dimmed' : '',
    className,
  ]
    .filter(Boolean)
    .join(' ');

  const content = (
    <>
      <span className="playing-card__corner">
        <span className="playing-card__rank">{rankLabel}</span>
        <SuitIcon suit={suit} size={compact ? 9 : 11} />
      </span>
      <span className="playing-card__center">
        <CardFace suit={suit} rank={rankLabel} />
        {pips[rankLabel] && <span className="playing-card__pip"><SuitIcon suit={suit} size={20}/></span>}
      </span>
      <span
        className="playing-card__corner playing-card__corner--bottom"
        aria-hidden="true"
      >
        <span className="playing-card__rank">{rankLabel}</span>
        <SuitIcon suit={suit} size={compact ? 9 : 11} />
      </span>
    </>
  );

  if (!interactive) {
    return (
      <div
        className={classes}
        data-card-id={cardId}
        aria-label={formatCardAriaLabel(cardId)}
      >
        {content}
      </div>
    );
  }

  const handleKeyDown = (e: React.KeyboardEvent<HTMLButtonElement>) => {
    if (e.key === 'ArrowLeft' && onKeyNavigate) {
      e.preventDefault();
      onKeyNavigate(cardId, -1);
    } else if (e.key === 'ArrowRight' && onKeyNavigate) {
      e.preventDefault();
      onKeyNavigate(cardId, 1);
    }
  };

  return (
    <button
      type="button"
      className={classes}
      data-card-id={cardId}
      aria-pressed={selected}
      aria-label={`${formatCardAriaLabel(cardId)}${selected ? ', đã chọn' : ''}`}
      disabled={disabled}
      onClick={() => onToggle?.(cardId)}
      onKeyDown={handleKeyDown}
    >
      {content}
    </button>
  );
};

export interface OpponentCardStackProps {
  cardCount: number;
  displayMode: OpponentCardDisplay;
  showNumericCount: boolean;
  seatName: string;
}

export const OpponentCardStack: React.FC<OpponentCardStackProps> = ({
  cardCount,
  displayMode,
  showNumericCount,
  seatName,
}) => {
  if (cardCount <= 0) {
    return <span className="seat-finished-label">Hết bài</span>;
  }

  if (displayMode === 'BlankHiddenStack') {
    return (
      <div
        className="card-back-stack"
        data-display-mode="BlankHiddenStack"
        aria-label={`${seatName}: bài úp kín`}
      >
        <div className="card-back card-back--blank" aria-hidden="true" />
      </div>
    );
  }

  const visualBacks = Math.max(1, Math.min(13, cardCount));

  return (
    <div
      className="card-back-stack"
      data-display-mode="PhysicalStackOnly"
      aria-label={
        showNumericCount
          ? `${seatName}: còn ${cardCount} lá`
          : `${seatName}: xấp bài vật lý`
      }
    >
      <div className="card-back-stack__fans" aria-hidden="true">
        {Array.from({ length: visualBacks }).map((_, idx) => (
          <div key={idx} className="card-back card-back--stacked" />
        ))}
      </div>
      {showNumericCount ? (
        <span className="seat-card-count mono" data-testid="hud-card-counter">
          {cardCount}
        </span>
      ) : null}
    </div>
  );
};
