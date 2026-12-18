# TienLen-Master-Trainer — Self-Play Optimization & Quality Gate Report

- **Total Self-Play Optimization Games:** **127680** (`>= 100,000` required — Stage 1 CEM + Stage 2 CRN-SPSA)
- **Total Disjoint Held-Out Verification Games (`seed % 10 == 9`):** **36000** (4-seat duplicate rotations across all positions `0..=3`)
- **Grand Total Benchmark Games Executed:** **163680** in `738.9s` (16 threads)

## 1. Tuned Master Style Parameter Vectors ($\theta \in \mathbb{R}^{16}$)

### `TempoAssassin` (14400 CEM + 28160 SPSA = 42560 games)
```rust
[1.4420704, 0.18804494, 0.60531616, 0.4652322, 1.4327904, 0.579607, 1.1808921, 0.31522638, 1.5381829, 1.1076849, 1.5934367, 1.4958273, 1.3324258, 1.3199949, -0.272108, 0.9014854]
```

### `ControlTrap` (14400 CEM + 28160 SPSA = 42560 games)
```rust
[2.4067008, 0.11701925, 0.78054327, 0.17161655, 1.246923, 1.0719649, 1.3, 1.696662, 0.9397305, 0.33716065, 1.838476, 0.74173313, 0.11796626, 0.96523833, 0.25, 1.2960358]
```

### `PredatorEV` (14400 CEM + 28160 SPSA = 42560 games)
```rust
[1.4335457, 0.041669875, 0.4, 0.0, 1.1917261, 0.77278316, 0.968191, 0.8138996, 0.31524888, 0.30353504, 2.4509983, 0.6291204, 0.9916547, 0.60769385, -0.38746518, 1.3377312]
```

## 2. Out-of-Sample Paired A/B Comparison (Tuned vs Initial Seed, 3,000 Held-Out Games Each)

| Style | Untuned Mean EV | Tuned Mean EV | Paired $\Delta$ EV | 95% Bootstrap CI | Tuned Win Rate | Seat Means `[S0, S1, S2, S3]` |
| :--- | :---: | :---: | :---: | :---: | :---: | :--- |
| `TempoAssassin` | +3.90 | +4.24 | +0.34 | [-0.20, +0.85] | 31.9% | [+5.4, +4.6, +3.7, +3.2] |
| `ControlTrap` | +3.30 | +5.45 | +2.15 | [+1.52, +2.75] | 36.6% | [+5.8, +5.9, +4.8, +5.3] |
| `PredatorEV` | +4.23 | +5.82 | +1.59 | [+0.99, +2.18] | 35.2% | [+7.0, +5.8, +5.9, +4.6] |

## 3. Multi-Baseline Dominance (2,000 Held-Out Duplicate Games per Matchup)

| Matchup | Games | Master Mean EV | 95% Bootstrap CI | Win Rate | Cut Net Profit | Seat Means `[S0, S1, S2, S3]` |
| :--- | :---: | :---: | :---: | :---: | :---: | :--- |
| PredatorEV vs 3x RandomBot (DemLa) | 2000 | +16.09 | [+15.44, +16.74] | 79.5% | +0.20 | [+16.1, +15.4, +16.0, +16.8] |
| PredatorEV vs 3x GreedyLowestBot (DemLa) | 2000 | +7.17 | [+6.61, +7.75] | 53.2% | +0.20 | [+7.7, +6.1, +6.9, +8.0] |
| PredatorEV vs 3x HeuristicDecomp/RuleMaster (DemLa) | 2000 | +18.25 | [+17.28, +19.18] | 53.0% | -0.17 | [+18.7, +17.4, +18.6, +18.3] |
| PredatorEV vs 3x FlatPIMC (DemLa) | 2000 | +2.09 | [+1.60, +2.57] | 34.6% | -0.24 | [+1.5, +1.6, +2.8, +2.4] |
| PredatorEV vs 3x UntunedISMCTS (DemLa) | 2000 | +2.04 | [+1.54, +2.56] | 29.4% | -0.07 | [+1.5, +0.5, +3.3, +2.9] |
| PredatorEV vs Mixed Baselines (NhatNhiBaBet) | 2000 | +1.58 | [+1.37, +1.78] | 44.0% | -0.04 | [+1.5, +1.4, +2.0, +1.4] |

## 4. Behavioral Divergence Across the 3 Master Styles (2,000 Held-Out Games Each)

| Archetype | Mean EV | Win Rate | Cut Net Profit | Avg Lead Combo Len | Avg Rank-`2` Play Turn | Cóng Rate |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `TempoAssassin` | +3.11 | 28.1% | -0.12 | 2.58 cards | Turn 20.2 | 2.85% |
| `ControlTrap` | +3.17 | 31.9% | +0.09 | 2.33 cards | Turn 23.7 | 3.25% |
| `PredatorEV` | +4.83 | 31.8% | -0.09 | 2.38 cards | Turn 19.2 | 2.95% |

## 5. Master AI Strength Invariance Across Memory Levels

- **L1 vs L5 Identical-Seed Parity Check (100 games):** **PASS (100% bit-for-bit identical AI moves)**
