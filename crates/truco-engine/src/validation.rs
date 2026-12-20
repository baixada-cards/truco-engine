use crate::rules::{
    both_players_on_eleven, compare_plays, decide_hand_winner, eleven_hand_decision_player,
    expected_round_leader, first_round_leader, next_raise_after, other_player,
    score_triggers_eleven_hand, score_winner, starting_hand_value, ELEVEN_AUTO_HAND_VALUE,
    ELEVEN_FOLD_AWARD,
};
use crate::state::Visibility;
use crate::{
    Card, EngineError, GameState, Player, Score, INITIAL_HAND_VALUE, MATCH_TARGET, RAISE_LADDER,
};

pub fn validate_state(state: &GameState) -> Result<(), EngineError> {
    let state = normalize_state(state.clone())?;
    validate_normalized_state(&state)
}

pub(crate) fn validate_exported_normalized_state(
    state: &GameState,
    hand_winner: Option<Player>,
    match_winner: Option<Player>,
) -> Result<(), EngineError> {
    if match_winner.is_some_and(|player| !is_player(player)) {
        return Err(EngineError::InvalidInitialState);
    }
    if let Some(winner) = hand_winner {
        validate_finished_normalized_state(state, winner, match_winner)
    } else {
        validate_normalized_state(state)?;
        if score_winner(&state.score).is_some() || match_winner.is_some() {
            return Err(EngineError::InvalidInitialState);
        }
        Ok(())
    }
}

pub(crate) fn normalize_state(mut state: GameState) -> Result<GameState, EngineError> {
    validate_state_players(&state)?;
    if state.last_raised_by.is_none() {
        state.last_raised_by = state
            .pending_raise
            .as_ref()
            .map(|pending_raise| pending_raise.raised_by);
    }
    if state.hand_value == 1 && state.pending_raise.is_none() {
        state.last_raised_by = None;
    }

    let played_cards: Vec<(Player, Card)> = state
        .current_round
        .plays
        .iter()
        .map(|play| (play.player, play.card.clone()))
        .collect();
    for (player, played_card) in played_cards {
        let hand = player_hand_mut(&mut state, player);
        if let Some(index) = hand.iter().position(|card| card.id == played_card.id) {
            if hand[index] != played_card {
                return Err(EngineError::InvalidInitialState);
            }
            hand.remove(index);
        }
    }
    Ok(state)
}

pub(crate) fn player_hand_mut(
    state: &mut GameState,
    player: Player,
) -> &mut smallvec::SmallVec<[Card; 3]> {
    match player {
        0 => &mut state.hands.zero,
        1 => &mut state.hands.one,
        _ => unreachable!("player ids are validated to 0|1 before hand access"),
    }
}

pub(crate) fn validate_normalized_state(state: &GameState) -> Result<(), EngineError> {
    validate_shared_normalized_state(state)?;

    // A live hand cannot exist once the match is decided.
    if score_winner(&state.score).is_some() {
        return Err(EngineError::InvalidInitialState);
    }

    if both_players_on_eleven(&state.score) {
        if state.hand_value != starting_hand_value(&state.score) {
            return Err(EngineError::InvalidInitialState);
        }
        if state.pending_decision.is_some() {
            return Err(EngineError::InvalidInitialState);
        }
    }

    // Raises are forbidden for the whole hand whenever any player is on 11,
    // and a one-player-at-11 hand is worth 1 only while the decision is open
    // (accepting makes it 3; folding ends it).
    if score_triggers_eleven_hand(&state.score)
        && (state.pending_raise.is_some() || state.last_raised_by.is_some())
    {
        return Err(EngineError::InvalidInitialState);
    }
    if eleven_hand_decision_player(&state.score).is_some() {
        let expected_value = if state.pending_decision.is_some() {
            INITIAL_HAND_VALUE
        } else {
            ELEVEN_AUTO_HAND_VALUE
        };
        if state.hand_value != expected_value {
            return Err(EngineError::InvalidInitialState);
        }
    }

    let expected_leader = expected_round_leader(state.dealer, &state.completed_rounds);
    if state.current_round.leader != expected_leader {
        return Err(EngineError::InvalidInitialState);
    }

    if let Some(play) = state.current_round.plays.first() {
        if play.player != state.current_round.leader {
            return Err(EngineError::InvalidInitialState);
        }
    }

    if let Some(pending_raise) = &state.pending_raise {
        if !raise_value_reachable_from(state.hand_value, pending_raise.previous_value) {
            return Err(EngineError::InvalidInitialState);
        }
        if state.last_raised_by != Some(pending_raise.raised_by) {
            return Err(EngineError::InvalidInitialState);
        }
        let expected_to = next_raise_after(pending_raise.previous_value)
            .ok_or(EngineError::InvalidInitialState)?;
        if pending_raise.to != expected_to {
            return Err(EngineError::InvalidInitialState);
        }
    } else if state.hand_value == 1 {
        if state.last_raised_by.is_some() {
            return Err(EngineError::InvalidInitialState);
        }
    } else if state.last_raised_by.is_none() && !score_triggers_eleven_hand(&state.score) {
        return Err(EngineError::InvalidInitialState);
    }

    if let Some(decision) = &state.pending_decision {
        let expected_decision_player =
            eleven_hand_decision_player(&state.score).ok_or(EngineError::InvalidInitialState)?;
        if decision.player != expected_decision_player
            || !state.completed_rounds.is_empty()
            || !state.current_round.plays.is_empty()
        {
            return Err(EngineError::InvalidInitialState);
        }
    }

    if !live_bidding_reachable(state) {
        return Err(EngineError::InvalidInitialState);
    }

    if decide_hand_winner(
        &state.completed_rounds,
        first_round_leader(state.dealer, &state.completed_rounds),
    )
    .is_some()
    {
        return Err(EngineError::HandAlreadyDecided);
    }

    let expected_next_player = if let Some(decision) = &state.pending_decision {
        Some(decision.player)
    } else if let Some(pending_raise) = &state.pending_raise {
        Some(other_player(pending_raise.raised_by))
    } else if state.current_round.plays.is_empty() {
        Some(state.current_round.leader)
    } else {
        Some(other_player(state.current_round.plays[0].player))
    };

    if state.next_player != expected_next_player {
        return Err(EngineError::InvalidInitialState);
    }

    Ok(())
}

fn validate_finished_normalized_state(
    state: &GameState,
    hand_winner: Player,
    match_winner: Option<Player>,
) -> Result<(), EngineError> {
    validate_shared_normalized_state(state)?;

    if !is_player(hand_winner) || state.next_player.is_some() {
        return Err(EngineError::InvalidInitialState);
    }
    if state.pending_decision.is_some() || state.pending_raise.is_some() {
        return Err(EngineError::InvalidInitialState);
    }

    let expected_leader = expected_round_leader(state.dealer, &state.completed_rounds);
    if state.current_round.leader != expected_leader {
        return Err(EngineError::InvalidInitialState);
    }

    if let Some(play) = state.current_round.plays.first() {
        if play.player != state.current_round.leader {
            return Err(EngineError::InvalidInitialState);
        }
    }

    if let Some(resolved_winner) = decide_hand_winner(
        &state.completed_rounds,
        first_round_leader(state.dealer, &state.completed_rounds),
    ) {
        if resolved_winner != hand_winner || !state.current_round.plays.is_empty() {
            return Err(EngineError::InvalidInitialState);
        }
    }

    if !finished_bidding_reachable(state, hand_winner) {
        return Err(EngineError::InvalidInitialState);
    }

    if match_winner != score_winner(&state.score) {
        return Err(EngineError::InvalidInitialState);
    }

    Ok(())
}

/// Possible last raisers of the accepted stake at the final card turn. Before
/// any card is played, the opening leader starts the alternating raise chain.
/// Once a card has been played, either seat has had a card turn on which to
/// start it. Thus a single witness chain suffices for any reachable metadata.
fn accepted_raisers(state: &GameState, raises_allowed: bool) -> Vec<Option<Player>> {
    if !raises_allowed {
        return if state.hand_value == ELEVEN_AUTO_HAND_VALUE {
            vec![None]
        } else {
            vec![]
        };
    }
    if state.hand_value == INITIAL_HAND_VALUE {
        return vec![None];
    }
    if !state.completed_rounds.is_empty() || !state.current_round.plays.is_empty() {
        return vec![Some(0), Some(1)];
    }
    let steps = RAISE_LADDER
        .iter()
        .position(|&value| value == state.hand_value)
        .expect("stake was validated before bidding reachability");
    let opener = state.current_round.leader;
    vec![Some(if steps % 2 == 1 {
        opener
    } else {
        other_player(opener)
    })]
}

/// Offers achievable in one unanswered raise chain, which necessarily starts
/// with the normal card actor and alternates seats along the ladder.
fn pending_offers(value: u8, last_raiser: Option<Player>, actor: Player) -> Vec<(u8, u8, Player)> {
    let mut offers = Vec::new();
    if last_raiser == Some(actor) {
        return offers;
    }
    let mut previous = value;
    let mut bidder = actor;
    while let Some(next) = next_raise_after(previous) {
        offers.push((previous, next, bidder));
        previous = next;
        bidder = other_player(bidder);
    }
    offers
}

fn ordinary_turn(state: &GameState) -> Player {
    state
        .current_round
        .plays
        .first()
        .map_or(state.current_round.leader, |play| other_player(play.player))
}

fn live_bidding_reachable(state: &GameState) -> bool {
    if state.pending_decision.is_some() {
        // The decision and its stake/actor/no-play constraints were checked above.
        return true;
    }
    let raises_allowed = !score_triggers_eleven_hand(&state.score);
    let actor = ordinary_turn(state);
    accepted_raisers(state, raises_allowed)
        .into_iter()
        .any(|last_raiser| match &state.pending_raise {
            Some(pending) => {
                raises_allowed
                    && pending_offers(state.hand_value, last_raiser, actor).contains(&(
                        pending.previous_value,
                        pending.to,
                        pending.raised_by,
                    ))
            }
            None => last_raiser == state.last_raised_by,
        })
}

fn finished_bidding_reachable(state: &GameState, winner: Player) -> bool {
    let (winner_score, loser_score) = if winner == 0 {
        (state.score.zero, state.score.one)
    } else {
        (state.score.one, state.score.zero)
    };
    if loser_score >= MATCH_TARGET {
        return false;
    }
    let resolved = decide_hand_winner(
        &state.completed_rounds,
        first_round_leader(state.dealer, &state.completed_rounds),
    )
    .is_some();
    let actor = ordinary_turn(state);
    for prior_winner_score in 0..MATCH_TARGET {
        let prior_score = if winner == 0 {
            Score {
                zero: prior_winner_score,
                one: loser_score,
            }
        } else {
            Score {
                zero: loser_score,
                one: prior_winner_score,
            }
        };
        let award_matches =
            |award: u8| (prior_winner_score + award).min(MATCH_TARGET) == winner_score;
        // A single player on eleven may fold or concede before any card play.
        if !resolved
            && state.completed_rounds.is_empty()
            && state.current_round.plays.is_empty()
            && eleven_hand_decision_player(&prior_score) == Some(other_player(winner))
            && state.hand_value == INITIAL_HAND_VALUE
            && award_matches(ELEVEN_FOLD_AWARD)
        {
            return true;
        }
        let raises_allowed = !score_triggers_eleven_hand(&prior_score);
        for last_raiser in accepted_raisers(state, raises_allowed) {
            if (resolved || actor != winner)
                && last_raiser == state.last_raised_by
                && award_matches(state.hand_value)
            {
                return true;
            }
            if !resolved && raises_allowed {
                for (previous_value, _, bidder) in
                    pending_offers(state.hand_value, last_raiser, actor)
                {
                    // Folding/conceding a pending offer awards its immediately
                    // preceding step. At the initial stake the importer clears
                    // the recorded last proposer, including on finished hands.
                    let terminal_raiser =
                        (state.hand_value != INITIAL_HAND_VALUE).then_some(bidder);
                    if bidder == winner
                        && terminal_raiser == state.last_raised_by
                        && award_matches(previous_value)
                    {
                        return true;
                    }
                }
            }
        }
    }
    false
}

/// Check player identifiers before normalization can discard any metadata or
/// use a player to index a hand.
fn validate_state_players(state: &GameState) -> Result<(), EngineError> {
    if !is_player(state.dealer)
        || !is_player(state.current_round.leader)
        || state.next_player.is_some_and(|player| !is_player(player))
        || state
            .last_raised_by
            .is_some_and(|player| !is_player(player))
        || state
            .pending_raise
            .as_ref()
            .is_some_and(|raise| !is_player(raise.raised_by))
        || state
            .pending_decision
            .as_ref()
            .is_some_and(|decision| !is_player(decision.player))
        || state
            .current_round
            .plays
            .iter()
            .any(|play| !is_player(play.player))
        || state.completed_rounds.iter().any(|round| {
            !is_player(round.leader)
                || round.winner.is_some_and(|winner| !is_player(winner))
                || round.plays.iter().any(|play| !is_player(play.player))
        })
    {
        return Err(EngineError::InvalidInitialState);
    }
    Ok(())
}

pub(crate) fn validate_score(score: &Score) -> Result<(), EngineError> {
    if score.zero > MATCH_TARGET
        || score.one > MATCH_TARGET
        || (score.zero == MATCH_TARGET && score.one == MATCH_TARGET)
    {
        return Err(EngineError::InvalidInitialState);
    }
    Ok(())
}

fn validate_shared_normalized_state(state: &GameState) -> Result<(), EngineError> {
    validate_score(&state.score)?;
    if !RAISE_LADDER.contains(&state.hand_value) {
        return Err(EngineError::InvalidInitialState);
    }
    if state.completed_rounds.len() > 3 || state.current_round.plays.len() > 1 {
        return Err(EngineError::InvalidInitialState);
    }
    if state.pending_decision.is_some() && state.pending_raise.is_some() {
        return Err(EngineError::InvalidInitialState);
    }
    if state
        .completed_rounds
        .iter()
        .any(|round| !valid_completed_round_history(round, state))
    {
        return Err(EngineError::InvalidInitialState);
    }
    // A hand cannot produce a third round if the first two already decided it.
    if state.completed_rounds.len() == 3
        && decide_hand_winner(
            &state.completed_rounds[..2],
            state.completed_rounds[0].leader,
        )
        .is_some()
    {
        return Err(EngineError::InvalidInitialState);
    }
    validate_round_leader_chain(state)?;
    let first_round_plays = state
        .completed_rounds
        .first()
        .map_or(state.current_round.plays.as_slice(), |round| {
            round.plays.as_slice()
        });
    if first_round_plays
        .iter()
        .any(|play| matches!(play.visibility, Visibility::Down))
    {
        return Err(EngineError::InvalidInitialState);
    }
    if has_duplicate_physical_cards(state) || has_duplicate_card_ids(state) {
        return Err(EngineError::InvalidInitialState);
    }
    validate_card_counts(state)?;

    Ok(())
}

/// Each round's leader is forced by the rules: the dealer's opponent leads
/// round 1 (the dealer is pé), and afterwards the previous round's winner —
/// or its leader, on a tie — leads. `Engine::from_state` derives
/// `first_round_leader` from this history, and that value decides
/// all-three-tied hands, so a corrupted chain corrupts hand resolution.
fn validate_round_leader_chain(state: &GameState) -> Result<(), EngineError> {
    if let Some(first) = state.completed_rounds.first() {
        if first.leader != other_player(state.dealer) {
            return Err(EngineError::InvalidInitialState);
        }
    }
    for pair in state.completed_rounds.windows(2) {
        if pair[1].leader != pair[0].winner.unwrap_or(pair[0].leader) {
            return Err(EngineError::InvalidInitialState);
        }
    }
    Ok(())
}

/// Card-count conservation: every completed round consumed exactly one card
/// per player and a current-round play consumes one more, so each hand must
/// hold exactly `3 - completed - played_now` cards. (Folded hands keep their
/// remaining cards, so this holds for finished states too.)
fn validate_card_counts(state: &GameState) -> Result<(), EngineError> {
    for player in [0u8, 1u8] {
        let played_now = state
            .current_round
            .plays
            .iter()
            .filter(|play| play.player == player)
            .count();
        let expected = 3usize
            .checked_sub(state.completed_rounds.len())
            .and_then(|left| left.checked_sub(played_now))
            .ok_or(EngineError::InvalidInitialState)?;
        if state.hands.player(player).len() != expected {
            return Err(EngineError::InvalidInitialState);
        }
    }
    Ok(())
}

fn all_physical_cards(state: &GameState) -> impl Iterator<Item = &Card> {
    state
        .hands
        .zero
        .iter()
        .chain(state.hands.one.iter())
        .chain(
            state
                .completed_rounds
                .iter()
                .flat_map(|round| round.plays.iter().map(|play| &play.card)),
        )
        .chain(state.current_round.plays.iter().map(|play| &play.card))
}

fn has_duplicate_physical_cards(state: &GameState) -> bool {
    let mut seen = vec![(state.turnup.rank, state.turnup.suit)];
    for card in all_physical_cards(state) {
        let key = (card.rank, card.suit);
        if seen.contains(&key) {
            return true;
        }
        seen.push(key);
    }
    false
}

/// Card ids must be unique: `apply_play` finds cards by id, so a duplicated
/// id makes action application ambiguous.
fn has_duplicate_card_ids(state: &GameState) -> bool {
    let mut seen: Vec<&str> = Vec::new();
    for card in all_physical_cards(state) {
        if seen.contains(&card.id.as_ref()) {
            return true;
        }
        seen.push(&card.id);
    }
    false
}

fn is_player(player: Player) -> bool {
    matches!(player, 0 | 1)
}

fn raise_value_reachable_from(current: u8, target: u8) -> bool {
    let mut step = Some(current);

    while let Some(value) = step {
        if value == target {
            return true;
        }
        step = next_raise_after(value);
    }

    false
}

fn valid_completed_round_history(round: &crate::CompletedRound, state: &GameState) -> bool {
    if round.plays.is_empty() {
        return true;
    }
    if round.plays.len() != 2 {
        return false;
    }
    let first = &round.plays[0];
    let second = &round.plays[1];
    first.player == round.leader
        && is_player(first.player)
        && is_player(second.player)
        && first.player != second.player
        && compare_plays(&state.turnup, first, second) == round.winner
}
