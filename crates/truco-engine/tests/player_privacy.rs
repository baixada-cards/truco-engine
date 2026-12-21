use truco_engine::{Action, Card, Engine, EngineError, Hands, Rank, Score, Suit, Turnup};

fn deal() -> Engine {
    let card = |id: &str, rank| Card {
        id: id.into(),
        rank,
        suit: Suit::Diamonds,
    };
    Engine::new_hand(
        1,
        Score { zero: 0, one: 0 },
        Turnup {
            rank: Rank::Seven,
            suit: Suit::Spades,
        },
        Hands {
            zero: smallvec::smallvec![
                card("a", Rank::King),
                card("b", Rank::Four),
                card("c", Rank::Queen),
            ],
            one: smallvec::smallvec![
                card("d", Rank::Five),
                card("e", Rank::Six),
                card("f", Rank::Jack),
            ],
        },
    )
    .unwrap()
}

fn play_up(id: &str) -> Action {
    Action::PlayFaceUp { card_id: id.into() }
}

#[test]
fn snapshots_distinguish_raise_eligibility_by_public_last_raiser() {
    let mut leader_raised = deal();
    let mut follower_raised = leader_raised.clone();

    for action in [Action::Raise { to: 3 }, Action::AcceptRaise, play_up("a")] {
        leader_raised
            .apply_action_for_current_player(&action)
            .unwrap();
    }

    for action in [play_up("a"), Action::Raise { to: 3 }, Action::AcceptRaise] {
        follower_raised
            .apply_action_for_current_player(&action)
            .unwrap();
    }

    assert_eq!(leader_raised.current_player(), Some(1));
    assert_eq!(follower_raised.current_player(), Some(1));
    assert_eq!(leader_raised.state().last_raised_by, Some(0));
    assert_eq!(follower_raised.state().last_raised_by, Some(1));
    for player in [0, 1] {
        let mut leader_view = leader_raised.player_view(player).unwrap();
        let follower_view = follower_raised.player_view(player).unwrap();
        assert_eq!(leader_view.public_state.last_raised_by, Some(0));
        assert_eq!(follower_view.public_state.last_raised_by, Some(1));
        assert_ne!(leader_view, follower_view);
        leader_view.public_state.last_raised_by = Some(1);
        assert_eq!(leader_view, follower_view);
    }

    let next_raise = Action::Raise { to: 6 };
    assert!(leader_raised
        .legal_actions(1)
        .unwrap()
        .contains(&next_raise));
    assert!(!follower_raised
        .legal_actions(1)
        .unwrap()
        .contains(&next_raise));
    assert_eq!(
        follower_raised.apply_action(1, &next_raise),
        Err(EngineError::RaiseNotAllowed)
    );
    assert!(leader_raised.apply_action(1, &next_raise).is_ok());
}

#[test]
fn alternate_concealed_leads_remain_indistinguishable_after_reply() {
    let mut low = deal();
    low.apply_action(0, &play_up("a")).unwrap();
    low.apply_action(1, &play_up("d")).unwrap();
    let mut high = low.clone();

    // Both are legal second-round leads, but "c" is a manilha and "b" is not.
    low.apply_action(
        0,
        &Action::PlayFaceDown {
            card_id: "b".into(),
        },
    )
    .unwrap();
    high.apply_action(
        0,
        &Action::PlayFaceDown {
            card_id: "c".into(),
        },
    )
    .unwrap();

    let low_view = low.player_view(1).unwrap();
    assert_eq!(low_view, high.player_view(1).unwrap());
    assert_eq!(low_view.public_state.current_round.plays[0].card, None);
    assert_eq!(low.legal_actions(1), high.legal_actions(1));
    assert_eq!(
        low.strategic_legal_actions(1),
        high.strategic_legal_actions(1)
    );

    // Guessing either private card id fails with the same reason in both hands.
    for id in ["b", "c"] {
        assert_eq!(
            low.apply_action(1, &play_up(id)),
            Err(EngineError::CardNotInHand)
        );
        assert_eq!(
            high.apply_action(1, &play_up(id)),
            Err(EngineError::CardNotInHand)
        );
    }

    low.apply_action(1, &play_up("e")).unwrap();
    high.apply_action(1, &play_up("e")).unwrap();

    assert_eq!(low.current_player(), Some(1));
    assert_eq!(high.current_player(), Some(1));
    let low_view = low.player_view(1).unwrap();
    assert_eq!(low_view, high.player_view(1).unwrap());
    assert_eq!(low_view.public_state.completed_rounds.len(), 2);
    assert_eq!(low_view.public_state.completed_rounds[1].winner, Some(1));
    assert_eq!(low.legal_actions(1), high.legal_actions(1));
    assert_eq!(
        low.strategic_legal_actions(1),
        high.strategic_legal_actions(1)
    );
    assert_ne!(
        low.state().completed_rounds[1].plays[0].card,
        high.state().completed_rounds[1].plays[0].card
    );
}
