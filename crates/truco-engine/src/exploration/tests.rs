use super::*;
use crate::{Action, Score};

fn card(rank: Rank, suit: Suit) -> CardFace {
    CardFace { rank, suit }
}

fn exact_range(cards: Vec<CardFace>) -> PlayerRangeSpec {
    PlayerRangeSpec {
        weighted_hands: vec![WeightedHandOption {
            weight: 1,
            hand: HandPattern::Exact { cards },
        }],
    }
}

fn weighted_card(face: CardFace, weight: u32) -> WeightedCardOption {
    WeightedCardOption {
        weight,
        card: serde_json::from_value(serde_json::json!({ "exact": face })).unwrap(),
    }
}

fn predeal_spec() -> ExplorationMatchSpec {
    ExplorationMatchSpec {
        base_state: MatchState {
            next_dealer: 1,
            score: Score { zero: 0, one: 0 },
            winner: None,
            current_hand: None,
        },
        pending_hand: Some(PendingHandSpec {
            turnup: Turnup {
                rank: Rank::Ace,
                suit: Suit::Spades,
            },
        }),
        hidden_ranges: HiddenRanges::default(),
        hidden_plays: HiddenPlayRanges::default(),
        completed_hidden_plays: Vec::new(),
        seed: Some(23),
    }
}

fn active_spec() -> ExplorationMatchSpec {
    let mut spec = predeal_spec();
    spec.hidden_ranges.zero = Some(exact_range(vec![
        card(Rank::Four, Suit::Diamonds),
        card(Rank::Seven, Suit::Diamonds),
        card(Rank::Three, Suit::Clubs),
    ]));
    spec.hidden_ranges.one = Some(exact_range(vec![
        card(Rank::Five, Suit::Diamonds),
        card(Rank::Six, Suit::Diamonds),
        card(Rank::Seven, Suit::Clubs),
    ]));
    spec.base_state = resolve_match_spec(&spec).unwrap();
    spec.pending_hand = None;
    spec.hidden_ranges = HiddenRanges::default();
    spec
}

#[test]
fn incompatible_predeal_ranges_are_rejected() {
    let mut spec = predeal_spec();
    spec.hidden_ranges.zero = Some(exact_range(vec![
        card(Rank::Four, Suit::Diamonds),
        card(Rank::Seven, Suit::Diamonds),
        card(Rank::Three, Suit::Clubs),
    ]));
    spec.hidden_ranges.one = Some(exact_range(vec![
        card(Rank::Four, Suit::Diamonds),
        card(Rank::Six, Suit::Diamonds),
        card(Rank::Seven, Suit::Clubs),
    ]));

    assert!(matches!(
        resolve_match_spec(&spec),
        Err(ExplorationError::NoRangeCandidates)
    ));
}

#[test]
fn unranged_predeal_still_produces_a_legal_deal() {
    let state = resolve_match_spec(&predeal_spec()).unwrap();
    let hands = &state.current_hand.unwrap().state.hands;
    assert_eq!(hands.zero.len(), 3);
    assert_eq!(hands.one.len(), 3);
}

#[test]
fn exact_ranges_ignore_order_of_tied_cards() {
    let weak = card(Rank::Seven, Suit::Diamonds);
    let tied = card(Rank::Seven, Suit::Hearts);
    let strong = card(Rank::King, Suit::Clubs);

    for mut spec in [predeal_spec(), active_spec()] {
        spec.hidden_ranges.zero = Some(exact_range(vec![
            tied.clone(),
            strong.clone(),
            weak.clone(),
        ]));
        let hand = resolve_match_spec(&spec).unwrap().current_hand.unwrap();
        let faces = hand
            .state
            .hands
            .zero
            .iter()
            .map(CardFace::from)
            .collect::<Vec<_>>();
        assert_eq!(faces, vec![weak.clone(), tied.clone(), strong.clone()]);

        spec.hidden_ranges.zero = Some(exact_range(vec![
            weak.clone(),
            tied.clone(),
            strong.clone(),
        ]));
        let reordered = resolve_match_spec(&spec).unwrap().current_hand.unwrap();
        assert_eq!(hand, reordered);
    }
}

#[test]
fn hidden_play_candidates_are_conditioned_on_remaining_hand() {
    let mut spec = active_spec();
    let mut game = ApiMatch::from_state(spec.base_state).unwrap();
    game.apply_action_for_current_player(&Action::PlayFaceUp {
        card_id: "p0c2".into(),
    })
    .unwrap();
    game.apply_action_for_current_player(&Action::PlayFaceUp {
        card_id: "p1c0".into(),
    })
    .unwrap();
    game.apply_action_for_current_player(&Action::PlayFaceDown {
        card_id: "p0c0".into(),
    })
    .unwrap();
    spec.base_state = game.export_state();

    let ace = card(Rank::Ace, Suit::Hearts);
    let king = card(Rank::King, Suit::Clubs);
    spec.hidden_ranges.zero = Some(exact_range(vec![ace.clone()]));
    let conflicting = weighted_card(ace.clone(), 1);
    let compatible = weighted_card(king.clone(), 1);

    for weighted_cards in [
        vec![conflicting.clone(), compatible.clone()],
        vec![compatible, conflicting.clone()],
    ] {
        spec.hidden_plays.zero = Some(HiddenPlayRangeSpec { weighted_cards });
        let hand = resolve_match_spec(&spec).unwrap().current_hand.unwrap();
        assert_eq!(CardFace::from(&hand.state.hands.zero[0]), ace);
        assert_eq!(
            CardFace::from(&hand.state.current_round.plays[0].card),
            king
        );
    }

    spec.hidden_plays.zero = Some(HiddenPlayRangeSpec {
        weighted_cards: vec![conflicting],
    });
    assert!(matches!(
        resolve_match_spec(&spec),
        Err(ExplorationError::NoRangeCandidates)
    ));
}

#[test]
fn overlapping_completed_play_branches_contribute_their_own_weights() {
    let target = CompletedHiddenPlayTarget {
        round_index: 1,
        player: 0,
    };
    let ace = card(Rank::Ace, Suit::Hearts);
    let king = card(Rank::King, Suit::Clubs);
    let override_spec = CompletedHiddenPlayOverride {
        round_index: target.round_index,
        player: target.player,
        weighted_cards: vec![
            weighted_card(ace.clone(), 1),
            weighted_card(ace.clone(), 9),
            weighted_card(king.clone(), 10),
        ],
    };
    let turnup = predeal_spec().pending_hand.unwrap().turnup;
    let candidates = build_completed_hidden_play_candidates(
        &[ace.clone(), king.clone()],
        target,
        &override_spec,
        &turnup,
    )
    .unwrap();
    let candidate_map = HashMap::from([(target, candidates)]);
    let mut assignments = Vec::new();
    build_completed_assignments(
        &[target],
        0,
        &candidate_map,
        &mut HashMap::new(),
        1,
        &mut assignments,
    );

    // Sum the actual sampling mass for each face instead of relying on a statistical draw.
    for face in [ace, king] {
        let weight: u64 = assignments
            .iter()
            .filter(|assignment| assignment.assignments[&target] == face)
            .map(|assignment| assignment.weight)
            .sum();
        assert_eq!(weight, 10);
    }
}
