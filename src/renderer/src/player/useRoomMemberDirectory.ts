import { useEffect, useRef, useState } from 'react'
import { t } from '../../../shared/ui-language'
import type { Member } from '../../../shared/types'
import type { ApiCall } from '../music-data'
import { parseMemberDirectory } from '../member-recommendations'

type Directory = ReturnType<typeof parseMemberDirectory> & {
  roomId: string
  onlineCount: number | null
  membersKey: string
}

export function useRoomMemberDirectory(
  api: ApiCall,
  roomId: string | undefined,
  version: number | undefined,
  fallback: readonly Member[],
  onlineCount: number | null,
) {
  const [directory, setDirectory] = useState<Directory | null>(null)
  const [loading, setLoading] = useState(false)
  const [error, setError] = useState('')
  const [revision, setRevision] = useState(0)
  const latestApi = useRef(api)
  latestApi.current = api
  // The push can report a new online count before the corresponding profiles arrive.
  const membersKey = fallback.map((member) => member.uid).join(',')

  useEffect(() => {
    setError('')
    if (!roomId) {
      setDirectory(null)
      setLoading(false)
      return
    }
    let active = true
    setLoading(true)
    latestApi
      .current('multiRoomUserList', { roomId })
      .then((body) => {
        if (active) setDirectory({ ...parseMemberDirectory(body), roomId, onlineCount, membersKey })
      })
      .catch((failure) => {
        if (active)
          setError(
            failure instanceof Error
              ? failure.message
              : t('memberRecommendations.couldntLoadRecommendationsTryAgain'),
          )
      })
      .finally(() => {
        if (active) setLoading(false)
      })
    return () => {
      active = false
    }
  }, [roomId, version, membersKey, onlineCount, revision])

  const cached = directory?.roomId === roomId ? directory : null
  const page =
    cached && cached.membersKey === membersKey && cached.onlineCount === onlineCount ? cached : null
  const total = roomId ? Math.max(onlineCount ?? fallback.length, page?.total ?? 0) : 0
  let members: readonly Member[] = roomId && total > 0 ? fallback : []
  if (page) {
    members = page.members
    if (members.length < total) {
      const known = new Set(members.map((member) => member.uid))
      const additional = fallback.filter((member) => !known.has(member.uid))
      members = [...members, ...additional.slice(0, total - members.length)]
    }
  } else if (cached) {
    // Members already known to this room keep their official counts during a refresh.
    const known = new Map(cached.members.map((member) => [member.uid, member]))
    members = members.map((member) => known.get(member.uid) ?? member)
  }

  return {
    members,
    total: Math.max(total, members.length),
    complete: !!page && !error,
    loading,
    error,
    refresh: () => setRevision((value) => value + 1),
  }
}
