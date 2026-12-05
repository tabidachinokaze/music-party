import { expect, it } from 'vitest'
import { MemberDetailRequestGate } from '../src/renderer/src/player/member-detail-request-gate'

it('keeps member B single-flight when member A releases its page after the switch', () => {
  const gate = new MemberDetailRequestGate()
  // A's next page is in flight when the user switches to B.
  const alice = gate.begin()
  const alicePage = gate.tryStart()
  expect(alicePage).toBe(alice)
  const bob = gate.begin()
  const bobPage = gate.tryStart()
  expect(bobPage).toBe(bob)
  // A resolves late: it must not release B's lock, or B's cursor would be requested twice.
  gate.finish(alicePage!)
  expect(gate.isCurrent(alicePage!)).toBe(false)
  expect(gate.tryStart()).toBeNull()
  // B resolves; only then may the same cursor be requested again.
  gate.finish(bobPage!)
  expect(gate.tryStart()).not.toBeNull()
})

it('releases the lock once per generation', () => {
  const gate = new MemberDetailRequestGate()
  const run = gate.begin()
  expect(gate.tryStart()).toBe(run)
  expect(gate.tryStart()).toBeNull()
  gate.finish(run)
  expect(gate.tryStart()).toBe(run)
  gate.invalidate()
  expect(gate.isCurrent(run)).toBe(false)
})
