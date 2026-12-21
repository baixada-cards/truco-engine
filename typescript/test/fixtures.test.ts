import assert from 'node:assert/strict'
import { readdirSync, readFileSync } from 'node:fs'
import { join, relative } from 'node:path'
import { fileURLToPath } from 'node:url'
import { test } from 'node:test'

import {
  Engine,
  executeFixture,
  validateState,
  type Action,
  type EngineFixture,
  type EngineState,
  type GameState,
  type Player,
  type Score,
} from '../src/index.ts'

const SPEC_ROOT = process.env.TRUCO_SPEC_DIR ?? fileURLToPath(
  new URL('../../.cache/truco-spec/', import.meta.url),
)
const FIXTURES_DIR = join(SPEC_ROOT, 'engine', 'fixtures')
const FIXTURE_PATHS = collectFixturePaths(FIXTURES_DIR)

test('TypeScript engine fixture corpus size matches the Rust runner corpus', () => {
  const manifest = JSON.parse(readFileSync(join(SPEC_ROOT, 'spec-manifest.json'), 'utf8'))
  assert.equal(FIXTURE_PATHS.length, manifest.corpora.engine.count)
})

for (const fixturePath of FIXTURE_PATHS) {
  test(`TypeScript engine passes ${relative(FIXTURES_DIR, fixturePath)}`, () => {
    const fixture = JSON.parse(readFileSync(fixturePath, 'utf8')) as EngineFixture
    const report = executeFixture(fixture)

    assert.equal(report.fixture_id, fixture.id)
    assert.equal(report.status, 'pass', report.message)
  })
}

// The fixture format describes live hand imports. Exercise the exported-hand
// boundary directly for historical saves that cannot occur in a fixture's
// initial_state.
function sampleState(): GameState {
  const fixture = JSON.parse(readFileSync(
    join(FIXTURES_DIR, 'hand-resolution/first-round-tie-second-round-win.json'),
    'utf8',
  )) as EngineFixture
  return fixture.initial_state
}

function restorePublicState(engine: Engine): EngineState {
  const restored = Engine.fromExportedState(engine.exportState())
  assert.deepEqual(restored.publicState(), engine.publicState())
  return restored.exportState()
}

test('last raiser is public and distinguishes histories with different raise eligibility', () => {
  const leaderRaised = Engine.fromState(sampleState())
  const followerRaised = Engine.fromState(sampleState())
  assert.equal(leaderRaised.publicState().last_raised_by, null)

  const play: Action = { type: 'play_face_up', card_id: 'p0c0' }
  const raise: Action = { type: 'raise', to: 3 }
  const accept: Action = { type: 'accept_raise' }
  for (const action of [raise, accept, play]) {
    leaderRaised.applyActionForCurrentPlayer(action)
  }
  for (const action of [play, raise, accept]) {
    followerRaised.applyActionForCurrentPlayer(action)
  }

  for (const player of [0, 1] as const) {
    const leader = leaderRaised.playerView(player)
    const follower = followerRaised.playerView(player)
    assert.equal(leader.public_state.last_raised_by, 0)
    assert.equal(follower.public_state.last_raised_by, 1)
    assert.notDeepEqual(leader, follower)
    leader.public_state.last_raised_by = 1
    assert.deepEqual(leader, follower)
  }
  const nextRaise: Action = { type: 'raise', to: 6 }
  assert(leaderRaised.legalActions(1).some(action => action.type === 'raise' && action.to === nextRaise.to))
  assert(!followerRaised.legalActions(1).some(action => action.type === 'raise' && action.to === nextRaise.to))
  restorePublicState(leaderRaised)
  restorePublicState(followerRaised)
})

test('last raiser projects pending bids and normalizes terminal stake-one folds', () => {
  const engine = Engine.fromState(sampleState())
  engine.applyActionForCurrentPlayer({ type: 'raise', to: 3 })
  assert.equal(engine.publicState().last_raised_by, 0)
  restorePublicState(engine)
  engine.applyActionForCurrentPlayer({ type: 'raise', to: 6 })
  assert.equal(engine.publicState().last_raised_by, 1)
  restorePublicState(engine)
  engine.applyActionForCurrentPlayer({ type: 'fold' })
  assert.equal(engine.exportState().state.last_raised_by, 1)
  assert.equal(engine.publicState().last_raised_by, null)
  assert.equal(engine.playerView(1).public_state.last_raised_by, null)
  assert.equal(restorePublicState(engine).state.last_raised_by, null)
})

test('finished hand import rejects missing awards and impossible match scores', () => {
  const engine = Engine.fromState(sampleState())
  engine.applyActionForCurrentPlayer({ type: 'concede_hand' })
  const saved = restorePublicState(engine)
  assert.equal(saved.hand_winner, 1)
  assert.deepEqual(saved.state.score, { 0: 0, 1: 1 })
  const withoutAward = structuredClone(saved)
  withoutAward.state.score = { 0: 0, 1: 0 }
  assert.throws(() => Engine.fromExportedState(withoutAward), { code: 'INVALID_INITIAL_STATE' })

  const bothWinners = structuredClone(saved)
  bothWinners.state.score = { 0: 12, 1: 12 }
  bothWinners.match_winner = 1
  assert.throws(() => Engine.fromExportedState(bothWinners), { code: 'INVALID_INITIAL_STATE' })
})

test('player identifiers are validated before import normalization', () => {
  const invalidPlayer = 2 as Player
  const invalidRaiser = sampleState()
  invalidRaiser.last_raised_by = invalidPlayer
  assert.throws(() => validateState(invalidRaiser), { code: 'INVALID_INITIAL_STATE' })
  assert.throws(() => Engine.fromState(invalidRaiser), { code: 'INVALID_INITIAL_STATE' })
  assert.throws(() => Engine.fromExportedState({
    state: invalidRaiser,
    hand_winner: null,
    match_winner: null,
  }), { code: 'INVALID_INITIAL_STATE' })

  const invalidLead = sampleState()
  invalidLead.current_round.plays.push({
    player: invalidPlayer,
    visibility: 'up',
    card: invalidLead.hands[1][0]!,
  })
  assert.throws(() => Engine.fromState(invalidLead), { code: 'INVALID_INITIAL_STATE' })
  const engine = Engine.fromState(sampleState())
  assert.throws(() => engine.playerView(invalidPlayer), { code: 'INVALID_PLAYER' })
})

test('finished rounds admit omitted pairs and reject any later play', () => {
  const engine = Engine.fromState(sampleState())
  for (const cardId of ['p0c0', 'p1c0', 'p0c1', 'p1c1']) {
    engine.applyActionForCurrentPlayer({ type: 'play_face_up', card_id: cardId })
  }
  const saved = restorePublicState(engine)
  assert.equal(saved.hand_winner, 0)
  const abbreviated = structuredClone(saved)
  for (const round of abbreviated.state.completed_rounds) {
    delete round.plays
  }
  assert.doesNotThrow(() => Engine.fromExportedState(abbreviated))

  const extraPlay = structuredClone(saved)
  extraPlay.state.current_round.plays.push({
    player: 0,
    visibility: 'up',
    card: extraPlay.state.hands[0].pop()!,
  })
  assert.throws(() => Engine.fromExportedState(extraPlay), { code: 'INVALID_INITIAL_STATE' })

  const extraRound = structuredClone(abbreviated)
  extraRound.state.completed_rounds.push({ leader: 0, winner: 0 })
  extraRound.state.hands = { 0: [], 1: [] }
  assert.throws(() => Engine.fromExportedState(extraRound), { code: 'INVALID_INITIAL_STATE' })

  const decidedLive = structuredClone(saved)
  decidedLive.hand_winner = null
  decidedLive.state.next_player = 0
  assert.throws(() => Engine.fromExportedState(decidedLive), { code: 'HAND_ALREADY_DECIDED' })
  decidedLive.match_winner = 2 as Player
  assert.throws(() => Engine.fromExportedState(decidedLive), { code: 'INVALID_INITIAL_STATE' })
})

test('folding a counteroffer and an eleven decision preserve reachable saves', () => {
  const ordinary = Engine.fromState(sampleState())
  for (const action of [
    { type: 'raise', to: 3 },
    { type: 'raise', to: 6 },
    { type: 'fold' },
  ] satisfies Action[]) {
    ordinary.applyActionForCurrentPlayer(action)
    restorePublicState(ordinary)
  }
  const saved = restorePublicState(ordinary)
  assert.equal(saved.state.hand_value, 1)
  assert.deepEqual(saved.state.score, { 0: 0, 1: 3 })
  const unreachableWinner = structuredClone(saved)
  unreachableWinner.hand_winner = 0
  assert.throws(() => Engine.fromExportedState(unreachableWinner), { code: 'INVALID_INITIAL_STATE' })

  const deal = sampleState()
  const singleEleven = Engine.newHand(deal.dealer, { 0: 11, 1: 10 }, deal.turnup, deal.hands)
  singleEleven.applyActionForCurrentPlayer({ type: 'fold_eleven' })
  const folded = restorePublicState(singleEleven)
  assert.deepEqual(folded.state.score, { 0: 11, 1: 11 })
  folded.state.score = { 0: 11, 1: 12 }
  folded.match_winner = 1
  assert.throws(() => Engine.fromExportedState(folded), { code: 'INVALID_INITIAL_STATE' })
})

test('reachable exports restore across every opening score and both dealers', () => {
  const deal = sampleState()
  const scores: Score[] = []
  for (let zero = 0; zero < 12; zero += 1) {
    for (let one = 0; one < 12; one += 1) {
      scores.push({ 0: zero, 1: one })
    }
  }
  for (const score of scores) {
    for (const dealer of [0, 1] as const) {
      const engine = Engine.newHand(dealer, score, deal.turnup, deal.hands)
      restorePublicState(engine)
      while (!engine.isHandOver()) {
        const actions = engine.legalActionsForCurrentPlayer()
        // Prefer successive legal offers, then accept; play through any
        // contested hand so the terminal award must also validate.
        const action = actions.find((candidate) => candidate.type === 'raise')
          ?? actions.find((candidate) => candidate.type === 'accept_raise' || candidate.type === 'accept_eleven')
          ?? actions.find((candidate) => candidate.type === 'play_face_up')
        assert.ok(action)
        engine.applyActionForCurrentPlayer(action)
        restorePublicState(engine)
      }
    }
  }
})

function collectFixturePaths(dir: string): string[] {
  const paths: string[] = []
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const path = `${dir}/${entry.name}`
    if (entry.isDirectory()) {
      paths.push(...collectFixturePaths(path))
    } else if (entry.isFile() && entry.name.endsWith('.json')) {
      paths.push(path)
    }
  }
  return paths.sort()
}
