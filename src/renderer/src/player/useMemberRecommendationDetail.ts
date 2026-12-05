import { useCallback, useEffect, useRef, useState } from 'react'
import { t } from '../../../shared/ui-language'
import type { ApiCall } from '../music-data'
import { parseMemberRecommendation, type MemberRecommendationPage } from '../member-recommendations'
import { MemberDetailPages } from './member-detail-pages'
import { MemberDetailRequestGate } from './member-detail-request-gate'

export function useMemberRecommendationDetail(
  api: ApiCall,
  roomId: string | undefined,
  uid: string | undefined,
  version: number | undefined,
  actionRevision: number,
) {
  const [detail, setDetail] = useState<MemberRecommendationPage | null>(null)
  const [loading, setLoading] = useState(false)
  const [loadingMore, setLoadingMore] = useState(false)
  const [error, setError] = useState('')
  const [revision, setRevision] = useState(0)
  const gate = useRef<MemberDetailRequestGate | null>(null)
  if (!gate.current) gate.current = new MemberDetailRequestGate()
  const pages = useRef<MemberDetailPages | null>(null)
  const refreshing = useRef(false)
  const identity = useRef('')
  const lastAction = useRef(actionRevision)
  const lastRevision = useRef(0)
  const latestApi = useRef(api)
  latestApi.current = api

  useEffect(() => {
    const requestGate = gate.current!
    const run = requestGate.begin()
    const nextIdentity = `${roomId ?? ''}:${uid ?? ''}`
    if (
      identity.current !== nextIdentity ||
      lastAction.current !== actionRevision ||
      lastRevision.current !== revision
    ) {
      pages.current = null
      setDetail(null)
      setError('')
    }
    identity.current = nextIdentity
    lastAction.current = actionRevision
    lastRevision.current = revision
    setLoadingMore(false)

    if (!roomId || !uid) {
      setLoading(false)
      refreshing.current = false
      return
    }

    const memberPages = (pages.current ??= new MemberDetailPages())
    setLoading(true)
    refreshing.current = true
    latestApi
      .current('multiRoomUserInfo', { roomId, userId: uid })
      .then((body) => {
        if (!requestGate.isCurrent(run)) return
        setDetail(memberPages.accept(parseMemberRecommendation(body, uid), ''))
        setError('')
      })
      .catch((failure) => {
        if (requestGate.isCurrent(run) && !memberPages.latest)
          setError(
            failure instanceof Error
              ? failure.message
              : t('memberRecommendations.couldntLoadRecommendationsTryAgain'),
          )
      })
      .finally(() => {
        if (requestGate.isCurrent(run)) {
          refreshing.current = false
          setLoading(false)
        }
      })
    return () => requestGate.invalidate()
  }, [roomId, uid, version, actionRevision, revision])

  const loadMore = useCallback(async () => {
    if (identity.current !== `${roomId ?? ''}:${uid ?? ''}`) return
    const memberPages = pages.current
    const cursor = memberPages?.latest?.cursor
    if (!roomId || !uid || !memberPages || !cursor || refreshing.current) return
    const requestGate = gate.current!,
      run = requestGate.tryStart()
    if (run === null) return
    setLoadingMore(true)
    setError('')
    try {
      const body = await latestApi.current('multiRoomUserInfo', { roomId, userId: uid, cursor })
      if (!requestGate.isCurrent(run)) return
      setDetail(memberPages.accept(parseMemberRecommendation(body, uid), cursor))
    } catch (failure) {
      if (requestGate.isCurrent(run))
        setError(
          failure instanceof Error
            ? failure.message
            : t('memberRecommendations.couldntLoadRecommendationsTryAgain'),
        )
    } finally {
      requestGate.finish(run)
      if (requestGate.isCurrent(run)) setLoadingMore(false)
    }
  }, [roomId, uid])

  return {
    user: detail?.user ?? null,
    played: detail?.played ?? [],
    waiting: detail?.waiting ?? [],
    ready: detail !== null,
    complete: detail !== null && !detail.more,
    more: detail?.more ?? false,
    loading,
    loadingMore,
    error,
    loadMore,
    refresh: () => setRevision((value) => value + 1),
  }
}
