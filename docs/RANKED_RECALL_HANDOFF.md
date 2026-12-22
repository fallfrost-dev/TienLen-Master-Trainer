# Ranked games and late recall

[Pages](https://fallfrost-dev.github.io/TienLen-Master-Trainer/) release 76bb43b uses cache 5aededd7d420. Changes after 99b8475 are 511287e (memory scheduler, WASM bridge and modal), 920cb18 (mode choice and standings) and 8e9182b (browser coverage).

New profiles start with NhatNhiBaBet. Existing choices survive. The opening selector and Settings change the next deal. The existing core stops after third place. Only reports with three public PlayerFinished events receive a fourth place by elimination. Neither instant wins nor count-cards games fabricate runners-up. Old complete ranked histories work without migration.

The memory scheduler adds up to one Light or two Standard/Intensive prompts at eligible windows after public finishes. It observes ordinary cooldowns and waits at least two public events. At two finishes the seed varies the question between second place and the remaining pair. Ineligible short endings can have fewer prompts. Rust memory and the WASM adapter changed, so the offline binary was rebuilt. Core rules and AI search did not change.

- VERIFIED release WASM build and web build.
- SIMULATED 14 Rust memory tests including a 48-deal sweep, one WASM package test and 36 Vitest tests passed. Playwright Chromium and WebKit mobile ran 24 checks. Initial 22 passed. The two old Intensive sequence assertions depended on DemLa. Pinned that fixture and reran six checks including both failures and the entire ranked action sequence against public history. All six passed.
- SIMULATED e2e/update.mjs from the d20ae60 Pages build retained a 173-game profile, settings and history with a 13-card offline deal.
- NOT TESTED physical iPhone.
