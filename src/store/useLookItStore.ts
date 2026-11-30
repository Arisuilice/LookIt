import { create } from 'zustand'
import { createSeed } from '../data/seedData'
import { command } from '../lib/tauriBridge'
import { rollover } from '../lib/quota'
import type {
  ActiveTab,
  IslandMode,
  LookItSettings,
  ProviderId,
  Snapshot,
  SubscriptionQuota,
} from '../types/lookit'

interface IslandStore extends Snapshot {
  islandMode: IslandMode
  activeTab: ActiveTab
  showSettings: boolean
  pinned: boolean
  privacyMode: boolean
  fullscreen: boolean
  selectedProviderId: ProviderId | null
  error: string | null
  setMode: (mode: IslandMode) => void
  setTab: (tab: ActiveTab) => void
  selectProvider: (id: ProviderId | null) => void
  togglePin: () => void
  toggleSettings: () => void
  clearError: () => void
  hydrate: () => Promise<boolean>
  autoRollover: (now: number) => void
  useResetCard: (id: ProviderId, windowId: string) => Promise<boolean>
  upsertQuota: (quota: SubscriptionQuota) => Promise<boolean>
  deleteQuota: (id: ProviderId) => Promise<boolean>
  acknowledgeTask: (id: string) => Promise<boolean>
  dismissTask: (id: string) => Promise<boolean>
  updateSettings: (patch: Partial<LookItSettings>) => Promise<boolean>
  resetPosition: () => Promise<boolean>
  resetDemo: () => Promise<boolean>
}

const seed = createSeed()
export const useLookItStore = create<IslandStore>((set, get) => {
  // Serialize IPC responses and evaluate settings patches against the latest snapshot.
  let tail: Promise<unknown> = Promise.resolve()
  const commit = (operation: (state: Snapshot) => Promise<Snapshot>) => {
    const run = tail
      .then(async () => {
        const { quotas, tasks, settings } = get()
        const next = await operation({ quotas, tasks, settings })
        set({
          quotas: next.quotas,
          tasks: next.tasks,
          settings: next.settings,
          privacyMode: next.settings.privacyMode,
          error: null,
        })
        return true
      })
      .catch((error) => {
        set({ error: error instanceof Error ? error.message : String(error) })
        return false
      })
    tail = run
    return run
  }
  let rolling = false
  return {
    ...seed,
    islandMode: 'compact',
    activeTab: 'overview',
    selectedProviderId: null,
    showSettings: false,
    pinned: false,
    privacyMode: false,
    fullscreen: false,
    error: null,
    setMode: (islandMode) =>
      set(
        islandMode === 'expanded'
          ? { islandMode }
          : { islandMode, showSettings: false, pinned: false },
      ),
    setTab: (activeTab) => set({ activeTab, showSettings: false }),
    selectProvider: (selectedProviderId) =>
      set({ selectedProviderId, activeTab: 'quotas', showSettings: false }),
    togglePin: () => set((s) => ({ pinned: !s.pinned })),
    toggleSettings: () => set((s) => ({ showSettings: !s.showSettings })),
    clearError: () => set({ error: null }),
    hydrate: () => commit((state) => command('get_initial_state', {}, () => state)),
    autoRollover: (now) => {
      if (
        rolling ||
        !get().quotas.some((q) => q.windows.some((w) => Date.parse(w.resetsAt) <= now))
      )
        return
      rolling = true
      void commit((state) =>
        command('get_initial_state', {}, () => ({
          ...state,
          quotas: state.quotas.map((q) => ({
            ...q,
            windows: q.windows.map((w) => rollover(w, now)),
          })),
        })),
      ).finally(() => {
        rolling = false
      })
    },
    useResetCard: (providerId, windowId) =>
      commit((state) =>
        command('use_reset_card', { providerId, windowId }, () => {
          const q = state.quotas.find((q) => q.providerId === providerId)
          const w = q?.windows.find((w) => w.id === windowId)
          if (!q || !w || !q.resetCards) throw new Error('额度窗口不存在或重置卡已用完')
          const now = Date.now()
          const windows = q.windows.map((w) => rollover(w, now))
          const previousRemaining = windows.find((w) => w.id === windowId)!.remaining
          const updated = {
            ...q,
            resetCards: q.resetCards - 1,
            windows: windows.map((w) => (w.id === windowId ? { ...w, remaining: 100 } : w)),
            resetLog: [
              {
                id: crypto.randomUUID(),
                usedAt: new Date(now).toISOString(),
                windowId,
                previousRemaining,
              },
              ...q.resetLog,
            ],
          }
          return { ...state, quotas: state.quotas.map((item) => (item === q ? updated : item)) }
        }),
      ),
    upsertQuota: (quota) =>
      commit((state) =>
        command('upsert_quota', { quota }, () => {
          const exists = state.quotas.some((q) => q.providerId === quota.providerId)
          const updated = { ...quota, windows: quota.windows.map((w) => rollover(w, Date.now())) }
          return {
            ...state,
            quotas: exists
              ? state.quotas.map((q) => (q.providerId === quota.providerId ? updated : q))
              : [...state.quotas, updated],
          }
        }),
      ),
    deleteQuota: (providerId) =>
      commit((state) =>
        command('delete_quota', { providerId }, () => ({
          ...state,
          quotas: state.quotas.filter((q) => q.providerId !== providerId),
        })),
      ),
    acknowledgeTask: (id) =>
      commit((state) =>
        command('acknowledge_task', { id }, () => ({
          ...state,
          tasks: state.tasks.map((task) =>
            task.id !== id || !['needs_approval', 'failed'].includes(task.status)
              ? task
              : {
                  ...task,
                  status: 'completed',
                  currentStep: '已手动解决',
                  progress: 1,
                  step: task.totalSteps,
                  finishedAt: new Date().toISOString(),
                },
          ),
        })),
      ),
    dismissTask: (id) =>
      commit((state) =>
        command('dismiss_task', { id }, () => ({
          ...state,
          tasks: state.tasks.filter((task) => task.id !== id),
        })),
      ),
    updateSettings: (patch) =>
      commit((state) => {
        const settings = { ...state.settings, ...patch }
        return command('update_settings', { settings }, () => ({ ...state, settings }))
      }),
    resetPosition: () =>
      commit((state) => {
        const position = { anchor: 'center', monitor: 'primary', offsetY: 8 } as const
        return command('set_island_position', position, () => ({
          ...state,
          settings: { ...state.settings, ...position },
        }))
      }),
    resetDemo: () => commit(() => command('reset_demo_data', {}, () => createSeed())),
  }
})
