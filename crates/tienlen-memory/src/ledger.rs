use tienlen_core::{
    card_id, rank_of, suit_of, CardMask, Combo, ComboKind, PlayerId, PublicEvent,
    PublicObservation, FULL_DECK_MASK,
};

/// Strictly legal observation inputs to the live memory engine during a round.
///
/// INVARIANT: Contains ZERO private opponent card bits.
#[derive(Clone, Copy, Debug)]
pub struct LiveMemoryInput<'a> {
    pub human_seat: PlayerId,
    pub my_hand: CardMask,
    pub public: &'a PublicObservation,
    pub now_ms: u64,
}

/// Publicly observed bomb play (`Quad` or `ConsecutivePairs(>= 3)`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BombRecord {
    pub event_seq: u32,
    pub trick_index: u16,
    pub player: PlayerId,
    pub combo: Combo,
    pub is_cut: bool,
}

/// Publicly observed pass against a specific active table combo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PassObservationRecord {
    pub event_seq: u32,
    pub trick_index: u16,
    pub player: PlayerId,
    pub facing_combo: Combo,
    pub facing_player: PlayerId,
}

/// Chronological step inside a single trick.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TrickStep {
    Play {
        event_seq: u32,
        player: PlayerId,
        combo: Combo,
        is_cut: bool,
    },
    Pass {
        event_seq: u32,
        player: PlayerId,
    },
}

impl TrickStep {
    #[inline]
    pub const fn event_seq(self) -> u32 {
        match self {
            Self::Play { event_seq, .. } | Self::Pass { event_seq, .. } => event_seq,
        }
    }

    #[inline]
    pub const fn player(self) -> PlayerId {
        match self {
            Self::Play { player, .. } | Self::Pass { player, .. } => player,
        }
    }
}

/// Complete record of a single trick reconstructed solely from `PublicEvent`s.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrickRecord {
    pub trick_index: u16,
    pub leader: PlayerId,
    pub steps: Vec<TrickStep>,
    pub winner: Option<PlayerId>,
}

/// Incremental public memory ground-truth ledger derived solely from `(human_seat, my_hand, &PublicObservation)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemoryLedger {
    pub human_seat: PlayerId,
    pub my_hand: CardMask,
    pub played_mask: CardMask,
    /// Cards publicly known to be absent from opponent hands: `my_hand | played_mask`.
    pub known_accounted_mask: CardMask,
    /// Exact unseen mask outside `my_hand` and `played_mask`.
    pub unseen_mask: CardMask,
    /// Who played each card (`None` if unplayed).
    pub card_owner: [Option<PlayerId>; 52],
    /// 1-based event sequence index at which each card was played (`None` if unplayed).
    pub card_played_seq: [Option<u32>; 52],
    pub hand_counts: [u8; 4],
    pub bombs_seen: Vec<BombRecord>,
    pub pass_records: Vec<PassObservationRecord>,
    pub tricks: Vec<TrickRecord>,
    pub ingested_events: usize,
    open_trick_index: Option<usize>,
    open_trick_last_play: Option<(Combo, PlayerId)>,
    last_actor_event_seq: [u32; 4],
}

impl MemoryLedger {
    pub fn new(human_seat: PlayerId, my_hand: CardMask) -> Self {
        let accounted = my_hand;
        let unseen = CardMask(FULL_DECK_MASK & !accounted.0);
        Self {
            human_seat,
            my_hand,
            played_mask: CardMask::EMPTY,
            known_accounted_mask: accounted,
            unseen_mask: unseen,
            card_owner: [None; 52],
            card_played_seq: [None; 52],
            hand_counts: [13; 4],
            bombs_seen: Vec::new(),
            pass_records: Vec::new(),
            tricks: Vec::new(),
            ingested_events: 0,
            open_trick_index: None,
            open_trick_last_play: None,
            last_actor_event_seq: [0; 4],
        }
    }

    /// Incrementally ingests any newly appended `PublicEvent`s and refreshes masks/counts.
    ///
    /// Returns the number of newly ingested events.
    pub fn sync(&mut self, input: &LiveMemoryInput<'_>) -> usize {
        self.human_seat = input.human_seat;
        self.my_hand = input.my_hand;
        self.played_mask = input.public.played_cards_mask;
        self.known_accounted_mask = self.my_hand | self.played_mask;
        self.unseen_mask = CardMask(FULL_DECK_MASK & !self.known_accounted_mask.0);
        self.hand_counts = input.public.hand_counts;

        let history = &input.public.event_history;
        if self.ingested_events >= history.len() {
            return 0;
        }

        let start = self.ingested_events;
        let mut newly_ingested = 0usize;

        for (offset, ev) in history[start..].iter().enumerate() {
            let idx = start + offset;
            let event_seq = (idx + 1) as u32;
            newly_ingested += 1;

            match *ev {
                PublicEvent::ComboPlayed {
                    player,
                    combo,
                    is_cut,
                } => {
                    self.last_actor_event_seq[player.index()] = event_seq;
                    let trick_idx = match self.open_trick_index {
                        Some(ti) => {
                            self.tricks[ti].steps.push(TrickStep::Play {
                                event_seq,
                                player,
                                combo,
                                is_cut,
                            });
                            ti
                        }
                        None => {
                            let ti = self.tricks.len();
                            self.tricks.push(TrickRecord {
                                trick_index: ti as u16,
                                leader: player,
                                steps: vec![TrickStep::Play {
                                    event_seq,
                                    player,
                                    combo,
                                    is_cut,
                                }],
                                winner: None,
                            });
                            self.open_trick_index = Some(ti);
                            ti
                        }
                    };
                    self.open_trick_last_play = Some((combo, player));

                    for id in combo.mask.iter() {
                        self.card_owner[id as usize] = Some(player);
                        self.card_played_seq[id as usize] = Some(event_seq);
                    }

                    if matches!(combo.kind, ComboKind::Quad | ComboKind::ConsecutivePairs(_)) {
                        self.bombs_seen.push(BombRecord {
                            event_seq,
                            trick_index: trick_idx as u16,
                            player,
                            combo,
                            is_cut,
                        });
                    }
                }
                PublicEvent::Passed { player } => {
                    self.last_actor_event_seq[player.index()] = event_seq;
                    if let (Some(ti), Some((facing_combo, facing_player))) =
                        (self.open_trick_index, self.open_trick_last_play)
                    {
                        self.tricks[ti].steps.push(TrickStep::Pass { event_seq, player });
                        self.pass_records.push(PassObservationRecord {
                            event_seq,
                            trick_index: ti as u16,
                            player,
                            facing_combo,
                            facing_player,
                        });
                    }
                }
                PublicEvent::TrickWon { trick_winner, .. } => {
                    if let Some(ti) = self.open_trick_index.take() {
                        self.tricks[ti].winner = Some(trick_winner);
                    }
                    self.open_trick_last_play = None;
                }
                PublicEvent::CutSettled { .. }
                | PublicEvent::PlayerFinished { .. }
                | PublicEvent::ToiTrangWon { .. } => {}
            }
        }

        self.ingested_events = history.len();
        newly_ingested
    }

    #[inline]
    pub fn current_event_seq(&self) -> u32 {
        self.ingested_events as u32
    }

    #[inline]
    pub fn open_trick_index(&self) -> Option<u16> {
        self.open_trick_index.map(|i| i as u16)
    }

    #[inline]
    pub fn last_actor_event_seq(&self, seat: PlayerId) -> u32 {
        self.last_actor_event_seq[seat.index()]
    }

    /// Number of cards of `rank` (`0..=12`) outside `my_hand` and `played_mask`.
    #[inline]
    pub const fn unseen_rank_count(&self, rank: u8) -> u8 {
        if rank >= 13 {
            return 0;
        }
        ((self.unseen_mask.0 >> (rank * 4)) & 0b1111).count_ones() as u8
    }

    /// 4-bit suit mask (`0b0001 = ♠`, `0b0010 = ♣`, `0b0100 = ♦`, `0b1000 = ♥`) of unseen cards of `rank`.
    #[inline]
    pub const fn unseen_suit_mask(&self, rank: u8) -> u8 {
        if rank >= 13 {
            return 0;
        }
        ((self.unseen_mask.0 >> (rank * 4)) & 0b1111) as u8
    }

    /// 4-bit suit mask of already-played cards of `rank`.
    #[inline]
    pub const fn played_suit_mask(&self, rank: u8) -> u8 {
        if rank >= 13 {
            return 0;
        }
        ((self.played_mask.0 >> (rank * 4)) & 0b1111) as u8
    }

    /// Maximum remaining hand count among all seats excluding `human_seat`.
    #[inline]
    pub fn max_opponent_hand_count(&self) -> u8 {
        let mut best = 0u8;
        for p in PlayerId::ALL {
            if p != self.human_seat && self.hand_counts[p.index()] > best {
                best = self.hand_counts[p.index()];
            }
        }
        best
    }

    /// Returns `true` iff all 4 suits of `rank` (`0..=12`) remain unseen outside `my_hand`
    /// and at least one opponent still holds `>= 4` cards.
    #[inline]
    pub fn can_opponents_hold_quad(&self, rank: u8) -> bool {
        rank < 13 && self.unseen_rank_count(rank) == 4 && self.max_opponent_hand_count() >= 4
    }

    /// Returns `true` iff opponents could collectively/individually form `ConsecutivePairs(num_pairs)`
    /// starting at `start_rank` (rank `2` excluded, `num_pairs >= 3`).
    #[inline]
    pub fn can_opponents_hold_consecutive_pairs(&self, start_rank: u8, num_pairs: u8) -> bool {
        if num_pairs < 3 || start_rank + num_pairs > 12 {
            return false;
        }
        if self.max_opponent_hand_count() < num_pairs * 2 {
            return false;
        }
        let mut r = start_rank;
        while r < start_rank + num_pairs {
            if self.unseen_rank_count(r) < 2 {
                return false;
            }
            r += 1;
        }
        true
    }

    /// Returns `true` iff opponents have `>= 1` unseen card in every rank of `Straight(len)`
    /// starting at `start_rank` (`len >= 3`, rank `2` excluded) and an opponent holds `>= len` cards.
    #[inline]
    pub fn can_opponents_hold_straight(&self, start_rank: u8, len: u8) -> bool {
        if len < 3 || start_rank + len > 12 {
            return false;
        }
        if self.max_opponent_hand_count() < len {
            return false;
        }
        let mut r = start_rank;
        while r < start_rank + len {
            if self.unseen_rank_count(r) < 1 {
                return false;
            }
            r += 1;
        }
        true
    }

    /// Highest single `card_id` (`0..=51`) remaining unseen outside `my_hand` and `played_mask`.
    #[inline]
    pub const fn highest_unseen_single(&self) -> Option<u8> {
        if self.unseen_mask.0 == 0 {
            None
        } else {
            Some((63 - self.unseen_mask.0.leading_zeros()) as u8)
        }
    }

    /// Bitmask of all played cards whose owner was an opponent (`player != human_seat`).
    pub fn opponent_played_cards_mask(&self) -> CardMask {
        let mut m = 0u64;
        for id in self.played_mask.iter() {
            if let Some(owner) = self.card_owner[id as usize] {
                if owner != self.human_seat {
                    m |= 1u64 << id;
                }
            }
        }
        CardMask(m)
    }

    /// Latest 1-based `event_seq` at which any card in `rank` was played (`0` if none).
    pub fn latest_played_seq_for_rank(&self, rank: u8) -> u32 {
        let mut best = 0u32;
        if rank >= 13 {
            return 0;
        }
        for suit in 0..4u8 {
            let id = card_id(rank, suit);
            if let Some(seq) = self.card_played_seq[id as usize] {
                if seq > best {
                    best = seq;
                }
            }
        }
        best
    }

    /// Latest 1-based `event_seq` at which any card in `mask` was played (`0` if none).
    pub fn latest_played_seq_in_mask(&self, mask: CardMask) -> u32 {
        let mut best = 0u32;
        for id in (mask & self.played_mask).iter() {
            if let Some(seq) = self.card_played_seq[id as usize] {
                if seq > best {
                    best = seq;
                }
            }
        }
        best
    }

    /// Helper: returns true if any card of `rank` was played by an opponent (`!= human_seat`).
    pub fn rank_has_played_card(&self, rank: u8) -> bool {
        self.played_suit_mask(rank) != 0
    }

    /// Helper: returns suit bit `0..4` for `card_id`.
    #[inline]
    pub const fn card_suit(card_id: u8) -> u8 {
        suit_of(card_id)
    }

    /// Helper: returns rank `0..13` for `card_id`.
    #[inline]
    pub const fn card_rank(card_id: u8) -> u8 {
        rank_of(card_id)
    }
}
