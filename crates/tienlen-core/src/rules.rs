/// Scoring and round-termination mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum GameMode {
    /// Primary competitive mode: round ends immediately when 1st player empties their hand.
    #[default]
    DemLa,
    /// Secondary mode: play continues until 3 players finish (`1st`, `2nd`, `3rd`, `4th`).
    NhatNhiBaBet,
}

/// Point values for Chặt (mid-round cuts) and Thối (dead 2s/bombs left at round end).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PenaltyTable {
    pub black_2: i32,
    pub red_2: i32,
    pub three_pairs: i32,
    pub quad: i32,
    pub four_pairs: i32,
    pub five_pairs: i32,
    pub six_pairs: i32,
}

impl Default for PenaltyTable {
    fn default() -> Self {
        Self {
            black_2: 3,
            red_2: 6,
            three_pairs: 6,
            quad: 10,
            four_pairs: 12,
            five_pairs: 16,
            six_pairs: 20,
        }
    }
}

impl PenaltyTable {
    #[inline]
    pub const fn consecutive_pairs(&self, len: u8) -> i32 {
        match len {
            3 => self.three_pairs,
            4 => self.four_pairs,
            5 => self.five_pairs,
            6 => self.six_pairs,
            _ => 0,
        }
    }
}

/// Complete rule configuration for a round/match.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RuleConfig {
    pub game_mode: GameMode,
    pub must_play_3_spades_first_game: bool,
    pub forbid_ending_with_2: bool,
    pub four_pairs_no_turn_needed: bool,
    pub enable_toi_trang: bool,
    pub toi_trang_quad_3_first_game: bool,
    pub toi_trang_same_color: bool,
    pub penalties: PenaltyTable,
}

impl Default for RuleConfig {
    fn default() -> Self {
        Self {
            game_mode: GameMode::DemLa,
            must_play_3_spades_first_game: true,
            forbid_ending_with_2: false,
            four_pairs_no_turn_needed: true,
            enable_toi_trang: true,
            toi_trang_quad_3_first_game: false,
            toi_trang_same_color: false,
            penalties: PenaltyTable::default(),
        }
    }
}
