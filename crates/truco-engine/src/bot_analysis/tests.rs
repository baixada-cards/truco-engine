use super::*;
use crate::{Hands, Score};
use rand::{rngs::StdRng, seq::SliceRandom, RngCore, SeedableRng};
use std::time::Instant;

fn tactical_match(score: Score) -> Match {
    let card = |id: &str, rank, suit| Card {
        id: id.into(),
        rank,
        suit,
    };
    let mut game = Match::new(1, score).unwrap();
    game.start_hand(
        Turnup {
            rank: Rank::Ace,
            suit: Suit::Spades,
        },
        Hands {
            zero: smallvec::smallvec![
                card("p0c0", Rank::Four, Suit::Hearts),
                card("p0c1", Rank::Seven, Suit::Diamonds),
                card("p0c2", Rank::Six, Suit::Clubs),
            ],
            one: smallvec::smallvec![
                card("p1c0", Rank::Four, Suit::Diamonds),
                card("p1c1", Rank::Seven, Suit::Hearts),
                card("p1c2", Rank::Five, Suit::Spades),
            ],
        },
    )
    .unwrap();
    game
}

fn after_actions(mut game: Match, actions: &[Action]) -> Match {
    for action in actions {
        game.apply_action_for_current_player(action).unwrap();
    }
    game
}

fn up(card_id: &str) -> Action {
    Action::PlayFaceUp {
        card_id: card_id.into(),
    }
}

fn down(card_id: &str) -> Action {
    Action::PlayFaceDown {
        card_id: card_id.into(),
    }
}

fn tactical_cases() -> Vec<(&'static str, Match)> {
    let game = tactical_match(Score { zero: 0, one: 0 });
    let first_response = after_actions(game.clone(), &[up("p0c0")]);
    let tied_first_round = after_actions(first_response.clone(), &[up("p1c0")]);
    let hidden_response = after_actions(tied_first_round.clone(), &[down("p0c1")]);

    vec![
        ("opening", game.clone()),
        ("first_response", first_response.clone()),
        (
            "opening_raise",
            after_actions(game, &[Action::Raise { to: 3 }]),
        ),
        (
            "reraise_over_play",
            after_actions(
                first_response,
                &[Action::Raise { to: 3 }, Action::Raise { to: 6 }],
            ),
        ),
        ("second_hidden_response", hidden_response.clone()),
        (
            "third_hidden_history",
            after_actions(hidden_response, &[down("p1c1")]),
        ),
        (
            "third_visible_history",
            after_actions(tied_first_round, &[up("p0c1"), up("p1c1")]),
        ),
        ("mao_de_onze", tactical_match(Score { zero: 0, one: 11 })),
    ]
}

// The original exhaustive minimax, kept as the test oracle. Deliberately
// independent of the optimized search: it visits every legal child.
fn reference_minimax(game: &Match, player: Player) -> Result<i32, BotError> {
    let current_hand = game.current_hand().ok_or(EngineError::NoActiveHand)?;
    if current_hand.is_hand_over() {
        let winner = current_hand
            .hand_winner()
            .ok_or(EngineError::HandAlreadyDecided)?;
        let points = i32::from(current_hand.state().hand_value);
        return Ok(if winner == player { points } else { -points });
    }

    let current_player = game
        .current_player()
        .ok_or(EngineError::HandAlreadyDecided)?;
    let mut best = if current_player == player {
        i32::MIN
    } else {
        i32::MAX
    };
    for action in game.strategic_legal_actions_for_current_player()? {
        let mut next = game.clone();
        next.apply_action_for_current_player(&action)?;
        let value = reference_minimax(&next, player)?;
        best = if current_player == player {
            best.max(value)
        } else {
            best.min(value)
        };
    }
    Ok(best)
}

fn reference_analysis<R: Rng>(game: &Match, budget: usize, rng: &mut R) -> TacticalTurnAnalysis {
    let player = game.current_player().unwrap();
    let actions = game.strategic_legal_actions(player).unwrap();
    let perspective = build_perspective_request(&game.export_state(), player).unwrap();
    let sampled = budget > 0 && count_determinizations(&perspective) > budget;
    let mut aggregates = fresh_aggregates(actions.len());
    let mut count = 0;
    let mut visit = |hidden_faces: &[CardFace], hand_faces: &[CardFace]| -> Result<(), BotError> {
        let determinized = determinize_match(game, &perspective, hidden_faces, hand_faces)?;
        let values = actions
            .iter()
            .map(|action| {
                let mut next = determinized.clone();
                next.apply_action(player, action)?;
                reference_minimax(&next, player)
            })
            .collect::<Result<Vec<_>, _>>()?;
        accumulate_values(&mut aggregates, values);
        count += 1;
        Ok(())
    };
    if sampled {
        for (hidden, hand) in draw_sampled_determinizations(&perspective, budget, rng) {
            visit(&hidden, &hand).unwrap();
        }
    } else {
        enumerate_determinizations(&perspective, visit).unwrap();
    }
    finalize_analysis(player, actions, aggregates, count, sampled).unwrap()
}

#[test]
fn tactical_search_matches_full_minimax_and_preserves_rng() {
    for (name, game) in tactical_cases() {
        let player = game.current_player().unwrap();
        // The last visible-history case has only 34 compatible deals, so a
        // budget of 64 exercises the exhaustive path as well as sampling.
        let budget = if name == "third_visible_history" {
            64
        } else {
            8
        };
        for seed in [7, 42] {
            let mut actual_rng = StdRng::seed_from_u64(seed);
            let mut reference_rng = actual_rng.clone();
            let actual =
                analyze_tactical_turn_sampled(&game, player, budget, &mut actual_rng).unwrap();
            let expected = reference_analysis(&game, budget, &mut reference_rng);
            assert_eq!(actual, expected, "case {name}, seed {seed}");
            assert_eq!(
                actual_rng.next_u64(),
                reference_rng.next_u64(),
                "RNG changed for {name}, seed {seed}"
            );
            if name == "third_visible_history" {
                assert_eq!(analyze_tactical_turn(&game, player).unwrap(), expected);
            }
        }
    }
}

#[test]
fn tactical_search_matches_full_minimax_during_seeded_legal_playouts() {
    let mut play_rng = StdRng::seed_from_u64(204);
    for (dealer, score) in [
        (0, Score { zero: 0, one: 0 }),
        (1, Score { zero: 10, one: 10 }),
        (0, Score { zero: 11, one: 10 }),
        (1, Score { zero: 11, one: 11 }),
    ] {
        let mut deck = full_deck();
        deck.shuffle(&mut play_rng);
        let turnup = Turnup {
            rank: deck[0].rank,
            suit: deck[0].suit,
        };
        let hand = |seat, faces: &[CardFace]| {
            faces
                .iter()
                .enumerate()
                .map(|(index, face)| face.card(format!("p{seat}c{index}").into()))
                .collect()
        };
        let mut game = Match::new(dealer, score).unwrap();
        game.start_hand(
            turnup,
            Hands {
                zero: hand(0, &deck[1..4]),
                one: hand(1, &deck[4..7]),
            },
        )
        .unwrap();

        while let Some(player) = game.current_player() {
            let mut actual_rng = StdRng::seed_from_u64(play_rng.next_u64());
            let mut reference_rng = actual_rng.clone();
            let actual = analyze_tactical_turn_sampled(&game, player, 4, &mut actual_rng).unwrap();
            let expected = reference_analysis(&game, 4, &mut reference_rng);
            assert_eq!(actual, expected, "state {:?}", game.export_state());
            assert_eq!(actual_rng.next_u64(), reference_rng.next_u64());

            let actions = game.strategic_legal_actions_for_current_player().unwrap();
            let action = actions.choose(&mut play_rng).unwrap();
            game.apply_action_for_current_player(action).unwrap();
        }
    }
}

#[test]
#[ignore = "release timing harness; run with --release --ignored --nocapture"]
fn benchmark_tactical_analysis() {
    for (name, game) in tactical_cases() {
        let player = game.current_player().unwrap();
        // Warm up the Rayon pool and code paths before collecting samples.
        analyze_tactical_turn_sampled(&game, player, 64, &mut StdRng::seed_from_u64(42)).unwrap();
        let mut elapsed = Vec::new();
        let mut result = None;
        for _ in 0..7 {
            let mut rng = StdRng::seed_from_u64(42);
            let start = Instant::now();
            let analysis = analyze_tactical_turn_sampled(&game, player, 64, &mut rng).unwrap();
            elapsed.push(start.elapsed());
            let observed = (analysis, rng.next_u64());
            if let Some(previous) = &result {
                assert_eq!(&observed, previous);
            } else {
                result = Some(observed);
            }
        }
        elapsed.sort_unstable();
        println!(
            "TIMING {name} min_us={} median_us={} max_us={}",
            elapsed[0].as_micros(),
            elapsed[elapsed.len() / 2].as_micros(),
            elapsed[elapsed.len() - 1].as_micros()
        );
        println!(
            "RESULT {name} {}",
            serde_json::to_string(&result.unwrap()).unwrap()
        );
    }
}
