# Strategic card counting

Backend 5c90091 supersedes the default probe mix in RANKED_RECALL_HANDOFF and the original level descriptions. The old enum values stay stable for stored profiles. The web switch exactRecall starts the original L5 bank including placement recall. Missing preference keys default to strategic counting. Prior mastery statistics and match history are retained.

Strategic rounds cap Light, Standard and Intensive at 1, 2 and 4 prompts, with cooldowns of 13, 11 and 9 public events respectively. No extra placement prompts. L1 counts twos and opponent hand sizes. L2 adds high ranks and singles. L3 adds mid ranks, pairs and triples. L4 adds straights and bombs. L5 also asks whether the chance of a pair exceeds 50% under uniform assignment to remaining opponent slots.

CanBeat assumes a fresh lead, counts all hands with sufficient capacity and delegates comparisons to core beats_or_cuts. It checks feasibility from unplayed cards outside the human hand. It makes no claim about actual holdings, willingness to beat or current pass locks. PairOdds counts assignments with distinct owners as a complement. It does not infer strategy from passes. Combat answers remain sealed until the terminal report.

VERIFIED release WASM and web builds, 18 Rust checks and 39 web unit tests. SIMULATED 80 seeded ranked deals per level using first legal actions in WASM, 400 completed, 795 prompts, none revealing expected answers in combat. PWA update from 747d3621a415 to e62c4e578f2d preserved the 173-match fixture and offline dealing. NOT TESTED physical iPhone.
