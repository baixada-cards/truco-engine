use truco_engine::{
    Action, Card, EngineError, Hands, Match, MatchState, Player, Rank, Score, Suit, Turnup,
};

fn turnup() -> Turnup {
    Turnup {
        rank: Rank::Ace,
        suit: Suit::Spades,
    }
}

fn hands() -> Hands {
    Hands {
        zero: smallvec::smallvec![
            Card {
                id: "a".into(),
                rank: Rank::Seven,
                suit: Suit::Diamonds,
            },
            Card {
                id: "b".into(),
                rank: Rank::Six,
                suit: Suit::Clubs,
            },
            Card {
                id: "c".into(),
                rank: Rank::Four,
                suit: Suit::Hearts,
            },
        ],
        one: smallvec::smallvec![
            Card {
                id: "d".into(),
                rank: Rank::Three,
                suit: Suit::Clubs,
            },
            Card {
                id: "e".into(),
                rank: Rank::Five,
                suit: Suit::Spades,
            },
            Card {
                id: "f".into(),
                rank: Rank::Four,
                suit: Suit::Diamonds,
            },
        ],
    }
}

fn assert_same_observations(first: &Match, second: &Match) {
    assert_eq!(first.public_view(), second.public_view());
    assert_eq!(
        first.legal_actions_for_current_player(),
        second.legal_actions_for_current_player()
    );
    assert_eq!(
        first.strategic_legal_actions_for_current_player(),
        second.strategic_legal_actions_for_current_player()
    );
    for player in [0, 1, 2] {
        assert_eq!(first.player_view(player), second.player_view(player));
        assert_eq!(first.legal_actions(player), second.legal_actions(player));
        assert_eq!(
            first.strategic_legal_actions(player),
            second.strategic_legal_actions(player)
        );
    }
}

#[test]
fn save_load_preserves_future_behavior_through_fold_and_eleven_hand() {
    let mut original = Match::new(1, Score { zero: 10, one: 0 }).unwrap();
    original.start_hand(turnup(), hands()).unwrap();
    assert_eq!(original.public_view().hand.unwrap().last_raised_by, None);
    original.apply_action(0, &Action::Raise { to: 3 }).unwrap();
    assert_eq!(original.public_view().hand.unwrap().last_raised_by, Some(0));

    let saved = original.export_state();
    let mut resumed = Match::from_state(saved.clone()).unwrap();
    assert_eq!(resumed.export_state(), saved);
    assert_same_observations(&original, &resumed);

    for game in [&mut original, &mut resumed] {
        assert_eq!(
            game.apply_action(0, &Action::Fold),
            Err(EngineError::ActOutOfTurn)
        );
        assert_eq!(game.export_state(), saved);
        assert_eq!(
            game.start_hand(turnup(), hands()).unwrap_err(),
            EngineError::HandStillInProgress
        );
        assert_eq!(game.export_state(), saved);
        assert_eq!(
            game.apply_action_for_current_player(&Action::Fold).unwrap(),
            1
        );
    }
    assert_eq!(original.export_state(), resumed.export_state());
    assert_eq!(original.score(), &Score { zero: 11, one: 0 });
    assert_eq!(original.dealer_for_next_hand(), 0);
    assert_eq!(original.public_view().hand.unwrap().last_raised_by, None);

    // A terminal stake-one fold retains the last raiser in the running
    // engine; restoration canonicalizes that historical field.
    let mut canonical = original.export_state();
    let finished = canonical.current_hand.as_mut().unwrap();
    assert_eq!(finished.state.last_raised_by, Some(0));
    finished.state.last_raised_by = None;
    resumed = Match::from_state(original.export_state()).unwrap();
    assert_eq!(resumed.export_state(), canonical);
    assert_same_observations(&original, &resumed);
    for game in [&mut original, &mut resumed] {
        let before = game.export_state();
        assert_eq!(
            game.apply_action_for_current_player(&Action::AcceptRaise),
            Err(EngineError::HandAlreadyDecided)
        );
        assert_eq!(game.export_state(), before);
        game.start_hand(turnup(), hands()).unwrap();
    }
    assert_eq!(original.export_state(), resumed.export_state());
    assert_eq!(original.current_player(), Some(0));
    assert_same_observations(&original, &resumed);

    for game in [&mut original, &mut resumed] {
        let before = game.export_state();
        assert_eq!(
            game.apply_action(
                0,
                &Action::PlayFaceUp {
                    card_id: "a".into()
                }
            ),
            Err(EngineError::DecisionPending)
        );
        assert_eq!(game.export_state(), before);
        assert_eq!(
            game.apply_action_for_current_player(&Action::AcceptEleven)
                .unwrap(),
            0
        );
        assert_eq!(game.current_player(), Some(1));
        game.apply_action(1, &Action::ConcedeHand).unwrap();
    }
    assert_eq!(original.winner(), Some(0));
    assert_eq!(original.export_state(), resumed.export_state());
    assert_same_observations(&original, &resumed);
    for game in [&mut original, &mut resumed] {
        assert_eq!(
            game.start_hand(turnup(), hands()).unwrap_err(),
            EngineError::MatchAlreadyDecided
        );
    }
}

fn other(player: Player) -> Player {
    1 - player
}

fn exchange_optional(player: &mut Option<Player>) {
    *player = player.map(other);
}

fn exchange_score(score: &mut Score) {
    std::mem::swap(&mut score.zero, &mut score.one);
}

fn exchange_hands(hands: &mut Hands) {
    std::mem::swap(&mut hands.zero, &mut hands.one);
}

fn exchanged(mut saved: MatchState) -> MatchState {
    saved.next_dealer = other(saved.next_dealer);
    exchange_score(&mut saved.score);
    exchange_optional(&mut saved.winner);
    if let Some(hand) = &mut saved.current_hand {
        exchange_optional(&mut hand.hand_winner);
        exchange_optional(&mut hand.match_winner);
        let state = &mut hand.state;
        state.dealer = other(state.dealer);
        exchange_optional(&mut state.next_player);
        exchange_score(&mut state.score);
        exchange_hands(&mut state.hands);
        exchange_optional(&mut state.last_raised_by);
        if let Some(raise) = &mut state.pending_raise {
            raise.raised_by = other(raise.raised_by);
        }
        if let Some(decision) = &mut state.pending_decision {
            decision.player = other(decision.player);
        }
        state.current_round.leader = other(state.current_round.leader);
        for play in &mut state.current_round.plays {
            play.player = other(play.player);
        }
        for round in &mut state.completed_rounds {
            round.leader = other(round.leader);
            exchange_optional(&mut round.winner);
            for play in &mut round.plays {
                play.player = other(play.player);
            }
        }
    }
    saved
}

fn assert_exchanged(first: &Match, second: &Match) {
    let state = exchanged(first.export_state());
    assert_eq!(state, second.export_state());
    assert_same_observations(&Match::from_state(state).unwrap(), second);
    assert_eq!(
        first.public_view().hand.unwrap().last_raised_by.map(other),
        second.public_view().hand.unwrap().last_raised_by
    );
    for player in [0, 1] {
        assert_eq!(
            first.legal_actions(player),
            second.legal_actions(other(player))
        );
        assert_eq!(
            first.strategic_legal_actions(player),
            second.strategic_legal_actions(other(player))
        );
    }
    assert_eq!(first.legal_actions(2), second.legal_actions(2));
    assert_eq!(first.player_view(2), second.player_view(2));
}

#[test]
fn exchanging_seats_preserves_actions_queries_and_errors() {
    let mut first = Match::new(1, Score { zero: 2, one: 4 }).unwrap();
    let mut second = Match::new(0, Score { zero: 4, one: 2 }).unwrap();
    let mut exchanged_hands = hands();
    exchange_hands(&mut exchanged_hands);
    first.start_hand(turnup(), hands()).unwrap();
    second.start_hand(turnup(), exchanged_hands).unwrap();
    assert_exchanged(&first, &second);

    let actions = [
        (
            1,
            Action::PlayFaceUp {
                card_id: "e".into(),
            },
            Err(EngineError::ActOutOfTurn),
        ),
        (
            0,
            Action::PlayFaceDown {
                card_id: "a".into(),
            },
            Err(EngineError::HideNotAllowedInFirstRound),
        ),
        (
            0,
            Action::PlayFaceUp {
                card_id: "a".into(),
            },
            Ok(()),
        ),
        (
            1,
            Action::PlayFaceUp {
                card_id: "e".into(),
            },
            Ok(()),
        ),
        (
            0,
            Action::PlayFaceDown {
                card_id: "b".into(),
            },
            Ok(()),
        ),
        (
            1,
            Action::Raise { to: 6 },
            Err(EngineError::InvalidRaiseTarget),
        ),
        (1, Action::Raise { to: 3 }, Ok(())),
        (
            0,
            Action::PlayFaceUp {
                card_id: "c".into(),
            },
            Err(EngineError::RaisePending),
        ),
        (0, Action::Raise { to: 6 }, Ok(())),
        (1, Action::AcceptRaise, Ok(())),
        (
            1,
            Action::PlayFaceDown {
                card_id: "f".into(),
            },
            Ok(()),
        ),
    ];
    for (player, action, expected) in actions {
        let before_first = first.export_state();
        let before_second = second.export_state();
        assert_eq!(first.apply_action(player, &action), expected);
        assert_eq!(second.apply_action(other(player), &action), expected);
        if expected.is_err() {
            assert_eq!(first.export_state(), before_first);
            assert_eq!(second.export_state(), before_second);
        }
        assert_exchanged(&first, &second);
    }
    assert_eq!(first.score(), &Score { zero: 8, one: 4 });
    assert_eq!(second.score(), &Score { zero: 4, one: 8 });
    assert_eq!(first.current_player(), None);
    assert_eq!(second.current_player(), None);
}
