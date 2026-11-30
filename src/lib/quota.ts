import type { AgentTask, QuotaWindow, SubscriptionQuota } from '../types/lookit'

export function rollover(window: QuotaWindow, now: number): QuotaWindow {
  const due = Date.parse(window.resetsAt)
  if (due > now) return window
  let next: number
  if (window.cadence === 'monthly') {
    const date = new Date(due)
    const today = new Date(now)
    date.setUTCDate(1)
    date.setUTCFullYear(today.getUTCFullYear(), today.getUTCMonth(), 1)
    const setBillingDay = () => {
      const end = new Date(Date.UTC(date.getUTCFullYear(), date.getUTCMonth() + 1, 0)).getUTCDate()
      date.setUTCDate(Math.min(window.billingDay, end))
    }
    setBillingDay()
    if (date.getTime() <= now) {
      date.setUTCMonth(date.getUTCMonth() + 1, 1)
      setBillingDay()
    }
    next = date.getTime()
  } else {
    const period = window.periodHours * 3_600_000
    next = due + (1 + Math.floor((now - due) / period)) * period
  }
  return { ...window, remaining: 100, resetsAt: new Date(next).toISOString() }
}

export function quotaSignals(quotas: SubscriptionQuota[]) {
  const windows = quotas.flatMap((q) => q.windows)
  return {
    tightest: windows.length
      ? windows.reduce((a, b) => (a.remaining <= b.remaining ? a : b))
      : undefined,
    soonest: windows.length
      ? windows.reduce((a, b) => (Date.parse(a.resetsAt) <= Date.parse(b.resetsAt) ? a : b))
      : undefined,
    cards: quotas.reduce((sum, q) => sum + q.resetCards, 0),
  }
}
const priority = { needs_approval: 0, failed: 1, running: 2, completed: 3 }
export const attentionQueue = (tasks: AgentTask[]) =>
  tasks
    .filter((t) => t.status !== 'completed')
    .sort(
      (a, b) =>
        priority[a.status] - priority[b.status] ||
        Date.parse(a.startedAt) - Date.parse(b.startedAt),
    )
export const quotaTone = (value: number) =>
  value <= 0 ? 'error' : value < 25 ? 'warning' : 'tertiary'
export const statusInfo = {
  needs_approval: ['待确认', 'warning'],
  failed: ['异常', 'error'],
  running: ['运行中', 'primary'],
  completed: ['已完成', 'tertiary'],
} as const
export function daysLeft(date: string, now: number) {
  const today = new Date(now)
  return Math.round(
    (Date.parse(date + 'T00:00:00Z') -
      Date.UTC(today.getFullYear(), today.getMonth(), today.getDate())) /
      86_400_000,
  )
}
export function duration(ms: number, clock = false) {
  const seconds = Math.max(0, Math.ceil(ms / 1000))
  const h = Math.floor(seconds / 3600),
    m = Math.floor(seconds / 60) % 60,
    s = seconds % 60
  if (clock) return [h, m, s].map((n) => String(n).padStart(2, '0')).join(':')
  if (h >= 24) return Math.floor(h / 24) + 'd ' + (h % 24) + 'h'
  if (h) return h + 'h ' + m + 'm'
  return m ? m + 'm ' + s + 's' : s + 's'
}
export const countdown = (end: string | undefined, now: number, clock = false) =>
  end ? duration(Date.parse(end) - now, clock) : '—'
export const shortName = (name: string) => name.split(' / ')[0]
export const workspaceName = (path: string) => path.split(/[\\/]/).filter(Boolean).at(-1) || path
