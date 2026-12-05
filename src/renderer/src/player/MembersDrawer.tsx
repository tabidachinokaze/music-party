import { t } from '../../../shared/ui-language'
import { useLayoutEffect, useRef, useState } from 'react'
import { ArrowUpToLine, Music2, Trash2 } from 'lucide-react'
import type { Member, RoomQueueEntry } from '../../../shared/types'
import type { useParty } from '../useParty'
import {
  currentMemberRecommendation,
  currentRecommendationOwner,
  memberRecommendationGroups,
  type RoomMemberSummary,
} from '../member-recommendations'
import { UserAvatar } from '../design/UserAvatar'
import { Overlay } from './Overlay'
import { MusicianNames } from '../MusicianNames'
import { useQueueTracks } from './useQueueTracks'
import { useMemberRecommendations } from './useMemberRecommendations'
import { useMemberRecommendationDetail } from './useMemberRecommendationDetail'
import { useRoomMemberDirectory } from './useRoomMemberDirectory'
import './member-recommendations.css'

function MemberAvatar({ member }: { member: Member }) {
  return (
    <UserAvatar
      className="member-recommendation-avatar"
      name={member.nickname}
      src={member.avatar}
    />
  )
}

export function MembersDrawer({
  party: p,
  selected,
  onSelect,
  onArtist,
  onClose,
}: {
  party: ReturnType<typeof useParty>
  selected: Member | null
  onSelect(member: Member): void
  onArtist(id: string, name: string): void
  onClose(): void
}) {
  const [removing, setRemoving] = useState<RoomQueueEntry | null>(null)
  const records = useMemberRecommendations(
    p.api,
    p.room?.roomId,
    p.roomPlayback?.version,
    p.members.map((member) => member.uid).join(','),
    p.queueRevision,
  )
  const directory = useRoomMemberDirectory(
    p.api,
    p.room?.roomId,
    p.roomPlayback?.version,
    p.members,
  )
  const current = currentMemberRecommendation(
      p.roomPlayback,
      [...records.played, ...records.waiting],
      p.current,
    ),
    owner = currentRecommendationOwner(directory.members, current),
    member = directory.members.find((member) => member.uid === selected?.uid) || selected
  const detail = useMemberRecommendationDetail(
    p.api,
    p.room?.roomId,
    member?.uid,
    p.roomPlayback?.version,
    p.queueRevision,
  )
  const loadedGroups = detail.ready
    ? { played: detail.played, waiting: detail.waiting }
    : { played: records.played, waiting: records.waiting }
  const groups = member
    ? memberRecommendationGroups(member.uid, loadedGroups.played, loadedGroups.waiting, current)
    : null
  const { tracks } = useQueueTracks(
    p.api,
    p.room?.roomId || '',
    groups ? [...groups.waiting, ...groups.played].map((entry) => entry.songId) : [],
  )
  const directoryRef = useRef<HTMLDivElement>(null)
  const directoryPosition = useRef(0)
  const lastMember = useRef('')
  const memberUid = member?.uid
  useLayoutEffect(() => {
    if (memberUid) {
      lastMember.current = memberUid
    } else if (directoryRef.current) {
      directoryRef.current.scrollTop = directoryPosition.current
      if (lastMember.current) {
        const row = Array.from(
          directoryRef.current.querySelectorAll<HTMLElement>('[data-member]'),
        ).find((node) => node.dataset.member === lastMember.current)
        row?.focus({ preventScroll: true })
      }
    }
  }, [memberUid])
  function selectMember(target: Member) {
    directoryPosition.current = directoryRef.current?.scrollTop || 0
    onSelect(target)
  }
  const selectedReady = member
    ? detail.ready || (!!detail.error && records.complete)
    : records.complete
  const selectedLoading = member
    ? detail.loading || (!detail.ready && records.loading)
    : records.loading
  const officialCount = (uid: string): number | undefined => {
    const summary = (directory.members as readonly RoomMemberSummary[]).find(
      (candidate: RoomMemberSummary) => candidate.uid === uid,
    )
    return summary && typeof summary.rcmdSongCount === 'number' ? summary.rcmdSongCount : undefined
  }
  const selectedCount =
    detail.user?.rcmdSongCount ??
    (member ? officialCount(member.uid) : undefined) ??
    (groups ? groups.waiting.length + groups.played.length : 0)
  const onRecommendationScroll = (event: React.UIEvent<HTMLDivElement>) => {
    const el = event.currentTarget
    if (el.scrollHeight - el.scrollTop - el.clientHeight < 320) void detail.loadMore()
  }
  const missingMembers = Math.max(0, directory.total - directory.members.length)
  const count = (uid: string) => {
    const official = officialCount(uid)
    if (official !== undefined) return official
    const groups = memberRecommendationGroups(uid, records.played, records.waiting, current)
    return groups.waiting.length + groups.played.length
  }
  // The official directory makes the legacy aggregation redundant; its errors are noise then.
  const officialActive = directory.complete || directory.loading
  const detailInlineError = !!member && detail.ready && !!detail.error
  const readError =
    (detail.error && !detail.ready && !records.complete ? detail.error : '') ||
    (!officialActive && (!member || !detail.ready) ? records.error : '') ||
    (!member && !records.complete && !records.loading && !directory.complete
      ? directory.error
      : '') ||
    (p.memberStatusError ? p.membersStatus : '')
  const renderGroup = (title: string, entries: RoomQueueEntry[], waiting: boolean) => (
    <section className="member-recommendation-group" aria-label={title}>
      <h3>
        {title} · {entries.length}
      </h3>
      {!entries.length && <p className="muted">{t('membersDrawer.noSongs')}</p>}
      {entries.map((entry) => (
        <div
          key={entry.songBizId}
          className="member-recommendation-song"
          data-biz-id={entry.songBizId}
          data-current={entry.songBizId === current?.songBizId}
        >
          {entry.track.cover ? (
            <img src={entry.track.cover} alt="" loading="lazy" referrerPolicy="no-referrer" />
          ) : (
            <span className="member-recommendation-art">
              <Music2 size={18} />
            </span>
          )}
          <div className="member-recommendation-copy">
            <strong>{entry.track.name}</strong>
            <small>
              <MusicianNames
                credits={tracks[entry.songId]?.artists || entry.track.artists}
                fallback={entry.track.artist}
                onOpen={onArtist}
              />
            </small>
            {entry.songBizId === current?.songBizId && <span>{t('common.nowPlaying')}</span>}
          </div>
          {waiting ? (
            <div className="member-recommendation-actions">
              <button
                className="icon-btn"
                aria-label={t('common.upvote', { name: entry.track.name })}
                title={entry.uped ? t('membersDrawer.upvoted') : t('membersDrawer.upvote')}
                disabled={!!p.busy || entry.uped}
                onClick={() =>
                  p.act(t('membersDrawer.upvoteAction'), () =>
                    p.recommendOperation('multiUp', entry),
                  )
                }
              >
                <ArrowUpToLine size={16} />
                {!!entry.upCount && <small>{entry.upCount}</small>}
              </button>
              {entry.songRcmdUid === String(p.account?.userId) && (
                <button
                  className="icon-btn"
                  aria-label={t('common.removeRecommendation', { name: entry.track.name })}
                  disabled={!!p.busy}
                  onClick={() => {
                    p.setError('')
                    setRemoving(entry)
                  }}
                >
                  <Trash2 size={16} />
                </button>
              )}
            </div>
          ) : (
            <small className="member-recommendation-likes">
              {t('room.likeCount', { count: entry.likeCount })}
            </small>
          )}
        </div>
      ))}
    </section>
  )
  return (
    <Overlay title={t('common.roomMembers')} onClose={onClose}>
      {member && groups ? (
        <>
          <div className="member-recommendation-heading">
            <MemberAvatar member={member} />
            <strong>{member.nickname}</strong>
            <small>
              {selectedReady
                ? t('membersDrawer.tracksRecommended', {
                    count: selectedCount,
                  })
                : t('membersDrawer.loadingRecommendationCount')}
            </small>
          </div>
          <div
            data-list-viewport=""
            className="member-recommendation-list"
            onScroll={onRecommendationScroll}
          >
            {selectedReady ? (
              <>
                {renderGroup(t('membersDrawer.upNext'), groups.waiting, true)}
                {renderGroup(t('membersDrawer.previouslyPlayed'), groups.played, false)}
                {member && detail.more && !detailInlineError && (
                  <div className="member-recommendation-more">
                    <button
                      className="secondary"
                      disabled={detail.loadingMore}
                      onClick={() => void detail.loadMore()}
                    >
                      {detail.loadingMore
                        ? t('memberRecommendations.loadingMore')
                        : t('memberRecommendations.loadMore')}
                    </button>
                  </div>
                )}
                {detailInlineError && (
                  <div className="member-recommendation-more">
                    <p className="queue-error" role="alert">
                      {detail.error}
                      <button
                        className="text-btn"
                        disabled={detail.loadingMore}
                        onClick={() => void detail.loadMore()}
                      >
                        {t('common.retry')}
                      </button>
                    </p>
                  </div>
                )}
              </>
            ) : (
              <p className="chat-empty">
                {selectedLoading
                  ? t('membersDrawer.loadingRecommendations')
                  : t('membersDrawer.recommendationsUnavailable')}
              </p>
            )}
          </div>
        </>
      ) : (
        <>
          {owner && (
            <button
              className="member-current-recommender"
              aria-label={t('room.viewRecommender', { nickname: owner.nickname })}
              onClick={() => selectMember(owner)}
            >
              <Music2 size={18} />
              <MemberAvatar member={owner} />
              <strong>{owner.nickname}</strong>
              <small>{p.playing ? t('common.nowPlaying') : t('membersDrawer.paused')}</small>
            </button>
          )}
          <div ref={directoryRef} data-list-viewport="" className="member-directory">
            {directory.members.map((member) => (
              <button
                className="member-directory-row"
                key={member.uid}
                data-member={member.uid}
                aria-label={t('room.viewRecommendations', { nickname: member.nickname })}
                onClick={() => selectMember(member)}
              >
                <MemberAvatar member={member} />
                <strong>{member.nickname}</strong>
                {String(p.account?.userId) === member.uid && <span>{t('common.me')}</span>}
                <small>
                  {officialCount(member.uid) !== undefined || records.complete
                    ? t('membersDrawer.memberTrackCount', { count: count(member.uid) })
                    : '—'}
                </small>
              </button>
            ))}
            {Array.from({ length: Math.min(8, missingMembers) }, (_, index) => (
              <div className="member-pending" key={index}>
                <span className="member-pending-avatar" aria-hidden="true" />
                <span>
                  {index === 7 && missingMembers > 8
                    ? t('room.waitingForProfiles', { count: missingMembers - index })
                    : t('membersDrawer.waitingForMemberDetails')}
                </span>
              </div>
            ))}
            {!directory.members.length && !directory.total && (
              <p className="chat-empty">
                {directory.loading
                  ? t('membersDrawer.loadingMembers')
                  : p.memberStatusError && !directory.complete
                    ? t('membersDrawer.memberDetailsUnavailable')
                    : t('membersDrawer.noRoomMembers')}
              </p>
            )}
          </div>
        </>
      )}
      {readError && (
        <p className="queue-error" role="alert">
          {readError}
          <button
            className="text-btn"
            disabled={!!p.busy || records.loading}
            onClick={() => {
              if (p.memberStatusError)
                void p.act(t('membersDrawer.refreshMembers'), p.refreshMembers)
              if (detail.error) detail.refresh()
              if (directory.error) directory.refresh()
              if (records.error) records.refresh()
            }}
          >
            {t('common.retry')}
          </button>
        </p>
      )}
      {removing && (
        <Overlay title={t('common.removeYourRecommendation')} onClose={() => setRemoving(null)}>
          <p className="overlay-intro">
            {t('common.removeFromTheRoomQueue', { name: removing.track.name })}
          </p>
          {p.error && (
            <p className="private-error" role="alert">
              {p.error}
            </p>
          )}
          <div className="row-actions">
            <button className="secondary" onClick={() => setRemoving(null)}>
              {t('common.cancel')}
            </button>
            <button
              className="primary"
              disabled={!!p.busy}
              onClick={() =>
                p.act(t('membersDrawer.removeRecommendation'), async () => {
                  await p.recommendOperation('multiRemove', removing)
                  setRemoving(null)
                })
              }
            >
              {t('membersDrawer.confirmRemoveRecommendation')}
            </button>
          </div>
        </Overlay>
      )}
    </Overlay>
  )
}
