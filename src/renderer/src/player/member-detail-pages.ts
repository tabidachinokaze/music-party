import type { RoomQueueEntry } from '../../../shared/types'
import type { MemberRecommendationPage } from '../member-recommendations'

/** Loaded pages for one member. Only successful requests advance the cursor. */
export class MemberDetailPages {
  private readonly requested = new Set<string>()
  private headWaiting = new Set<string>()
  latest: MemberRecommendationPage | null = null

  accept(page: MemberRecommendationPage, requestCursor: string) {
    const head = requestCursor === ''
    const previous = this.latest
    if (head && !page.more) this.requested.clear()
    this.requested.add(requestCursor)

    const seen = new Set<string>()
    const unseen = (entries: RoomQueueEntry[]) =>
      entries.filter(({ songBizId }) => {
        if (seen.has(songBizId)) return false
        seen.add(songBizId)
        return true
      })

    // Prefer the newest page when the same occurrence changes from waiting to played.
    const first = head || !previous ? page : previous
    const older = head ? previous : page
    const firstPlayed = unseen(first.played)
    const firstWaiting = unseen(first.waiting)
    const olderPlayed = unseen(older?.played ?? [])
    let olderWaiting = older?.waiting ?? []
    if (head) {
      // The new head replaces its own waiting rows. Other pages may also contain
      // waiting rows, unless this response already contains the entire list.
      olderWaiting = page.more
        ? olderWaiting.filter((entry) => !this.headWaiting.has(entry.songBizId))
        : []
      this.headWaiting = new Set(page.waiting.map((entry) => entry.songBizId))
    }

    const tail = head && page.more && this.requested.size > 1 && previous ? previous : page
    const cursor = tail.more && !this.requested.has(tail.cursor) ? tail.cursor : ''
    this.latest = {
      user: page.user,
      played: firstPlayed.concat(olderPlayed),
      waiting: firstWaiting.concat(unseen(olderWaiting)),
      cursor,
      more: !!cursor,
    }
    return this.latest
  }
}
